//! Single-row writes from a fixed preview. Review and execution use the same plan.
use super::*;

#[derive(Debug, PartialEq)]
pub enum Input {
    Default,
    Null,
    Text(String),
}

pub struct InputColumn {
    pub label: String,
    pub nullable: bool,
    pub optional: bool,
    pub value: Input,
}

pub struct RowPlan(Plan);

impl RowPlan {
    pub fn template(&self) -> &str {
        self.0.template()
    }
    pub fn review(&self) -> &str {
        &self.0.review
    }

    pub fn save(self, profile: &Profile, login: Login) -> Result<()> {
        write_once(profile, login, async move |db| self.apply(db).await)
    }

    pub async fn apply(self, db: &mut Client) -> Result<()> {
        self.0.commit(db).await
    }
}

impl Table {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn can_insert(&self) -> bool {
        self.check_insert().is_ok()
    }

    pub fn check_insert(&self) -> Result<()> {
        self.insert
    }

    pub fn can_delete(&self) -> bool {
        self.delete.is_ok()
    }

    pub(super) fn writable_inputs(&self) -> impl Iterator<Item = &Field> {
        self.fields.iter().enumerate().filter_map(|(i, f)| {
            (!f.generated && !f.computed && Some(i) != self.version).then_some(f)
        })
    }

    /// Use the metadata's source positions even if the user moved columns.
    /// Key and generated values must never be copied into an insert.
    pub fn copy_inputs(&self, g: &Grid) -> Result<Vec<InputColumn>> {
        let mut fields = self.input_columns()?;
        if !self.matches(g) || g.anchor.is_some() {
            return Err("Select one cell in the preview.".into());
        }
        let row = &g.rows[*g.visible.get(g.row).ok_or("Select a row to copy.")?];
        let mut values = fields.iter_mut();
        for (i, f) in self.fields.iter().enumerate() {
            if f.generated || f.computed || Some(i) == self.version || !f.supported() {
                continue;
            }
            let input = values.next().ok_or(STALE)?;
            if f.key || g.cols[i].hidden {
                continue;
            }
            input.value = match &row[i] {
                Value::Null => Input::Null,
                v => {
                    let s = v.raw();
                    if s.len() > 8192 || s.contains(char::is_control) {
                        return Err("Cannot copy large or multiline values.".into());
                    }
                    Input::Text(s)
                }
            }
        }
        Ok(fields)
    }

    pub fn input_columns(&self) -> Result<Vec<InputColumn>> {
        self.insert?;
        let mut columns = vec![];
        for f in self.writable_inputs() {
            let optional = f.has_default || f.nullable;
            if !f.supported() && !optional {
                return Err("Unsupported required column. Cannot insert.".into());
            }
            if f.supported() {
                columns.push(InputColumn {
                    label: format!("{} · {}", quote(&f.name), f.kind),
                    nullable: f.nullable,
                    optional,
                    value: Input::Default,
                });
            }
        }
        Ok(columns)
    }

    // The column names and types always come from the table, never the form.
    pub fn insert_row(
        self: &Arc<Self>,
        values: &[InputColumn],
    ) -> std::result::Result<RowPlan, (usize, &'static str)> {
        self.insert.map_err(|e| (0, e.message()))?;
        let mut params = vec![];
        let mut columns = vec![];
        let mut placeholders = vec![];
        let mut checks = String::new();
        let mut lines = vec![];
        let mut i = 0;
        for f in self.writable_inputs() {
            let name = quote(&f.name);
            if !f.supported() {
                if !f.nullable && !f.has_default {
                    return Err((0, "Unsupported required column."));
                }
                lines.push(format!("{name} = DEFAULT"));
                continue;
            }
            let value = &values.get(i).ok_or((0, STALE))?.value;
            let index = i;
            i += 1;
            let text = match value {
                Input::Default if f.has_default || f.nullable => {
                    lines.push(format!("{name} = DEFAULT"));
                    continue;
                }
                Input::Default => return Err((index, "Enter a value for this required column.")),
                Input::Null => None,
                Input::Text(s) if s.len() > 8192 || s.chars().any(char::is_control) => {
                    return Err((index, "Enter a single line of up to 8192 bytes."));
                }
                Input::Text(s) => Some(s.as_str()),
            };
            params.push(f.bind(text).map_err(|e| (index, e.message()))?);
            let param = format!("@P{}", params.len());
            let shown = text.map_or("NULL".to_owned(), |s| format!("{s:?}"));
            lines.push(format!("{name} = {shown} ({param})"));
            columns.push(name);
            placeholders.push(
                f.assignment(params.len(), &mut checks)
                    .map_err(|e| (index, e.message()))?,
            );
        }
        if values.len() != i {
            return Err((0, STALE));
        }
        let statement = if params.is_empty() {
            format!(
                "INSERT INTO {}\nOUTPUT 1 AS changed\nDEFAULT VALUES;",
                self.name
            )
        } else {
            format!(
                "{checks}INSERT INTO {} ({})\nOUTPUT 1 AS changed\nVALUES ({});",
                self.name,
                columns.join(", "),
                placeholders.join(", ")
            )
        };
        let review = format!("{}\n{}\n\n{statement}", self.name, lines.join("\n"));
        Ok(RowPlan(Plan {
            table: self.clone(),
            operation: Operation::Insert,
            review,
            statement,
            key: String::new(),
            key_count: 0,
            params,
        }))
    }

    pub fn delete_row(self: &Arc<Self>, row: &Row) -> Result<RowPlan> {
        self.delete?;
        let Predicate {
            key,
            key_count,
            keys,
            params,
            conditions,
            guard,
        } = self.predicate(row, vec![])?;
        let statement = format!(
            "DELETE FROM {}\nOUTPUT 1 AS changed\nWHERE {};",
            self.name,
            conditions.join(" AND ")
        );
        let mut review = format!("{}\nKey   {}\nCheck {guard}\n", self.name, keys.join(", "));
        for (field, value) in self.fields.iter().zip(row) {
            let shown = if *value == Value::Null {
                "NULL".to_owned()
            } else {
                format!("{:?}", value.raw())
            };
            review.push_str(&format!("\n{} = {shown}", quote(&field.name)));
        }
        review.push_str(&format!("\n\n{statement}"));
        Ok(RowPlan(Plan {
            table: self.clone(),
            operation: Operation::Delete,
            review,
            statement,
            key,
            key_count,
            params,
        }))
    }
}
