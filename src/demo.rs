//! Synthetic fixtures only. SQL is displayed and simulated, never executed.
use crate::grid::{
    Column, Row,
    Value::{self, *},
};
use radverk::storage::Environment;
use std::{
    sync::mpsc::{self, Receiver},
    thread,
};

pub const TARGETS: [(Environment, &str); 4] = [
    (Environment::Local, "localhost"),
    (Environment::Dev, "dev-sql"),
    (Environment::Stage, "stage-sql"),
    (Environment::Prod, "prod-sql"),
];
pub fn target(environment: Environment) -> usize {
    TARGETS
        .iter()
        .position(|&(env, _)| env == environment)
        .expect("Missing demo environment")
}

pub const TABLES: [&str; 4] = ["Users", "Accounts", "Queue", "Wide"];
pub const LIMIT: usize = 10_000;
pub const SAMPLE: &str = "SELECT TOP (100)\n    Id, FirstName, LastName, City\nFROM dbo.Users\nWHERE Active = 1\nORDER BY Id DESC;";
pub const WIDE: &str = "SELECT * FROM dbo.Wide;";
pub const UNSUPPORTED: &str = "Unsupported SQL";
pub const SAMPLE_HINT: &str =
    "Demo supports only sample queries. Press Esc, then 2 and v to preview a table.";

pub fn matches(sql: &str, example: &str) -> bool {
    // All built-in queries have one statement and no string literals.
    let sql = sql.trim();
    let mut words = sql.strip_suffix(';').unwrap_or(sql).split_whitespace();
    example
        .trim_end_matches(';')
        .split_whitespace()
        .all(|word| {
            words
                .next()
                .is_some_and(|input| input.eq_ignore_ascii_case(word))
        })
        && words.next().is_none()
}

pub fn preview(table: usize) -> String {
    format!(
        "SELECT TOP (100) *\nFROM [dbo].[{}]\nORDER BY [Id] ASC;",
        TABLES[table]
    )
}

pub fn schema(table: usize) -> Vec<Column> {
    let mut cols = vec![Column::new("Id", "int", 7)];
    let fields: &[_] = match table {
        1 => &[
            ("Account", "nvarchar", 18),
            ("Balance", "int", 13),
            ("Active", "bit", 10),
        ],
        2 => &[
            ("Job", "nvarchar", 18),
            ("Attempts", "int", 12),
            ("Payload", "json", 30),
        ],
        _ => &[
            ("FirstName", "nvarchar", 13),
            ("LastName", "nvarchar", 12),
            ("City", "nvarchar", 13),
            ("Active", "bit", 10),
            ("Note", "nvarchar", 15),
            ("Profile", "json", 24),
        ],
    };
    cols.extend(fields.iter().map(|&(n, t, w)| Column::new(n, t, w)));
    if table == 3 {
        for i in cols.len() + 1..=50 {
            cols.push(Column::new(&format!("Field{i:02}"), "int", 12))
        }
    }
    cols
}

fn json(id: usize) -> Value {
    Text(serde_json::json!({"id":id,"teams":["Design","Research","Development"],"settings":{"theme":"graphite","language":"sv-SE","notifications":true},"notes":"A long synthetic record for inspecting, scrolling and copying."}).to_string())
}

pub fn rows(table: usize, range: std::ops::Range<usize>) -> Vec<Row> {
    const FIRST: [&str; 20] = [
        "Anna", "Johan", "Sara", "Erik", "Lina", "Nils", "Alma", "Hugo", "Ella", "Leo", "Oskar",
        "Maja", "Agnes", "Olle", "Elin", "Vera", "Ebba", "William", "Axel", "Astrid",
    ];
    const LAST: [&str; 10] = [
        "Lind", "Berg", "Lund", "Holm", "Dahl", "Ek", "Vik", "Sjö", "Nyberg", "Sand",
    ];
    const CITY: [&str; 10] = [
        "Uppsala",
        "Stockholm",
        "Malmö",
        "Uppsala",
        "Lund",
        "Visby",
        "Umeå",
        "Solna",
        "Örebro",
        "Åre",
    ];
    range
        .map(|i| {
            let k = i % FIRST.len();
            let id = i + 1;
            let mut row = vec![Number(id as i64)];
            let active = Number((!id.is_multiple_of(5)) as i64);
            match table {
                1 => row.extend([
                    Text(format!("Group {id}")),
                    Number((id * 53 % 2000) as i64),
                    active,
                ]),
                2 => row.extend([
                    Text(format!("Import {id}")),
                    Number((i % 7) as i64),
                    json(id),
                ]),
                _ => {
                    let note = match i % 5 {
                        0 => Null,
                        1 => Text(String::new()),
                        2 => Text("NULL".into()),
                        3 => Text("A\u{30a} · 東京 · 🦀".into()),
                        _ => Text("Verified".into()),
                    };
                    row.extend([
                        Text(FIRST[k].into()),
                        Text(LAST[(i + i / 10) % LAST.len()].into()),
                        Text(CITY[(i + i / 15 * 5) % CITY.len()].into()),
                        active,
                        note,
                        json(id),
                    ]);
                    if table == 3 {
                        row.extend((8..=50).map(|j| Number((100 * id + j) as i64)))
                    }
                }
            }
            row
        })
        .collect()
}

// The receiver belongs to one run in one tab. Dropping it wakes a blocked sender.
pub fn stream(table: usize) -> Receiver<Vec<Row>> {
    let (tx, rx) = mpsc::sync_channel(8);
    thread::spawn(move || {
        for start in (0..LIMIT).step_by(128) {
            if tx.send(rows(table, start..LIMIT.min(start + 128))).is_err() {
                break;
            }
        }
    });
    rx
}

pub fn sample_grid() -> crate::grid::Grid {
    let mut cols = schema(0);
    cols.truncate(4);
    let mut data = rows(0, 0..125);
    data.retain(|row| matches!(row[4], Number(1)));
    for row in &mut data {
        row.truncate(4)
    }
    let mut grid = crate::grid::Grid::new(cols, data);
    grid.sort = Some((0, true));
    grid.refresh();
    grid.select(0, 0, false);
    grid
}

pub fn completion_catalog() -> &'static radverk::db::schema::Catalog {
    use radverk::db::{
        Kind, Object,
        schema::{Catalog, Relation},
    };
    use std::sync::LazyLock;
    static CATALOG: LazyLock<Catalog> = LazyLock::new(|| Catalog {
        omitted_identifiers: false,
        descriptions: Default::default(),
        objects: TABLES
            .iter()
            .enumerate()
            .map(|(i, name)| Object {
                schema: "dbo".into(),
                name: (*name).into(),
                columns: schema(i)
                    .into_iter()
                    .map(|col| {
                        let nullability = if col.name == "Note" {
                            "NULL"
                        } else {
                            "NOT NULL"
                        };
                        (col.name, format!("{} {nullability}", col.kind))
                    })
                    .collect(),
                kind: Kind::Table,
            })
            .collect(),
        relations: vec![Relation {
            parent: 1,
            referenced: 0,
            protected: false,
            columns: vec![("Id".into(), "Id".into())],
        }],
    });
    &CATALOG
}
