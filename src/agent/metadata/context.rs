//! Rank visible catalog objects, then emit complete records within a byte budget.
use super::{
    Catalog, Client, Details, Error, Output, READ_ERROR, Result, Value, json, kind, qualified,
    quote, table,
};
use crate::db::schema::Relation;
use futures_util::TryStreamExt;
use std::collections::{BTreeSet, HashMap, VecDeque};

// Both ends must resolve to objects in this snapshot. No definition text,
// unresolved names, or cross-database references are read.
const DEPENDENCIES: &str = r#"
IF HAS_PERMS_BY_NAME(DB_NAME(), 'DATABASE', 'VIEW DEFINITION')=1
   AND HAS_PERMS_BY_NAME('sys.sql_expression_dependencies', 'OBJECT', 'SELECT')=1
    SELECT DISTINCT d.referencing_id, d.referenced_id
    FROM sys.sql_expression_dependencies d JOIN sys.procedures p ON p.object_id=d.referencing_id
    WHERE d.referenced_class=1 AND d.referenced_id IS NOT NULL AND d.is_ambiguous=0
ELSE
    SELECT CAST(NULL AS int), CAST(NULL AS int);"#;

pub(super) async fn dependencies(
    client: &mut Client,
    details: &Details,
    partial: &mut bool,
) -> Result<Vec<(usize, usize)>> {
    let ids: HashMap<_, _> = details
        .object_ids
        .iter()
        .copied()
        .enumerate()
        .map(|(i, id)| (id, i))
        .collect();
    let mut refs = vec![];
    let mut rows = client.simple_query_compat(DEPENDENCIES).into_row_stream();
    while let Some(row) = rows.try_next().await.map_err(|_| READ_ERROR)? {
        let find = |i: usize| ids.get(&row.get::<i32, _>(i)?).copied();
        if let (Some(proc), Some(target)) = (find(0), find(1)) {
            refs.push((proc, target));
        } else if row.get::<i32, _>(0).is_none() {
            *partial = true;
        }
    }
    refs.sort_unstable();
    Ok(refs)
}

struct Choice {
    id: usize,
    reason: String,
}

fn ranked(
    catalog: &Catalog,
    terms: &BTreeSet<String>,
    dependencies: &[(usize, usize)],
) -> Vec<Choice> {
    let mut hits = vec![];
    let mut direct = vec![false; catalog.objects.len()];
    for (id, obj) in catalog.objects.iter().enumerate() {
        let name = obj.name.to_lowercase();
        let label = obj.label().to_lowercase();
        let fields: Vec<_> = obj.columns.iter().map(|(n, _)| n.to_lowercase()).collect();
        let mut reasons = vec![];
        let mut score = 0;
        for term in terms {
            let (rank, why) = if &name == term || &label == term {
                (8, "exact name")
            } else if fields.contains(term) {
                (4, "exact column")
            } else if label.contains(term) {
                (2, "name")
            } else if fields.iter().any(|f| f.contains(term)) {
                (1, "column")
            } else {
                continue;
            };
            score += rank;
            reasons.push(format!("{why} {term}"));
        }
        if score > 0 {
            direct[id] = true;
            hits.push((
                score,
                Choice {
                    id,
                    reason: reasons.join(", "),
                },
            ));
        }
    }
    // Ties preserve catalog order, independent of hash or dependency order.
    hits.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    let mut choices: Vec<_> = hits.into_iter().map(|(_, choice)| choice).collect();
    let mut selected = direct.clone();
    let mut expand = |id, source: usize, why: &str| {
        if direct[source] && !std::mem::replace(&mut selected[id], true) {
            choices.push(Choice {
                id,
                reason: format!("{why} {}", qualified(&catalog.objects[source])),
            });
        }
    };
    for fk in &catalog.relations {
        expand(fk.parent, fk.referenced, "foreign key to");
        expand(fk.referenced, fk.parent, "referenced by");
    }
    for &(proc, target) in dependencies {
        expand(proc, target, "uses");
    }
    choices
}

// Count shortest paths only up to two, including parallel foreign keys.
// Every predecessor at distance d is processed before a node at d+1.
fn path(
    catalog: &Catalog,
    adjacent: &[Vec<(usize, &Relation)>],
    from: &str,
    to: &str,
) -> Result<Vec<Choice>> {
    let (start, end) = (table(catalog, from)?, table(catalog, to)?);
    if start == end {
        return Err(Error::new("invalid_input", "Specify two different tables."));
    }
    let n = catalog.objects.len();
    let mut previous = vec![start; n];
    let mut distance = vec![usize::MAX; n];
    let mut ambiguous = vec![false; n];
    let mut queue = VecDeque::from([start]);
    distance[start] = 0;
    while let Some(i) = queue.pop_front() {
        if i == end {
            break;
        }
        for &(j, _) in &adjacent[i] {
            if distance[j] == usize::MAX {
                distance[j] = distance[i] + 1;
                previous[j] = i;
                ambiguous[j] = ambiguous[i];
                queue.push_back(j);
            } else if distance[j] == distance[i] + 1 {
                ambiguous[j] = true;
            }
        }
    }
    if distance[end] == usize::MAX {
        return Err(Error::new(
            "not_found",
            "No visible foreign key path between these tables.",
        ));
    }
    if ambiguous[end] {
        return Err(Error::new(
            "ambiguous",
            "Multiple shortest foreign key paths. Inspect relations to choose a route.",
        ));
    }
    let mut choices = vec![];
    let mut id = end;
    loop {
        let reason = if id == start || id == end {
            "endpoint"
        } else {
            "foreign key path"
        };
        choices.push(Choice {
            id,
            reason: reason.into(),
        });
        if id == start {
            break;
        }
        id = previous[id];
    }
    choices.reverse();
    Ok(choices)
}

