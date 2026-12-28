//! Read-only Query Store snapshots on a disposable connection.
use super::{
    Client, Login,
    inspection::{Item, procedure},
    read_cancellable,
};
use crate::storage::{Profile, Result};
use chrono::{DateTime, Duration, NaiveDateTime, Utc};
use mssql_rs::Row;
use tokio_util::sync::CancellationToken;

const ACCESS: &str = "Check VIEW DATABASE STATE or VIEW DATABASE PERFORMANCE STATE (2022+).";
const BAD: &str = "Unexpected Query Store data.";
const READ: &str = "Cannot read Query Store history. Check database state and permissions.";
const PROBE: &str = "SELECT OBJECT_ID('sys.database_query_store_options'),
    HAS_PERMS_BY_NAME(DB_NAME(), 'DATABASE', 'VIEW DATABASE STATE'),
    HAS_PERMS_BY_NAME(DB_NAME(), 'DATABASE', 'VIEW DATABASE PERFORMANCE STATE')";
const OPTIONS: &str = "SELECT *, CONVERT(varchar(19),SYSUTCDATETIME(),120) AS utc_now
    FROM sys.database_query_store_options";

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Metric {
    #[default]
    Duration,
    Cpu,
    Reads,
    Runs,
}

#[derive(Clone, Copy)]
pub struct Filter {
    pub hours: i64,
    pub metric: Metric,
    pub average: bool,
    pub older: bool,
    pub end: Option<DateTime<Utc>>,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            hours: 24,
            metric: Metric::Duration,
            average: true,
            older: false,
            end: None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Windows {
    pub start: DateTime<Utc>,
    pub split: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub partial: bool,
}

impl Windows {
    fn new(now: DateTime<Utc>, minutes: i64, filter: Filter) -> Result<Self> {
        if !(1..=1440).contains(&minutes) || !matches!(filter.hours, 1 | 6 | 24 | 168) {
            return Err(BAD.into());
        }
        let seconds = minutes * 60;
        let end = match filter.end {
            Some(t) => t,
            None => {
                DateTime::from_timestamp((now.timestamp() / seconds + 1) * seconds, 0).ok_or(BAD)?
            }
        };
        let span = Duration::minutes((filter.hours * 60).max(minutes));
        let split = end.checked_sub_signed(span).ok_or(BAD)?;
        let start = split.checked_sub_signed(span).ok_or(BAD)?;
        Ok(Self {
            start,
            split,
            end,
            partial: end > now,
        })
    }

