//! Keep complete per-object results in request order. The budget counts the
//! encoded data array, including delimiters, escaping and UTF-8 bytes.
use super::{Client, Error, Output, Reads, Result, Snapshot, Value, description, json};

pub const DEFAULT_BATCH_BUDGET: usize = 16_384;
pub const FIELDS: [&str; 4] = ["columns", "indexes", "foreign_keys", "row_count"];

pub(super) async fn lookup(
    client: &mut Client,
    snapshot: &Snapshot,
    names: &[String],
    fields: &[String],
    budget: usize,
    reads: &mut Reads,
) -> Result<Output> {
    validate(names, fields, budget)?;
    let mut batch = Batch {
        results: vec![],
        remaining: budget - 2,
        partial: snapshot.details.partial,
    };
    for name in names {
        let item = description(client, snapshot, name, fields, reads, &mut batch.partial).await;
        if !batch.push(name, item) {
            break;
        }
    }
    Ok(Output {
        data: Value::Array(batch.results),
        partial: batch.partial,
    })
}

pub fn validate(names: &[String], fields: &[String], budget: usize) -> Result<()> {
    if !(1..=16).contains(&names.len())
        || !(2..=65536).contains(&budget)
        || fields.len() > FIELDS.len()
        || fields
            .iter()
            .enumerate()
            .any(|(i, f)| !FIELDS.contains(&f.as_str()) || fields[..i].contains(f))
    {
        return Err(Error::new(
            "invalid_input",
            "Use 1–16 names, distinct description fields and a 2–65536 byte budget.",
        ));
    }
    Ok(())
}

struct Batch {
    results: Vec<Value>,
    remaining: usize,
    partial: bool,
}

impl Batch {
    fn push(&mut self, name: &str, item: Result<Value>) -> bool {
        let record = match item {
            Ok(data) => json!({"name": name, "data": data}),
            Err(error) => {
                self.partial = true;
                json!({"name": name, "error": error})
            }
        };
        if self.append(record) {
            return true;
        }
        self.partial = true;
        self.append(json!({"name":name, "error":Error::new("budget_exceeded", "Object exceeds remaining budget.")}))
    }

    fn append(&mut self, item: Value) -> bool {
        let size = item.to_string().len() + usize::from(!self.results.is_empty());
        let Some(left) = self.remaining.checked_sub(size) else {
            return false;
        };
        self.remaining = left;
        self.results.push(item);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_names_fields_and_budget() {
        let names = vec!["a".into(); 17];
        assert!(validate(&names[1..], &[], 65536).is_ok());
        assert!(validate(&names, &[], 2000).is_err());
        assert!(validate(&[], &[], 2000).is_err());
        for fields in [vec!["sql".into()], vec!["indexes".into(); 2]] {
            assert!(validate(&names[1..], &fields, 2000).is_err());
        }
        for budget in [1, 65537] {
            assert!(validate(&names[1..], &[], budget).is_err());
        }
    }

    #[test]
    fn exact_byte_boundary_keeps_order_escaping_and_per_object_errors() {
        let error = Error::new("ambiguous", "Specify schema.");
        let name = "fågel\"";
        let expected = json!([{"name": name,"error":error},{"name":"b","data":{"columns":[]}}]);
        let budget = expected.to_string().len();
        let mut batch = Batch {
            results: vec![],
            remaining: budget - 2,
            partial: false,
        };
        assert!(batch.push(name, Err(error)));
        assert!(batch.partial);
        assert!(batch.push("b", Ok(json!({"columns":[]}))));
        assert_eq!(batch.remaining, 0);
        assert!(!batch.push("c", Ok(json!({}))));
        assert_eq!(Value::Array(batch.results), expected);
    }

    #[test]
    fn oversized_object_does_not_hide_later_short_results() {
        let mut batch = Batch {
            results: vec![],
            remaining: 198,
            partial: false,
        };
        assert!(batch.push("big", Ok(json!("x".repeat(300)))));
        assert!(batch.push("small", Ok(json!({}))));
        assert_eq!(batch.results[0]["error"]["code"], "budget_exceeded");
        assert!(batch.partial);
        assert_eq!(batch.results[1]["name"], "small");
        assert!(Value::Array(batch.results).to_string().len() <= 200);
    }
}
