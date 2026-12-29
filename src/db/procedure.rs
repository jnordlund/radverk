//! A reviewed call owns its SQL and typed RPC arguments. Compare the same
//! catalog projection on the execution connection before invoking the procedure.
use super::{Client, Object, parameters::Parameter, quote};
use crate::storage::Result;
use mssql_rs::ToSql;
use mssql_tds::datatypes::{decoder::DecimalParts, sqltypes::SqlType};
use serde::{Deserialize, Serialize};
use std::fmt::Write;

const CATALOG: &str = include_str!("procedure.sql");
const MISSING: &str = "Procedure unavailable. Check permissions and refresh Objects.";
const UNSUPPORTED: &str = "Unsupported type. Use Script as → EXEC to edit the call.";
pub const MAX_INPUT: usize = 4096;

#[derive(Clone, Deserialize)]
pub struct Argument {
    pub name: String,
    #[serde(default)]
    pub kind: String,
    pub bytes: i16,
    pub precision: u8,
    pub scale: u8,
    pub output: bool,
    pub optional: bool,
    pub builtin: bool,
}
#[derive(Deserialize)]
struct Metadata {
    db: String,
    schema: String,
    name: String,
    // FOR JSON omits the nested property when no parameters exist.
    #[serde(default)]
    args: Vec<Argument>,
}
#[derive(Clone)]
pub struct Signature {
    pub args: Vec<Argument>,
    pub stamp: String,
    pub name: String,
}
#[derive(Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Input {
    #[default]
    Missing,
    Value(String),
    Null,
    Default,
}
pub struct Call {
    pub sql: String,
    pub params: Vec<Parameter>,
    pub bindings: String,
}

pub async fn load(client: &mut Client, object: &Object) -> Result<Signature> {
    let name = object.quoted_name();
    if name.chars().any(char::is_control) {
        return Err(MISSING.into());
    }
    let sql = format!(
        "DECLARE @rv_name nvarchar(517)=@P1, @meta nvarchar(max); SET @meta=({CATALOG}); SELECT @meta, CONVERT(varchar(64),HASHBYTES('SHA2_256',@meta),2);"
    );
    let row = client
        .query(&sql, &[&name])
        .await
        .map_err(|_| "Cannot read procedure metadata.")?
        .into_first_result()
        .pop()
        .ok_or(MISSING)?;
    let meta: Metadata =
        serde_json::from_str(row.get::<&str, _>(0).ok_or("Procedure metadata missing.")?)
            .map_err(|_| "Invalid procedure metadata.")?;
    let stamp = row
        .get::<&str, _>(1)
        .ok_or("Procedure signature unavailable.")?
        .to_owned();
    if meta.schema != object.schema
        || meta.name != object.name
        || meta.db.chars().any(char::is_control)
        || meta
            .args
            .iter()
            .any(|a| a.name.chars().any(char::is_control))
    {
        return Err(MISSING.into());
    }
    Ok(Signature {
        args: meta.args,
        stamp,
        name: format!("{}.{name}", quote(&meta.db)),
    })
}

