//! Máy chủ HTTP tối giản cho test: trả lời theo nội dung header của request.

use std::io::{Read, Write};
use std::net::TcpListener;

/// `reply` nhận phần header và trả về (mã HTTP, body). Trả về URL để gọi.
pub fn serve(reply: impl Fn(&str) -> (u16, &'static str) + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());

    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut data = Vec::new();
            let mut chunk = [0u8; 4096];
            let head_end = loop {
                if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                    break end;
                }
                match stream.read(&mut chunk).unwrap() {
                    0 => return,
                    n => data.extend_from_slice(&chunk[..n]),
                }
            };
            let head = String::from_utf8_lossy(&data[..head_end]).to_lowercase();
            // Đọc hết body rồi mới trả lời để client không bị ngắt giữa chừng.
            let length: usize = head
                .lines()
                .find_map(|line| line.strip_prefix("content-length:"))
                .map_or(0, |value| value.trim().parse().unwrap());
            while data.len() < head_end + 4 + length {
                match stream.read(&mut chunk).unwrap() {
                    0 => return,
                    n => data.extend_from_slice(&chunk[..n]),
                }
            }

            let (status, body) = reply(&head);
            write!(
                stream,
                "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });

    url
}
