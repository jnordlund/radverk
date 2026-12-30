//! A reviewed call owns its SQL and typed RPC arguments. Compare the same
//! catalog projection on the execution connection before invoking the procedure.
use super::{Client, Object, parameters::Parameter, quote};
use crate::storage::Result;
use chrono::{NaiveDate, NaiveTime, Timelike};
use mssql_rs::ToSql;
use mssql_tds::datatypes::{column_values::SqlMoney, decoder::DecimalParts, sqltypes::SqlType};
use serde::{Deserialize, Serialize};
use std::fmt::Write;

const CATALOG: &str = include_str!("procedure.sql");
const MISSING: &str = "Procedure unavailable. Check permissions and refresh Objects.";
const UNSUPPORTED: &str = "Cannot bind this type. Choose DEFAULT if defined or F8 for EXEC.";
pub const MAX_INPUT: usize = 4096;

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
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
    pub legacy_stamp: String,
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
    // 0.9.4 files have only positional values and the original metadata hash.
    // Reconstruct that exact hash before using their positions.
    let sql = format!(
        "DECLARE @rv_name nvarchar(517)=@P1, @meta nvarchar(max);
         SET @meta=({CATALOG});
         SELECT @meta, CONVERT(varchar(64),HASHBYTES('SHA2_256',@meta),2),
                CONVERT(varchar(64),HASHBYTES('SHA2_256',JSON_MODIFY(@meta,'$.body',NULL)),2);"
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
        legacy_stamp: row.get::<&str, _>(2).ok_or(MISSING)?.to_owned(),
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
                    | "time"
                    | "datetime"
                    | "datetime2"
                    | "money"
                    | "float"
                    | "real"
                    | "decimal"
                    | "numeric"
                    | "nvarchar"
                    | "nchar"
                    | "varchar"
                    | "char"
                    | "uniqueidentifier"
            )
    }
    pub fn validate(&self, input: &Input) -> Result<()> {
        self.checked_value(input).map(drop)
    }

    fn checked_value(&self, input: &Input) -> Result<Option<SqlType>> {
        match input {
            _ if self.output && !self.supported() => {
                Err("Cannot bind this OUTPUT type. Use F8 for an editable EXEC.".into())
            }
            Input::Default if !self.output => Ok(None),
            Input::Default => Err("DEFAULT cannot collect OUTPUT. Use NULL, a value or F8.".into()),
            _ if !self.supported() => Err(UNSUPPORTED.into()),
            Input::Missing => Err("Enter a value or choose Empty, NULL or DEFAULT.".into()),
            Input::Null => Ok(None),
            Input::Value(s) => self.bind(s).map(Some),
        }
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
            "date" => date(s)?.to_sql(),
            "time" => time(s, self.scale)?.to_sql(),
            "datetime" | "datetime2" => {
                let (day, clock) = s
                    .split_once(['T', ' '])
                    .ok_or("Use YYYY-MM-DD HH:MM:SS[.fraction].")?;
                let day = date(day)?;
                let legacy = self.kind == "datetime";
                let clock = time(clock, if legacy { 3 } else { self.scale })?;
                if legacy {
                    if day < NaiveDate::from_ymd_opt(1753, 1, 1).unwrap() {
                        return Err("Use a date from 1753-01-01 to 9999-12-31.".into());
                    }
                    if !matches!((clock.nanosecond() / 1_000_000) % 10, 0 | 3 | 7) {
                        return Err("Use datetime milliseconds ending in 0, 3 or 7.".into());
                    }
                }
                day.and_time(clock).to_sql()
            }
            "money" => {
                let invalid = "Use a money amount in range with up to 4 decimal places.";
                let (whole, fraction) = s.split_once('.').unwrap_or((s, ""));
                let digits = whole.strip_prefix(['+', '-']).unwrap_or(whole);
                if digits.is_empty()
                    || fraction.len() > 4
                    || !digits
                        .bytes()
                        .chain(fraction.bytes())
                        .all(|b| b.is_ascii_digit())
                {
                    return Err(invalid.into());
                }
                // Parse the signed, scaled integer directly, including i64::MIN.
                let scaled = format!("{whole}{fraction:0<4}")
                    .parse::<i64>()
                    .map_err(|_| invalid)?;
                return Ok(SqlType::Money(Some(SqlMoney {
                    msb_part: (scaled >> 32) as i32,
                    lsb_part: scaled as i32,
                })));
            }
            "float" | "real" => {
                let invalid = "Use a finite number in range, e.g. -1.25e3.";
                let zero = !s
                    .split(['e', 'E'])
                    .next()
                    .unwrap()
                    .bytes()
                    .any(|b| matches!(b, b'1'..=b'9'));
                if self.kind == "real" || self.precision <= 24 {
                    s.parse::<f32>()
                        .ok()
                        .filter(|v| v.is_normal() || (*v == 0.0 && zero))
                        .ok_or(invalid)?
                        .to_sql()
                } else {
                    s.parse::<f64>()
                        .ok()
                        .filter(|v| v.is_normal() || (*v == 0.0 && zero))
                        .ok_or(invalid)?
                        .to_sql()
                }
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

fn date(s: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(s, "%F")
        .ok()
        .filter(|d| s.len() == 10 && !s.starts_with("0000") && d.to_string() == s)
        .ok_or_else(|| "Use YYYY-MM-DD.".into())
}

fn time(s: &str, scale: u8) -> Result<NaiveTime> {
    let invalid = "Use HH:MM:SS with at most the declared fractional digits.";
    let (clock, fraction) = s.split_once('.').unwrap_or((s, ""));
    if clock.len() != 8
        || fraction.len() > usize::from(scale)
        || s.ends_with('.')
        || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(invalid.into());
    }
    NaiveTime::parse_from_str(s, "%H:%M:%S%.f")
        .ok()
        .filter(|t| t.nanosecond() < 1_000_000_000 && t.format("%H:%M:%S").to_string() == clock)
        .ok_or_else(|| invalid.into())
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
            let bound = a.checked_value(v).map_err(|e| (i, e.message()))?;
            let local = format!("@v{}", i + 1);
            let param = format!("@p{}", i + 1);
            let (expr, shown) = match v {
                Input::Missing => unreachable!(),
                Input::Null => ("NULL".to_string(), "NULL".to_string()),
                Input::Default => ("DEFAULT".to_string(), "DEFAULT".to_string()),
                Input::Value(s) => {
                    params.push(Parameter {
                        name: param.clone(),
                        value: bound.expect("validated input value"),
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
    fn typed_boundaries_reject_rounding_overflow_and_invalid_dates() {
        for (kind, valid, invalid) in [
            ("datetime", "1753-01-01 00:00:00", "1752-12-31 23:59:59"),
            (
                "datetime",
                "9999-12-31T23:59:59.997",
                "9999-12-31T23:59:59.999",
            ),
            (
                "datetime",
                "2024-02-29 12:00:00.007",
                "2024-02-29 12:00:00.001",
            ),
            ("datetime2", "0001-01-01 00:00:00.00", "0000-01-01 00:00:00"),
            (
                "datetime2",
                "9999-12-31 23:59:59.99",
                "2026-01-01 12:00:00.123",
            ),
            ("datetime2", "2024-02-29T23:59:59", "2025-02-29T23:59:59"),
            ("time", "00:00:00", "24:00:00"),
            ("time", "23:59:59.99", "23:59:59.999"),
            ("time", "12:00:00.2", "12:00:60"),
            ("money", "-922337203685477.5808", "-922337203685477.5809"),
            ("money", "922337203685477.5807", "922337203685477.5808"),
            ("money", "+12.5", "12.00001"),
            ("float", "1.7976931348623157e308", "1e309"),
            ("float", "-2.2250738585072014e-308", "1e-500"),
            ("float", "0e-500", "NaN"),
            ("float", "-1.2e-6", "-inf"),
            ("real", "3.4e38", "3.5e38"),
        ] {
            let mut a = argument(kind);
            if kind == "float" {
                a.precision = 53;
            }
            assert!(a.bind(valid).is_ok(), "{kind} {valid}");
            assert!(a.bind(invalid).is_err(), "{kind} {invalid}");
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
            legacy_stamp: "A".repeat(64),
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
        assert!(sig.prepare(&[Null]).err().unwrap().1.contains("OUTPUT"));
        sig.args[0].output = false;
        assert_eq!(sig.prepare(&[Null]).err().unwrap().1, UNSUPPORTED);
        sig.args[0].kind = "xml".into();
        let call = sig.prepare(&[Default]).unwrap();
        assert!(call.sql.contains("InvoiceSummary] DEFAULT;"));
        assert!(!call.sql.contains("DECLARE @v1"));
        assert_eq!(call.params.len(), 1);
        assert!(sig.prepare(&[Value("<x/>".into())]).is_err());
    }
}