impl Argument {
    pub fn datatype(&self) -> String {
        match self.kind.as_str() {
            "nvarchar" | "nchar" | "varchar" | "char" => {
                let len = if self.bytes == -1 {
                    "max".into()
                } else {
                    (self.bytes / if self.kind.starts_with('n') { 2 } else { 1 }).to_string()
                };
                format!("{}({len})", self.kind)
            }
            "numeric" | "decimal" => format!("{}({},{})", self.kind, self.precision, self.scale),
            "datetime2" | "time" => format!("{}({})", self.kind, self.scale),
            "" => "unknown".into(),
            _ => self.kind.clone(),
        }
    }
    pub fn supported(&self) -> bool {
        self.builtin
            && matches!(
                self.kind.as_str(),
                "int"
                    | "smallint"
                    | "tinyint"
                    | "bigint"
                    | "bit"
                    | "date"
                    | "decimal"
                    | "numeric"
                    | "nvarchar"
                    | "nchar"
                    | "varchar"
                    | "char"
                    | "uniqueidentifier"
            )
    }
    fn bind(&self, s: &str) -> Result<SqlType> {
        if s.len() > MAX_INPUT || s.chars().any(char::is_control) {
            return Err("Use a single line of up to 4096 bytes.".into());
        }
        let invalid = "Invalid value or outside the SQL type range.";
        let value = match self.kind.as_str() {
            "int" => s.parse::<i32>().map_err(|_| invalid)?.to_sql(),
            "tinyint" => s.parse::<u8>().map_err(|_| invalid)?.to_sql(),
            "smallint" => s.parse::<i16>().map_err(|_| invalid)?.to_sql(),
            "bigint" => s.parse::<i64>().map_err(|_| invalid)?.to_sql(),
            "bit" => match s {
                "0" | "false" => false.to_sql(),
                "1" | "true" => true.to_sql(),
                _ => return Err("Use 0 or 1 for bit.".into()),
            },
            "uniqueidentifier" => s
                .parse::<uuid::Uuid>()
                .map_err(|_| "Enter a UUID.")?
                .to_sql(),
            "date" => {
                let date = chrono::NaiveDate::parse_from_str(s, "%F")
                    .ok()
                    .filter(|d| s.len() == 10 && !s.starts_with("0000") && d.to_string() == s)
                    .ok_or("Use YYYY-MM-DD.")?;
                date.to_sql()
            }
            "numeric" | "decimal" => {
                if !s
                    .bytes()
                    .all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'-' | b'+'))
                {
                    return Err(invalid.into());
                }
                let dp = DecimalParts::from_string(s, self.precision, self.scale)
                    .map_err(|_| "Check decimal precision and scale. Use a decimal point.")?;
                return Ok(SqlType::Numeric(Some(dp)));
            }
            "nvarchar" | "nchar" | "varchar" | "char" => {
                if !self.kind.starts_with('n') && !s.is_ascii() {
                    return Err("Use Script as → EXEC for non-ASCII varchar or char.".into());
                }
                let length =
                    s.encode_utf16().count() * if self.kind.starts_with('n') { 2 } else { 1 };
                if self.bytes >= 0 && length > self.bytes as usize {
                    return Err("Text exceeds the parameter length.".into());
                }
                s.to_sql()
            }
            _ => return Err(UNSUPPORTED.into()),
        };
        value.map_err(|_| invalid.into())
    }
}

