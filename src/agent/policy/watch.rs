//! Guard the gap between checking policy on a worker and applying an edit.
//! Open and watch both files before checking them. The editor only polls a
//! kernel queue with zero timeout, never reading configuration on the UI thread.
use super::{CONFIG, GRANTS, Profiles, Result};
use std::{
    fs::{self, File},
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    os::unix::fs::MetadataExt,
    path::PathBuf,
};

pub struct EditWatch {
    queue: OwnedFd,
    _files: [File; 2],
}

impl EditWatch {
    pub fn start() -> Result<Self> {
        let path = Profiles::path().map_err(|_| CONFIG)?;
        let paths = [path.clone(), path.with_file_name(GRANTS)];
        let files = Self::open(&paths)?;
        Self::register(&paths, files)
    }

    fn open(paths: &[PathBuf; 2]) -> Result<[File; 2]> {
        let open = |p| {
            super::private_options()
                .read(true)
                .open(p)
                .map_err(|_| CONFIG)
        };
        Ok([open(&paths[0])?, open(&paths[1])?])
    }

    fn register(paths: &[PathBuf; 2], files: [File; 2]) -> Result<Self> {
        // SAFETY: kqueue takes no arguments and returns a fresh descriptor on success.
        let fd = unsafe { libc::kqueue() };
        if fd < 0 {
            return Err(CONFIG);
        }
        // SAFETY: take sole ownership of the successful kqueue result.
        let queue = unsafe { OwnedFd::from_raw_fd(fd) };
        let changes = files.each_ref().map(|file| libc::kevent {
            ident: file.as_raw_fd() as usize,
            filter: libc::EVFILT_VNODE,
            flags: libc::EV_ADD | libc::EV_ONESHOT,
            fflags: libc::NOTE_DELETE
                | libc::NOTE_WRITE
                | libc::NOTE_RENAME
                | libc::NOTE_ATTRIB
                | libc::NOTE_REVOKE
                | libc::NOTE_LINK,
            data: 0,
            udata: std::ptr::null_mut(),
        });
        // SAFETY: both descriptors and change records remain live. No output requested.
        let result = unsafe {
            libc::kevent(
                fd,
                changes.as_ptr(),
                2,
                std::ptr::null_mut(),
                0,
                std::ptr::null(),
            )
        };
        if result != 0 {
            return Err(CONFIG);
        }
        // An atomic replacement before registration would leave us watching
        // a stale descriptor while the policy check opens the new file.
        for (path, file) in paths.iter().zip(&files) {
            let current = fs::symlink_metadata(path).map_err(|_| CONFIG)?;
            let watched = file.metadata().map_err(|_| CONFIG)?;
            if !current.is_file()
                || (current.dev(), current.ino()) != (watched.dev(), watched.ino())
            {
                return Err(CONFIG);
            }
        }
        Ok(Self {
            queue,
            _files: files,
        })
    }

    pub fn unchanged(&self) -> bool {
        let mut event = libc::pollfd {
            fd: self.queue.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one valid record. Fail closed on any pending change or error.
        unsafe { libc::poll(&mut event, 1, 0) == 0 }
    }
}

#[test]
fn replacing_a_file_before_registration_invalidates_the_watch() {
    let dir = tempfile::tempdir().unwrap();
    let paths = [dir.path().join("config.toml"), dir.path().join(GRANTS)];
    for path in &paths {
        fs::write(path, b"").unwrap();
    }
    for path in &paths {
        let files = EditWatch::open(&paths).unwrap();
        tempfile::NamedTempFile::new_in(dir.path())
            .unwrap()
            .persist(path)
            .unwrap();
        assert!(EditWatch::register(&paths, files).is_err());
    }
}
