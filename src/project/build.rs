//! Opening reads XML and file names only. MSBuild evaluates trusted code on request.
use radverk::storage::IoContext;
use radverk::storage::Result;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, mpsc::SyncSender},
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

const UNSUPPORTED: &str =
    "Use an SDK-style Microsoft.Build.Sql .sqlproj. Convert legacy SSDT projects first.";
const READ: &str = "Cannot read project. Check file permissions and paths.";
const STALE: &str = "Project or DACPAC changed. Rebuild before publishing.";
const SDK: &str = "Install the .NET SDK and make dotnet available on PATH.";
const CANCELLED: &str = "Cancelled. No package available.";
const LIMIT: usize = 10000;
type DigestKey = [u8; 32];

pub struct Files {
    pub project: PathBuf,
    pub scripts: Vec<PathBuf>,
    inputs: Vec<PathBuf>,
}

fn index(dir: &Path, depth: usize, files: &mut Files, remaining: &mut usize) -> Result<()> {
    for entry in fs::read_dir(dir).io_context(READ)? {
        *remaining = remaining
            .checked_sub(1)
            .ok_or("Project exceeds 10,000 entries.")?;
        let entry = entry.io_context(READ)?;
        let ty = entry.file_type().io_context(READ)?;
        let path = entry.path();
        if ty.is_dir() {
            if matches!(
                entry.file_name().to_str(),
                Some("bin" | "obj" | ".git" | ".vs")
            ) {
                continue;
            }
            if depth >= 40 {
                return Err("Project directory nesting exceeds 40 levels.".into());
            }
            index(&path, depth + 1, files, remaining)?;
        } else if ty.is_file() {
            let ext = path
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase();
            if ext == "sql" {
                files.scripts.push(path.clone());
            }
            if matches!(
                ext.as_str(),
                "sql" | "sqlproj" | "props" | "targets" | "dacpac" | "json" | "config"
            ) {
                files.inputs.push(path);
            }
        }
    }
    Ok(())
}

pub fn open(path: PathBuf) -> Result<Files> {
    let project = radverk::expand_home(path)?
        .canonicalize()
        .io_context(READ)?;
    if !project
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("sqlproj"))
    {
        return Err(UNSUPPORTED.into());
    }
    let meta = project.metadata().io_context(READ)?;
    if !meta.is_file() || meta.len() > 2 * 1024 * 1024 {
        return Err("Choose a regular .sqlproj up to 2 MiB.".into());
    }
    let xml = fs::read_to_string(&project).io_context(READ)?;
    let doc = roxmltree::Document::parse(&xml)
        .map_err(|_| "Invalid project XML. Check the .sqlproj file.")?;
    let root = doc.root_element();
    let sdk = |s: &str| {
        s.split('/')
            .next()
            .is_some_and(|n| n.eq_ignore_ascii_case("Microsoft.Build.Sql"))
    };
    if !root.has_tag_name("Project")
        || !(root.attribute("Sdk").is_some_and(sdk)
            || root
                .children()
                .any(|n| n.has_tag_name("Sdk") && n.attribute("Name").is_some_and(sdk)))
    {
        return Err(UNSUPPORTED.into());
    }
    let dir = project.parent().ok_or(READ)?.to_owned();
    let mut files = Files {
        project,
        scripts: vec![],
        inputs: vec![],
    };
    let mut remaining = LIMIT;
    index(&dir, 0, &mut files, &mut remaining)?;
    files.scripts.sort();
    files.inputs.sort();
    Ok(files)
}

fn digest(path: &Path) -> Result<DigestKey> {
    let mut hash = Sha256::new();
    let mut file = fs::File::open(path).io_context(READ)?;
    std::io::copy(&mut file, &mut hash).io_context(READ)?;
    Ok(hash.finalize().into())
}

fn fingerprint(files: &Files) -> Result<DigestKey> {
    let mut hash = Sha256::new();
    for path in &files.inputs {
        hash.update(path.as_os_str().as_encoded_bytes());
        hash.update(digest(path)?);
    }
    Ok(hash.finalize().into())
}

pub struct Artifact {
    _output: TempDir,
    project: PathBuf,
    source: DigestKey,
    pub path: PathBuf,
    hash: DigestKey,
}
impl Artifact {
    pub fn check(&self) -> Result<()> {
        if fingerprint(&open(self.project.clone())?)? != self.source
            || digest(&self.path)? != self.hash
        {
            return Err(STALE.into());
        }
        Ok(())
    }
}

