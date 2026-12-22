use super::*;
use crate::db::schema::{Field, Relation};
use std::time::Instant;

fn billing() -> (Catalog, Details) {
    use Kind::*;
    let mut details = Details::default();
    let mut catalog = Catalog::default();
    for (name, kind, cols) in [
        ("Customer", Table, "Tenant* Id* ParentId+"),
        ("Invoice", Table, "Id* Tenant+ CustomerId+"),
        ("Payment", Table, "Id* InvoiceId+"),
        ("Adjustment", Table, "Id* CustomerId+"),
        ("Audit", Table, "Id*"),
        ("Reconcile", Procedure, "@date"),
    ] {
        let mut obj = Object {
            schema: "bill".into(),
            name: name.into(),
            kind,
            columns: vec![],
        };
        let mut fields = vec![];
        for col in cols.split_whitespace() {
            let field = Field {
                ty: Some("int".into()),
                primary_key: col.ends_with('*'),
                foreign_key: col.ends_with('+'),
                nullable: (kind == Table).then_some(false),
                ..Default::default()
            };
            obj.columns
                .push((col.trim_end_matches(['*', '+']).into(), field.label()));
            fields.push(field);
        }
        details.fields.push(fields);
        catalog.objects.push(obj);
    }
    for (name, parent, referenced, fields) in [
        ("FK_Invoice", 1, 0, "Tenant:Tenant CustomerId:Id"),
        ("FK_Parent", 0, 0, "ParentId:Id"),
        ("FK_Payment", 2, 1, "InvoiceId:Id"),
        ("FK_Adjust", 3, 0, "CustomerId:Id"),
    ] {
        details.constraints.push(name.into());
        catalog.relations.push(Relation {
            parent,
            referenced,
            protected: false,
            columns: fields
                .split_whitespace()
                .map(|p| {
                    let (a, b) = p.split_once(':').unwrap();
                    (a.into(), b.into())
                })
                .collect(),
        });
    }
    (catalog, details)
}

#[test]
fn discovery_reuses_exact_first_search_and_quotes_names() {
    let (mut c, mut d) = billing();
    let mut duplicate = c.objects[0].clone();
    duplicate.schema = "à.]x".into();
    duplicate.kind = Kind::View;
    duplicate.columns.clear();
    c.objects.push(duplicate);
    d.fields.push(vec![]);
    let found = search(&c, &d, "cusTOMER", None).unwrap().data;
    let size = json!([found[0]]).to_string().len();
    let first = search(&c, &d, "customer", Some(size)).unwrap();
    assert!(first.partial);
    assert_eq!(first.data, json!([found[0]]));
    assert_eq!(search(&c, &d, "customer", Some(2)).unwrap().data, json!([]));
    assert_eq!(found[0]["qualified_name"], "[bill].[Customer]");
    assert_eq!(found[1]["kind"], "view");
    assert_eq!(found[1]["qualified_name"], "[à.]]x].[Customer]");
    assert_eq!(found[2]["column"]["name"], "CustomerId");
    assert_eq!(found[2]["column"]["type"], "int");
    assert_eq!(found[2]["column"]["nullable"], false);
    assert_eq!(found[2]["column"]["foreign_key"], true);
    assert_eq!(resolve(&c, "Customer").unwrap_err().code, "ambiguous");
    assert_eq!(resolve(&c, "[à.]]x].[Customer]").unwrap(), 6);
    assert_eq!(
        search(&c, &d, "\"à.]x\".\"Customer\"", None).unwrap().data,
        json!([found[1]])
    );
    assert_eq!(search(&c, &d, "missing", None).unwrap().data, json!([]));
    assert_eq!(resolve(&c, "notVisible").unwrap_err().code, "not_found");
    for input in ["", "dbo..foo", "a.b.c", "[bad", "[dbo].[]", "[a]b"] {
        assert_eq!(resolve(&c, input).unwrap_err().code, "invalid_input");
    }
}

