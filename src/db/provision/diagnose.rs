use crate::diagnostics::Diagnostics;

fn stage(status: i32) -> &'static str {
    match status {
        10 => "Read package",
        11 | 32 => "Connect to SQL Server",
        12 | 15 | 16 => "Create database",
        13 => "Import BACPAC",
        17 => "Export BACPAC",
        18 => "Verify BACPAC",
        19 => "Extract DACPAC",
        20 | 22 | 23 => "Compare schemas",
        21 => "Generate script",
        30 | 31 => "Validate DACPAC",
        33 => "Recheck deployment",
        34 | 35 => "Generate deployment report",
        36 => "Apply deployment",
        _ => "Run helper",
    }
}

// Rebuild the message locally, even for output from a matching helper.
// Only numeric fields from typed SqlException/DacMessage metadata are accepted.
pub(super) fn parse(diag: &Diagnostics, line: &str) {
    if !diag.enabled() {
        return;
    }
    let Some((status, reason)) = line.split_once(' ') else {
        return;
    };
    let Ok(status) = status.parse::<i32>() else {
        return;
    };
    let (code, next) = match reason {
        "tls" => (
            "TLS certificate validation failed".into(),
            "Check the server name and trusted certificate chain.",
        ),
        "unsupported" => (
            "Unsupported object or feature".into(),
            "Check target compatibility and the package model.",
        ),
        "missing" => (
            "File not found".into(),
            "Check that the package and its directory still exist.",
        ),
        "timeout" => (
            "Operation timed out".into(),
            "Check connectivity and server load before retrying.",
        ),
        "access" => (
            "File access denied".into(),
            "Check file and directory permissions.",
        ),
        "package" => (
            "Invalid package".into(),
            "Check package format and integrity.",
        ),
        "validation" => (
            "DacFx validation failed".into(),
            "Check schema references and deployment blockers.",
        ),
        _ => {
            let Some((kind, number)) = reason.split_once(' ') else {
                return;
            };
            let Ok(n @ 1..=999999) = number.parse::<u32>() else {
                return;
            };
            match (kind, n) {
                ("sql", 18456) => (
                    "SQL 18456 · Login failed".into(),
                    "Verify the SQL login and database access.",
                ),
                ("sql", 229 | 230 | 262 | 297 | 916 | 15151) => (
                    format!("SQL {n} · Permission denied"),
                    "Check permissions and inspect the target before retrying.",
                ),
                ("sql", 4060) => (
                    "SQL 4060 · Database unavailable".into(),
                    "Check the database name and login access.",
                ),
                ("sql", _) => (
                    format!("SQL {n}"),
                    "Check the SQL error number and target state.",
                ),
                ("dac", _) => (
                    format!("DacFx SQL{n}"),
                    "Check model compatibility and deployment blockers.",
                ),
                _ => return,
            }
        }
    };
    diag.record("DacFx", stage(status), code, next);
}

pub(super) fn exit(diag: &Diagnostics, status: i32) {
    if !diag.enabled() || matches!(status, 0 | 14 | 37) {
        return;
    }
    let (code, next) = match status {
        15 => (
            "SQL 1801 · Database exists",
            "Check the target and choose an unused database name.",
        ),
        16 => (
            "SQL 262 · Permission denied",
            "Check CREATE DATABASE permission.",
        ),
        22 => (
            "VIEW DEFINITION required",
            "Verify metadata access to both databases.",
        ),
        31 => (
            "Blocked package",
            "Remove scripts and table data from the package.",
        ),
        33 => (
            "Deployment check failed",
            "Verify the package and target, then review again.",
        ),
        35 => ("Report too large", "Reduce the deployment scope."),
        _ => {
            return diag.record(
                "DacFx",
                stage(status),
                format!("Helper exit {status}"),
                "Check the operation above and the helper version.",
            );
        }
    };
    diag.record("DacFx", stage(status), code, next);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_structured_codes_cross_the_package_boundary() {
        let off = Diagnostics::default();
        parse(&off, "36 sql 229");
        exit(&off, 36);
        assert!(off.detail().is_none());
        let on = Diagnostics::new(true);
        for bad in [
            "36 sql 229 Password=private",
            "36 dac 12345\x1b[0m",
            "36 private",
            "36 sql 999999999",
            "20 tls private",
            "36 sql 123\nSELECT private",
        ] {
            parse(&on, bad);
        }
        assert!(on.detail().is_none());
        parse(&on, "36 sql 229");
        exit(&on, 36);
        let d = on.detail().unwrap();
        assert_eq!(d.stage, "Apply deployment");
        assert_eq!(d.code, "SQL 229 · Permission denied");
        for (line, stage, code) in [
            ("11 tls", "Connect to SQL Server", "TLS"),
            ("17 unsupported", "Export BACPAC", "Unsupported"),
            ("19 dac 71501", "Extract DACPAC", "SQL71501"),
            ("34 validation", "Generate deployment report", "validation"),
            ("20 sql 18456", "Compare schemas", "Login failed"),
        ] {
            let diag = Diagnostics::new(true);
            parse(&diag, line);
            assert_eq!(diag.detail().unwrap().stage, stage);
            assert!(diag.detail().unwrap().code.contains(code));
        }
    }
}
