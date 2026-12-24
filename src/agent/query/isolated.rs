//! Exercise the same metadata and SQL runners as the block, without using
//! a developer's saved profiles, keyring, helper or active editor connection.
use super::*;
use crate::{
    agent::metadata::{self, Request},
    storage::{Environment, Secret},
};
use std::env;

const DATABASE: &str = "radverk_test";

fn config() -> db::Config {
    let port = env::var("RADVERK_TEST_PORT").unwrap();
    let (profile, _) = Profile::import(
        "fixture".into(),
        Environment::Dev,
        String::new(),
        &format!(
            "Server=127.0.0.1,{port};Database=radverk_test;UID=radverk_reader;Pwd=placeholder"
        ),
    )
    .unwrap();
    let password = Secret::new(env::var("RADVERK_READER_PASSWORD").unwrap());
    let mut cfg = db::config(&profile, &password).unwrap();
    cfg.trust_cert_ca(env::var("RADVERK_TEST_CERT").unwrap());
    cfg
}

async fn bounded(sql: &str, estimate: bool, rows: usize, bytes: usize) -> Result<Output> {
    validate(sql)?;
    let handle = CancelHandle::new();
    let db = prepare(config(), DATABASE, estimate, &handle).await?;
    let limits = Limits {
        rows,
        bytes,
        summary: false,
        timeout: Duration::from_secs(4),
    };
    tokio::time::timeout(
        limits.timeout,
        read(db, sql.into(), estimate, limits, &handle),
    )
    .await
    .unwrap()
}

#[tokio::test]
#[ignore = "requires scripts/test-mssql.py"]
async fn restricted_reader() {
    let mut client = mssql_rs::Client::connect(&config()).await.unwrap();
    let snapshot = metadata::Snapshot::load(&mut client, false).await.unwrap();
    let mut reads = metadata::Reads::default();
    let mut page = 0;
    let mut tables = Vec::new();
    loop {
        let out = metadata::answer(
            &mut client,
            &snapshot,
            Request::Tables {
                offset: page,
                limit: 1,
            },
            &mut reads,
        )
        .await
        .unwrap();
        tables.push(out.data["tables"][0].clone());
        let Some(next) = out.data["next_offset"].as_u64() else {
            break;
        };
        assert!(out.partial);
        assert_eq!(next as usize, page + 1);
        page += 1;
        assert!(page < 10);
    }
    assert_eq!(
        json!(tables),
        json!(["[dbo].[LinkChild]", "[dbo].[LinkRoot]", "[dbo].[Probe]"])
    );
    let out = metadata::answer(
        &mut client,
        &snapshot,
        Request::Overview { budget: 16384 },
        &mut reads,
    )
    .await
    .unwrap();
    assert!(out.partial);
    assert_eq!(out.data["visibility"], "restricted");
    let search = metadata::run(
        &mut client,
        Request::Search {
            term: "LinkRoot",
            budget: Some(2),
        },
    )
    .await
    .unwrap();
    assert!(search.partial);
    assert_eq!(search.data, json!([]));
    let details = metadata::run(&mut client, Request::Describe("dbo.LinkRoot"))
        .await
        .unwrap();
    assert_eq!(details.data["columns"][0]["primary_key"], true);
    assert_eq!(details.data["columns"][1]["primary_key"], true);
    let links = metadata::run(&mut client, Request::Relations("dbo.LinkChild"))
        .await
        .unwrap();
    assert_eq!(links.data[0]["columns"].as_array().unwrap().len(), 2);
    let path = metadata::run(
        &mut client,
        Request::Context {
            terms: "",
            between: Some(("dbo.LinkRoot", "dbo.LinkChild")),
            budget: 16384,
            text: false,
        },
    )
    .await
    .unwrap();
    assert_eq!(path.data["joins"].as_array().unwrap().len(), 1);
    let sql = "SELECT id, ref FROM dbo.LinkChild ORDER BY id";
    let rows = bounded(sql, false, 2, 8192).await.unwrap();
    assert!(rows.partial);
    assert_eq!(rows.data["truncated_by"], "rows");
    assert_eq!(rows.data["result_sets"][0]["row_count"], 2);
    let tiny = bounded(sql, false, 100, 2).await.unwrap();
    assert!(tiny.partial);
    assert_eq!(tiny.data["truncated_by"], "bytes");
    let plan = bounded(sql, true, 100, 131072).await.unwrap();
    assert!(
        !plan.data["result_sets"][0]["rows"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        bounded("SELECT * FROM dbo.Plain", false, 10, 1024)
            .await
            .unwrap_err()
            .code,
        "permission_denied"
    );
    assert_eq!(
        bounded("DELETE FROM dbo.Probe", false, 10, 1024)
            .await
            .unwrap_err()
            .code,
        "forbidden"
    );
    assert_eq!(
        bounded("SELECT id INTO dbo.Copy FROM dbo.Probe", true, 10, 1024)
            .await
            .unwrap_err()
            .code,
        "forbidden"
    );

    // Hold a read on an independent connection, then cancel its TDS request.
    let mut handle = CancelHandle::new();
    handle.set_cancel_timeout_secs(1);
    let db = prepare(config(), DATABASE, false, &handle).await.unwrap();
    let limits = Limits {
        rows: 1,
        bytes: 1024,
        timeout: Duration::from_secs(4),
        summary: false,
    };
    let sql = "SELECT COUNT_BIG(*) FROM sys.all_objects a CROSS JOIN sys.all_objects b CROSS JOIN sys.all_objects c CROSS JOIN sys.all_objects d";
    validate(sql).unwrap();
    let work = read(db, sql.into(), false, limits, &handle);
    tokio::pin!(work);
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut work)
            .await
            .is_err()
    );
    handle.cancel();
    let error = tokio::time::timeout(Duration::from_secs(4), work)
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(error.code, "cancelled");
    assert!(
        !bounded("SELECT id FROM dbo.Probe", false, 1, 1024)
            .await
            .unwrap()
            .partial
    );
}
