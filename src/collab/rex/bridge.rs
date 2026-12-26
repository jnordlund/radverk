//! One local request per Rex plugin invocation. The link key and payload
//! travel on stdin only. Rex supplies a separate deadline for the process.
use super::{REQUEST_BYTES, delivery, directory};
use std::{
    fs,
    io::{self, Read, Write},
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::PathBuf,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
    time::timeout,
};

fn socket(id: &str) -> io::Result<PathBuf> {
    if id.len() != 32 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let dir = directory(id);
    let meta = fs::symlink_metadata(&dir)?;
    // SAFETY: geteuid has no preconditions.
    let uid = unsafe { libc::geteuid() };
    if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let path = dir.join("s");
    let meta = fs::symlink_metadata(&path)?;
    if !meta.file_type().is_socket() || meta.uid() != uid {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(path)
}

pub(crate) fn run(id: &str) -> io::Result<()> {
    let path = socket(id)?;
    let mut request = Vec::new();
    io::stdin()
        .lock()
        .take(REQUEST_BYTES + 1)
        .read_to_end(&mut request)?;
    if request.len() as u64 > REQUEST_BYTES
        || !request
            .strip_suffix(b"\n")
            .is_some_and(|body| !body.is_empty() && !body.contains(&b'\n'))
    {
        return Err(io::ErrorKind::InvalidData.into());
    }

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let reply = runtime.block_on(async {
        timeout(delivery::LIMIT + Duration::from_millis(500), async {
            let mut stream = UnixStream::connect(path).await?;
            stream.write_all(&request).await?;
            // Keep both halves open until the TUI completes or cancels delivery.
            // Allow room for the Lua markers that preserve NULL and empty arrays.
            const MAX_REPLY: u64 = 4 * 1024 * 1024;
            let mut reply = Vec::new();
            stream.take(MAX_REPLY + 1).read_to_end(&mut reply).await?;
            if reply.is_empty() || reply.len() as u64 > MAX_REPLY {
                return Err(io::Error::from(io::ErrorKind::InvalidData));
            }
            Ok(reply)
        })
        .await?
    })?;
    io::stdout().lock().write_all(&reply)
}
