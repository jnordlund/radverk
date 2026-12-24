//! Guard the gap between checking policy on a worker and applying an edit.
//! Open and watch both files before checking them. The editor only polls a
//! kernel queue with zero timeout, never reading configuration on the UI thread.
use super::{CONFIG, GRANTS, Profiles, Result};
use std::{
    fs::File,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
};

pub struct EditWatch {
    queue: OwnedFd,
    _files: [File; 2],
}

impl EditWatch {
    pub fn start() -> Result<Self> {
        let path = Profiles::path().map_err(|_| CONFIG)?;
        let open = |p| {
            super::private_options()
                .read(true)
                .open(p)
                .map_err(|_| CONFIG)
        };
        let files = [open(path.clone())?, open(path.with_file_name(GRANTS))?];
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