    fn bounds(self) -> [String; 3] {
        [self.start, self.split, self.end].map(|t| t.to_rfc3339())
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Totals {
    pub runs: i64,
    pub duration: f64,
    pub cpu: f64,
    pub reads: f64,
}

impl Totals {
    fn read(r: &Row, n: usize) -> Result<Self> {
        Ok(Self {
            runs: r.get(n).ok_or(BAD)?,
            duration: r.get(n + 1).ok_or(BAD)?,
            cpu: r.get(n + 2).ok_or(BAD)?,
            reads: r.get(n + 3).ok_or(BAD)?,
        })
    }

    pub fn value(self, metric: Metric, average: bool) -> Option<f64> {
        if self.runs == 0 {
            return None;
        }
        let total = match metric {
            Metric::Duration => self.duration,
            Metric::Cpu => self.cpu,
            Metric::Reads => self.reads,
            Metric::Runs => return Some(self.runs as f64),
        };
        Some(if average {
            total / self.runs as f64
        } else {
            total
        })
    }
}

pub struct Query {
    pub id: i64,
    pub preview: String,
    pub periods: [Totals; 2],
}

pub struct Board {
    pub state: String,
    pub windows: Windows,
    pub interval_minutes: i64,
    pub queries: Vec<Query>,
}

pub struct Interval {
    pub older: bool,
    pub start: String,
    pub end: String,
    pub plan: i64,
    pub totals: Totals,
}

pub struct Detail {
    pub sql: String,
    pub intervals: Vec<Interval>,
    pub waits: Vec<(bool, String, i64)>,
    pub capture: String,
    pub clipped: bool,
}

pub enum Request {
    Rank(Filter),
    Inspect(Windows, i64),
}

pub enum Response {
    Ranked(Board),
    Details(Detail),
}

pub fn fetch(
    profile: &Profile,
    login: Login,
    stop: CancellationToken,
    request: Request,
) -> Result<Response> {
    fetch_scoped(profile, login, stop, request, None)
}

pub fn fetch_scoped(
    profile: &Profile,
    login: Login,
    stop: CancellationToken,
    request: Request,
    item: Option<&Item>,
) -> Result<Response> {
    read_cancellable(profile, login, stop, async |db| {
        let scope = if let Some(item) = item {
            let id = procedure(db, item).await?.id.ok_or(BAD)?;
            if let Request::Inspect(_, query) = &request {
                check_query(db, id, *query).await?;
            }
            Some(id)
        } else {
            None
        };
        load(db, request, scope).await
    })
}

async fn load(db: &mut Client, request: Request, scope: Option<i32>) -> Result<Response> {
    let probe = db
        .simple_query(PROBE)
        .await
        .map_err(|_| READ)?
        .into_first_result();
    let probe = probe.first().ok_or(BAD)?;
    if probe.get::<i32, _>(0).is_none() {
        return Err(
            "Query Store unavailable. Requires SQL Server 2016+ and a user database.".into(),
        );
    }
    if !(1..=2).any(|i| probe.get::<i32, _>(i) == Some(1)) {
        return Err(ACCESS.into());
    }
    let options = db
        .simple_query(OPTIONS)
        .await
        .map_err(|_| ACCESS)?
        .into_first_result();
    let row = options
        .first()
        .ok_or("Query Store unavailable for this database.")?;
    let mode = row.get::<&str, _>("actual_state_desc").ok_or(BAD)?;
    let capture = row
        .get::<&str, _>("query_capture_mode_desc")
        .unwrap_or("unknown");
    let state = match mode {
        "OFF" => {
            return Err("Query Store OFF · Collection disabled. Ask the database owner.".into());
        }
        "ERROR" => {
            return Err(
                "Query Store ERROR · Collection stopped. Contact the database owner.".into(),
            );
        }
        "READ_ONLY" => format!(
            "READ_ONLY · Collection paused (reason {})",
            row.get::<i32, _>("readonly_reason").unwrap_or_default()
        ),
        _ if capture == "NONE" => format!("{mode} · No new queries captured"),
        _ => format!("{mode} · Capture {capture}"),
    };
    match request {
        Request::Rank(filter) => {
            let now = NaiveDateTime::parse_from_str(row.get("utc_now").ok_or(BAD)?, "%F %T")
                .map_err(|_| BAD)?
                .and_utc();
            let minutes = row.get::<i64, _>("interval_length_minutes").ok_or(BAD)?;
            let windows = Windows::new(now, minutes, filter)?;
            let [start, split, end] = windows.bounds();
            let sql = ranking(filter, scope);
            let rows = db
                .query(sql, &[&start, &split, &end])
                .await
                .map_err(|_| READ)?
                .into_first_result();
            let queries = rows
                .iter()
                .map(|r| {
                    let mut periods = [Totals::default(); 2];
                    periods[filter.older as usize] = Totals::read(r, 1)?;
                    if r.get::<i64, _>(5).is_some() {
                        periods[usize::from(!filter.older)] = Totals::read(r, 5)?;
                    }
                    Ok(Query {
                        id: r.get(0).ok_or(BAD)?,
                        preview: r
                            .get::<&str, _>(9)
                            .unwrap_or("(text unavailable)")
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" "),
                        periods,
                    })
                })
                .collect::<Result<_>>()?;
            Ok(Response::Ranked(Board {
                state,
                windows,
                interval_minutes: minutes,
                queries,
            }))
        }
        Request::Inspect(windows, id) => {
            let waits = row
                .try_get::<&str, _>("wait_stats_capture_mode_desc")
                .ok()
                .flatten();
            details(db, windows, id, waits).await.map(Response::Details)
        }
    }
}

// Count every execution type and every active-interval fragment. Join neither
// waits nor text until the runtime rows have been reduced to the intended grain.
const TOTALS: &str = include_str!("store_totals.sql");
const RUNTIME: &str = "FROM sys.query_store_runtime_stats r
    JOIN sys.query_store_plan p ON p.plan_id=r.plan_id
    JOIN sys.query_store_runtime_stats_interval i ON i.runtime_stats_interval_id=r.runtime_stats_interval_id
    WHERE i.start_time>=CONVERT(datetimeoffset,@P1) AND i.start_time<CONVERT(datetimeoffset,@P3)";

fn ranking(filter: Filter, scope: Option<i32>) -> String {
    // Scope before ranking so unrelated busy statements cannot displace this procedure.
    let restriction = scope.map(|id| {
        format!("AND p.query_id IN (SELECT query_id FROM sys.query_store_query WHERE object_id={id})")
    }).unwrap_or_default();
    let metric = match filter.metric {
        Metric::Duration => "a.duration_ms",
        Metric::Cpu => "a.cpu_ms",
        Metric::Reads => "a.reads",
        Metric::Runs => "a.runs",
    };
    let divisor = if filter.average && filter.metric != Metric::Runs {
        "/NULLIF(a.runs,0)"
    } else {
        ""
    };
    let side = filter.older as u8;
    format!("WITH totals AS (
        SELECT p.query_id, CASE WHEN i.start_time<CONVERT(datetimeoffset,@P2) THEN 1 ELSE 0 END AS older,
               {TOTALS} {RUNTIME} {restriction}
        GROUP BY p.query_id, CASE WHEN i.start_time<CONVERT(datetimeoffset,@P2) THEN 1 ELSE 0 END
    ), ranked AS (
        SELECT TOP (50) a.*, {metric}{divisor} AS score FROM totals a
        WHERE a.older={side} AND a.runs>0 ORDER BY score DESC, a.query_id
    )
    SELECT a.query_id,a.runs,a.duration_ms,a.cpu_ms,a.reads,b.runs,b.duration_ms,b.cpu_ms,b.reads,
           LEFT(t.query_sql_text,200)
    FROM ranked a LEFT JOIN totals b ON b.query_id=a.query_id AND b.older<>a.older
    LEFT JOIN sys.query_store_query q ON q.query_id=a.query_id
    LEFT JOIN sys.query_store_query_text t ON t.query_text_id=q.query_text_id
    ORDER BY a.score DESC,a.query_id")
}

async fn check_query(db: &mut Client, object: i32, query: i64) -> Result<()> {
    if db
        .query(
            "SELECT 1 FROM sys.query_store_query WHERE query_id=@P1 AND object_id=@P2",
            &[&query, &object],
        )
        .await
        .map_err(|_| READ)?
        .into_first_result()
        .is_empty()
    {
        return Err("Statement changed. Refresh Query Store.".into());
    }
    Ok(())
}

pub struct Plans {
    pub choices: Vec<(i64, super::plan::xml::Imported)>,
    pub partial: bool,
}
pub async fn plans(db: &mut Client, item: &Item, query: i64, ids: &[i64]) -> Result<Plans> {
    let id = procedure(db, item).await?.id.ok_or(BAD)?;
    check_query(db, id, query).await?;
    let mut plans = Plans {
        choices: vec![],
        partial: ids.len() > 8,
    };
    for plan in ids.iter().take(8) {
        let rows = db
            .query(
                "SELECT CASE WHEN DATALENGTH(p.query_plan)<=4194304 THEN p.query_plan END
          FROM sys.query_store_plan p JOIN sys.query_store_query q ON q.query_id=p.query_id
          WHERE q.object_id=@P1 AND q.query_id=@P2 AND p.plan_id=@P3",
                &[&id, &query, plan],
            )
            .await
            .map_err(|_| READ)?
            .into_first_result();
        if let Some(items) = rows
            .first()
            .and_then(|r| r.get::<&str, _>(0))
            .and_then(|s| super::plan::xml::parse(s).ok())
        {
            plans.choices.extend(items.into_iter().map(|p| (*plan, p)));
        } else {
            plans.partial = true
        }
    }
    if plans.choices.is_empty() {
        return Err("No readable plans · Missing, unsupported or over 4 MiB.".into());
    }
    Ok(plans)
}

async fn details(db: &mut Client, windows: Windows, id: i64, mode: Option<&str>) -> Result<Detail> {
    let [start, split, end] = windows.bounds();
    let text = db
        .query(
            "SELECT LEFT(t.query_sql_text,8193) FROM sys.query_store_query q
        JOIN sys.query_store_query_text t ON q.query_text_id=t.query_text_id WHERE q.query_id=@P1",
            &[&id],
        )
        .await
        .map_err(|_| READ)?
        .into_first_result();
    let text = text
        .first()
        .and_then(|r| r.get::<&str, _>(0))
        .unwrap_or("(text unavailable)");
    let mut sql: String = text.chars().take(8192).collect();
    if sql.len() < text.len() {
        sql.push_str("… [clipped]");
    }
    let statement = format!("WITH buckets AS (
        SELECT CASE WHEN i.start_time<CONVERT(datetimeoffset,@P2) THEN 1 ELSE 0 END AS older,
            i.start_time,i.end_time,p.plan_id,{TOTALS} {RUNTIME} AND p.query_id=@P4
        GROUP BY i.start_time,i.end_time,p.plan_id
    ), ordered AS (SELECT *,ROW_NUMBER() OVER(PARTITION BY older ORDER BY start_time DESC,plan_id) AS n FROM buckets)
    SELECT older,CONVERT(varchar(16),SWITCHOFFSET(start_time,'+00:00'),120),
        CONVERT(varchar(16),SWITCHOFFSET(end_time,'+00:00'),120),plan_id,runs,duration_ms,cpu_ms,reads
    FROM ordered WHERE n<=101 ORDER BY older,n");
    let args: &[&dyn mssql_rs::ToSql] = &[&start, &split, &end, &id];
    let rows = db
        .query(statement, args)
        .await
        .map_err(|_| READ)?
        .into_first_result();
    let mut counts = [0; 2];
    let mut intervals = Vec::new();
    for r in &rows {
        let older = r.get::<i32, _>(0) == Some(1);
        counts[older as usize] += 1;
        if counts[older as usize] <= 100 {
            intervals.push(Interval {
                older,
                start: r.get::<&str, _>(1).ok_or(BAD)?.into(),
                end: r.get::<&str, _>(2).ok_or(BAD)?.into(),
                plan: r.get(3).ok_or(BAD)?,
                totals: Totals::read(r, 4)?,
            });
        }
    }
    let mut detail = Detail {
        sql,
        intervals,
        waits: vec![],
        capture: "Unavailable".into(),
        clipped: counts.iter().any(|n| *n > 100),
    };
    // A separate request keeps the runtime view usable on servers without waits.
    if let Some(mode) = mode
        && let Ok(result) = db.query(WAITS, args).await
    {
        detail.capture = mode.into();
        for r in result.into_first_result() {
            detail.waits.push((
                r.get::<i32, _>(0) == Some(1),
                r.get::<&str, _>(1).ok_or(BAD)?.into(),
                r.get(2).ok_or(BAD)?,
            ));
        }
    }
    Ok(detail)
}

const WAITS: &str = "SELECT TOP (100)
    CASE WHEN i.start_time<CONVERT(datetimeoffset,@P2) THEN 1 ELSE 0 END,
    w.wait_category_desc,SUM(w.total_query_wait_time_ms)
    FROM sys.query_store_wait_stats w
    JOIN sys.query_store_plan p ON p.plan_id=w.plan_id
    JOIN sys.query_store_runtime_stats_interval i ON i.runtime_stats_interval_id=w.runtime_stats_interval_id
    WHERE i.start_time>=CONVERT(datetimeoffset,@P1) AND i.start_time<CONVERT(datetimeoffset,@P3) AND p.query_id=@P4
    GROUP BY CASE WHEN i.start_time<CONVERT(datetimeoffset,@P2) THEN 1 ELSE 0 END,w.wait_category_desc
    ORDER BY 1,3 DESC";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adjacent_buckets_use_server_utc_and_keep_the_selected_boundary() {
        let now = "2026-12-18T23:59:42Z".parse().unwrap();
        let mut filter = Filter {
            hours: 1,
            ..Default::default()
        };
        let latest = Windows::new(now, 15, filter).unwrap();
        assert_eq!(latest.end.to_rfc3339(), "2026-12-19T00:00:00+00:00");
        assert!(latest.partial);
        assert_eq!(latest.end - latest.split, Duration::hours(1));
        filter.end = Some(latest.split);
        let previous = Windows::new(now, 15, filter).unwrap();
        assert!(!previous.partial);
        assert_eq!(previous.split, latest.start);
        filter.end = None;
        let day = Windows::new(now, 1440, filter).unwrap();
        assert_eq!(day.end - day.start, Duration::days(2));
    }

    #[test]
    fn weighted_totals_use_all_runs_and_preserve_missing_values() {
        let totals = Totals {
            runs: 10,
            duration: 30.,
            cpu: 11.,
            reads: 70.,
        };
        assert_eq!(totals.value(Metric::Duration, true), Some(3.));
        assert_eq!(totals.value(Metric::Cpu, true), Some(1.1));
        assert_eq!(totals.value(Metric::Reads, false), Some(70.));
        assert_eq!(totals.value(Metric::Runs, true), Some(10.));
        assert_eq!(Totals::default().value(Metric::Cpu, true), None);
        assert_eq!(
            Totals {
                runs: 1,
                ..Default::default()
            }
            .value(Metric::Cpu, true),
            Some(0.)
        );
    }
}
