//! Linux process identity for local Rex calls.
use super::Process;
use std::{fs, os::fd::AsRawFd, path::PathBuf};

impl Process {
    pub(super) fn lookup(pid: u32) -> Option<(Self, u32)> {
        if pid <= 1 {
            return None;
        }
        // Pin the proc directory across reads. If the task exits, a recycled
        // PID cannot supply a different task's credentials or start time.
        let dir = fs::File::open(format!("/proc/{pid}")).ok()?;
        let root = PathBuf::from(format!("/proc/self/fd/{}", dir.as_raw_fd()));
        let status = fs::read(root.join("status")).ok()?;
        let uid = status
            .split(|&b| b == b'\n')
            .find_map(|line| line.strip_prefix(b"Uid:"))?;
        let effective = std::str::from_utf8(uid)
            .ok()?
            .split_ascii_whitespace()
            .nth(1)?
            .parse::<u32>()
            .ok()?;
        // SAFETY: geteuid has no preconditions.
        if effective != unsafe { libc::geteuid() } {
            return None;
        }
        parse_stat(pid, &fs::read(root.join("stat")).ok()?)
    }

    pub(super) fn path(self) -> Option<PathBuf> {
        let path = fs::read_link(format!("/proc/{}/exe", self.pid)).ok()?;
        self.alive().then_some(path)
    }
}

fn parse_stat(pid: u32, stat: &[u8]) -> Option<(Process, u32)> {
    // Field 2 (comm) can contain spaces, closing parentheses and non-UTF8.
    let end = stat.iter().rposition(|&b| b == b')')?;
    let mut fields = std::str::from_utf8(&stat[end + 1..])
        .ok()?
        .split_ascii_whitespace();
    if matches!(fields.next()?, "Z" | "X" | "x") {
        return None;
    }
    let parent = fields.next()?.parse().ok()?; // field 4
    let ticks = fields.nth(17)?.parse().ok()?; // field 22
    Some((
        Process {
            pid,
            start: (ticks, 0),
        },
        parent,
    ))
}

#[test]
fn process_name_cannot_shift_parent_or_start_time() {
    let stat = b"23 (x) \xff\n) S 19 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 4242 23";
    let (process, parent) = parse_stat(23, stat).unwrap();
    assert_eq!((parent, process.start), (19, (4242, 0)));
    assert!(parse_stat(23, b"23 (x) S 1").is_none());
    assert!(
        parse_stat(
            23,
            b"23 (x) Z 1 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 42"
        )
        .is_none()
    );
}
