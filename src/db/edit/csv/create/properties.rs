use super::*;
use proptest::{collection::vec, prelude::*, sample::select};

/// A number keeps its meaning as text only without a plus sign or padding.
fn plain_number(s: &str) -> bool {
    let digits = s.strip_prefix('-').unwrap_or(s);
    digits.starts_with(|c: char| c.is_ascii_digit())
        && (!digits.starts_with('0') || digits == "0" || digits.starts_with("0."))
}

fn column() -> impl Strategy<Value = Vec<String>> {
    let cell = prop_oneof![
        "-?[0-9]{1,5}",
        "[+-]?[0-9]{1,20}",
        "[+-]?[0-9]{1,6}\\.[0-9]{1,6}",
        "(19|20)[0-9]{2}-[01][0-9]-[0-3][0-9]",
        select(vec![
            "true", "false", "TRUE", "", "NULL", "1e5", "å🦀", "-", "+", "."
        ])
        .prop_map(String::from),
    ];
    // Columns with one kind of value are the ones that get a narrow type.
    prop_oneof![
        vec("-?[0-9]{1,5}", 1..20),
        vec("[+-]?[0-9]{1,12}", 1..6),
        vec("-?[0-9]{1,6}\\.[0-9]{1,6}", 1..20),
        vec("(19|20)[0-9]{2}-(0[1-9]|1[0-2])-[0-3][0-9]", 1..4),
        vec(cell, 1..6),
    ]
}

proptest! {
    /// #164: proposing a type must never change what the file says.
    #[test]
    fn a_proposed_type_preserves_every_sampled_value(values in column()) {
        let rows: Vec<RowData> = values.iter().map(|v| vec![Some(v.clone())]).collect();
        let datatype = infer(&rows, 0, false);
        let kind = Kind::parse(&datatype).unwrap();
        for s in &values {
            prop_assert!(kind.check(Some(s), false).is_ok(), "{} as {}", s, datatype);
            match kind {
                Kind::Int | Kind::Big => prop_assert!(plain_number(s), "{} as {}", s, datatype),
                Kind::Decimal(p, scale) => {
                    let (whole, fraction) = s.split_once('.').unwrap_or((s, ""));
                    let whole = whole.trim_start_matches('-').trim_start_matches('0');
                    prop_assert!(plain_number(s), "{} as {}", s, datatype);
                    prop_assert!(fraction.len() <= scale && whole.len() <= p - scale, "{} as {}", s, datatype);
                }
                Kind::Bit => prop_assert!(matches!(s.as_str(), "true" | "false")),
                Kind::Date => {
                    let date: chrono::NaiveDate = s.parse().unwrap();
                    prop_assert_eq!(date.format("%Y-%m-%d").to_string(), s.as_str());
                }
                Kind::Text(width) => prop_assert!(s.encode_utf16().count() <= width),
            }
        }
    }
}