#[derive(PartialEq, Eq)]
pub struct Item {
    pub text: String,
    pub location: Option<(PathBuf, usize, usize)>,
}
impl Item {
    fn parse(line: &str, files: &Files) -> Self {
        let dir = files.project.parent().unwrap();
        let line = line.trim();
        let line = line
            .strip_suffix(&format!(" [{}]", files.project.display()))
            .unwrap_or(line);
        let mut item = Self {
            text: line.to_string(),
            location: None,
        };
        if let Some((point, detail)) = line.split_once("):")
            && let Some((file, coords)) = point.rsplit_once('(')
        {
            let mut numbers = coords.split(',');
            let row = numbers
                .next()
                .and_then(|s| s.trim().parse::<usize>().ok())
                .unwrap_or(0);
            let col = numbers
                .next()
                .and_then(|s| s.trim().parse::<usize>().ok())
                .unwrap_or(1);
            let path = dir.join(file.trim());
            if row != 0 && files.scripts.binary_search(&path).is_ok() {
                item.text = format!(
                    "{}:{row}:{col}  {}",
                    path.strip_prefix(dir).unwrap().display(),
                    detail.trim()
                );
                item.location = Some((path, row, col));
            }
        }
        item
    }
}

pub struct Report {
    pub files: Files,
    pub diagnostics: Vec<Item>,
    pub artifact: Option<Arc<Artifact>>,
    pub status: &'static str,
}

fn read_output(stream: impl Read, progress: SyncSender<String>) -> Vec<String> {
    let mut reader = BufReader::new(stream);
    let mut lines = Vec::new();
    loop {
        let mut buf = Vec::new();
        if !matches!(reader.by_ref().take(8192).read_until(b'\n',&mut buf),Ok(n) if n>0) {
            break;
        }
        let text = String::from_utf8_lossy(&buf)
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .collect::<String>();
        if text.is_empty() {
            continue;
        }
        let _ = progress.try_send(text.clone());
        if lines.len() < 1000 {
            lines.push(text);
        }
    }
    lines
}

