//! Live checks for the disposable instance created by scripts/test-mssql.py.
//! No default server, saved profiles or externally supplied SQL.

const MILLION: &str = "
WITH digits(n) AS (SELECT * FROM (VALUES(0),(1),(2),(3),(4),(5),(6),(7),(8),(9)) d(n))
SELECT CAST(ROW_NUMBER() OVER (ORDER BY (SELECT NULL)) AS int) AS id
FROM digits a CROSS JOIN digits b CROSS JOIN digits c
CROSS JOIN digits d CROSS JOIN digits e CROSS JOIN digits f
OPTION (MAXDOP 1);";

mod microsoft {
    use super::MILLION;
    use futures_util::TryStreamExt;
    use mssql_rs::Client;
    use mssql_tds::{connection::tds_client::ExecuteOptions, core::CancelHandle, error::Error};
    use radverk::db::Config;
    use radverk::{
        db,
        storage::{Environment, Profile, Secret},
    };
    use std::{
        env,
        time::{Duration, Instant},
    };
    use tokio::{
        sync::mpsc,
        time::{sleep, timeout},
    };

    type Check<T = ()> = Result<T, Box<dyn std::error::Error>>;

    const TYPED: &str = "
            SELECT CAST(1234567890123456789012345678901234.5600 AS decimal(38,4)) AS amount,
                   CAST('2026-01-02T03:04:05.1234567+05:30' AS datetimeoffset(7)) AS stamp,
                   CAST(NULL AS nvarchar(10)) AS missing, N'' AS blank, N'NULL' AS literal,
                   N'Malmö' AS city, 0x00FF10 AS bytes;
            SELECT 1 AS empty_column WHERE 1=0;
            SELECT CAST(REPLICATE(CAST('x' AS varchar(max)), 2097152) AS varbinary(max)) AS payload;
        ";
    const HOST: &str = "radverk.test";

    fn config() -> Check<Config> {
        let p = Profile {
            name: "fixture".into(),
            color: None,
            group: String::new(),
            environment: Environment::Local,
            id: uuid::Uuid::new_v4().to_string(),
            host: "127.0.0.1".into(),
            editor: Default::default(),
            #[cfg(target_os = "macos")]
            session_only: false,
            #[cfg(target_os = "linux")]
            secret_service: false,
            trust_server_certificate: false,
            server_certificate: None,
            port: Some(env::var("RADVERK_TEST_PORT")?.parse()?),
            instance: None,
            database: "radverk_test".into(),
            user: "radverk_probe".into(),
            kerberos: false,
            entra: None,
        };
        Ok(db::config(
            &p,
            &Secret::new(env::var("RADVERK_TEST_PASSWORD")?),
        )?)
    }

