//! Presentation only. Permissions and approvals use the original target.
use super::*;
use radverk::storage::Profile;

pub(super) struct TargetLine {
    pub text: String,
    pub color: Color,
}

impl TargetLine {
    pub const CHANGED: &'static str = "SQL Changed";

    pub(super) fn new(profile: &Profile, database: &str) -> Self {
        Self {
            text: display_text(&format!(
                "{} / {} · {} · {}",
                profile.environment,
                if database.is_empty() {
                    "Unknown database"
                } else {
                    database
                },
                profile.endpoint(),
                profile.name
            )),
            color: env_color(profile.environment),
        }
    }

    pub fn active(app: &App) -> Self {
        let tab = app.tab();
        if let Some(source) = app.sources.get(tab.target) {
            let p = &source.profile;
            Self::new(p, tab.query.database.as_deref().unwrap_or(&p.database))
        } else {
            let env = app.environment(tab.target);
            Self {
                text: format!("{env} / Demo"),
                color: env_color(env),
            }
        }
    }

    pub fn result(app: &App) -> Option<Self> {
        let t = app.tab();
        let q = &t.query;
        let mut line = if let Some(origin) = &q.origin {
            let (database, label) = if t.grid.messages {
                let label = if origin.database.is_empty() {
                    "Unconfirmed ·"
                } else if origin.mixed {
                    "Mixed · started on"
                } else {
                    "From"
                };
                (origin.database.as_str(), label)
            } else if let Some(context) = q.result_context(q.current) {
                (
                    context.database,
                    if context.mixed {
                        "Mixed · set context"
                    } else {
                        "From"
                    },
                )
            } else {
                ("", "Unconfirmed ·")
            };
            let mut line = Self::new(origin.profile(), database);
            line.text = format!("{label} {}", line.text);
            line
        } else if !app.live()
            && !t.last_sql.is_empty()
            && t.status != crate::app::Status::Unsupported
        {
            let mut line = Self::active(app);
            line.text = format!("From {} · Simulated", line.text);
            line
        } else if app.live() && (q.outcome.is_some() || !q.sets.is_empty()) {
            Self {
                text: "Source unconfirmed".into(),
                color: GOLD,
            }
        } else {
            return None;
        };
        if t.editor_changed_since_run() {
            line.text = format!("{} · {}", Self::CHANGED, line.text);
        }
        Some(line)
    }
}
