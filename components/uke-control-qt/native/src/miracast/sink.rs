// SPDX-License-Identifier: MIT
//! A single foreground WFD sink. Only the explicitly selected, private
//! NetworkManager group can supply the RTSP and transport endpoints.
use super::*;
use std::net::UdpSocket;
use tokio::net::TcpSocket;

const CAPS: &str = concat!(
    "wfd_video_formats: 40 00 01 10 00000100 00000000 00000000 00 0000 0000 00 none none\r\n",
    "wfd_audio_codecs: AAC 00000001 00\r\n",
    "wfd_client_rtp_ports: RTP/AVP/UDP;unicast 19000 0 mode=play\r\n",
    "wfd_content_protection: none\r\n",
    "wfd_uibc_capability: none\r\n",
    "wfd_coupled_sink: none\r\n",
    "wfd_display_edid: none\r\n",
);

fn neighbor(table: &str, device: &str, local: Ipv4Addr, prefix: u8) -> Option<Ipv4Addr> {
    if !device.starts_with("p2p-") || !(16..=30).contains(&prefix) { return None; }
    let mask = u32::MAX << (32 - prefix);
    let network = u32::from(local) & mask;
    let mut found = None;
    for line in table.lines().skip(1) {
        let words = line.split_ascii_whitespace().collect::<Vec<_>>();
        if words.len() != 6 || words[5] != device || words[2] != "0x2" { continue; }
        let ip = words[0].parse::<Ipv4Addr>().ok()?;
        let n = u32::from(ip);
        if ip == local || n & mask != network || n == network || n == (network | !mask) { continue; }
        if found.replace(ip).is_some() { return None; }
    }
    found
}

async fn endpoint(local: Ipv4Addr, prefix: u8) -> Result<(Ipv4Addr, String)> {
    let path = std::path::Path::new("/sys/class/net");
    let mut devices = std::fs::read_dir(path)?.flatten().filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| uke_control_qt_native::miracast::p2p_link(name) == Some((local, prefix)));
    let dev = devices.next().ok_or("No matching Wi-Fi Direct group")?;
    if devices.next().is_some() { return Err("Ambiguous Wi-Fi Direct group".into()); }
    for _ in 0..24 {
        let table = std::fs::read_to_string("/proc/net/arp")?;
        if let Some(peer) = neighbor(&table, &dev, local, prefix) { return Ok((peer, dev)); }
        time::sleep(Duration::from_millis(250)).await;
    }
    Err("No unique source on this Wi-Fi Direct group".into())
}

fn validate(body: &str, peer: SocketAddrV4) -> Result<String> {
    let offer = ReceiverOffer::parse(body).ok_or("Missing WFD formats")?;
    if !offer.video.full_hd_60() || offer.audio != Some(AudioMode::Aac)
        || offer.rtp_port != SOURCE_RTP || offer.rtcp_port != 0
    {
        return Err("Unexpected WFD playback mode".into());
    }
    let url = format!("rtsp://{peer}/wfd1.0/streamid=0");
    for line in body.lines() {
        let Some((key, value)) = line.split_once(':') else { continue };
        if key.eq_ignore_ascii_case("wfd_content_protection") && !value.trim().eq_ignore_ascii_case("none") {
            return Err("Protected playback requires a compatible content protection system".into());
        }
        if key.eq_ignore_ascii_case("wfd_presentation_URL")
            && value.split_ascii_whitespace().next() != Some(url.as_str())
        {
            return Err("The presentation does not belong to this source".into());
        }
    }
    Ok(url)
}

struct Playback { header: String, port: u16 }

fn playback(reply: Frame) -> Result<Playback> {
    let session = reply.headers.get("session").and_then(|v| v.split(';').next()).unwrap_or("").trim();
    if session.is_empty() || session.len() > 128 ||
        !session.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.+".contains(&b)) {
        return Err("Invalid WFD session".into());
    }
    let transport = reply.headers.get("transport").ok_or("Missing RTP transport")?;
    if !valid_transport(transport, SOURCE_RTP) { return Err("Invalid RTP transport".into()); }
    let port = transport.split(';').filter_map(|v| v.trim().split_once('='))
        .find(|(k,_)| k.eq_ignore_ascii_case("server_port"))
        .and_then(|(_,p)| p.split('-').next()?.parse::<u16>().ok())
        .filter(|p| *p >= 1024).ok_or("Missing RTP source port")?;
    Ok(Playback { header: format!("Session: {session}\r\n"), port })
}

