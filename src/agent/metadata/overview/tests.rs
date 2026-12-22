use super::super::IndexKey;
use super::*;
use mssql_rs::{
    ColumnValues::{BigInt, Int, Null, String as Sql},
    Row,
};
use mssql_tds::datatypes::sql_string::SqlString;

fn fixture(names: &[&str], visible: bool) -> (Snapshot, [Vec<Row>; 3]) {
    let mut snapshot = Snapshot::default();
    let mut stats = vec![];
    let text = |s: &str| Sql(SqlString::from_utf8_string(s.into()));
    for (i, name) in names.iter().enumerate() {
        let id = i as i32;
        snapshot.details.object_ids.push(id);
        snapshot.catalog.objects.push(Object {
            kind: Kind::Table,
            schema: "dbo".into(),
            name: (*name).into(),
            columns: vec![("Id".into(), "int".into())],
        });
        stats.push(Row::from_tds(
            &[],
            vec![Int(id), text("dbo"), text(name), BigInt(0), Int(0), Int(0)],
        ));
    }
    let summary = Row::from_tds(
        &[],
        vec![
            BigInt(names.len() as i64),
            BigInt(0),
            BigInt(0),
            BigInt(0),
            BigInt(0),
            Int(visible.into()),
        ],
    );
    (snapshot, [vec![summary], stats, vec![]])
}

#[test]
fn empty_and_restricted_catalogs_have_distinct_coverage() {
    for visible in [true, false] {
        let (snapshot, sets) = fixture(&[], visible);
        let output = decode(&snapshot, &sets, 16384).unwrap();
        assert_eq!(output.partial, !visible);
        assert_eq!(
            output.data["counts"],
            json!({"tables":0,"views":0,"indexes":0,"procedures":0,"functions":0})
        );
        assert_eq!(
            output.data["rankings"]["estimated_rows"],
            json!({"total":0,"items":[]})
        );
    }
}

#[test]
fn missing_metadata_never_turns_into_zero_rows_or_a_missing_key() {
    let (snapshot, mut sets) = fixture(&["Empty", "Unknown"], false);
    let text = |s: &str| Sql(SqlString::from_utf8_string(s.into()));
    sets[1][1] = Row::from_tds(
        &[],
        vec![Int(1), text("dbo"), text("Unknown"), Null, Null, Int(0)],
    );
    let out = decode(&snapshot, &sets, 16384).unwrap();
    assert!(out.partial);
    assert_eq!(out.data["counts"]["tables"], 2);
    assert!(out.data["counts"]["indexes"].is_null());
    assert_eq!(
        out.data["rankings"]["estimated_rows"],
        json!({"total":1,"items":[{"qualified_name":"[dbo].[Empty]","estimated_rows":0}]})
    );
    assert_eq!(
        out.data["review_candidates"]["no_visible_primary_key"]["total"],
        1
    );
}

#[test]
fn stable_ties_and_budget_keep_full_totals_and_whole_items() {
    let (snapshot, sets) = fixture(&["Ö", "B", "A", "E", "C", "D"], true);
    let out = decode(&snapshot, &sets, 16384).unwrap();
    let columns = &out.data["rankings"]["columns"];
    assert!(out.partial);
    assert_eq!(columns["total"], 6);
    assert_eq!(columns["items"].as_array().unwrap().len(), 5);
    assert_eq!(columns["items"][0]["qualified_name"], "[dbo].[A]");
    assert_eq!(columns["items"][4]["qualified_name"], "[dbo].[E]");

    let (snapshot, sets) = fixture(&["Fågel\"]."], true);
    let render = |n| decode(&snapshot, &sets, n).unwrap();
    let full = render(16384);
    let size = full.data.to_string().len();
    assert!(!render(size).partial);
    assert_eq!(render(size).data, full.data);
    for n in [2, 128, 512, 800, size - 1] {
        let out = render(n);
        assert!(out.partial);
        assert!(out.data.to_string().len() <= n);
        if n >= 128 {
            assert_eq!(out.data["counts"], full.data["counts"]);
        }
    }
}

fn index(keys: &[&str], included: &[&str]) -> Index {
    Index {
        kind: "NONCLUSTERED".into(),
        keys: keys
            .iter()
            .map(|name| IndexKey {
                name: (*name).into(),
                descending: false,
            })
            .collect(),
        included: included.iter().map(|s| (*s).into()).collect(),
        ..Index::default()
    }
}

#[test]
fn foreign_keys_need_all_leading_columns_and_overlap_requires_coverage() {
    let fk = ["Tenant", "Id"];
    let short = index(&["Tenant"], &["Id"]);
    assert!(!short.leads_with(&fk));
    assert!(!index(&["Tenant", "Other", "Id"], &[]).leads_with(&fk));
    assert!(!index(&["Tenant", "Other"], &[]).covers(&short));
    let mut long = index(&["Tenant", "Id", "Other"], &[]);
    assert!(long.leads_with(&fk) && long.covers(&short));
    long.keys[0].descending = true;
    assert!(!long.covers(&short));
    long.unique = true;
    assert!(long.leads_with(&fk) && !long.comparable());
    long.unique = false;
    long.disabled = true;
    assert!(!long.leads_with(&fk) && !long.comparable());
    long.disabled = false;
    long.filtered = true;
    assert!(!long.leads_with(&fk) && !long.comparable());
    assert!(index(&["Id", "Tenant"], &[]).leads_with(&fk));
}

#[test]
fn incomplete_index_metadata_cannot_create_a_missing_index_finding() {
    use crate::db::schema::Relation;

    let (mut snapshot, mut sets) = fixture(&["Nodes"], true);
    snapshot.catalog.relations.push(Relation {
        parent: 0,
        referenced: 0,
        protected: false,
        columns: vec![("Id".into(), "Id".into())],
    });
    snapshot.details.constraints.push("FK_Self".into());
    let full = decode(&snapshot, &sets, 16384).unwrap();
    let key = "foreign_keys_without_leading_index";
    assert_eq!(full.data["review_candidates"][key]["total"], 1);
    for metric in ["incoming_foreign_keys", "outgoing_foreign_keys"] {
        assert_eq!(full.data["rankings"][metric]["items"][0][metric], 1);
    }
    // One expected index, with no visible definition.
    let text = |s: &str| Sql(SqlString::from_utf8_string(s.into()));
    sets[1][0] = Row::from_tds(
        &[],
        vec![
            Int(0),
            text("dbo"),
            text("Nodes"),
            BigInt(1),
            Int(0),
            Int(1),
        ],
    );
    let partial = decode(&snapshot, &sets, 16384).unwrap();
    assert!(partial.partial);
    assert_eq!(partial.data["review_candidates"][key]["total"], 0);
}
