//! Config file and signal watching on one kqueue thread that sleeps until
//! something happens.
//!
//! The config file and its directory are both watched: the file for in-place
//! writes (following symlinks to the real file), the directory for atomic
//! saves, creation and deletion. Any event re-checks the file and reports a
//! change only if its identity, size or timestamps differ, so unrelated files
//! in the directory don't trigger reloads.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::{ptr, thread};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchEvent {
    ConfigChanged,
    /// SIGINT, SIGTERM or SIGHUP.
    Shutdown,
}

pub struct Watching {
    /// Why the config can't be watched, if it can't. Signals still work.
    pub config_error: Option<io::Error>,
}

const SIGNALS: [libc::c_int; 3] = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP];
const VNODE_EVENTS: u32 = libc::NOTE_WRITE
    | libc::NOTE_EXTEND
    | libc::NOTE_ATTRIB
    | libc::NOTE_LINK
    | libc::NOTE_DELETE
    | libc::NOTE_RENAME
    | libc::NOTE_REVOKE;

/// Starts the watcher thread. It calls `on_event` for each change until that
/// returns `false`. With `signals`, SIGINT, SIGTERM and SIGHUP are reported
/// as [`WatchEvent::Shutdown`] instead of terminating the process.
pub fn spawn(
    config_path: &Path,
    signals: bool,
    mut on_event: impl FnMut(WatchEvent) -> bool + Send + 'static,
) -> io::Result<Watching> {
    let kq = Kqueue::new()?;
    if signals {
        for signal in SIGNALS {
            kq.add(signal.cast_unsigned() as usize, libc::EVFILT_SIGNAL, 0)?;
        }
    }
    let mut config = ConfigWatch::new(config_path);
    let (_, config_error) = config.sync(&kq);

    thread::Builder::new()
        .name("watcher".into())
        .spawn(move || {
            loop {
                let Some(event) = kq.wait() else { return };
                let event = if event.filter == libc::EVFILT_SIGNAL {
                    WatchEvent::Shutdown
                } else if config.sync(&kq).0 {
                    WatchEvent::ConfigChanged
                } else {
                    continue;
                };
                if !on_event(event) {
                    return;
                }
            }
        })?;

    if signals {
        // kqueue still reports ignored signals; ignoring them stops the
        // default action from terminating the process first.
        for signal in SIGNALS {
            // SAFETY: SIG_IGN is a valid disposition for these signals.
            unsafe { libc::signal(signal, libc::SIG_IGN) };
        }
    }
    Ok(Watching { config_error })
}

struct Kqueue(OwnedFd);

impl Kqueue {
    fn new() -> io::Result<Self> {
        // SAFETY: kqueue takes no arguments and returns a new fd or -1.
        let fd = unsafe { libc::kqueue() };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `fd` is a freshly created descriptor that we own.
        Ok(Self(unsafe { OwnedFd::from_raw_fd(fd) }))
    }

    fn add(&self, ident: usize, filter: i16, fflags: u32) -> io::Result<()> {
        let change = libc::kevent {
            ident,
            filter,
            flags: libc::EV_ADD | libc::EV_CLEAR,
            fflags,
            data: 0,
            udata: ptr::null_mut(),
        };
        // SAFETY: one valid change, no event output.
        let n = unsafe {
            libc::kevent(
                self.0.as_raw_fd(),
                &raw const change,
                1,
                ptr::null_mut(),
                0,
                ptr::null(),
            )
        };
        if n < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn watch(&self, fd: RawFd) -> io::Result<()> {
        self.add(
            fd.cast_unsigned() as usize,
            libc::EVFILT_VNODE,
            VNODE_EVENTS,
        )
    }

    /// Blocks until an event arrives. `None` means the kqueue is unusable.
    fn wait(&self) -> Option<libc::kevent> {
        loop {
            // SAFETY: an all-zero kevent is valid output storage.
            let mut event: libc::kevent = unsafe { std::mem::zeroed() };
            // SAFETY: no changes, room for one event, no timeout.
            let n = unsafe {
                libc::kevent(
                    self.0.as_raw_fd(),
                    ptr::null(),
                    0,
                    &raw mut event,
                    1,
                    ptr::null(),
                )
            };
            match n {
                1 => return Some(event),
                0 => {}
                _ if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted => {}
                _ => return None,
            }
        }
    }
}

/// What a change to the config file looks like from `stat`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Signature {
    dev: u64,
    ino: u64,
    size: u64,
    mtime: (i64, i64),
    ctime: (i64, i64),
}

impl Signature {
    fn of(meta: &std::fs::Metadata) -> Self {
        Self {
            dev: meta.dev(),
            ino: meta.ino(),
            size: meta.size(),
            mtime: (meta.mtime(), meta.mtime_nsec()),
            ctime: (meta.ctime(), meta.ctime_nsec()),
        }
    }

    fn same_file(&self, meta: &std::fs::Metadata) -> bool {
        self.dev == meta.dev() && self.ino == meta.ino()
    }
}

struct ConfigWatch {
    path: PathBuf,
    dir_path: PathBuf,
    dir: Option<(File, Signature)>,
    file: Option<(File, Signature)>,
    last: Option<Signature>,
}

impl ConfigWatch {
    fn new(path: &Path) -> Self {
        let dir_path = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
            .to_path_buf();
        let _ = std::fs::create_dir_all(&dir_path);
        Self {
            path: path.to_path_buf(),
            dir_path,
            dir: None,
            file: None,
            last: signature(path),
        }
    }

    /// Re-attaches to the directory and file if they were replaced, and
    /// returns whether the file changed since the last call, plus any error
    /// re-attaching.
    fn sync(&mut self, kq: &Kqueue) -> (bool, Option<io::Error>) {
        let dir_error = reattach(&mut self.dir, &self.dir_path, kq).err();
        let file_error = reattach(&mut self.file, &self.path, kq).err();
        let now = signature(&self.path);
        let changed = now != self.last;
        self.last = now;
        (changed, dir_error.or(file_error))
    }
}

fn signature(path: &Path) -> Option<Signature> {
    std::fs::metadata(path).ok().map(|m| Signature::of(&m))
}

/// Keeps `slot` watching whatever `path` currently resolves to.
fn reattach(slot: &mut Option<(File, Signature)>, path: &Path, kq: &Kqueue) -> io::Result<()> {
    let Ok(meta) = std::fs::metadata(path) else {
        *slot = None;
        return Ok(());
    };
    if slot.as_ref().is_some_and(|(_, sig)| sig.same_file(&meta)) {
        return Ok(());
    }
    // Closing the old descriptor also removes its kqueue registration.
    *slot = None;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_EVTONLY)
        .open(path)?;
    let sig = Signature::of(&file.metadata()?);
    kq.watch(file.as_raw_fd())?;
    *slot = Some((file, sig));
    Ok(())
}
