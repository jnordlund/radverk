//! Quick Query declarations are comments. Only typed RPC values cross the wire.
use crate::storage::Result;
use mssql_rs::ToSql;
use mssql_tds::message::parameters::rpc_parameters::{RpcParameter, StatusFlags};

pub struct Field {
    pub name: String,
    pub kind: &'static str,
    pub value: String,
    pub required: bool,
}
pub struct Parameter {
    name: String,
    value: Value,
}
enum Value {
    Int(i32),
    Big(i64),
    Bit(bool),
    Text(String),
}

pub fn declarations(sql: &str) -> Result<Vec<Field>> {
    let mut fields = Vec::<Field>::new();
    for line in sql.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let Some(comment) = line.trim_start().strip_prefix("--") else {
            break;
        };
        let mut words = comment.trim().splitn(2, char::is_whitespace);
        if !words.next().unwrap_or("").eq_ignore_ascii_case("@param") {
            continue;
        }
        let spec = words.next().unwrap_or("");
        let (head, default) = spec
            .split_once('=')
            .map_or((spec, None), |(h, v)| (h, Some(v.trim())));
        let mut tokens = head.split_whitespace();
        let name = tokens.next().unwrap_or("").trim_start_matches('@');
        if fields.len() >= 32
            || name.len() > 64
            || !name.starts_with(|c: char| c.is_ascii_alphabetic())
            || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
            || fields.iter().any(|f| f.name.eq_ignore_ascii_case(name))
        {
            return Err("Use up to 32 unique parameter names, starting with a letter.".into());
        }
        let kind =
            match tokens.next().unwrap_or("").to_ascii_lowercase().as_str() {
                "int" => "int",
                "bigint" => "bigint",
                "bit" => "bit",
                "nvarchar" => "nvarchar",
                _ => return Err(
                    "Use -- @param Name int, bigint, bit or nvarchar with an optional = default."
                        .into(),
                ),
            };
        if tokens.next().is_some()
            || default.is_some_and(|s| s.chars().any(char::is_control) || s.len() > 4096)
        {
            return Err("Invalid Quick Query parameter declaration.".into());
        }
        fields.push(Field {
            name: name.into(),
            kind,
            value: default.unwrap_or("").into(),
            required: default.is_none(),
        });
    }
    if !fields.is_empty() && super::batches::split(sql, 1).len() != 1 {
        return Err("Use one batch for a parameterized Quick Query.".into());
    }
    Ok(fields)
}

impl Field {
    pub fn bind(&self) -> Result<Parameter> {
        if self.value.is_empty() && self.required {
            return Err("A required parameter is empty.".into());
        }
        let value = match self.kind {
            "int" => Value::Int(self.value.parse().map_err(|_| "Enter a valid int.")?),
            "bigint" => Value::Big(self.value.parse().map_err(|_| "Enter a valid bigint.")?),
            "bit" => Value::Bit(match self.value.as_str() {
                "1" | "true" => true,
                "0" | "false" => false,
                _ => return Err("Enter 0 or 1 for bit.".into()),
            }),
            "nvarchar" if self.value.len() <= 4096 && !self.value.chars().any(char::is_control) => {
                Value::Text(self.value.clone())
            }
            _ => return Err("Enter up to 4096 bytes of text on one line.".into()),
        };
        Ok(Parameter {
            name: format!("@{}", self.name),
            value,
        })
    }
}
impl Parameter {
    pub(super) fn rpc(&self) -> RpcParameter {
        let value = match &self.value {
            Value::Int(n) => n.to_sql(),
            Value::Big(n) => n.to_sql(),
            Value::Bit(n) => n.to_sql(),
            Value::Text(s) => s.to_sql(),
        }
        .expect("primitive SQL types have infallible encodings");
        RpcParameter::new(Some(self.name.clone()), StatusFlags::NONE, value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_valid_header_in_one_batch_declares_parameters() {
        for sql in [
            "-- @param A int\n-- @param a int\nSELECT @A",
            "-- @param x int\nSELECT @x\nGO\nSELECT 2",
            "-- @param Name unknown\nSELECT @Name",
            "-- @param 1id bit\nSELECT 1",
        ] {
            assert!(declarations(sql).is_err());
        }
        let literal = "SELECT N'line one\n-- @param Fake int\nline three';";
        assert!(declarations(literal).unwrap().is_empty());
        for (kind, bad) in [
            ("bit", "2"),
            ("bigint", "99999999999999999999"),
            ("int", "1; SELECT 5"),
        ] {
            let sql = format!("-- @param Id {kind} = {bad}\nSELECT @Id");
            assert!(declarations(&sql).unwrap()[0].bind().is_err());
        }
    }
}
