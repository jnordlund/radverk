//! A single background thread owns both pipes. The TUI only submits and polls.
use super::{FAILED, Output, SETUP};
use radverk::storage::Result;
use serde::{Deserialize, Serialize};
use std::{ops::Range, path::PathBuf, process::Stdio, thread, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::{mpsc, oneshot},
    time::timeout,
};
use tokio_util::sync::CancellationToken;

const MAX_FRAME: usize = 8 * 1024 * 1024;
const TOO_LARGE: &str = "SQL analysis request exceeds 8 MiB.";
const DEADLINE: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Operation {
    Diagnostics,
    // Opt in on a diagnostics request so an older helper can keep its pipe
    // open and return ordinary diagnostics, which completion ignores.
    #[serde(rename = "diagnostics")]
    Completion,
    Styled,
    Fix,
    Format,
    Statement,
}

#[derive(Serialize)]
struct Request {
    id: u64,
    operation: Operation,
    completion: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    style: Option<super::styles::Style>,
    highlight: bool,
    #[serde(skip)]
    catalog: Option<crate::workspace::Catalog>,
    sql: String,
    start: usize,
    end: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    caret: Option<usize>,
    #[serde(skip)]
    reply: oneshot::Sender<Result<Output>>,
}

#[derive(Deserialize)]
struct Response {
    id: u64,
    status: u8,
    data: Option<Output>,
}

pub type Job = oneshot::Receiver<Result<Output>>;

pub fn poll(job: &mut Job) -> Option<Result<Output>> {
    match job.try_recv() {
        Ok(result) => Some(result),
        Err(oneshot::error::TryRecvError::Empty) => None,
        Err(oneshot::error::TryRecvError::Closed) => Some(Err(FAILED.into())),
    }
}

#[derive(Default)]
pub struct Worker(Option<Running>);

struct Running {
    queue: mpsc::Sender<Request>,
    stop: CancellationToken,
    thread: Option<thread::JoinHandle<()>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.cancel();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Worker {
    pub fn submit(&mut self, operation: Operation, sql: String, range: Range<usize>) -> Job {
        self.request(operation, sql, range, None, None)
    }
    pub fn analyze(&mut self, sql: String, catalog: crate::workspace::Catalog) -> Job {
        self.request(Operation::Diagnostics, sql, 0..0, None, Some(catalog))
    }
    pub fn styled(
        &mut self,
        sql: String,
        range: Range<usize>,
        caret: usize,
        style: super::styles::Style,
    ) -> Job {
        self.request(Operation::Styled, sql, range, Some((style, caret)), None)
    }
    fn request(
        &mut self,
        operation: Operation,
        sql: String,
        range: Range<usize>,
        settings: Option<(super::styles::Style, usize)>,
        catalog: Option<crate::workspace::Catalog>,
    ) -> Job {
        let (reply, job) = oneshot::channel();
        if sql.len() > MAX_FRAME {
            let _ = reply.send(Err(TOO_LARGE.into()));
            return job;
        }
        let worker = self.0.get_or_insert_with(|| {
            Running::start(|| radverk::helper::Helper::Sql.executable(), DEADLINE)
        });
        let request = Request {
            id: 0,
            operation,
            highlight: catalog.is_some(),
            catalog,
            completion: matches!(operation, Operation::Completion),
            style: settings.map(|x| x.0),
            caret: settings.map(|x| x.1),
            sql,
            start: range.start,
            end: range.end,
            reply,
        };
        if let Err(err) = worker.queue.try_send(request) {
            let _ = err.into_inner().reply.send(Err(FAILED.into()));
        }
        job
    }
}

impl Running {
    fn start(program: impl Fn() -> Option<PathBuf> + Send + 'static, deadline: Duration) -> Self {
        // Allow a live check, a completion and a dialog request. Dismissed
        // dialogs cannot build up an unbounded queue of editor snapshots.
        let (queue, rx) = mpsc::channel(3);
        let stop = CancellationToken::new();
        let cancel = stop.clone();
        let thread = thread::Builder::new()
            .spawn(move || {
                let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                runtime.block_on(async {
                    let mut child = None;
                    tokio::select! {
                        biased;
                        _ = cancel.cancelled() => {}
                        _ = serve(rx, &mut child, program, deadline) => {}
                    }
                    if let Some(process) = child {
                        process.shutdown().await;
                    }
                });
            })
            .ok();
        Self {
            queue,
            stop,
            thread,
        }
    }
}

struct Process {
    child: Child,
    input: ChildStdin,
    output: ChildStdout,
}

impl Process {
    fn spawn(path: PathBuf) -> Option<Self> {
        let mut child = Command::new(path)
            .arg("worker")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .ok()?;
        // Child::wait closes any attached stdin, even when used in select!
        let input = child.stdin.take()?;
        let output = child.stdout.take()?;
        Some(Self {
            child,
            input,
            output,
        })
    }