impl Signature {
    pub fn prepare(&self, inputs: &[Input]) -> std::result::Result<Call, (usize, &'static str)> {
        if inputs.len() != self.args.len()
            || self.stamp.len() != 64
            || !self.stamp.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err((0, MISSING));
        }
        // sp_executesql also binds the SQL text, declarations and object name.
        if inputs
            .iter()
            .filter(|v| matches!(v, Input::Value(_)))
            .count()
            > 2097
        {
            return Err((0, "Too many bound values. Use Script as → EXEC."));
        }
        let mut params = vec![Parameter {
            name: "@rv_name".into(),
            value: self.name.to_sql().map_err(|_| (0, MISSING))?,
        }];
        let mut bindings = String::new();
        let mut sql = String::new();
        let mut values = vec![];
        let mut results = vec!["@rv_return AS [Return code]".to_string()];
        for (i, (a, v)) in self.args.iter().zip(inputs).enumerate() {
            if !a.supported() {
                return Err((i, UNSUPPORTED));
            }
            let local = format!("@v{}", i + 1);
            let param = format!("@p{}", i + 1);
            let (expr, shown) = match v {
                Input::Missing => {
                    return Err((i, "Enter a value or choose Empty, NULL or DEFAULT."));
                }
                Input::Null => ("NULL".to_string(), "NULL".to_string()),
                Input::Default if a.output => {
                    return Err((
                        i,
                        "DEFAULT cannot collect OUTPUT. Use NULL, a value or Script as.",
                    ));
                }
                Input::Default => ("DEFAULT".to_string(), "DEFAULT".to_string()),
                Input::Value(s) => {
                    params.push(Parameter {
                        name: param.clone(),
                        value: a.bind(s).map_err(|e| (i, e.message()))?,
                    });
                    (param.clone(), format!("{param} = {s:?}"))
                }
            };
            let out = if a.output { " OUTPUT" } else { "" };
            writeln!(bindings, "{} {}{out} · {shown}", a.name, a.datatype()).unwrap();
            if *v == Input::Default {
                values.push(expr);
                continue;
            }
            writeln!(sql, "DECLARE {local} {} = {expr};", a.datatype()).unwrap();
            values.push(format!("{local}{out}"));
            if a.output {
                results.push(format!("{local} AS {}", quote(&a.name)))
            }
        }
        // The metadata and target check is on the same connection and in the
        // same batch as EXEC. A missing object must also fail closed.
        let guard = format!(
            "IF ISNULL(HASHBYTES('SHA2_256',({CATALOG})),0x) <> 0x{}\n    THROW 51041, 'Procedure or database changed. Reopen and review.', 1;\n",
            self.stamp
        );
        let args = values.join(", ");
        let outputs = results.join(", ");
        let separator = if args.is_empty() { "" } else { " " };
        let sql = format!(
            "{sql}DECLARE @rv_return int;\n{guard}EXEC @rv_return = {}{separator}{args};\nSELECT {outputs};",
            self.name
        );
        Ok(Call {
            sql,
            params,
            bindings,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argument(kind: &str) -> Argument {
        Argument {
            name: "@input".into(),
            kind: kind.into(),
            bytes: 4,
            precision: 5,
            scale: 2,
            output: false,
            builtin: true,
            optional: false,
        }
    }

    #[test]
    fn validate_before_binding() {
        for (kind, valid, invalid) in [
            ("nvarchar", "😀", "😀a"),
            ("varchar", "abcd", "Ö"),
            ("tinyint", "255", "256"),
            ("bigint", "-9223372036854775808", "9223372036854775808"),
            ("bit", "1", "2"),
            ("date", "2024-02-29", "2025-02-29"),
            ("decimal", "-999.99", "1000"),
            ("numeric", "0.01", "0.001"),
            ("decimal", "42", "1e9"),
            (
                "uniqueidentifier",
                "e116c5ec-7242-4088-8514-6ea90335d968",
                "xyz",
            ),
        ] {
            let a = argument(kind);
            assert!(a.bind(valid).is_ok(), "{kind}");
            assert!(a.bind(invalid).is_err(), "{kind}");
        }
    }

    #[test]
    fn only_placeholders_enter_the_batch() {
        use Input::*;
        let mut a = argument("nvarchar");
        a.bytes = -1;
        let mut sig = Signature {
            name: "[Shop].[sales].[InvoiceSummary]".into(),
            stamp: "A".repeat(64),
            args: vec![a],
        };
        let text = "Ö'); SELECT 3;--";
        let call = sig.prepare(&[Value(text.into())]).unwrap();
        assert!(!call.sql.contains(text));
        assert!(call.bindings.contains(text));
        assert_eq!(call.params.len(), 2);
        let empty = sig.prepare(&[Value(String::new())]).unwrap();
        assert_eq!(call.sql, empty.sql);
        assert!(sig.prepare(&[Missing]).is_err());
        let null = sig.prepare(&[Null]).unwrap();
        assert!(null.sql.contains("nvarchar(max) = NULL"));
        assert_eq!(null.params.len(), 1);
        assert!(
            sig.prepare(&[Default])
                .unwrap()
                .sql
                .contains("InvoiceSummary] DEFAULT;")
        );
        sig.args[0].output = true;
        assert!(sig.prepare(&[Default]).is_err());
        assert!(sig.prepare(&[Null]).unwrap().sql.contains("@v1 OUTPUT"));
        sig.args[0].builtin = false;
        assert_eq!(sig.prepare(&[Null]).err().unwrap().1, UNSUPPORTED);
    }
}
