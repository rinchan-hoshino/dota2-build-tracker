use crate::core::gsi::{parse_gsi_payload, GsiSnapshot, GSI_PORT};
use crate::core::model::HeroDb;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_GSI_UPDATE: u32 = WM_APP + 110;

pub fn spawn_gsi_server(hwnd_raw: isize, db: Arc<HeroDb>, tx: Sender<GsiSnapshot>) {
    std::thread::spawn(move || {
        let Ok(listener) = TcpListener::bind(("127.0.0.1", GSI_PORT)) else {
            return;
        };
        for stream in listener.incoming().flatten() {
            if let Some(snap) = handle_connection(stream, &db) {
                if tx.send(snap).is_ok() {
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            WM_APP_GSI_UPDATE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            }
        }
    });
}

fn handle_connection(mut stream: TcpStream, db: &HeroDb) -> Option<GsiSnapshot> {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 2048];
    let mut content_len: Option<usize> = None;
    let mut header_end: Option<usize> = None;

    loop {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if header_end.is_none() {
                    if let Some(pos) = find_header_end(&buf) {
                        header_end = Some(pos);
                        let hdr = String::from_utf8_lossy(&buf[..pos]);
                        for line in hdr.lines() {
                            if let Some((k, v)) = line.split_once(':') {
                                if k.trim().eq_ignore_ascii_case("content-length") {
                                    content_len = v.trim().parse::<usize>().ok();
                                }
                            }
                        }
                    }
                }
                if let (Some(he), Some(cl)) = (header_end, content_len) {
                    if buf.len() >= he + cl {
                        break;
                    }
                }
                if buf.len() > 256 * 1024 {
                    break;
                }
            }
            Err(_) => break,
        }
    }

    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK");

    let he = header_end?;
    let body = &buf[he..];
    parse_gsi_payload(body, db).ok()
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| i + 4)
}
