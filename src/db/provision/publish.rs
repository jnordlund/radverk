//! An approval is valid only for the package, profile, database and report
//! captured by this deployment. The helper rechecks them before writing.
use super::{Database, Package, PackageProgress, Profile, Result, run_helper, validate_name};
use crate::storage::IoContext;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tokio_util::sync::CancellationToken;

#[derive(Serialize, Clone, Copy)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Publication<'a> {
    file: &'a Path,
    target_key: Option<&'a str>,
    pub(super) approval: Option<&'a str>,
}

#[derive(Deserialize)]
struct Report {
    hash: String,
    stamp: String,
    summary: String,
    script: Option<String>,
    blocked: bool,
}

pub struct Deployment {
    profile: Profile,
    name: String,
    file: PathBuf,
    key: Option<String>,
    report: Report,
}

impl Deployment {
    pub fn review(
        profile: Profile,
        name: String,
        selected: Option<Database>,
        file: PathBuf,
        stop: CancellationToken,
        progress: impl Into<PackageProgress>,
    ) -> Result<Self> {
        validate_name(&name)?;
        if !file
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dacpac"))
            || !file
                .symlink_metadata()
                .io_context("Choose an existing .dacpac file.")?
                .is_file()
        {
            return Err("Choose an existing .dacpac file.".into());
        }
        let key = match selected {
            Some(db) if db.accessible && db.name == name => {
                Some(db.change_key.ok_or("Protected database.")?)
            }
            Some(_) => return Err("Target changed. Start again.".into()),
            None => None,
        };
        let request = Publication {
            file: &file,
            target_key: key.as_deref(),
            approval: None,
        };
        let raw = run_helper(&profile, &name, Package::Publish(request), stop, progress)?
            .ok_or("Deployment report missing.")?;
        let report: Report =
            serde_json::from_str(&raw).map_err(|_| "Invalid deployment report.")?;
        Ok(Self {
            profile,
            name,
            file,
            key,
            report,
        })
    }

    pub fn path(&self) -> &Path {
        &self.file
    }

    pub fn summary(&self) -> String {
        format!("SHA-256\n{}\n\n{}", self.report.hash, self.report.summary)
    }

    pub fn preview_sql(&self) -> Option<&str> {
        self.report.script.as_deref()
    }
    pub fn filtered_report(&self, term: &str) -> String {
        filter_lines(&self.report.summary, term)
    }

    pub fn blocked(&self) -> bool {
        self.report.blocked
    }

    pub fn publish(
        self,
        stop: CancellationToken,
        progress: impl Into<PackageProgress>,
    ) -> Result<()> {
        if self.blocked() {
            return Err("Publication blocked. Check the deployment report.".into());
        }
        let request = Publication {
            file: &self.file,
            target_key: self.key.as_deref(),
            approval: Some(&self.report.stamp),
        };
        run_helper(
            &self.profile,
            &self.name,
            Package::Publish(request),
            stop,
            progress,
        )
        .map(|_| ())
    }
}

fn filter_lines(report: &str, term: &str) -> String {
    let needle = term.trim().to_lowercase();
    let matches = report
        .lines()
        .filter(|line| line.to_lowercase().contains(&needle))
        .collect::<Vec<_>>();
    format!(
        "{} matching lines of {}\n{}",
        matches.len(),
        report.lines().count(),
        matches.join("\n")
    )
}

#[test]
fn report_filter_keeps_risk_markers_and_never_mutates_the_review() {
    let report = "Create  Table  Orders\n! Drop  Index  Old";
    assert_eq!(
        filter_lines(report, "DROP"),
        "1 matching lines of 2\n! Drop  Index  Old"
    );
    assert!(filter_lines(report, "missing").starts_with("0 matching"));
    assert!(filter_lines(report, "").ends_with(report));
}