    #[test]
    #[ignore = "requires scripts/test-mssql.py"]
    fn connection_test_distinguishes_tls_login_and_database_errors() -> Check {
        use db::connection_test::{Field, run};
        let port = env::var("RADVERK_TEST_PORT")?;
        let (mut profile, _) = Profile::import(
            "fixture".into(),
            Environment::Dev,
            String::new(),
            &format!(
                "Server=127.0.0.1,{port};Database=radverk_test;UID=radverk_probe;Pwd=placeholder"
            ),
        )?;
        let password = Secret::new(env::var("RADVERK_TEST_PASSWORD")?);
        let test = |p: &Profile, secret: &Secret| run(db::config(p, secret).unwrap(), &p.database);
        assert_eq!(test(&profile, &password).unwrap_err().stage, "TLS");
        profile.trust_server_certificate = true;
        let failure = test(&profile, &Secret::new("incorrect".into())).unwrap_err();
        assert_eq!(failure.field, Some(Field::Password));
        assert!(failure.code.contains("18456"));
        profile.database = "radverk_missing".into();
        let failure = test(&profile, &password).unwrap_err();
        assert_eq!(failure.field, Some(Field::Database));
        assert!(failure.code.contains("4060"));
        let names =
            db::connection_test::databases(db::config(&profile, &password)?, Default::default())
                .unwrap();
        assert!(names.iter().any(|name| name == "radverk_test"));
        assert!(names.iter().any(|name| name == "radverk_alt"));
        assert!(!names.iter().any(|name| name == "radverk_hidden"));
        profile.database = "radverk_test".into();
        test(&profile, &password).unwrap();
        Ok(())
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn imported_loopback_profile_requires_encryption() -> Check {
        use mssql_tds::core::EncryptionSetting;
        let port = env::var("RADVERK_TEST_PORT")?;
        let input = Secret::new(format!(
            "Data Source=localhost,{port};Initial Catalog=radverk_test;User ID=radverk_probe;Password='{}';TrustServerCertificate=True",
            env::var("RADVERK_TEST_PASSWORD")?
        ));
        let (mut profile, password) =
            Profile::import("fixture".into(), Environment::Local, String::new(), &input)?;
        let cfg = db::config(&profile, &password)?;
        assert_eq!(cfg.datasource_string(), format!("tcp:127.0.0.1,{port}"));
        let tls = cfg.to_client_context().encryption_options;
        assert!(matches!(tls.mode, EncryptionSetting::Required));
        assert!(tls.trust_server_certificate);
        let mut client = Client::connect(&cfg).await?;
        assert!(
            db::catalog(&mut client)
                .await?
                .iter()
                .any(|o| o.name == "Probe")
        );

        profile.host = "remote.invalid".into();
        assert!(db::config(&profile, &password).is_err());
        profile.host = "localhost".into();
        profile.trust_server_certificate = false;
        let strict = db::config(&profile, &password)?;
        assert!(
            !strict
                .to_client_context()
                .encryption_options
                .trust_server_certificate
        );
        Ok(())
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn live_catalog_and_preview() -> Check {
        let mut conn = client().await?;
        let snapshot = db::schema::load(&mut conn).await?;
        let objects = snapshot.objects;
        assert!(
            snapshot
                .relations
                .iter()
                .any(|r| objects[r.parent].label() == "reports.Detail"
                    && objects[r.referenced].label() == "dbo.Probe"
                    && r.columns == [("parent".into(), "id".into())])
        );
        let lookup = |name: &str| {
            objects
                .iter()
                .find(|o| o.name == name && o.schema == "dbo")
                .unwrap()
        };
        let databases = db::databases(&mut conn).await?;
        assert!(
            databases
                .iter()
                .any(|d| d.name == "radverk_alt" && d.accessible)
        );
        assert!(
            databases
                .iter()
                .any(|d| d.name == "radverk_hidden" && !d.accessible)
        );
        let report = |name: &str| {
            objects
                .iter()
                .find(|o| o.schema == "reports" && o.name == name)
                .unwrap()
        };
        let procedure = report("Summary");
        assert_eq!(procedure.kind, db::Kind::Procedure);
        assert_eq!(procedure.columns[1], ("@total".into(), "int OUT".into()));
        assert!(db::preview(&mut conn, procedure).await.is_err());
        let function = report("Tax");
        assert_eq!(function.kind, db::Kind::Function);
        assert_eq!(function.columns[0], ("RETURNS".into(), "int".into()));
        assert!(function.preview_sql().is_err());
        assert_eq!(report("Detail").columns[0].1, "int UQ NULL");
        assert_eq!(report("Detail").columns[1].1, "int FK NULL");
        let keys = db::keys(&mut conn, report("Detail")).await?;
        assert!(
            keys.iter()
                .any(|s| s.contains("[parent] → [dbo].[Probe].[id]"))
        );
        use db::metadata::Section::{Indexes, Triggers};
        let indexes = Indexes.read(&mut conn, report("Detail")).await?;
        assert!(indexes.iter().any(|s| s.contains("UNIQUE constraint")));
        let pair = indexes
            .iter()
            .find(|s| s.contains("[IX_Detail]]Pair]"))
            .unwrap();
        assert!(
            pair.contains("NONCLUSTERED · UNIQUE · Enabled")
                && pair.contains("[parent] DESC, [code] ASC")
                && pair.contains("IS NOT NULL")
        );
        let cover = indexes
            .iter()
            .find(|s| s.contains("IX_DetailCover"))
            .unwrap();
        assert!(cover.contains("Disabled") && cover.contains("Include  [parent]"));
        let changes = Triggers.read(&mut conn, report("Detail")).await?;
        assert_eq!(
            changes,
            ["[DetailChanges]\n  AFTER INSERT, UPDATE · Disabled"]
        );
        assert_eq!(
            Triggers.read(&mut conn, lookup("Triggered")).await?,
            ["[BlockEdit]\n  AFTER UPDATE · Enabled"]
        );
        assert_eq!(
            Triggers.read(&mut conn, lookup("EmptyView")).await?,
            ["[ViewInsert]\n  INSTEAD OF INSERT · Enabled"]
        );
        assert!(
            Indexes
                .read(&mut conn, lookup("EmptyView"))
                .await?
                .is_empty()
        );
        assert!(
            Triggers
                .read(&mut conn, lookup("Odd]Name"))
                .await?
                .is_empty()
        );
        assert!(Indexes.read(&mut conn, lookup("NoKey")).await?.is_empty());
        assert!(Indexes.read(&mut conn, procedure).await.is_err());
        let mut missing = lookup("Probe").clone();
        missing.name = "Absent]Object".into();
        assert!(Triggers.read(&mut conn, &missing).await.is_err());
        let composite = db::keys(&mut conn, lookup("Edit]Test")).await?;
        assert!(composite[0].ends_with("[tenant]") && composite[1].ends_with("[id]"));
        let obj = lookup("Odd]Name");
        assert_eq!(
            obj.preview_sql()?,
            "SELECT TOP (100) *\nFROM [dbo].[Odd]]Name];"
        );
        assert_eq!(obj.columns[0].1, "int PK NOT NULL");
        let grid = db::preview(&mut conn, obj).await?;
        assert_eq!(grid.rows.len(), 100);
        for row in grid.rows {
            assert_eq!(row[1].raw(), "Malmö");
            assert_eq!(row[2], radverk::grid::Value::Null);
            assert_eq!(row[3].raw(), "1234567890123456789012345678901234.5600");
            assert!(row[3].is_numeric());
            assert_eq!(row[4].raw(), "2026-01-02T03:04:05.123456700+05:30");
            assert_eq!(row[5].raw(), "0x00FF10");
        }
        let view = lookup("EmptyView");
        assert_eq!(view.kind, db::Kind::View);
        let empty = db::preview(&mut conn, view).await?;
        assert!(empty.rows.is_empty());
        assert_eq!(empty.cols[0].name, "id");
        assert!(
            matches!(db::preview(&mut conn,lookup("Restricted")).await, Err(e) if e.to_string().contains("SELECT access"))
        );
        Ok(())
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn csv_import_is_atomic() -> Check {
        use std::fs;
        let mut conn = client().await?;
        let objects = db::catalog(&mut conn).await?;
        let object = objects.iter().find(|o| o.name == "Transfer").unwrap();
        let (_, table) = db::edit::load(&mut conn, object).await?;
        let table = table?;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("sample.csv");
        let prepare = |text: &str| {
            fs::write(&path, text).unwrap();
            table.prepare_csv(path.clone()).unwrap()
        };
        let long = "å".repeat(5000);
        let csv = format!(
            "\u{feff}n]ote;id;active\r\n\"O'Neil; \"\"Malmö\"\"\r\nline 2\";1;true\r\nNULL;2;0\r\n\"NULL\";3;1\r\n;4;1\r\n{long};5;1\r\n"
        );
        let plan = prepare(&csv);
        assert_eq!(plan.count, 5);
        assert!(plan.review().contains("[n]]ote]"));
        assert!(
            !plan
                .review()
                .split_once("INSERT INTO")
                .unwrap()
                .1
                .contains("O'Neil")
        );
        plan.apply(&mut conn).await?;
        let conflict = prepare("id,n]ote\n6,New\n1,Duplicate\n");
        assert!(conflict.apply(&mut conn).await.is_err());
        let (grid, _) = db::edit::load(&mut conn, object).await?;
        assert_eq!(grid.rows.len(), 5);
        assert_eq!(grid.rows[0][1].raw(), "O'Neil; \"Malmö\"\r\nline 2");
        assert_eq!(grid.rows[0][2].raw(), "7");
        assert_eq!(grid.rows[1][1], radverk::grid::Value::Null);
        assert_eq!(grid.rows[2][1].raw(), "NULL");
        assert_eq!(grid.rows[3][1].raw(), "");
        assert_eq!(grid.rows[4][1].raw(), long);
        let mut errors = String::new();
        fs::write(&path, "id;amount;booked\n6;+1,25;31/02/2026")?;
        assert!(
            table
                .check_csv_format(path.clone(), None, &mut errors, true)
                .is_err()
        );
        assert_eq!(errors.lines().count(), 3);
        assert_eq!(db::edit::load(&mut conn, object).await?.0.rows.len(), 5);
        fs::write(
            &path,
            "id;amount;booked;n]ote\n6;1,25;31/12/2026;\"01,25\nX\"",
        )?;
        table
            .check_csv_format(path, None, &mut errors, true)
            .unwrap()
            .apply(&mut conn)
            .await?;
        let (grid, _) = db::edit::load(&mut conn, object).await?;
        assert_eq!(grid.rows[5][1].raw(), "01,25\nX");
        assert_eq!(grid.rows[5][5].raw(), "1.25");
        assert_eq!(grid.rows[5][6].raw(), "2026-12-31");
        Ok(())
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn guarded_rows() -> Check {
        use db::edit::{Input, load};
        let mut conn = client().await?;
        let objects = db::catalog(&mut conn).await?;
        let obj = |name: &str| objects.iter().find(|o| o.name == name).unwrap();
        for (name, reason) in [("GuardRows", "trigger"), ("ReadOnlyTest", "permission")] {
            let (_, table) = load(&mut conn, obj(name)).await?;
            let table = table?;
            assert!(
                table
                    .input_columns()
                    .err()
                    .unwrap()
                    .to_string()
                    .contains(reason)
            );
            assert!(
                table
                    .delete_row(&vec![])
                    .err()
                    .unwrap()
                    .to_string()
                    .contains(reason)
            );
        }
        let (probe, table) = load(&mut conn, obj("Probe")).await?;
        assert!(
            table?
                .delete_row(&probe.rows[0])
                .err()
                .unwrap()
                .to_string()
                .contains("foreign key")
        );
        let (_, table) = load(&mut conn, obj("AutoRow")).await?;
        let table = table?;
        let insert = table.insert_row(&table.input_columns()?).unwrap();
        assert!(insert.review().contains("DEFAULT VALUES"));
        insert.apply(&mut conn).await?;
        let auto = db::preview(&mut conn, obj("AutoRow")).await?;
        assert_eq!(auto.rows[0][1].raw(), "9");
        table.delete_row(&auto.rows[0])?.apply(&mut conn).await?;

        let item = obj("RowItems");
        let (_, table) = load(&mut conn, item).await?;
        let table = table?;
        let mut fields = table.input_columns()?;
        assert_eq!(fields.len(), 3);
        assert!(table.insert_row(&fields).is_err());
        let label = "O'Neil – Malmö";
        fields[0].value = Input::Text(label.into());
        fields[1].value = Input::Null;
        assert!(table.insert_row(&fields).is_err());
        fields[1].value = Input::Default;
        fields[2].value = Input::Null;
        let insert = table.insert_row(&fields).unwrap();
        assert!(insert.review().contains("([label], [note])"));
        insert.apply(&mut conn).await?;
        let grid = db::preview(&mut conn, item).await?;
        assert_eq!(grid.rows.len(), 1);
        let row = &grid.rows[0];
        assert_eq!(row[1].raw(), label);
        assert_eq!(row[2].raw(), "7");
        assert_eq!(row[3], radverk::grid::Value::Null);
        assert_eq!(row[4].raw(), "8");
        let stale = table.delete_row(row)?;
        let fresh = table.plan(row, 2, Some("8"))?.apply(&mut conn).await?;
        assert!(
            stale
                .apply(&mut conn)
                .await
                .unwrap_err()
                .to_string()
                .contains("changed")
        );
        table.delete_row(&fresh)?.apply(&mut conn).await?;
        assert!(db::preview(&mut conn, item).await?.rows.is_empty());

        let composite = obj("Edit]Test");
        let (_, table) = load(&mut conn, composite).await?;
        let table = table?;
        let mut fields = table.input_columns()?;
        for (field, val) in fields.iter_mut().zip(["3", "1", "", "8"]) {
            field.value = Input::Text(val.into());
        }
        table.insert_row(&fields).unwrap().apply(&mut conn).await?;
        assert!(
            table
                .insert_row(&fields)
                .unwrap()
                .apply(&mut conn)
                .await
                .is_err()
        );
        let grid = db::preview(&mut conn, composite).await?;
        let row = grid.rows.iter().find(|r| r[0].raw() == "3").unwrap();
        assert_eq!(row[2].raw(), "");
        let delete = table.delete_row(row)?;
        assert!(
            delete
                .review()
                .contains("[tenant]=@P1 AND [id]=@P2 AND [rv]=@P3")
        );
        delete.apply(&mut conn).await?;
        assert_eq!(db::preview(&mut conn, composite).await?.rows.len(), 2);
        Ok(())
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn guarded_edits() -> Check {
        use radverk::db::edit::load;
        let mut conn = client().await?;
        let objects = db::catalog(&mut conn).await?;
        let obj = |name: &str| objects.iter().find(|o| o.name == name).unwrap();
        for (name, reason) in [
            ("NoKey", "primary key"),
            ("Intercepted", "trigger"),
            ("EmptyView", "Views"),
        ] {
            let (_, table) = load(&mut conn, obj(name)).await?;
            let reason_found = table.unwrap_err();
            assert!(
                reason_found.to_string().contains(reason),
                "{name}: {reason_found}"
            );
        }
        let (_, table) = load(&mut conn, obj("ReadOnlyTest")).await?;
        assert!(
            table?
                .column(1)
                .unwrap_err()
                .to_string()
                .contains("permission")
        );
        assert!(
            conn.simple_query("UPDATE dbo.ReadOnlyTest SET qty=2 WHERE id=1")
                .await
                .is_err()
        );

        let (grid, table) = load(&mut conn, obj("Edit]Test")).await?;
        let table = table?;
        for i in [0, 1, 4, 5] {
            assert!(table.column(i).is_err());
        }
        let row = grid.rows.iter().find(|r| r[0].raw() == "2").unwrap();
        let text = "Malmö ']; SELECT 123; --";
        assert!(table.column(2).is_ok(), "{table:?}");
        let change = table.plan(row, 2, Some(text))?;
        assert!(change.review.contains("[tenant]=@P1 AND [id]=@P2"));
        assert!(change.review.contains("[rv]=@P4"));
        assert!(table.plan(row, 3, Some("2147483648")).is_err());
        assert!(table.plan(row, 3, None).is_err());
        assert!(table.plan(row, 2, Some(&"x".repeat(51))).is_err());
        let updated = change.apply(&mut conn).await?;
        assert_eq!(updated[2].raw(), text);
        assert_ne!(row[5], updated[5]);
        let mut other = client().await?;
        other
            .simple_query("UPDATE dbo.[Edit]]Test] SET qty=80 WHERE tenant=2")
            .await?;
        let stale = table.plan(&updated, 2, Some("must fail"))?;
        assert!(
            stale
                .apply(&mut conn)
                .await
                .unwrap_err()
                .to_string()
                .contains("changed")
        );
        let rows = db::preview(&mut other, obj("Edit]Test")).await?.rows;
        assert!(
            rows.iter()
                .any(|r| r[0].raw() == "1" && r[2].raw() == "First")
        );
        assert!(
            rows.iter()
                .any(|r| r[0].raw() == "2" && r[2].raw() == text && r[3].raw() == "80")
        );

        let (grid, table) = load(&mut conn, obj("Plain")).await?;
        let table = table?;
        let row = &grid.rows[0];
        let plan = table.plan(row, 2, Some("15"))?;
        assert!(plan.review.contains("[qty] IS NULL"));
        other
            .simple_query("UPDATE dbo.Plain SET note=N'text ' WHERE id=1")
            .await?;
        assert!(
            plan.apply(&mut conn)
                .await
                .unwrap_err()
                .to_string()
                .contains("changed")
        );
        let grid = db::preview(&mut conn, obj("Plain")).await?;
        let saved = table.plan(&grid.rows[0], 1, None)?.apply(&mut conn).await?;
        assert_eq!(saved[1], radverk::grid::Value::Null);
        assert_eq!(saved[2], radverk::grid::Value::Null);
        let saved = table.plan(&saved, 1, Some(""))?.apply(&mut conn).await?;
        assert_eq!(saved[1].raw(), "");
        Ok(())
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn edits_compare_precise_values_and_verify_after_triggers() -> Check {
        use radverk::db::edit::load;
        let mut conn = client().await?;
        let objects = db::catalog(&mut conn).await?;
        let obj = |name: &str| objects.iter().find(|o| o.name == name).unwrap();
        let (grid, table) = load(&mut conn, obj("CommonTypes")).await?;
        let table = table?;
        let row = &grid.rows[0];
        let changes = [
            (1, Some("Malmö ")),
            (2, Some("2026-03-04 05:06:07.1234568")),
            (3, Some("9999999999999999999999999999999999.9999")),
        ];
        let fresh = table.plan_changes(row, &changes)?.apply(&mut conn).await?;
        assert_eq!(fresh[1].raw(), "Malmö ");
        assert_eq!(fresh[2].raw(), "2026-03-04 05:06:07.123456800");
        assert_eq!(fresh[3].raw(), changes[2].1.unwrap());

        let err = table
            .plan(&fresh, 1, Some("東京"))?
            .apply(&mut conn)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("without loss"), "{err}");
        for change in [
            "label='Malmö'",
            "CreatedAt=DATEADD(nanosecond,100,CreatedAt)",
            "amount=0.0001",
        ] {
            let grid = db::preview(&mut conn, obj("CommonTypes")).await?;
            let stale = table.plan(&grid.rows[0], 4, None)?;
            conn.simple_query(format!("UPDATE dbo.CommonTypes SET {change} WHERE id=1"))
                .await?;
            let err = stale.apply(&mut conn).await.unwrap_err();
            assert!(err.to_string().contains("changed"), "{change}: {err}");
        }

        let (grid, table) = load(&mut conn, obj("Triggered")).await?;
        let table = table?;
        let plan = table.plan(&grid.rows[0], 1, Some("2"))?;
        assert!(plan.review.contains("AFTER UPDATE"));
        let row = plan.apply(&mut conn).await?;
        assert_eq!((row[1].raw(), row[2].raw()), ("2".into(), "1".into()));
        let err = table
            .plan(&row, 1, Some("-7"))?
            .apply(&mut conn)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("Trigger changed"), "{err}");
        let grid = db::preview(&mut conn, obj("Triggered")).await?;
        assert_eq!(grid.rows[0], row);
        Ok(())
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn lost_update_reply_never_reports_success() -> Check {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::{TcpListener, TcpStream},
        };

        // Relay the isolated TLS connection until the update response starts.
        // The client cannot tell whether the server committed the update.
        let mut observer = client().await?;
        let objects = db::catalog(&mut observer).await?;
        let obj = objects.iter().find(|o| o.name == "DropReply").unwrap();
        let (grid, table) = db::edit::load(&mut observer, obj).await?;
        let plan = table?.plan(&grid.rows[0], 1, Some("23"))?;
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        let upstream = env::var("RADVERK_TEST_PORT")?.parse::<u16>()?;
        let armed = Arc::new(AtomicBool::new(false));
        let disconnect = armed.clone();
        let relay = tokio::spawn(async move {
            let (down, _) = listener.accept().await.unwrap();
            drop(listener);
            let up = TcpStream::connect(("127.0.0.1", upstream)).await.unwrap();
            let (mut from_client, mut to_client) = down.into_split();
            let (mut from_db, mut to_db) = up.into_split();
            let replies = async {
                let mut buf = [0u8; 8192];
                loop {
                    let n = from_db.read(&mut buf).await.unwrap();
                    if n == 0 {
                        return false;
                    }
                    if disconnect.load(Ordering::SeqCst) {
                        return true;
                    }
                    to_client.write_all(&buf[..n]).await.unwrap();
                }
            };
            tokio::select! {
                _ = tokio::io::copy(&mut from_client, &mut to_db) => false,
                dropped = replies => dropped,
            }
        });
        let mut cfg = config()?;
        cfg.port(port).trust_cert_ca(env::var("RADVERK_TEST_CERT")?);
        let mut db = Client::connect(&cfg).await?;
        armed.store(true, Ordering::SeqCst);
        assert!(
            plan.apply(&mut db)
                .await
                .unwrap_err()
                .to_string()
                .contains("unknown")
        );
        assert!(relay.await?);
        let actual = db::preview(&mut observer, obj).await?;
        assert_eq!(actual.rows[0][1].raw(), "23");
        Ok(())
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn validated_tls_and_login() -> Check {
        let mut cfg = config()?;
        // The runner supplies a process-local CA on Linux. macOS uses the leaf pin.
        #[cfg(target_os = "linux")]
        cfg.host_name_in_certificate(HOST);
        #[cfg(not(target_os = "linux"))]
        cfg.trust_cert_ca(env::var("RADVERK_TEST_CERT")?);
        let mut db = Client::connect(&cfg).await?;
        let rows = db
            .simple_query(
                "SELECT DB_NAME(), SUSER_SNAME(), CONVERT(nvarchar(128), SERVERPROPERTY('ProductVersion'))",
            )
            .await?
            .into_first_result();
        let row = &rows[0];
        assert_eq!(row.try_get::<&str, _>(0)?, Some("radverk_test"));
        assert_eq!(row.try_get::<&str, _>(1)?, Some("radverk_probe"));
        let version = row
            .try_get::<&str, _>(2)?
            .expect("Missing SQL Server version");
        assert!(!version.is_empty());
        println!("SQL Server version {version}");

        #[cfg(target_os = "linux")]
        {
            cfg.host_name_in_certificate("wrong.test");
            match Client::connect(&cfg).await {
                Err(mssql_rs::Error::Tds(Error::TlsHandshakeError { expected_host, .. })) => {
                    assert_eq!(expected_host, "wrong.test");
                }
                Err(e) => return Err(e.into()),
                Ok(_) => panic!("Wrong certificate hostname accepted"),
            }
        }
        Ok(())
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn pinned_profile_accepts_only_the_server_leaf() -> Check {
        let port = env::var("RADVERK_TEST_PORT")?;
        let password = env::var("RADVERK_TEST_PASSWORD")?;
        let connect = async |file: &str| -> Check {
            let input = Secret::new(format!(
                "Server=127.0.0.1,{port};Database=radverk_test;UID=radverk_probe;Pwd='{password}';ServerCertificate='{}'",
                env::var(file)?.replace('\'', "''")
            ));
            let (profile, password) =
                Profile::import("pin".into(), Environment::Prod, String::new(), &input)?;
            let cfg = db::config(&profile, &password)?;
            let mut db = Client::connect(&cfg).await?;
            db.simple_query("SELECT 1").await?;
            Ok(())
        };
        connect("RADVERK_TEST_CERT").await?;
        let err = connect("RADVERK_TEST_CA").await.unwrap_err();
        assert!(matches!(
            err.downcast_ref::<mssql_rs::Error>(),
            Some(mssql_rs::Error::Tds(Error::CertificateMismatch))
        ));
        Ok(())
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn reject_unknown_issuer_and_wrong_pin() -> Check {
        let mut cfg = config()?;
        cfg.host_name_in_certificate(HOST);
        match Client::connect(&cfg).await {
            Err(mssql_rs::Error::Tds(Error::TlsError(_) | Error::TlsHandshakeError { .. })) => {}
            Err(e) => return Err(e.into()),
            Ok(_) => panic!("Untrusted issuer accepted"),
        }
        // This driver compares the exact server certificate, not the issuing CA.
        let mut cfg = config()?;
        cfg.trust_cert_ca(env::var("RADVERK_TEST_CA")?);
        match Client::connect(&cfg).await {
            Err(mssql_rs::Error::Tds(Error::CertificateMismatch)) => Ok(()),
            Err(e) => Err(e.into()),
            Ok(_) => panic!("Wrong certificate pin accepted"),
        }
    }

    async fn client() -> Check<Client> {
        let mut cfg = config()?;
        cfg.trust_cert_ca(env::var("RADVERK_TEST_CERT")?);
        let mut db = Client::connect(&cfg).await?;
        db.simple_query("CREATE TABLE #session_marker (id int); INSERT #session_marker VALUES (1)")
            .await?;
        Ok(db)
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn bounded_stream() -> Check {
        let mut db = client().await?;
        let start = Instant::now();
        let mut stream = db.simple_query_compat(MILLION).into_row_stream();
        let (tx, mut rx) = mpsc::channel(8);
        let producer = async move {
            let mut batch = Vec::with_capacity(128);
            let mut full = 0;
            let mut first = true;
            while let Some(row) = stream.try_next().await? {
                if first {
                    println!("First row after {:?}", start.elapsed());
                    first = false;
                }
                batch.push(row);
                if batch.len() == 128 {
                    if tx.capacity() == 0 {
                        full += 1;
                    }
                    tx.send(batch).await.unwrap();
                    batch = Vec::with_capacity(128);
                }
            }
            if !batch.is_empty() {
                tx.send(batch).await.unwrap()
            }
            Ok::<_, mssql_rs::Error>(full)
        };
        let consumer = async move {
            let mut cache = Vec::with_capacity(10_000);
            let mut count = 0;
            while let Some(batch) = rx.recv().await {
                if count == 0 {
                    println!("First batch received after {:?}", start.elapsed());
                    sleep(Duration::from_millis(100)).await;
                }
                for row in batch {
                    count += 1;
                    assert_eq!(row.get::<i32, _>(0), Some(count));
                    if cache.len() < 10_000 {
                        cache.push(row)
                    }
                    if matches!(count, 100_000 | 500_000 | 1_000_000) {
                        let rss = std::process::Command::new("ps")
                            .args(["-o", "rss=", "-p", &std::process::id().to_string()])
                            .output()
                            .unwrap();
                        assert!(rss.status.success());
                        println!(
                            "RSS at {count} rows: {} KiB",
                            String::from_utf8_lossy(&rss.stdout).trim()
                        );
                    }
                }
            }
            (count, cache.len())
        };
        let (sent, (count, retained)) = tokio::join!(producer, consumer);
        let full = sent?;
        println!(
            "{count} rows in {:?}, {} cached, queue full {full} times",
            start.elapsed(),
            retained
        );
        assert_eq!(count, 1_000_000);
        assert_eq!(retained, 10_000);
        assert!(full > 0);
        Ok(())
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn typed_rows_and_empty_result() -> Check {
        use mssql_rs::{ColumnValues, QueryItem};
        let mut db = client().await?;
        let mut stream = db.simple_query_compat(TYPED);
        let mut names = vec![];
        let mut counts = [0; 3];
        while let Some(item) = stream.try_next().await? {
            match item {
                QueryItem::Metadata(m) => {
                    assert_eq!(m.result_index(), names.len());
                    names.push(m.columns()[0].name().to_owned());
                }
                QueryItem::Row(row) => {
                    let i = row.result_index();
                    counts[i] += 1;
                    if i == 0 {
                        let Some(ColumnValues::Decimal(n) | ColumnValues::Numeric(n)) =
                            row.raw_value(0)
                        else {
                            panic!("Expected decimal")
                        };
                        assert_eq!(n.to_string(), "1234567890123456789012345678901234.5600");
                        assert!(
                            matches!(row.raw_value(1), Some(ColumnValues::DateTimeOffset(t)) if t.offset == 330)
                        );
                        assert_eq!(row.try_get::<&str, _>(2)?, None);
                        assert_eq!(row.try_get::<&str, _>(3)?, Some(""));
                        assert_eq!(row.try_get::<&str, _>(4)?, Some("NULL"));
                        assert_eq!(row.try_get::<&str, _>(5)?, Some("Malmö"));
                        assert_eq!(row.try_get::<&[u8], _>(6)?, Some([0, 255, 16].as_slice()));
                    } else {
                        assert_eq!(row.try_get::<&[u8], _>(0)?.unwrap().len(), 2_097_152)
                    }
                }
            }
        }
        assert_eq!(names, ["amount", "empty_column", "payload"]);
        assert_eq!(counts, [1, 0, 1]);
        Ok(())
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn late_error_after_rows() -> Check {
        let mut db = client().await?;
        let mut rows = db
            .simple_query_compat("SELECT 1 AS ok; THROW 51001, 'Synthetic error', 1;")
            .into_row_stream();
        assert_eq!(rows.try_next().await?.unwrap().get::<i32, _>(0), Some(1));
        let error = rows.try_next().await.expect_err("Late error missing");
        assert!(error.to_string().contains("Synthetic error"));
        assert_sql_error(error, 51001)
    }

    fn assert_sql_error(error: mssql_rs::Error, number: u32) -> Check {
        let mssql_rs::Error::Tds(Error::SqlServerError { diagnostics }) = error else {
            return Err(error.into());
        };
        assert_eq!(diagnostics.errors.first().map(|e| e.number), Some(number));
        Ok(())
    }

    async fn session(db: &mut Client) -> Check<(i32, i32, i32)> {
        assert!(!db.is_connection_dead());
        let rows = db
            .simple_query(
                "DECLARE @d int, @s int; SET @d=@@TRANCOUNT; SET @s=XACT_STATE();
            SELECT CAST(@@SPID AS int), @d, @s, id FROM #session_marker",
            )
            .await?
            .into_first_result();
        let row = &rows[0];
        assert_eq!(row.get::<i32, _>(3), Some(1));
        Ok((
            row.get(0).unwrap(),
            row.get(1).unwrap(),
            row.get(2).unwrap(),
        ))
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn cancel_before_first_row() -> Check {
        let mut db = client().await?;
        let initial = session(&mut db).await?;
        assert_eq!((initial.1, initial.2), (0, 0));
        let mut handle = CancelHandle::new();
        handle.set_cancel_timeout_secs(8);
        let signal = async {
            sleep(Duration::from_millis(300)).await;
            handle.cancel();
            Instant::now()
        };
        // Keep polling the native request through ATTENTION settlement.
        let query = db.inner_mut().execute(
            "WAITFOR DELAY '00:00:20'; SELECT 1".into(),
            ExecuteOptions::new().cancel(&handle),
        );
        let (result, sent) = timeout(Duration::from_secs(10), async {
            tokio::join!(query, signal)
        })
        .await?;
        println!(
            "Microsoft wait cancellation settled after {:?}",
            sent.elapsed()
        );
        match result {
            Err(Error::OperationCancelledError(_)) => {}
            Err(e) => return Err(e.into()),
            Ok(_) => panic!("WAITFOR completed without cancellation"),
        }
        assert_eq!(session(&mut db).await?, initial);
        Ok(())
    }

    const READ_PROBE: &str =
        "SET LOCK_TIMEOUT 500; SELECT value FROM dbo.Probe WITH (READCOMMITTEDLOCK) WHERE id=1";

    async fn assert_locked(observer: &mut Client) -> Check {
        match observer.simple_query(READ_PROBE).await {
            Err(error) => assert_sql_error(error, 1222),
            Ok(_) => panic!("Observer read the locked row"),
        }
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn cancel_mid_stream() -> Check {
        let mut db = client().await?;
        let initial = session(&mut db).await?;
        let mut observer = client().await?;
        db.simple_query("SET XACT_ABORT OFF; BEGIN TRAN; UPDATE dbo.Probe SET value=1 WHERE id=1;")
            .await?;
        assert_locked(&mut observer).await?;
        {
            let mut rows = db.simple_query_compat(MILLION).into_row_stream();
            for _ in 0..256 {
                assert!(rows.try_next().await?.is_some())
            }
        }
        assert!(db.inner_mut().has_open_batch());
        let start = Instant::now();
        timeout(Duration::from_secs(10), db.inner_mut().cancel_query(8)).await??;
        println!(
            "Microsoft stream cancellation settled after {:?}",
            start.elapsed()
        );
        let (id, depth, state) = session(&mut db).await?;
        println!(
            "Same session={}, open transactions={depth}, state={state}",
            id == initial.0
        );
        assert_eq!(id, initial.0);
        if depth > 0 {
            assert!(matches!(state, -1 | 1));
            assert_locked(&mut observer).await?;
            db.simple_query("ROLLBACK TRAN").await?;
        }
        assert_eq!(session(&mut db).await?, initial);
        let rows = observer.simple_query(READ_PROBE).await?.into_first_result();
        assert_eq!(rows[0].get::<i32, _>(0), Some(0));
        Ok(())
    }
}

mod execution {
    use radverk::db::execution::{Event, Outcome, Report, Run, Session};
    use radverk::storage::{Environment, Profile, Secret};
    use std::{env, time::Duration};
    use tokio::time::{sleep, timeout};
    const WAIT: &str = "WAITFOR DELAY '00:00:20'; SELECT 1";
    const SECONDS: Duration = Duration::from_secs(15);

    fn session() -> Session {
        let p = Profile {
            id: uuid::Uuid::new_v4().to_string(),
            name: "isolated".into(),
            environment: Environment::Local,
            color: None,
            group: String::new(),
            host: "localhost".into(),
            port: Some(env::var("RADVERK_TEST_PORT").unwrap().parse().unwrap()),
            instance: None,
            database: "radverk_test".into(),
            user: "radverk_probe".into(),
            kerberos: false,
            entra: None,
            editor: Default::default(),
            #[cfg(target_os = "macos")]
            session_only: false,
            #[cfg(target_os = "linux")]
            secret_service: false,
            trust_server_certificate: true,
            server_certificate: None,
        };
        Session::with_login(p, |_| {
            Ok(Secret::new(env::var("RADVERK_TEST_PASSWORD").unwrap()))
        })
    }

    async fn collect(run: Run) -> (Vec<Vec<String>>, Report) {
        collect_with_limit(run, SECONDS).await
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn nocount_loops_keep_the_session_and_allow_cancellation() {
        let db = session();
        let limit = Duration::from_secs(90);
        for (table, body) in [
            (
                "#sink",
                "BEGIN TRAN; CREATE TABLE #sink(id int); CREATE TABLE #copy(id int); DECLARE @i int=0; WHILE @i<100000 BEGIN INSERT #sink VALUES(@i); SET @i+=1; END;",
            ),
            (
                "#copy",
                "DECLARE @j int; DECLARE c CURSOR LOCAL FAST_FORWARD FOR SELECT id FROM #sink;
             OPEN c; FETCH NEXT FROM c INTO @j;
             WHILE @@FETCH_STATUS=0 BEGIN INSERT #copy VALUES(@j); FETCH NEXT FROM c INTO @j; END;
             CLOSE c; DEALLOCATE c;",
            ),
        ] {
            let sql = format!("SET NOCOUNT ON; {body} SELECT COUNT(*) FROM {table}");
            let (sets, r) = collect_with_limit(db.submit(sql, 1, limit).unwrap(), limit).await;
            assert_eq!(r.outcome, Outcome::Complete, "{r:?}");
            assert!(r.transaction);
            assert_eq!(sets, vec![vec!["100000"]]);
        }
        let (_, r) = collect(db.submit("ROLLBACK;".into(), 1, SECONDS).unwrap()).await;
        assert_eq!(r.outcome, Outcome::Complete, "{r:?}");
        assert!(!r.transaction);
        for cancel in [true, false] {
            let sql = "SET NOCOUNT ON; DECLARE @i bigint=0; WHILE 1=1 SET @i+=1;";
            let wait = Duration::from_millis(300);
            let run = db
                .submit(sql.into(), 1, if cancel { SECONDS } else { wait })
                .unwrap();
            if cancel {
                sleep(wait).await;
                run.cancel();
            }
            let (_, r) = collect(run).await;
            assert_eq!(
                r.outcome,
                if cancel {
                    Outcome::Cancelled
                } else {
                    Outcome::TimedOut
                },
                "{r:?}"
            );
            let (sets, r) = collect(db.submit("SELECT 1".into(), 1, SECONDS).unwrap()).await;
            assert_eq!(r.outcome, Outcome::Complete, "{r:?}");
            assert_eq!(sets, vec![vec!["1"]]);
        }
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn statement_errors_keep_later_results_but_stop_before_go() {
        for abort in ["OFF", "ON"] {
            let db = session();
            let sql = format!(
                "SET XACT_ABORT {abort}; CREATE TABLE #t(id int NOT NULL PRIMARY KEY);
INSERT #t VALUES(1);
INSERT #t VALUES(1);
INSERT #t VALUES(NULL);
DELETE #t WHERE id=1; PRINT 'after delete'; SELECT 99;
GO
INSERT #t VALUES(7); SELECT 101;"
            );
            let (sets, r) = collect(db.submit(sql, 5, SECONDS).unwrap()).await;
            assert_eq!(r.outcome, Outcome::Failed, "{r:?}");
            assert_eq!(r.errors[0].1, 7);
            assert!(r.messages.contains("SQL 2627"), "{r:?}");
            if abort == "OFF" {
                assert_eq!(sets, vec![vec!["99"]]);
                assert_eq!(r.errors[1].1, 8);
                let mut rest = r.messages.as_str();
                for marker in [
                    "1 row affected",
                    "SQL 2627",
                    "SQL 515",
                    "1 row affected",
                    "after delete",
                ] {
                    rest = rest
                        .split_once(marker)
                        .unwrap_or_else(|| panic!("{marker} missing in {r:?}"))
                        .1;
                }
            } else {
                assert!(
                    sets.is_empty() && !r.messages.contains("after delete") && r.errors.len() == 1
                );
            }
            let (sets, r) = collect(
                db.submit("SELECT COUNT(*) FROM #t".into(), 1, SECONDS)
                    .unwrap(),
            )
            .await;
            assert_eq!(r.outcome, Outcome::Complete, "{r:?}");
            assert_eq!(sets, vec![vec![if abort == "ON" { "1" } else { "0" }]]);
        }
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn cancellation_and_timeout_work_after_a_statement_error() {
        let db = session();
        for cancel in [false, true] {
            let sql = format!("RAISERROR('first',16,1) WITH NOWAIT; {WAIT}");
            let delay = Duration::from_millis(400);
            let run = db
                .submit(sql, 1, if cancel { SECONDS } else { delay })
                .unwrap();
            if cancel {
                sleep(delay).await;
                run.cancel();
            }
            let (sets, r) = collect(run).await;
            assert!(sets.is_empty());
            assert_eq!(
                r.outcome,
                if cancel {
                    Outcome::Cancelled
                } else {
                    Outcome::TimedOut
                },
                "{r:?}"
            );
        }
    }

    async fn collect_with_limit(mut run: Run, limit: Duration) -> (Vec<Vec<String>>, Report) {
        let mut sets: Vec<Vec<String>> = vec![];
        loop {
            match timeout(limit, run.events.recv()).await.unwrap().unwrap() {
                Event::Columns(_) => sets.push(vec![]),
                Event::Rows(rows) => sets
                    .last_mut()
                    .unwrap()
                    .extend(rows.into_iter().map(|r| r[0].raw())),
                Event::Partial => {}
                Event::Finished(report) => return (sets, report),
            }
        }
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn local_sort_uses_typed_values_and_preserves_display_precision() {
        use radverk::grid::Grid;
        let sql = r#"
SELECT id, CAST(amount AS decimal(38,4)), CAST(n AS numeric(9,2)),
       CAST(n AS money), CAST(n AS smallmoney), CAST(n AS float), CAST(n AS real),
       CAST(stamp AS datetimeoffset(7)), CAST(n AS varchar(10)),
       CASE id WHEN 1 THEN CAST(n AS sql_variant)
               WHEN 2 THEN CAST(CAST(n AS smallint) AS sql_variant)
               WHEN 3 THEN CAST(CAST(n AS decimal(10,1)) AS sql_variant)
               ELSE CAST(CAST(n AS money) AS sql_variant) END AS mixed
FROM (VALUES
 (1, '9999999999999999999999999999999999.0002', 10, '2026-01-01T09:00:00+00:00'),
 (2, '9999999999999999999999999999999999.0001', 2, '2026-01-01T10:00:00+02:00'),
 (3, '-2.5000', -2, '2026-01-01T08:00:00+00:00'),
 (4, '-10.5000', -10, '2026-01-01T07:00:00+00:00'),
 (5, NULL, NULL, NULL)
) AS data(id, amount, n, stamp) ORDER BY id;"#;
        let mut run = session().submit(sql.into(), 1, SECONDS).unwrap();
        let mut grid = Grid::default();
        loop {
            match timeout(SECONDS, run.events.recv()).await.unwrap().unwrap() {
                Event::Columns(cols) => grid = Grid::new(cols, vec![]),
                Event::Rows(rows) => grid.append(rows),
                Event::Partial => panic!("unexpected truncation"),
                Event::Finished(report) => {
                    assert_eq!(report.outcome, Outcome::Complete, "{report:?}");
                    break;
                }
            }
        }
        assert_eq!(grid.rows.len(), 5);
        for col in (1..=6).chain([9]) {
            grid.sort_by(col);
            assert_eq!(grid.visible, [4, 3, 2, 1, 0], "column {col}");
            grid.sort_by(col);
            assert_eq!(grid.visible, [0, 1, 2, 3, 4], "column {col}");
        }
        assert_eq!(grid.rows[3][3].raw(), "-10.0000");
        assert_eq!(grid.rows[2][4].raw(), "-2.0000");
        grid.sort_by(7);
        assert_eq!(grid.visible, [4, 3, 1, 2, 0]);
        grid.sort_by(8);
        assert_eq!(grid.visible, [4, 3, 2, 0, 1]);
        grid.select(3, 1, false);
        assert_eq!(
            grid.copy().unwrap(),
            "9999999999999999999999999999999999.0002"
        );
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn result_origins_survive_a_round_trip_in_one_batch() {
        let db = session();
        let sql =
            "SELECT DB_NAME(); USE radverk_alt; SELECT other FROM dbo.Probe; USE radverk_test;";
        let (sets, report) = collect(db.submit(sql.into(), 1, SECONDS).unwrap()).await;
        assert_eq!(report.outcome, Outcome::Complete, "{report:?}");
        assert_eq!(sets, [vec!["radverk_test"], vec!["91"]]);
        assert_eq!(report.database, "radverk_test");
        let origin = report.origin.unwrap();
        assert_eq!(origin.database, "radverk_test");
        assert_eq!(origin.sets, ["radverk_test", "radverk_alt"]);
        assert!(origin.mixed);
        let (_, report) = collect(db.submit("SELECT 1".into(), 1, SECONDS).unwrap()).await;
        let next = report.origin.unwrap();
        assert_eq!(next.sets, ["radverk_test"]);
        assert!(!next.mixed);
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn batches_messages_and_persistent_session() {
        let db = session();
        let sql = "CREATE TABLE #t(id int); INSERT #t VALUES(42);\nGO\nPRINT N'hello'; SELECT N'a\nGO\nb'; /*\nGO\n*/ SELECT 1 WHERE 1=0; SELECT id FROM #t;";
        let (sets, r) = collect(db.submit(sql.into(), 1, SECONDS).unwrap()).await;
        assert_eq!(r.outcome, Outcome::Complete, "{r:?}");
        assert_eq!(sets, vec![vec!["a\nGO\nb"], vec![], vec!["42"]]);
        assert!(
            r.messages.contains("hello") && r.messages.contains("1 row affected"),
            "{r:?}"
        );
        let (sets, r) = collect(
            db.submit(
                "SELECT id FROM #t;\nGO\nTHROW 51011, 'Batch failure', 1;\nGO\nSELECT 99;".into(),
                5,
                SECONDS,
            )
            .unwrap(),
        )
        .await;
        assert_eq!(sets, vec![vec!["42"]]);
        assert_eq!(r.outcome, Outcome::Failed, "{r:?}");
        assert!(r.messages.contains("Batch 2 · line 7 · SQL 51011"), "{r:?}");
        let start = std::time::Instant::now();
        let (sets, r) = collect(
            db.submit(
                "USE tempdb; SELECT id FROM #t; SELECT @@SPID".into(),
                1,
                SECONDS,
            )
            .unwrap(),
        )
        .await;
        eprintln!("TIMING  Driver switch to tempdb {:?}", start.elapsed());
        assert_eq!(r.outcome, Outcome::Complete);
        assert_eq!(r.database, "tempdb");
        assert_eq!(sets[0], ["42"]);

        // The original session stays alive with its own database and temporary table.
        let other = session();
        let sql = "SELECT @@SPID; SELECT IIF(OBJECT_ID('tempdb..#t') IS NULL, 1, 0)";
        let (independent, report) = collect(other.submit(sql.into(), 1, SECONDS).unwrap()).await;
        assert_eq!(report.outcome, Outcome::Complete);
        assert_eq!(report.database, "radverk_test");
        assert_ne!(independent[0], sets[1]);
        assert_eq!(independent[1], ["1"]);
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn partial_results_drain_before_next_set_and_error() {
        let db = session();
        let sql = format!("{} SELECT 88; THROW 51012, 'Late', 1;", super::MILLION);
        let (sets, r) = collect(db.submit(sql, 1, SECONDS).unwrap()).await;
        assert_eq!(r.outcome, Outcome::Failed, "{r:?}");
        assert!(r.partial && r.messages.contains("51012"), "{r:?}");
        assert_eq!(sets[0].len(), 10000);
        assert_eq!(sets[1], ["88"]);
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn row_limit_still_applies_after_a_statement_error() {
        let db = session();
        let sql = format!("RAISERROR('early',16,1); {} SELECT 88;", super::MILLION);
        let (sets, r) = collect(db.submit(sql, 1, SECONDS).unwrap()).await;
        assert_eq!(r.outcome, Outcome::Failed, "{r:?}");
        assert!(r.partial && r.messages.contains("early"));
        assert_eq!(sets[0].len(), 10000);
        assert_eq!(sets[1], ["88"]);
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn document_chunks_preserve_split_surrogate_pairs() {
        let sql = "SELECT REPLICATE(CAST(N'🦀' AS nvarchar(max)), 2050) AS Payload FOR JSON PATH;
                   SELECT REPLICATE(CAST(N'🦀' AS nvarchar(max)), 2050) AS Payload FOR XML PATH('Record');
                   SELECT N'after';";
        let (sets, r) = collect(session().submit(sql.into(), 1, SECONDS).unwrap()).await;
        assert_eq!(r.outcome, Outcome::Complete, "{r:?}");
        assert!(!r.partial, "{r:?}");
        let payload = "🦀".repeat(2050);
        assert_eq!(sets[0], [format!(r#"[{{"Payload":"{payload}"}}]"#)]);
        assert_eq!(
            sets[1],
            [format!("<Record><Payload>{payload}</Payload></Record>")]
        );
        assert_eq!(sets[2], ["after"]);
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn document_chunks_flag_an_unfinished_pair_only_in_its_own_result() {
        let sql = "SELECT N'ok' + CAST(0x3ED8 AS nvarchar(1)) AS [JSON_F52E2B61-18A1-11d1-B105-00805F49916B];
                   SELECT N'intact' AS [XML_F52E2B61-18A1-11d1-B105-00805F49916B];";
        let (sets, r) = collect(session().submit(sql.into(), 1, SECONDS).unwrap()).await;
        assert_eq!(r.outcome, Outcome::Complete, "{r:?}");
        assert!(
            r.partial && r.messages.contains("Result 1 · Invalid UTF-16"),
            "{r:?}"
        );
        assert_eq!(sets[0], ["ok"]);
        assert_eq!(sets[1], ["intact"]);
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn document_chunks_obey_limits_without_joining_ordinary_rows() {
        // Simulate short wire chunks to reach the row limit without a 20 MB fixture.
        let sql = "SELECT N'x' AS [JSON_F52E2B61-18A1-11d1-B105-00805F49916B]
                    FROM GENERATE_SERIES(1,10001);
                   SELECT N'a' AS [JSON] UNION ALL SELECT N'b';
                   SELECT N'c' AS [XML_F52E2B61-18A1-11d1-B105-00805F49916B], 1
                    UNION ALL SELECT N'd', 2;";
        let (sets, r) = collect(session().submit(sql.into(), 1, SECONDS).unwrap()).await;
        assert_eq!(r.outcome, Outcome::Complete, "{r:?}");
        assert!(r.partial && r.messages.contains("10,000 row limit"));
        assert_eq!(sets[0], ["x".repeat(10000)]);
        assert_eq!(sets[1], ["a", "b"]);
        assert_eq!(sets[2], ["c", "d"]);
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn byte_limit_reports_retained_rows_and_keeps_the_next_set() {
        // Each row costs 1 MiB plus column overhead, so row 64 cannot fit.
        let sql =
            "WITH d(n) AS (SELECT n FROM (VALUES (0),(1),(2),(3),(4),(5),(6),(7),(8),(9)) v(n))
                   SELECT TOP (65) 17, REPLICATE(CAST('x' AS varchar(max)), 1048576)
                   FROM d a CROSS JOIN d b;
                   SELECT 78;";
        let (sets, r) = collect(session().submit(sql.into(), 1, SECONDS).unwrap()).await;
        assert_eq!(r.outcome, Outcome::Complete, "{r:?}");
        assert!(r.partial);
        assert_eq!(sets[0], vec!["17"; 63]);
        assert_eq!(sets[1], ["78"]);
        assert!(
            r.messages
                .contains("64 MiB limit reached · 63 rows retained"),
            "{r:?}"
        );
        assert!(!r.messages.contains("No rows retained"));
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn single_select_stops_at_limit_and_keeps_the_same_session() {
        let db = session();
        let (_, setup) = collect(
            db.submit("CREATE TABLE #tail(n int)".into(), 1, SECONDS)
                .unwrap(),
        )
        .await;
        assert_eq!(setup.outcome, Outcome::Complete);
        let sql = "SELECT value FROM GENERATE_SERIES(1, 1000000000) OPTION (MAXDOP 1)";
        let (sets, report) = collect(db.submit(sql.into(), 1, SECONDS).unwrap()).await;
        assert_eq!(report.outcome, Outcome::Complete, "{report:?}");
        assert!(report.partial && report.messages.contains("10,000 row limit"));
        assert!(!report.messages.contains("may have committed"));
        assert_eq!(sets[0].len(), 10_000);

        // A missing semicolon must not cause the INSERT to be cancelled.
        let sql = "SELECT value FROM GENERATE_SERIES(1, 10001) INSERT #tail VALUES (7)";
        let (sets, report) = collect(db.submit(sql.into(), 1, SECONDS).unwrap()).await;
        assert_eq!(report.outcome, Outcome::Complete, "{report:?}");
        assert!(report.partial);
        assert_eq!(sets[0].len(), 10_000);
        let (sets, report) =
            collect(db.submit("SELECT n FROM #tail".into(), 1, SECONDS).unwrap()).await;
        assert_eq!(report.outcome, Outcome::Complete, "{report:?}");
        assert_eq!(sets[0], ["7"]);
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn large_run_drains_the_rest_and_keeps_the_next_set() {
        use radverk::db::execution::RowLimit;
        let db = session();
        let sql = format!("{} SELECT 78;", super::MILLION);
        let (sets, r) = collect(
            db.submit_with_limit(sql, 1, SECONDS, RowLimit::Large)
                .unwrap(),
        )
        .await;
        assert_eq!(r.outcome, Outcome::Complete, "{r:?}");
        assert!(
            r.partial && r.messages.contains("100,000 row limit"),
            "{r:?}"
        );
        assert_eq!(sets[0].len(), 100_000);
        assert_eq!(sets[1], ["78"]);
    }

    async fn load_grid(db: &Session, sql: &str) -> radverk::grid::Grid {
        use radverk::grid::Grid;
        let mut run = db.submit(sql.into(), 1, SECONDS).unwrap();
        let mut grid = Grid::default();
        loop {
            match timeout(SECONDS, run.events.recv()).await.unwrap().unwrap() {
                Event::Columns(cols) => grid = Grid::new(cols, vec![]),
                Event::Rows(rows) => grid.append(rows),
                Event::Partial => panic!("unexpected partial result"),
                Event::Finished(report) => {
                    assert_eq!(report.outcome, Outcome::Complete, "{report:?}");
                    return grid;
                }
            }
        }
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn copy_insert_round_trips_binary_and_text_including_sql_variant() {
        use radverk::export::{RowFormat, View};
        let db = session();
        let grid = load_grid(
            &db,
            "SELECT CAST(0x00FF10 AS varbinary(8)) AS Payload,
                    CAST(0x00FF10 AS sql_variant) AS BytesValue,
                    CAST(N'0x00FF10' AS sql_variant) AS TextValue,
                    CAST(NULL AS binary(8)) AS Missing;",
        )
        .await;
        let template = View::current_row(&grid)
            .unwrap()
            .row_text(RowFormat::Insert)
            .unwrap();
        let insert = template.replace("[target_table]", "@copy");
        let sql = format!(
            "DECLARE @copy TABLE (Payload varbinary(8), BytesValue sql_variant, TextValue sql_variant, Missing binary(8));
             {insert}
             SELECT COUNT(*) FROM @copy WHERE Payload = 0x00FF10 AND DATALENGTH(Payload) = 3
                 AND SQL_VARIANT_PROPERTY(BytesValue, 'BaseType') = 'varbinary' AND BytesValue = 0x00FF10
                 AND SQL_VARIANT_PROPERTY(TextValue, 'BaseType') = 'nvarchar' AND TextValue = N'0x00FF10'
                 AND Missing IS NULL;"
        );
        let (sets, report) = collect(db.submit(sql, 1, SECONDS).unwrap()).await;
        assert_eq!(report.outcome, Outcome::Complete, "{report:?}");
        assert_eq!(sets[0], ["1"], "{template}");
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn transfer_loaded_values() {
        use radverk::export::{Destination, View};
        let db = session();
        let sql = r#"SELECT N'Malmö,"x"' + NCHAR(9) + NCHAR(13) + NCHAR(10) + N'end' AS [a],
                  NULL AS [a], N'NULL' AS [a_2], N'' AS [empty],
                  CAST(1234567890123456789012345678901234.5600 AS decimal(38,4)) AS [amount]"#;
        let mut grid = load_grid(&db, sql).await;
        let dir = tempfile::tempdir().unwrap();
        let csv = dir.path().join("sample.csv");
        let json = dir.path().join("sample.json");
        for path in [&csv, &json] {
            assert_eq!(
                Destination::check(path.clone())
                    .unwrap()
                    .save(View::all(&grid))
                    .unwrap(),
                1
            );
        }
        let amount = "1234567890123456789012345678901234.5600";
        let value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(json).unwrap()).unwrap();
        assert_eq!(
            value,
            serde_json::json!([{"a":"Malmö,\"x\"\t\r\nend","a_3":null,"a_2":"NULL","empty":"","amount":amount}])
        );
        let quoted = "\"Malmö,\"\"x\"\"\t\r\nend\"";
        assert_eq!(
            std::fs::read_to_string(csv).unwrap(),
            format!(
                "\"a\",\"a\",\"a_2\",\"empty\",\"amount\"\r\n{quoted},NULL,\"NULL\",\"\",\"{amount}\"\r\n"
            )
        );
        assert_eq!(grid.copy().unwrap(), "Malmö,\"x\"\t\r\nend");
        grid.select(0, 4, true);
        assert_eq!(
            grid.copy().unwrap(),
            format!("{quoted}\tNULL\t\"NULL\"\t\t{amount}")
        );
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn explicit_transactions_preserve_the_session_and_guard_nested_commits() {
        use radverk::db::execution::Transaction::*;
        let db = session();
        let run = |sql: &str| collect(db.submit(sql.into(), 1, SECONDS).unwrap());
        let (start, r) = run("CREATE TABLE #tx79 (n int); SELECT @@SPID;").await;
        assert_eq!(r.outcome, Outcome::Complete, "{r:?}");
        for action in [Rollback, Commit] {
            let (_, r) = run(Begin.sql()).await;
            assert_eq!(r.outcome, Outcome::Complete, "{r:?}");
            assert!(r.transaction);
            let (inside, r) = run("INSERT #tx79 VALUES(79); SELECT @@SPID;").await;
            assert!(r.transaction && inside == start, "{r:?}");
            let (_, r) = run(action.sql()).await;
            assert_eq!(r.outcome, Outcome::Complete, "{r:?}");
            assert!(!r.transaction);
            let (sets, _) = run("SELECT COUNT(*) FROM #tx79;").await;
            assert_eq!(sets[0], [if action == Commit { "1" } else { "0" }]);
        }
        let (_, r) =
            run("SET XACT_ABORT ON; BEGIN TRAN; BEGIN TRAN; INSERT #tx79 VALUES(80);").await;
        assert!(r.transaction);
        for action in [Begin, Commit] {
            let (_, r) = run(action.sql()).await;
            assert_eq!(r.outcome, Outcome::Failed, "{r:?}");
            assert!(r.transaction);
            let (depth, _) = run("SELECT @@TRANCOUNT;").await;
            assert_eq!(depth[0], ["2"]);
        }
        let (_, r) = run(Rollback.sql()).await;
        assert!(!r.transaction);
        let (sets, _) = run("SELECT n FROM #tx79;").await;
        assert_eq!(sets[0], ["79"]);
        run("SET IMPLICIT_TRANSACTIONS ON;").await;
        let (_, r) = run(Begin.sql()).await;
        assert_eq!(r.outcome, Outcome::Failed, "{r:?}");
        assert!(!r.transaction);
    }

    #[tokio::test]
    #[ignore = "requires scripts/test-mssql.py"]
    async fn timeout_cancel_full_queue_and_transaction() {
        let db = session();
        let (_, r) = collect(
            db.submit(
                "SET XACT_ABORT OFF; CREATE TABLE #t(id int); BEGIN TRAN; INSERT #t VALUES(1);"
                    .into(),
                1,
                SECONDS,
            )
            .unwrap(),
        )
        .await;
        assert!(r.transaction, "{r:?}");
        let (_, r) = collect(
            db.submit(WAIT.into(), 1, Duration::from_millis(300))
                .unwrap(),
        )
        .await;
        assert_eq!(r.outcome, Outcome::TimedOut, "{r:?}");
        assert!(r.transaction);
        let run = db.submit(WAIT.into(), 1, SECONDS).unwrap();
        sleep(Duration::from_millis(300)).await;
        run.cancel();
        let (_, r) = collect(run).await;
        assert_eq!(r.outcome, Outcome::Cancelled, "{r:?}");
        // Fill the enlarged queue without exceeding the per-result row limit.
        let sql = "SELECT 1;".repeat(127) + super::MILLION;
        let run = db.submit(sql, 1, SECONDS).unwrap();
        timeout(Duration::from_secs(4), async {
            while run.events.capacity() != 0 {
                sleep(Duration::from_millis(10)).await
            }
        })
        .await
        .unwrap();
        run.cancel();
        sleep(Duration::from_millis(100)).await;
        let (sets, r) = collect(run).await;
        assert_eq!(r.outcome, Outcome::Cancelled, "{r:?}");
        assert!(r.transaction && sets.len() == 128 && !sets[127].is_empty());
        let (sets, r) = collect(
            db.submit("ROLLBACK; SELECT COUNT(*) FROM #t".into(), 1, SECONDS)
                .unwrap(),
        )
        .await;
        assert!(!r.transaction);
        assert_eq!(sets, vec![vec!["0"]]);
    }
}
