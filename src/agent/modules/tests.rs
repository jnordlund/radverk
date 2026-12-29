use super::*;
use mssql_rs::ColumnValues::{self, Null, String as Sql};
use mssql_tds::datatypes::sql_string::SqlString;

fn sql(value: &str) -> ColumnValues {
    Sql(SqlString::from_utf8_string(value.into()))
}

fn module(name: &str, kind: &str, extra: &str) -> Row {
    Row::from_tds(&[], vec![sql("bill"), sql(name), sql(kind), sql(extra)])
}

fn link(name: &str, kind: &str, direction: &str, resolution: &str) -> Row {
    Row::from_tds(
        &[],
        vec![
            sql("bill"),
            sql(name),
            sql(kind),
            sql(direction),
            Null,
            sql(resolution),
        ],
    )
}

fn unavailable() -> Row {
    Row::from_tds(&[], vec![Null, Null, Null, Null])
}

fn procedure() -> Value {
    object(&module("Set]Status", "P", "")).unwrap().unwrap()
}

#[test]
fn estimates_preserve_large_and_unavailable_counts() {
    let rows = |value| estimate(&Row::from_tds(&[], vec![value]));
    assert_eq!(
        rows(ColumnValues::BigInt(4_000_000_000)),
        json!({"estimate":true, "rows":4_000_000_000_i64})
    );
    assert_eq!(rows(Null), json!({"estimate":true, "rows":null}));
}

#[test]
fn unavailable_source_is_distinct_from_an_empty_definition() {
    let output = definition(procedure(), None, 4096);
    assert!(output.partial);
    assert_eq!(
        output.data,
        json!({
            "qualified_name":"[bill].[Set]]Status]", "kind":"procedure",
            "available":false, "definition":null, "truncated":false
        })
    );
    let output = definition(procedure(), Some(""), 4096);
    assert!(!output.partial);
    assert_eq!(output.data["definition"], "");
}

#[test]
fn source_prefix_fits_compact_json_even_with_escapes_and_supplementary_characters() {
    let source = "SELECT N'å🦀\"\\'\r\n\t\u{8}\u{c}\0\u{1f}";
    let exact = definition(procedure(), Some(source), 4096)
        .data
        .to_string()
        .len();
    for budget in 2..=exact {
        let out = definition(procedure(), Some(source), budget);
        assert!(out.data.to_string().len() <= budget);
        assert_eq!(out.partial, budget < exact);
        if out.data != json!({}) {
            assert_eq!(out.data["truncated"], out.partial);
            let prefix = out.data["definition"].as_str().unwrap();
            assert!(source.starts_with(prefix));
            assert_eq!(prefix == source, !out.partial);
        }
    }
}

#[test]
fn search_excludes_unavailable_sources_and_requires_explicit_snippets() {
    let rows = [unavailable(), module("OnPaid", "TR", "UPDATE [Invoice]")];
    let out = search(&rows, false, 4096).unwrap();
    assert!(out.partial);
    assert_eq!(
        out.data,
        json!({
            "unavailable_definitions":true,
            "truncated":false,
            "matches":[{"qualified_name":"[bill].[OnPaid]", "kind":"trigger"}]
        })
    );
    let out = search(&rows[1..], true, 4096).unwrap();
    assert!(!out.partial);
    assert_eq!(out.data["matches"][0]["snippet"], "UPDATE [Invoice]");
    assert_eq!(search(&[], false, 4096).unwrap().data["matches"], json!([]));
}

#[test]
fn records_are_atomic_with_byte_and_count_limits() {
    let rows = [module("A", "V", "🦀"), module("B", "FN", "\"abc\"")];
    let full = search(&rows, true, 4096).unwrap();
    let exact = full.data.to_string().len();
    let out = search(&rows, true, exact - 1).unwrap();
    assert!(out.partial);
    assert_eq!(out.data["truncated"], true);
    assert_eq!(out.data["matches"], json!([full.data["matches"][0]]));
    assert_eq!(search(&rows, true, exact).unwrap().data, full.data);
    assert_eq!(search(&rows, true, 2).unwrap().data, json!({}));
    let many = vec![module("A", "V", ""); MAX_RECORDS + 1];
    let out = search(&many, false, 1_048_576).unwrap();
    assert!(out.partial);
    assert_eq!(out.data["matches"].as_array().unwrap().len(), MAX_RECORDS);
}

#[test]
fn dependencies_distinguish_incomplete_links_from_missing_permissions() {
    let rows = [
        link("Invoice", "U", "outbound", "confirmed"),
        link("Reconcile", "P", "inbound", "confirmed"),
        link("Set]Status", "P", "self", "confirmed"),
        link("OldReport", "P", "inbound", "possible"),
    ];
    let out = dependencies(procedure(), &rows, 4096).unwrap();
    assert!(out.partial);
    assert_eq!(out.data["complete"], false);
    assert_eq!(out.data["truncated"], false);
    assert_eq!(out.data["available"], true);
    assert!(
        out.data["limitations"]
            .as_str()
            .unwrap()
            .contains("Dynamic SQL")
    );
    assert_eq!(
        out.data["links"],
        json!([
            {"qualified_name":"[bill].[Invoice]", "kind":"table", "direction":"outbound", "resolution":"confirmed"},
            {"qualified_name":"[bill].[Reconcile]", "kind":"procedure", "direction":"inbound", "resolution":"confirmed"},
            {"qualified_name":"[bill].[Set]]Status]", "kind":"procedure", "direction":"self", "resolution":"confirmed"},
            {"qualified_name":"[bill].[OldReport]", "kind":"procedure", "direction":"inbound", "resolution":"possible"}
        ])
    );
    let out = dependencies(procedure(), &[unavailable()], 4096).unwrap();
    assert!(out.partial);
    assert_eq!(out.data["available"], false);
    assert_eq!(out.data["links"], json!([]));
    let empty = dependencies(procedure(), &[], 4096).unwrap();
    assert_eq!(empty.data["available"], true);
    assert_eq!(empty.data["links"], json!([]));
}

#[test]
fn names_with_control_characters_are_omitted_without_failing_the_list() {
    let rows = [
        module("sensitive\tname", "P", "sensitive source"),
        link("OnPaid", "TR", "outbound", "confirmed"),
    ];
    let out = search(&rows, true, 4096).unwrap();
    assert!(out.partial);
    assert_eq!(out.data["matches"].as_array().unwrap().len(), 1);
    assert_eq!(out.data["matches"][0]["qualified_name"], "[bill].[OnPaid]");
    assert!(!out.data.to_string().contains("sensitive"));
    let out = dependencies(procedure(), &rows, 4096).unwrap();
    assert_eq!(out.data["links"].as_array().unwrap().len(), 1);
    assert!(!out.data.to_string().contains("sensitive"));
}

#[test]
fn invalid_metadata_errors_omit_names_and_text() {
    let rows = [
        module("OnPaid", "TR", ""),
        Row::from_tds(
            &[],
            vec![sql("bill"), Null, sql("P"), sql("sensitive source")],
        ),
    ];
    let err = search(&rows, true, 4096).unwrap_err();
    assert_eq!(err.code, "server_error");
    assert!(!err.message.contains("sensitive"));
}
