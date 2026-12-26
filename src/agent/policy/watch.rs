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
        let queue = Self::watch(&files)?;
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

    #[cfg(target_os = "linux")]
    fn watch(files: &[File; 2]) -> Result<OwnedFd> {
        // SAFETY: only documented flags. Own the returned descriptor on success.
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if fd < 0 {
            return Err(CONFIG);
        }
        // SAFETY: fd is a fresh, valid descriptor.
        let queue = unsafe { OwnedFd::from_raw_fd(fd) };
        let mask = libc::IN_MODIFY | libc::IN_ATTRIB | libc::IN_DELETE_SELF | libc::IN_MOVE_SELF;
        for file in files {
            // Follow our open descriptor so the watch and inode check refer to
            // the same file even during an atomic policy replacement.
            let name = std::ffi::CString::new(format!("/proc/self/fd/{}", file.as_raw_fd()))
                .map_err(|_| CONFIG)?;
            // SAFETY: both descriptors and the terminated path are live.
            if unsafe { libc::inotify_add_watch(fd, name.as_ptr(), mask) } < 0 {
                return Err(CONFIG);
            }
        }
        Ok(queue)
    }

    #[cfg(target_os = "macos")]
    fn watch(files: &[File; 2]) -> Result<OwnedFd> {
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
        Ok(queue)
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

#[test]
fn writing_or_replacing_either_policy_file_invalidates_the_watch() {
    let dir = tempfile::tempdir().unwrap();
    let paths = [dir.path().join("config.toml"), dir.path().join(GRANTS)];
    for path in &paths {
        fs::write(path, b"").unwrap();
    }
    for path in &paths {
        let watch = || EditWatch::register(&paths, EditWatch::open(&paths).unwrap()).unwrap();
        let before_write = watch();
        assert!(before_write.unchanged());
        fs::write(path, b"revoked").unwrap();
        assert!(!before_write.unchanged());
        let before_replace = watch();
        assert!(before_replace.unchanged());
        tempfile::NamedTempFile::new_in(dir.path())
            .unwrap()
            .persist(path)
            .unwrap();
        assert!(!before_replace.unchanged());
    }
}