#[test]
fn relation_direction_and_composite_pairs_survive_both_views() {
    let (c, d) = billing();
    let result = describe(&c, &d, 0, &[]);
    assert_eq!(result["columns"][0]["primary_key"], true);
    let links = &result["foreign_keys"];
    assert_eq!(links[0]["direction"], "inbound");
    assert_eq!(links[0]["constraint"], "[bill].[FK_Invoice]");
    assert_eq!(
        links[0]["columns"],
        json!([{"from":"Tenant","to":"Tenant"},{"from":"CustomerId","to":"Id"}])
    );
    assert_eq!(links[1]["direction"], "self");
    let other = relations(&c, &d, 1);
    assert_eq!(other[0]["direction"], "outbound");
    assert_eq!(other[0]["columns"], links[0]["columns"]);
    assert_eq!(relations(&c, &d, 4), json!([]));
}

const JOIN: &str = "[bill].[Invoice].[Tenant] = [bill].[Customer].[Tenant] AND [bill].[Invoice].[CustomerId] = [bill].[Customer].[Id]";

#[test]
fn billing_context_is_repeatable_and_compact() {
    let (c, d) = billing();
    let discover =
        || context::build(&c, &d, &[(5, 1)], "customer invoice", None, 2000, false).unwrap();
    let start = Instant::now();
    let data = json!([
        search(&c, &d, "customer", None).unwrap().data,
        search(&c, &d, "invoice", None).unwrap().data,
        describe(&c, &d, 0, &[]),
        describe(&c, &d, 1, &[]),
        relations(&c, &d, 0)
    ])
    .to_string();
    let separate = start.elapsed();
    let start = Instant::now();
    let out = discover();
    let compact = out.data.to_string();
    eprintln!(
        "In-memory billing fixture: 5 discovery calls {:?}, {} bytes. 1 context call {:?}, {} bytes.",
        separate,
        data.len(),
        start.elapsed(),
        compact.len()
    );
    assert!(compact.len() < data.len());
    assert!(!out.partial);
    assert_eq!(out.data, discover().data);
    assert_eq!(out.data["objects"][0]["qualified_name"], "[bill].[Invoice]");
    assert_eq!(out.data["joins"][0], JOIN);
    assert!(compact.contains("Reconcile") && compact.contains("uses [bill].[Invoice]"));
    assert!(!compact.contains("Audit"));
    let expanded = context::build(&c, &d, &[], "Payment", None, 2000, false)
        .unwrap()
        .data;
    assert_eq!(
        expanded["objects"][1]["reason"],
        "referenced by [bill].[Payment]"
    );
    assert_eq!(expanded["joins"].as_array().unwrap().len(), 1);
}

#[test]
fn billing_context_can_recover_a_missing_join_or_stay_truncated() {
    let context = |extra_columns, budget| {
        let (mut c, mut d) = billing();
        for i in 0..extra_columns {
            c.objects[0]
                .columns
                .push((format!("CustomerField{i}"), "int".into()));
            d.fields[0].push(Field {
                ty: Some("int".into()),
                ..Default::default()
            });
        }
        context::build(&c, &d, &[], "customer invoice", None, budget, false).unwrap()
    };

    let first = context(32, 2000);
    assert!(first.partial);
    assert_eq!(first.data["joins"], json!([]));
    let expanded = context(32, 4000);
    assert_eq!(expanded.data["joins"][0], JOIN);
    assert!(!expanded.partial);

    // A whole object may still be too large. Doubling adds no evidence.
    let first = context(100, 2000);
    let expanded = context(100, 4000);
    assert!(first.partial && expanded.partial);
    assert_eq!(first.data, expanded.data);
    assert_eq!(expanded.data["joins"], json!([]));
}

#[test]
fn budget_counts_utf8_and_escaping_and_keeps_paths_atomic() {
    let (mut c, d) = billing();
    c.objects[1].schema = "Ü\"".into();
    for text in [false, true] {
        let build = |budget| {
            context::build(&c, &d, &[], "", Some(("Payment", "Customer")), budget, text).unwrap()
        };
        let data = build(2000).data;
        let size = data
            .as_str()
            .map_or_else(|| data.to_string().len(), str::len);
        assert!(size > 100 && !build(size).partial);
        if !text {
            assert_eq!(data["joins"].as_array().unwrap().len(), 2);
        }
        assert_eq!(build(size).data, data);
        let short = build(size - 1);
        assert!(short.partial && !short.data.to_string().contains("Tenant"));
        let tiny = build(2);
        assert!(tiny.partial && tiny.data.to_string().len() <= 2);
    }
}

