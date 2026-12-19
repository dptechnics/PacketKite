//! Shell entry point. The sibling GUI reports readiness or a launch error over a private pipe.
#![forbid(unsafe_code)]
use std::{
    io::{self, BufRead},
    process::{Command, Stdio},
};
fn main() -> io::Result<()> {
    let exe = std::env::current_exe()?
        .with_file_name(format!("packetkite{}", std::env::consts::EXE_SUFFIX));
    let mut child = Command::new(exe)
        .args(std::env::args_os().skip(1))
        .env("PACKETKITE_LAUNCH", "1")
        .stdout(Stdio::piped())
        .spawn()?;
    let mut line = String::new();
    io::BufReader::new(
        child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("No launch pipe"))?,
    )
    .read_line(&mut line)?;
    if line.trim() == "ready" {
        Ok(())
    } else {
        let _ = child.wait();
        Err(io::Error::other(if line.is_empty() {
            "PacketKite did not acknowledge launch".into()
        } else {
            line
        }))
    }
}