    async fn shutdown(mut self) {
        // EOF is the normal exit. Bound shutdown even mid-request.
        drop(self.input);
        drop(self.output);
        if !matches!(
            timeout(Duration::from_millis(250), self.child.wait()).await,
            Ok(Ok(_))
        ) {
            let _ = self.child.kill().await;
        }
    }
}

async fn serve(
    mut rx: mpsc::Receiver<Request>,
    child: &mut Option<Process>,
    program: impl Fn() -> Option<PathBuf>,
    deadline: Duration,
) {
    // JSON escaping can enlarge SQL substantially. Encode into a bounded slice.
    let mut buffer = vec![0; MAX_FRAME];
    let mut id = 0;
    loop {
        let next = if let Some(process) = child {
            tokio::select! {
                _ = process.child.wait() => {
                    *child = None;
                    continue;
                }
                request = rx.recv() => request,
            }
        } else {
            rx.recv().await
        };
        let Some(mut request) = next else { return };
        if request.reply.is_closed() {
            continue;
        }
        id += 1;
        request.id = id;
        let mut remaining = buffer.as_mut_slice();
        if serde_json::to_writer(&mut remaining, &request).is_err() {
            let _ = request.reply.send(Err(TOO_LARGE.into()));
            continue;
        }
        let size = MAX_FRAME - remaining.len();
        let frame = &buffer[..size];
        if child.is_none() {
            *child = program().and_then(Process::spawn);
        }
        let Some(process) = child.as_mut() else {
            let _ = request.reply.send(Err(SETUP.into()));
            continue;
        };
        let result = timeout(deadline, exchange(process, frame, id, request.operation)).await;
        let mut answer = match result {
            Ok(Ok(Ok(Output::Styled { style, .. }))) if Some(style) != request.style => {
                Err(SETUP.into())
            }
            Ok(Ok(response)) => response,
            // A partial write or unread response poisons this stream. Don't
            // replay the request. The next explicit attempt gets a fresh pipe.
            _ => {
                let _ = process.child.kill().await;
                *child = None;
                Err(
                    if matches!(request.operation, Operation::Styled | Operation::Fix) {
                        SETUP
                    } else {
                        FAILED
                    }
                    .into(),
                )
            }
        };
        if let Ok(Output::Analysis { highlights, .. }) = &mut answer
            && let Some(catalog) = request.catalog
        {
            crate::editor::highlight::resolve(highlights, &catalog);
        }
        let _ = request.reply.send(answer);
    }
}

async fn exchange(
    process: &mut Process,
    frame: &[u8],
    id: u64,
    op: Operation,
) -> std::io::Result<Result<Output>> {
    use std::io::ErrorKind;
    let input = &mut process.input;
    input.write_u32(frame.len() as u32).await?;
    input.write_all(frame).await?;
    let output = &mut process.output;
    let size = output.read_u32().await? as usize;
    if size == 0 || size > MAX_FRAME {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; size];
    output.read_exact(&mut bytes).await?;
    let response: Response = serde_json::from_slice(&bytes)?;
    if response.id != id {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(match (response.status, response.data, op) {
        (
            0,
            Some(data @ (Output::Diagnostics(_) | Output::Analysis { .. })),
            Operation::Diagnostics,
        )
        | (0, Some(data @ Output::Diagnostics(_)), Operation::Completion)
        | (0, Some(data @ Output::Completion { .. }), Operation::Completion)
        | (0, Some(data @ Output::Styled { .. }), Operation::Styled)
        | (0, Some(data @ Output::Fix { .. }), Operation::Fix)
        | (0, Some(data @ Output::Statement { .. }), Operation::Statement)
        | (0, Some(data @ Output::Format { .. }), Operation::Format) => Ok(data),
        (2, None, _) => Err("No SQL statement here.".into()),
        (3, None, _) => Err("Cannot parse SQL. Check the syntax.".into()),
        (6, None, Operation::Fix) => Err("No verified Quick Fix for this error.".into()),
        (7, None, Operation::Styled) => Err(SETUP.into()),
        (4, None, Operation::Format | Operation::Styled) => {
            Err("Cannot format safely. SQL unchanged.".into())
        }
        (5, None, Operation::Statement) => Err("Nested SQL. Select text and use F5.".into()),
        _ => return Err(ErrorKind::InvalidData.into()),
    })
}

#[cfg(test)]
mod tests;
