//! Manual smoke server. Stop with Ctrl+C. Only synthetic requests belong here.
use std::{
    io::{Read, Write},
    net::TcpListener,
    time::Duration,
};
fn main() -> std::io::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:18080")?;
    println!("http://127.0.0.1:18080/  /404  /delay  /large");
    for incoming in listener.incoming() {
        let mut socket = incoming?;
        std::thread::spawn(move || -> std::io::Result<()> {
            socket.set_read_timeout(Some(Duration::from_secs(5)))?;
            let mut data = [0; 8192];
            let n = socket.read(&mut data)?;
            let request = String::from_utf8_lossy(&data[..n]);
            let path = request.split_whitespace().nth(1).unwrap_or("/");
            if path == "/delay" {
                std::thread::sleep(Duration::from_secs(12));
            }
            if path == "/large" {
                socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 104857600\r\n\r\n")?;
                for _ in 0..1600 {
                    socket.write_all(&[b'x'; 65536])?
                }
                return Ok(());
            }
            let status = if path == "/404" {
                "404 Not Found"
            } else {
                "200 OK"
            };
            write!(
                socket,
                "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\n{request}"
            )
        });
    }
    Ok(())
}
