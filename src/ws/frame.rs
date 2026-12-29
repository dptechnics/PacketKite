//! One reader owns partial frames throughout command and heartbeat handling.
use super::LIMIT;
use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use std::io::{Error, Result};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
pub(super) async fn write(w: &mut (impl AsyncWriteExt + Unpin), op: u8, data: &[u8]) -> Result<()> {
    if data.len() > LIMIT {
        return Err(Error::other("Message exceeds 4 MiB"));
    }
    let mut h = vec![128 | op];
    match data.len() {
        n @ 0..=125 => h.push(128 | n as u8),
        n @ 126..=65535 => {
            h.push(254);
            h.extend((n as u16).to_be_bytes())
        }
        n => {
            h.push(255);
            h.extend((n as u64).to_be_bytes())
        }
    }
    let mut mask = [0; 4];
    SystemRandom::new()
        .fill(&mut mask)
        .map_err(|_| Error::other("Mask unavailable"))?;
    h.extend(mask);
    h.extend(data.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    w.write_all(&h).await
}
#[derive(Default)]
pub(super) struct Reader {
    op: u8,
    partial: Vec<u8>,
}
impl Reader {
    pub async fn read(&mut self, r: &mut (impl AsyncReadExt + Unpin)) -> Result<(u8, Vec<u8>)> {
        loop {
            let a = r.read_u8().await?;
            let b = r.read_u8().await?;
            let fin = a & 128 != 0;
            let op = a & 15;
            if a & 112 != 0
                || b >= 128
                || !matches!(op,0..=2|8..=10)
                || op >= 8 && (!fin || b > 125)
                || op < 8 && (op == 0) == (self.op == 0)
            {
                return Err(Error::other("Invalid WebSocket frame"));
            }
            let n = match b {
                126 => r.read_u16().await? as u64,
                127 => r.read_u64().await?,
                n => n as u64,
            };
            if b == 126 && n < 126 || b == 127 && n <= 65535 {
                return Err(Error::other("Nonminimal length"));
            }
            if op >= 8 {
                let mut buf = vec![0; n as usize];
                r.read_exact(&mut buf).await?;
                if op == 8
                    && !buf.is_empty()
                    && (buf.len() < 2
                        || !matches!(u16::from_be_bytes([buf[0],buf[1]]),1000..=1003|1007..=1014|3000..=4999)
                        || std::str::from_utf8(&buf[2..]).is_err())
                {
                    return Err(Error::other("Invalid peer close"));
                }
                return Ok((op, buf));
            }
            if n > (LIMIT - self.partial.len()) as u64 {
                return Err(Error::other("Message exceeds 4 MiB"));
            }
            if op != 0 {
                self.op = op
            }
            let start = self.partial.len();
            self.partial.resize(start + n as usize, 0);
            r.read_exact(&mut self.partial[start..]).await?;
            if fin {
                if self.op == 1 && std::str::from_utf8(&self.partial).is_err() {
                    return Err(Error::other("Invalid text UTF-8"));
                }
                return Ok((
                    std::mem::take(&mut self.op),
                    std::mem::take(&mut self.partial),
                ));
            }
        }
    }
}
#[tokio::test]
async fn fragments_control_and_limits() {
    let mut stream = &[1, 2, b'h', b'e', 137, 1, 1, 128, 3, b'l', b'l', b'o'][..];
    let mut r = Reader::default();
    assert_eq!(r.read(&mut stream).await.unwrap(), (9, vec![1]));
    assert_eq!(r.read(&mut stream).await.unwrap(), (1, b"hello".to_vec()));
    for bad in [
        &[130, 127, 0, 0, 0, 0, 0, 64, 0, 1][..],
        &[129, 1, 255],
        &[0, 0],
        &[9, 0],
        &[130, 128],
        &[136, 1, 0],
    ] {
        assert!(r.read(&mut &bad[..]).await.is_err())
    }
}
