//! One session leader, elected under an OS file lock. A private mailbox holds
//! only transient launch commands. Filesystem events wake the leader, never polling it.
use notify::Watcher;
use packetkite::catalog::{Reference, inspect};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) enum Command {
    Global,
    New,
    Directory(PathBuf),
    File(Reference),
}
impl Command {
    pub(crate) fn parse() -> Result<Self, String> {
        let mut args = std::env::args_os().skip(1);
        let Some(arg) = args.next() else {
            return Ok(Self::Global);
        };
        if args.next().is_some() {
            return Err("Usage: kite [--new-window | directory | collection]".into());
        }
        if arg == "--new-window" {
            return Ok(Self::New);
        }
        Self::path(Path::new(&arg))
    }
    pub(crate) fn path(path: &Path) -> Result<Self, String> {
        let p = path
            .canonicalize()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        if p.is_dir() {
            Ok(Self::Directory(p))
        } else {
            inspect(&p).map(Self::File)
        }
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn session_id() -> io::Result<String> {
    let mut id = 0;
    // SAFETY: the OS writes one u32 to a live local variable, for this process only.
    if unsafe {
        windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId(std::process::id(), &mut id)
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(id.to_string())
}
#[cfg(not(windows))]
fn session_id() -> io::Result<String> {
    use std::hash::{Hash, Hasher};
    let mut key = std::hash::DefaultHasher::new();
    for var in [
        "XDG_SESSION_ID",
        "WAYLAND_DISPLAY",
        "DISPLAY",
        "SECURITYSESSIONID",
    ] {
        std::env::var_os(var).hash(&mut key);
    }
    Ok(key.finish().to_string())
}

pub(crate) fn directory() -> io::Result<PathBuf> {
    let config = crate::desktop::appearance::config_path()?;
    let root = config
        .parent()
        .ok_or_else(|| io::Error::other("No application directory"))?;
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("PacketKite"))
        .unwrap_or_else(|| root.into());
    #[cfg(not(windows))]
    let base = root.to_path_buf();
    Ok(base.join(format!("session-{}", session_id()?)))
}

pub(crate) struct Ticket {
    pub command: Command,
    reply: tokio::sync::oneshot::Sender<Result<(), String>>,
}
impl Ticket {
    pub(crate) fn finish(self, result: Result<(), String>) {
        let _ = self.reply.send(result);
    }
}
pub(crate) struct Leader {
    _watch: notify::RecommendedWatcher,
    _mail: tempfile::TempDir,
    _lock: File,
}
fn lock_file(dir: &Path, name: &str) -> io::Result<File> {
    File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join(name))
}
fn atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(
        path.parent()
            .ok_or_else(|| io::Error::other("Invalid mailbox"))?,
    )?;
    tmp.write_all(data)?;
    tmp.persist(path)?;
    Ok(())
}
/// Serializes election and mailbox publication, including simultaneous cold launches.
pub(crate) fn join(
    root: &Path,
    command: &Command,
    post: impl Fn(Ticket) + Send + Sync + 'static,
) -> io::Result<Option<Leader>> {
    fs::create_dir_all(root)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(root, fs::Permissions::from_mode(0o700))?;
    }
    let gate = lock_file(root, "election")?;
    gate.lock()?;
    let lock = lock_file(root, "owner")?;
    let address = root.join("address");
    match lock.try_lock() {
        Ok(()) => {}
        Err(fs::TryLockError::Error(e)) => return Err(e),
        Err(fs::TryLockError::WouldBlock) => {
            let (pid, name): (u32, String) = serde_json::from_slice(&fs::read(address)?)?;
            if !name.starts_with("inbox-")
                || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            {
                return Err(io::Error::other("Invalid session address"));
            }
            let dir = root.join(name);
            let tmp = tempfile::NamedTempFile::new_in(&dir)?;
            let req = tmp.path().with_extension("request");
            let reply = tmp.path().with_extension("reply");
            grant_focus(pid);
            let data = serde_json::to_vec(command)?;
            if data.len() > 131072 {
                return Err(io::Error::other("Launch command too long"));
            }
            atomic(&req, &data)?;
            drop(gate);
            let start = Instant::now();
            loop {
                match fs::read(&reply) {
                    Ok(bytes) => {
                        let _ = fs::remove_file(reply);
                        let result: Result<(), String> = serde_json::from_slice(&bytes)?;
                        return result.map(|_| None).map_err(io::Error::other);
                    }
                    Err(e)
                        if e.kind() == io::ErrorKind::NotFound
                            && start.elapsed() < Duration::from_secs(12) =>
                    {
                        std::thread::sleep(Duration::from_millis(12))
                    }
                    Err(_) => {
                        let _ = fs::remove_file(req);
                        return Err(io::Error::other(
                            "PacketKite did not acknowledge the command",
                        ));
                    }
                }
            }
        }
    }
    let mail = tempfile::Builder::new().prefix("inbox-").tempdir_in(root)?;
    let dir = mail.path().to_path_buf();
    let (wake, mut signals) = tokio::sync::mpsc::channel(1);
    let mut watch = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if event.is_ok_and(|e| {
            e.paths
                .iter()
                .any(|p| p.extension().is_some_and(|s| s == "request"))
        }) {
            let _ = wake.try_send(());
        }
    })
    .map_err(io::Error::other)?;
    watch
        .watch(&dir, notify::RecursiveMode::NonRecursive)
        .map_err(io::Error::other)?;
    let name = dir
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| io::Error::other("Invalid mailbox name"))?;
    atomic(&address, &serde_json::to_vec(&(std::process::id(), name))?)?;
    tokio::spawn(async move {
        while signals.recv().await.is_some() {
            let folder = dir.clone();
            let Ok(batch) = tokio::task::spawn_blocking(move || take_requests(&folder)).await
            else {
                break;
            };
            for (path, command) in batch {
                let (reply, rx) = tokio::sync::oneshot::channel();
                post(Ticket { command, reply });
                let result = rx.await.unwrap_or_else(|_| Err("Window closed".into()));
                let _ = tokio::task::spawn_blocking(move || {
                    atomic(&path, &serde_json::to_vec(&result)?)
                })
                .await;
            }
        }
    });
    Ok(Some(Leader {
        _lock: lock,
        _mail: mail,
        _watch: watch,
    }))
}
fn take_requests(dir: &Path) -> Vec<(PathBuf, Command)> {
    let mut pending = Vec::new();
    let Ok(items) = fs::read_dir(dir) else {
        return pending;
    };
    for entry in items.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|s| s != "request")
            || !entry.file_type().is_ok_and(|t| t.is_file())
        {
            continue;
        }
        let mut bytes = Vec::new();
        if File::open(&path)
            .and_then(|f| f.take(131073).read_to_end(&mut bytes))
            .is_ok()
            && bytes.len() <= 131072
            && let Ok(command) = serde_json::from_slice(&bytes)
            && fs::remove_file(&path).is_ok()
        {
            pending.push((path.with_extension("reply"), command))
        }
    }
    pending
}
#[cfg(windows)]
#[allow(unsafe_code)]
fn grant_focus(pid: u32) {
    // SAFETY: grants the elected process a foreground opportunity, no pointers involved.
    if pid != u32::MAX {
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(pid);
        }
    }
}
#[cfg(not(windows))]
fn grant_focus(_: u32) {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc, Barrier,
        atomic::{AtomicUsize, Ordering},
    };

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn simultaneous_launches_elect_one_owner_and_forward_equivalent_paths() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("Δ directory");
        fs::create_dir(&folder).unwrap();
        let count = Arc::new(AtomicUsize::new(0));
        let barrier = Arc::new(Barrier::new(5));
        let mut jobs = Vec::new();
        for n in 0..5 {
            let root = temp.path().join("session");
            let expected = folder.canonicalize().unwrap();
            let command = Command::path(&folder.join(if n % 2 == 0 { "." } else { "" })).unwrap();
            let calls = count.clone();
            let b = barrier.clone();
            jobs.push(tokio::task::spawn_blocking(move || {
                b.wait();
                join(&root, &command, move |ticket| {
                    assert!(matches!(&ticket.command,Command::Directory(p) if p==&expected));
                    calls.fetch_add(1, Ordering::Relaxed);
                    ticket.finish(Ok(()));
                })
                .unwrap()
            }));
        }
        let mut owners = Vec::new();
        for job in jobs {
            owners.extend(job.await.unwrap());
        }
        assert_eq!(owners.len(), 1);
        assert_eq!(count.load(Ordering::Relaxed), 4);
    }
}