pub fn run(
    project: PathBuf,
    analysis: bool,
    stop: CancellationToken,
    progress: SyncSender<String>,
) -> Result<Report> {
    run_with(Command::new("dotnet"), project, analysis, stop, progress)
}
fn run_with(
    mut command: Command,
    project: PathBuf,
    analysis: bool,
    stop: CancellationToken,
    progress: SyncSender<String>,
) -> Result<Report> {
    let files = open(project)?;
    let source = fingerprint(&files)?;
    let output = tempfile::Builder::new()
        .prefix("radverk-build-")
        .tempdir()
        .io_context("Cannot create build directory.")?;
    if stop.is_cancelled() {
        return Err(CANCELLED.into());
    }

    command
        .current_dir(files.project.parent().unwrap())
        .arg("build")
        .arg(&files.project)
        .args([
            "--no-incremental",
            "--disable-build-servers",
            "-v:minimal",
            "--nologo",
            "-o",
        ])
        .arg(output.path())
        .arg("-p:TreatTSqlWarningsAsErrors=true")
        .env("DOTNET_CLI_UI_LANGUAGE", "en-US")
        .env("MSBUILDTERMINALLOGGER", "off")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if analysis {
        command.arg("-p:RunSqlCodeAnalysis=true");
    }
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command.spawn().map_err(|_| SDK)?;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let tx = progress.clone();
    let out = thread::spawn(move || read_output(stdout, tx));
    let err = thread::spawn(move || read_output(stderr, progress));
    let start = Instant::now();
    let status = loop {
        if stop.is_cancelled() || start.elapsed() > Duration::from_secs(600) {
            // The unreaped child leads a dedicated group. Stop its MSBuild workers too.
            #[cfg(unix)]
            unsafe {
                libc::killpg(child.id() as i32, libc::SIGKILL);
            }
            let _ = child.kill();
            let _ = child.wait();
            return Err(if stop.is_cancelled() {
                CANCELLED.into()
            } else {
                "Build timed out after 10 minutes.".into()
            });
        }
        if let Some(status) = child
            .try_wait()
            .io_context("Cannot monitor dotnet build.")?
        {
            break status;
        }
        thread::sleep(Duration::from_millis(50));
    };
    let mut lines = out.join().unwrap_or_default();
    lines.extend(err.join().unwrap_or_default());
    if stop.is_cancelled() {
        return Err(CANCELLED.into());
    }
    let mut diagnostics = Vec::new();
    for line in &lines {
        let lower = line.to_ascii_lowercase();
        if lower.contains("error") || lower.contains("warning") {
            if lower.ends_with(" warning(s)") || lower.ends_with(" error(s)") {
                continue;
            }
            let item = Item::parse(line, &files);
            if !diagnostics.contains(&item) {
                diagnostics.push(item);
            }
        }
    }
    if !status.success() && diagnostics.is_empty() {
        diagnostics.extend(
            lines
                .iter()
                .rev()
                .take(10)
                .rev()
                .map(|s| Item::parse(s, &files)),
        );
    }
    diagnostics.sort_by_key(|i| i.location.is_none());
    let mut artifact = None;
    let message = if !status.success() {
        let log = lines.join("\n").to_lowercase();
        if log.contains("msb4236")
            || log.contains("nu1")
            || log.contains("sdk was found")
            || log.contains("no .net sdks")
        {
            "Build failed. Check .NET SDK, NuGet access and Microsoft.Build.Sql version."
        } else if log.contains("unresolved reference") {
            "Unresolved reference. Fix the object name or add its project reference."
        } else {
            "Build failed. Check diagnostics and SDK installation."
        }
    } else {
        let mut packages = Vec::new();
        for entry in fs::read_dir(output.path()).io_context(READ)? {
            let entry = entry.io_context(READ)?;
            if entry.file_type().io_context(READ)?.is_file()
                && entry
                    .path()
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("dacpac"))
            {
                packages.push(entry.path());
            }
        }
        if packages.len() != 1 {
            return Err(
                "Expected one new DACPAC. Check project references and output settings.".into(),
            );
        }
        let path = packages.pop().unwrap();
        if path.metadata().io_context(READ)?.len() == 0 {
            return Err("Empty DACPAC. Check build output.".into());
        }
        let package = Artifact {
            _output: output,
            project: files.project.clone(),
            source,
            hash: digest(&path)?,
            path,
        };
        package.check()?;
        artifact = Some(Arc::new(package));
        if analysis {
            "Analysis succeeded"
        } else {
            "Build succeeded"
        }
    };
    Ok(Report {
        files,
        diagnostics,
        artifact,
        status: message,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (TempDir, Files) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.sqlproj");
        fs::write(&path, "<Project Sdk=\"Microsoft.Build.Sql/2.4.0\"/>").unwrap();
        fs::write(dir.path().join("A view.sql"), "select 1").unwrap();
        (dir, open(path).unwrap())
    }

    #[test]
    fn missing_project_retains_the_io_category() {
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(
            open(dir.path().join("missing.sqlproj")),
            Err(radverk::storage::Error::Io {
                kind: std::io::ErrorKind::NotFound,
                ..
            })
        ));
    }

    #[test]
    fn only_diagnostics_inside_the_script_index_are_navigable() {
        let (_dir, files) = fixture();
        let item = Item::parse("A view.sql(12,3): Build error SQL71501: bad view", &files);
        assert_eq!(item.location, Some((files.scripts[0].clone(), 12, 3)));
        assert_eq!(
            Item::parse("../other.sql(3,5): error", &files).location,
            None
        );
        assert_eq!(
            Item::parse("warning MSB123: check SDK", &files).location,
            None
        );
    }

    #[test]
    fn missing_sdk_and_cancellation_return_without_a_package() {
        let (dir, files) = fixture();
        for cancelled in [false, true] {
            let stop = CancellationToken::new();
            if cancelled {
                stop.cancel();
            }
            let result = run_with(
                Command::new(dir.path().join("absent-dotnet")),
                files.project.clone(),
                false,
                stop,
                std::sync::mpsc::sync_channel(1).0,
            );
            assert_eq!(
                result.err().map(radverk::storage::Error::message),
                Some(if cancelled { CANCELLED } else { SDK })
            );
        }
    }

    #[test]
    fn package_is_bound_to_the_source_snapshot_and_output_bytes() {
        let (_dir, files) = fixture();
        let output = tempfile::tempdir().unwrap();
        let path = output.path().join("test.dacpac");
        fs::write(&path, "package").unwrap();
        let package = Artifact {
            project: files.project.clone(),
            source: fingerprint(&files).unwrap(),
            hash: digest(&path).unwrap(),
            path,
            _output: output,
        };
        assert_eq!(package.check(), Ok(()));
        fs::write(&files.scripts[0], "select 2").unwrap();
        assert_eq!(package.check(), Err(STALE.into()));
        fs::write(&files.scripts[0], "select 1").unwrap();
        fs::write(&package.path, "replaced").unwrap();
        assert_eq!(package.check(), Err(STALE.into()));
    }
}
