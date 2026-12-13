// SPDX-License-Identifier: MIT
use super::*;
#[test]
fn requires_decoded_metadata() {
    for label in [
        "Mastering display metadata",
        "Dolby Vision RPU Data",
        "Dolby Vision Metadata",
    ] {
        let data = json!({"frames":[{"side_data_list":[{"side_data_type":label}]}]});
        assert_eq!(has_vision(&data), label == "Dolby Vision Metadata");
    }
    assert!(!has_vision(
        &json!({"streams":[{"codec_tag_string":"dvh1"}]})
    ));
}
#[test]
fn no_implicit_modes_or_paths() {
    assert!(command(&[]).is_err());
    assert!(Info::inspect(Path::new("/dev/null")).is_err());
    assert!(Info::inspect(Path::new("https://localhost/media")).is_err());
    let info = Info {
        path: "/dev/null".into(),
        video: None,
        vision: false,
        objects: 0,
        stream: None,
        offset: 0.,
        external_id: 1,
    };
    for (v, a) in [
        ("auto", "off"),
        ("off", "off"),
        ("off", "stereo"),
        ("sdr", "headphones"),
        ("--playlist", "off"),
    ] {
        assert!(info.play(v, a).is_err())
    }
}
#[test]
#[ignore = "requires synthetic AV1 RPU and JOC samples, mpv and ffmpeg"]
fn playback() {
    let dir = PathBuf::from(std::env::var_os("UKE_MEDIA_FIXTURES").unwrap());
    let dv = Info::inspect(&dir.join("dv.mkv")).unwrap();
    assert!(dv.vision);
    assert!(!Info::inspect(&dir.join("base.obu")).unwrap().vision);
    dv.play("sdr", "off").unwrap();
    let joc = Info::inspect(&dir.join("joc.ec3")).unwrap();
    assert!(joc.objects > 0);
    let source = std::fs::read(&joc.path).unwrap();
    let mut pcm = vec![Vec::new(); 2];
    for (n, mode) in ["stereo", "headphones"].iter().enumerate() {
        atmos::render(&source[..], &mut pcm[n], n == 1).unwrap();
        assert_eq!(pcm[n].len(), (6 * 1536 + [32, 255][n]) * 8);
        assert!(pcm[n].iter().any(|b| *b != 0));
        assert!(pcm[n]
            .chunks_exact(4)
            .all(|bytes| f32::from_le_bytes(bytes.try_into().unwrap()).abs() <= 1.0));
        joc.play("off", mode).unwrap();
    }
    assert_ne!(pcm[0], pcm[1]);
    let both = Info::inspect(&dir.join("both.mkv")).unwrap();
    assert!(both.vision && both.objects > 0);
    both.play("auto", "stereo").unwrap();
    both.play("off", "headphones").unwrap();
}