fn predicate(catalog: &Catalog, fk: &Relation) -> String {
    let child = qualified(&catalog.objects[fk.parent]);
    let parent = qualified(&catalog.objects[fk.referenced]);
    fk.columns
        .iter()
        .map(|(a, b)| format!("{child}.{} = {parent}.{}", quote(a), quote(b)))
        .collect::<Vec<_>>()
        .join(" AND ")
}

fn context_object(
    catalog: &Catalog,
    details: &Details,
    terms: &BTreeSet<String>,
    neighbors: &[(usize, &Relation)],
    id: usize,
    reason: &str,
) -> (Value, String) {
    let obj = &catalog.objects[id];
    let name = qualified(obj);
    let mut columns = vec![];
    let mut labels = vec![];
    for ((column, label), field) in obj.columns.iter().zip(&details.fields[id]) {
        let mut keys = vec![];
        for (set, key) in [
            (field.primary_key, "PK"),
            (field.unique_constraint, "UQ"),
            (field.foreign_key, "FK"),
        ] {
            if set {
                keys.push(key);
            }
        }
        // A foreign key can reference a unique index rather than a PK or UQ
        // constraint. Keep every referenced column even on wide tables.
        if obj.columns.len() > 6 && keys.is_empty() {
            let name = column.to_lowercase();
            let referenced = neighbors
                .iter()
                .any(|(_, fk)| fk.referenced == id && fk.columns.iter().any(|(_, c)| c == column));
            if !referenced && !terms.iter().any(|term| name.contains(term)) {
                continue;
            }
        }
        columns.push(json!({"name":column, "type": field.ty, "keys":keys}));
        labels.push(format!("{} {label}", quote(column)));
    }
    let value =
        json!({"qualified_name":name, "kind":kind(obj), "reason":reason, "columns":columns});
    let line = format!("{} {name} ({reason}) {}", kind(obj), labels.join(", "));

    (value, line)
}

// Count the actual serialized members and separators. Never cut a UTF-8 string,
// JSON token, column list, or multi-column predicate to make a record fit.
#[derive(Default)]
struct Response {
    objects: Vec<Value>,
    joins: Vec<Value>,
    lines: String,
    remaining: usize,
    text: bool,
}

impl Response {
    fn push(&mut self, join: bool, value: Value, line: String) -> bool {
        if self.text {
            let Some(left) = self
                .remaining
                .checked_sub(line.len() + usize::from(!self.lines.is_empty()))
            else {
                return false;
            };
            self.remaining = left;
            if !self.lines.is_empty() {
                self.lines.push('\n');
            }
            self.lines.push_str(&line);
        } else {
            let list = if join {
                &mut self.joins
            } else {
                &mut self.objects
            };
            let Some(left) = self
                .remaining
                .checked_sub(value.to_string().len() + usize::from(!list.is_empty()))
            else {
                return false;
            };
            self.remaining = left;
            list.push(value);
        }
        true
    }

    fn data(self) -> Value {
        if self.text {
            Value::String(self.lines)
        } else {
            json!({"objects": self.objects, "joins": self.joins})
        }
    }
}

pub(super) fn build(
    catalog: &Catalog,
    details: &Details,
    deps: &[(usize, usize)],
    terms: &str,
    between: Option<(&str, &str)>,
    budget: usize,
    text: bool,
) -> Result<Output> {
    if terms.chars().any(char::is_control)
        || budget < 2
        || (between.is_none() && terms.trim().is_empty())
    {
        return Err(Error::new(
            "invalid_input",
            "Specify search terms or two tables and a budget of at least two bytes.",
        ));
    }
    let terms = terms
        .split_whitespace()
        .map(str::to_lowercase)
        .collect::<BTreeSet<_>>();
    let mut adjacent = vec![vec![]; catalog.objects.len()];
    for fk in &catalog.relations {
        if fk.parent != fk.referenced {
            adjacent[fk.parent].push((fk.referenced, fk));
            adjacent[fk.referenced].push((fk.parent, fk));
        }
    }
    let choices = match between {
        Some((a, b)) => path(catalog, &adjacent, a, b)?,
        None => ranked(catalog, &terms, deps),
    };
    let overhead = if text {
        0
    } else {
        Response::default().data().to_string().len()
    };
    let Some(remaining) = budget.checked_sub(overhead) else {
        return Ok(Output {
            data: json!([]),
            partial: !choices.is_empty(),
        });
    };
    let mut response = Response {
        remaining,
        text,
        ..Default::default()
    };
    let mut partial = false;
    let mut shown = vec![false; catalog.objects.len()];
    for Choice { id, reason } in choices {
        let (value, line) = context_object(catalog, details, &terms, &adjacent[id], id, &reason);
        if !response.push(false, value, line) {
            partial = true;
            break;
        }
        shown[id] = true;
        for &(other, fk) in &adjacent[id] {
            if shown[other] {
                let join = predicate(catalog, fk);
                if !response.push(true, json!(join), format!("ON {join}")) {
                    partial = true;
                }
            }
        }
    }
    if partial && between.is_some() {
        response = Response {
            text,
            ..Default::default()
        };
    }
    Ok(Output {
        data: response.data(),
        partial,
    })
}