#[test]
fn disconnected_and_equally_short_routes_are_explicit_errors() {
    let (mut c, d) = billing();
    let route = |catalog: &Catalog, end: &str| {
        context::build(catalog, &d, &[], "", Some(("Payment", end)), 2000, false)
    };
    assert_eq!(route(&c, "Audit").unwrap_err().code, "not_found");
    // Payment -> Invoice -> Customer or Payment -> Adjustment -> Customer.
    c.relations.push(Relation {
        parent: 2,
        referenced: 3,
        protected: false,
        columns: vec![("Id".into(), "Id".into())],
    });
    assert_eq!(route(&c, "Customer").unwrap_err().code, "ambiguous");
    assert!(route(&c, "Invoice").is_ok());
    c.relations.push(c.relations[2].clone());
    assert_eq!(route(&c, "Invoice").unwrap_err().code, "ambiguous");
}

#[test]
fn restricted_indexes_never_return_a_shortened_key() {
    use mssql_rs::{
        ColumnValues::{Bit, Int, Null, String as Sql, TinyInt},
        Row,
    };
    use mssql_tds::datatypes::sql_string::SqlString;
    let (c, _) = billing();
    let string = |name: &str| Sql(SqlString::from_utf8_string(name.into()));
    let row = |id, name, ordinal| {
        Row::from_tds(
            &[],
            vec![
                Int(id),
                string("IX"),
                string("NONCLUSTERED"),
                Bit(false),
                Bit(false),
                Bit(false),
                Bit(true),
                Bit(false),
                name,
                TinyInt(ordinal),
                Bit(ordinal == 2),
                Bit(ordinal == 0),
            ],
        )
    };
    let mut partial = false;
    let indexes = index_data(
        &[
            row(1, string("Tenant"), 1),
            row(1, Null, 2),
            row(2, string("ParentId"), 0),
            row(2, string("Tenant"), 1),
            row(2, string("Id"), 2),
        ],
        &c.objects[0],
        &mut partial,
    )
    .unwrap();
    assert!(partial);
    assert_eq!(indexes.len(), 1);
    let indexes = json!(indexes);
    assert_eq!(indexes[0]["included"], json!(["ParentId"]));
    assert_eq!(
        indexes[0]["keys"],
        json!([{"name":"Tenant","descending":false},{"name":"Id","descending":true}])
    );
}

#[test]
fn wide_tables_retain_join_columns_even_without_a_primary_key() {
    let (mut c, mut d) = billing();
    d.fields[0][0].primary_key = false;
    for i in 1..=7 {
        c.objects[0]
            .columns
            .push((format!("extra{i}"), "int".into()));
        d.fields[0].push(Field {
            ty: Some("int".into()),
            ..Default::default()
        });
    }
    let out = context::build(
        &c,
        &d,
        &[],
        "extra3",
        Some(("Customer", "Invoice")),
        2000,
        false,
    )
    .unwrap();
    let names = out.data["objects"][0]["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|col| col["name"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(names, ["Tenant", "Id", "ParentId", "extra3"]);
    assert_eq!(out.data["joins"][0], JOIN);
}

#[test]
fn field_selection_avoids_unrequested_details() {
    let (catalog, details) = billing();
    let data = describe(&catalog, &details, 1, &["foreign_keys".into()]);
    assert_eq!(data["kind"], "table");
    assert_eq!(data["qualified_name"], "[bill].[Invoice]");
    assert_eq!(data["foreign_keys"], relations(&catalog, &details, 1));
    for field in ["indexes", "row_count", "columns"] {
        assert!(data.get(field).is_none());
    }
}

#[test]
fn cache_accounting_includes_unused_heap_capacity() {
    let (catalog, details) = billing();
    let mut snapshot = Snapshot { catalog, details };
    let initial = snapshot.heap_bytes();
    snapshot.catalog.objects[0].columns[0]
        .0
        .reserve(16 * 1024 * 1024);
    assert!(snapshot.heap_bytes() > initial + 16_000_000);
}
