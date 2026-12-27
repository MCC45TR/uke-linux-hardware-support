// SPDX-License-Identifier: MIT
use std::{collections::BTreeMap, io};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{tcp::OwnedReadHalf, tcp::OwnedWriteHalf, TcpStream},
};

pub const METHODS: &str = "org.wfa.wfd1.0, OPTIONS, GET_PARAMETER, SET_PARAMETER, SETUP, PLAY, TEARDOWN";

const MAX_HEADERS: usize = 8192;
const MAX_BODY: usize = 16384;

fn invalid(what: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

pub struct Frame {
    pub first: String,
    pub sequence: u32,
    pub headers: BTreeMap<String, String>,
    pub body: String,
}

impl Frame {
    pub fn method(&self) -> Option<&str> {
        let (method, _) = self.first.split_once(' ')?;
        (!self.first.starts_with("RTSP/") && self.first.ends_with(" RTSP/1.0")).then_some(method)
    }
    pub fn success(&self) -> bool {
        self.first.starts_with("RTSP/1.0 200 ")
    }
}

pub struct Control {
    reader: OwnedReadHalf,
    buffered: Vec<u8>,
    writer: OwnedWriteHalf,
}

impl Control {
    pub fn new(stream: TcpStream) -> Self {
        let (reader, writer) = stream.into_split();
        Self { reader, buffered: Vec::new(), writer }
    }

    pub async fn read(&mut self) -> io::Result<Frame> {
        let header_end = loop {
            if let Some(position) = self.buffered.windows(4).position(|window| window == b"\r\n\r\n") {
                if position + 4 > MAX_HEADERS { return Err(invalid("RTSP headers exceed limit")); }
                break position + 4;
            }
            if self.buffered.len() >= MAX_HEADERS { return Err(invalid("RTSP headers exceed limit")); }
            self.fill().await?;
        };
        let header = String::from_utf8(self.buffered[..header_end].to_vec())
            .map_err(|_| invalid("Invalid RTSP headers"))?;
        let mut lines = header.split("\r\n");
        let first = lines.next().ok_or_else(|| invalid("Missing RTSP start line"))?.to_owned();
        let mut headers = BTreeMap::new();
        for line in lines.take_while(|line| !line.is_empty()) {
            let (name, value) = line.split_once(':').ok_or_else(|| invalid("Invalid RTSP header"))?;
            if headers.insert(name.to_ascii_lowercase(), value.trim().to_owned()).is_some() {
                return Err(invalid("Duplicate RTSP header"));
            }
        }
        let sequence = headers.get("cseq").and_then(|value| value.parse().ok())
            .ok_or_else(|| invalid("Missing RTSP sequence"))?;
        let length = headers.get("content-length").map_or(Ok(0), |value| value.parse::<usize>())
            .map_err(|_| invalid("Invalid RTSP body length"))?;
        if length > MAX_BODY { return Err(invalid("RTSP body exceeds limit")); }
        while self.buffered.len() < header_end + length {
            self.fill().await?;
        }
        let body = String::from_utf8(self.buffered[header_end..header_end + length].to_vec())
            .map_err(|_| invalid("Invalid RTSP body"))?;
        self.buffered.drain(..header_end + length);
        Ok(Frame { first, sequence, headers, body })
    }

    async fn fill(&mut self) -> io::Result<()> {
        let mut data = [0; 2048];
        let count = self.reader.read(&mut data).await?;
        if count == 0 { return Err(io::ErrorKind::UnexpectedEof.into()); }
        self.buffered.extend_from_slice(&data[..count]);
        Ok(())
    }

    async fn send(&mut self, first: &str, sequence: u32, headers: &str, body: &str) -> io::Result<()> {
        let content = if body.is_empty() { String::new() } else {
            format!("Content-Type: text/parameters\r\nContent-Length: {}\r\n", body.len())
        };
        let message = format!("{first}\r\nCSeq: {sequence}\r\n{headers}{content}\r\n{body}");
        tokio::time::timeout(std::time::Duration::from_secs(5), self.writer.write_all(message.as_bytes())).await?
    }

    pub async fn request(&mut self, method: &str, sequence: u32, headers: &str, body: &str) -> io::Result<()> {
        self.send(&format!("{method} rtsp://localhost/wfd1.0 RTSP/1.0"), sequence, headers, body).await
    }

    pub async fn answer(&mut self, sequence: u32, body: &str) -> io::Result<()> {
        self.send("RTSP/1.0 200 OK", sequence, "", body).await
    }

    pub async fn playback(&mut self, method: &str, url: &str, sequence: u32, headers: &str) -> io::Result<()> {
        self.send(&format!("{method} {url} RTSP/1.0"), sequence, headers, "").await
    }

    pub async fn respond(&mut self, sequence: u32, headers: &str) -> io::Result<()> {
        self.send("RTSP/1.0 200 OK", sequence, headers, "").await
    }
}