async fn negotiate(control: &mut Control, peer: SocketAddrV4) -> Result<Playback> {
    let options = control.read().await?;
    if options.method() != Some("OPTIONS") { return Err("Expected WFD OPTIONS".into()); }
    control.respond(options.sequence, &format!("Public: {METHODS}\r\n")).await?;
    control.request("OPTIONS", 101, "Require: org.wfa.wfd1.0\r\n", "").await?;
    let mut answered = false;
    let mut offered = false;
    let mut url = None;
    loop {
        let frame = control.read().await?;
        match frame.method() {
            None if frame.success() && frame.sequence == 101 => answered = true,
            Some("GET_PARAMETER") => {
                if frame.body.is_empty() { control.respond(frame.sequence, "").await?; continue; }
                control.answer(frame.sequence, CAPS).await?;
                offered = true;
            }
            Some("SET_PARAMETER") if offered => {
                let setup = frame.body.lines().any(|v| v.trim() == "wfd_trigger_method: SETUP");
                if !setup { url = Some(validate(&frame.body, peer)?); }
                if setup && (!answered || url.is_none()) { return Err("Early WFD setup".into()); }
                control.respond(frame.sequence, "").await?;
                if setup { break; }
            }
            _ => return Err("Unexpected WFD negotiation".into()),
        }
    }
    let url = url.ok_or("Missing WFD presentation")?;
    control.playback("SETUP", &url, 102,
        "Transport: RTP/AVP/UDP;unicast;client_port=19000-19001\r\n").await?;
    let play = playback(response(control, 102).await?)?;
    Ok(play)
}

fn graph(decoder: &str, display: &str, audio: &str) -> String {
    format!("udpsrc name=network close-socket=false timeout=8000000000 \
        caps=\"application/x-rtp,media=video,clock-rate=90000,encoding-name=MP2T,payload=33\" \
        ! rtpjitterbuffer latency=75 drop-on-latency=false do-lost=true \
        ! rtpmp2tdepay ! tsdemux name=ts latency=50 \
        ts. ! video/x-h264 ! queue max-size-time=250000000 ! h264parse \
        ! video/x-h264,width=1920,height=1080 ! {decoder} \
        ! queue max-size-buffers=3 max-size-bytes=0 max-size-time=0 \
        ! {display} name=display sync=true async=false max-lateness=80000000 \
        ts. ! audio/mpeg,mpegversion=4 ! queue max-size-time=250000000 ! aacparse \
        ! fdkaacdec ! audioconvert ! audioresample ! {audio} sync=true async=false")
}

fn build(description: &str, socket: UdpSocket) -> Result<Media> {
    let pipeline = gst::parse::launch(description)?.downcast::<gst::Pipeline>()
        .map_err(|_| "Missing Miracast sink graph")?;
    let src = pipeline.by_name("network").ok_or("Missing UDP source")?;
    src.set_property("socket", gio::Socket::from_fd(socket.into())?);
    Ok(Media { pipeline, held_tracks: Vec::new() })
}

pub(super) async fn receive() -> Result<()> {
    println!("portal-ready");
    io::stdout().flush()?;
    let (local, prefix) = time::timeout(Duration::from_secs(85), tokio::task::spawn_blocking(read_link)).await???;
    play(local, prefix).await
}

pub(super) async fn play(local: Ipv4Addr, prefix: u8) -> Result<()> {
    let decoder = ["v4l2h264dec", "vah264dec"].into_iter()
        .find(|name| gst::ElementFactory::find(name).is_some()).ok_or("Missing hardware AVC decoder")?;
    let (peer, dev) = endpoint(local, prefix).await?;
    let server = SocketAddrV4::new(peer, PORT);
    let mut control = time::timeout(Duration::from_secs(12), async {
        loop {
            let socket = TcpSocket::new_v4()?;
            bind_group(&socket, &dev)?;
            socket.bind(SocketAddrV4::new(local, 0).into())?;
            match socket.connect(server.into()).await {
                Ok(stream) => {
                    stream.set_nodelay(true)?;
                    return Ok::<_, io::Error>(Control::new(stream));
                }
                Err(error) if error.kind() == io::ErrorKind::ConnectionRefused =>
                    time::sleep(Duration::from_millis(350)).await,
                Err(error) => return Err(error),
            }
        }
    }).await??;
    let play = time::timeout(HANDSHAKE, negotiate(&mut control, server)).await??;
    // Match a single sender in the kernel. Do not expose a wildcard socket or
    // process datagrams from an unselected source in the media decoder.
    let socket = media_socket(local, SOURCE_RTP, &dev)?;
    socket.connect((peer, play.port))?;
    let media = build(&graph(decoder, "waylandsink", "pulsesink"), socket)?;
    let bus = media.pipeline.bus().ok_or("No receiver media bus")?;
    let events = media_events(&bus)?;
    let url = format!("rtsp://{server}/wfd1.0/streamid=0");
    let display = media.pipeline.by_name("display").ok_or("Missing display")?;
    let (ready, mut first) = tokio::sync::oneshot::channel();
    let ready = std::sync::Mutex::new(Some(ready));
    display.static_pad("sink").ok_or("Missing display pad")?.add_probe(gst::PadProbeType::BUFFER,
        move |_, _| {
            if let Some(ready) = ready.lock().ok().and_then(|mut sender| sender.take()) { let _ = ready.send(()); }
            gst::PadProbeReturn::Remove
        }).ok_or("Cannot observe first frame")?;
    media.pipeline.set_state(gst::State::Playing)?;
    control.playback("PLAY", &url, 103, &play.header).await?;
    response(&mut control, 103).await?;
    let mut started = false;
    let deadline = time::sleep(Duration::from_secs(10));
    tokio::pin!(deadline);
    let idle = time::sleep(Duration::from_secs(65));
    tokio::pin!(idle);
    control.request("SET_PARAMETER", 104, &play.header, "wfd_idr_request\r\n").await?;
    loop {
        tokio::select! {
            value = &mut first, if !started => {
                value?;
                started = true;
                println!("streaming 1920 1080 60");
                io::stdout().flush()?;
            }
            _ = &mut deadline, if !started => return Err("No decoded picture".into()),
            _ = &mut idle => return Err("WFD control timed out".into()),
            frame = control.read() => {
                let frame = frame?;
                idle.as_mut().reset(time::Instant::now() + Duration::from_secs(65));
                match frame.method() {
                    Some("TEARDOWN") => {
                        control.respond(frame.sequence, &play.header).await?;
                        return Ok(());
                    }
                    Some("GET_PARAMETER") => control.respond(frame.sequence, &play.header).await?,
                    Some("OPTIONS") => control.respond(frame.sequence, &format!("Public: {METHODS}\r\n")).await?,
                    None if frame.sequence == 104 => (),
                    _ => return Err("Unexpected WFD request".into()),
                }
            }
            event = events.readable() => {
                let mut event = event?;
                while let Some(message) = bus.pop() {
                    match message.view() {
                        gst::MessageView::Error(e) => return Err(e.error().into()),
                        gst::MessageView::Element(e) if e.structure().is_some_and(|s| s.name() == "GstUDPSrcTimeout") =>
                            return Err("RTP stream timed out".into()),
                        gst::MessageView::Latency(_) => { media.pipeline.recalculate_latency()?; }
                        gst::MessageView::Eos(_) => return Ok(()),
                        _ => (),
                    }
                }
                event.clear_ready();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn socket_rejects_non_p2p_device_and_invalid_names() {
        assert!(group_for(Ipv4Addr::LOCALHOST).is_err());
        for name in ["wlan0", "", "p2p-aaaaaaaaaaaa", "p2p-b\0ad"] {
            assert_eq!(media_socket(Ipv4Addr::LOCALHOST, 0, name).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        }
    }
    #[test]
    fn only_unambiguous_group_neighbor() {
        let local = Ipv4Addr::new(192,168,49,1);
        let table = "header\n192.168.49.2 0x1 0x2 peer * p2p-0\n192.168.49.3 0x1 0x2 other * wlan0\n";
        assert_eq!(neighbor(table, "p2p-0", local, 24), Some(Ipv4Addr::new(192,168,49,2)));
        assert_eq!(neighbor(&table.replace("wlan0","p2p-0"), "p2p-0", local, 24), None);
        assert_eq!(neighbor(table,"wlan0", local, 24), None);
    }
    #[test]
    fn accepts_matched_presentation_without_redirect_or_protection() {
        let peer = "192.168.49.2:7236".parse().unwrap();
        let offer = ReceiverOffer::parse(CAPS).unwrap();
        let body = offer.presentation(peer);
        assert!(validate(&body, peer).is_ok());
        for bad in [body.replace("49.2","49.3"), body.replace("00000100","00000080"),
            body.replace("protection: none","protection: HDCP2.1 port=1234"), body.replace("19000","12345")] {
            assert!(validate(&bad, peer).is_err());
        }
    }
}

#[cfg(test)]
mod integration {
    use super::*;
    #[test]
    fn source_and_sink_negotiate_interleaved_options_and_unicast() {
        Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let SocketAddr::V4(server) = listener.local_addr().unwrap() else { unreachable!() };
            let source = async {
                let mut c = Control::new(listener.accept().await.unwrap().0);
                c.request("OPTIONS", 1, "Require: org.wfa.wfd1.0\r\n", "").await.unwrap();
                response(&mut c, 1).await.unwrap();
                c.request("GET_PARAMETER", 2, "", "wfd_video_formats\r\nwfd_audio_codecs\r\n").await.unwrap();
                let offer = ReceiverOffer::parse(&response(&mut c, 2).await.unwrap().body).unwrap();
                c.request("SET_PARAMETER", 3, "", &offer.presentation(server)).await.unwrap();
                response(&mut c, 3).await.unwrap();
                c.request("SET_PARAMETER", 4, "", "wfd_trigger_method: SETUP\r\n").await.unwrap();
                response(&mut c, 4).await.unwrap();
                let setup = next_request(&mut c, "SETUP", "").await.unwrap();
                c.respond(setup.sequence, "Session: abc;timeout=60\r\nTransport: RTP/AVP/UDP;unicast;client_port=19000-19001;server_port=21000-21001\r\n").await.unwrap();
            };
            let sink = async {
                let mut c = Control::new(tokio::net::TcpStream::connect(server).await.unwrap());
                let result = negotiate(&mut c, server).await.unwrap();
                assert_eq!(result.port, 21000);
                assert_eq!(result.header, "Session: abc\r\n");
            };
            time::timeout(Duration::from_secs(4), async { tokio::join!(source, sink); }).await.unwrap();
        });
    }
}
