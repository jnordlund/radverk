use super::*;
use crate::inspection::{Body, Command as C, View};
use radverk::db::{
    self,
    inspection::{Filter, Item, LIMIT, cache, definition, dependencies, search},
    store::{self, Request, Response},
};
use tokio_util::sync::CancellationToken;

fn item(schema: &str, name: &str, kind: &'static str) -> Item {
    Item {
        schema: schema.into(),
        name: name.into(),
        kind,
        id: None,
    }
}
fn procedure(name: &str) -> Item {
    item("sales", name, "Procedure")
}

async fn check_metadata(db: &mut mssql_rs::Client) -> radverk::storage::Result<Item> {
    let summary = procedure("InvoiceSummary");
    let other = item("archive", "InvoiceSummary", "Procedure");
    let invoice = item("sales", "Invoices", "Table");
    let term = Filter {
        term: "Å%_[".into(),
        ..Default::default()
    };
    let src = definition(db, &summary, None).await?;
    assert!(src.source.starts_with("CREATE PROCEDURE sales."));
    assert!(src.parameters[0].contains("[nvarchar](12)"));
    assert!(src.parameters[1].contains("[decimal](12,2) OUTPUT"));
    assert!(
        definition(db, &procedure("Sealed"), None)
            .await?
            .source
            .is_empty()
    );
    assert_ne!(src.item.id, definition(db, &other, None).await?.item.id);
    let matches = search(db, &term).await?;
    assert_eq!(matches.count, 4);
    assert!(matches.hidden && !matches.partial);
    for group in &matches.groups {
        assert_eq!(group.hits.len(), 2);
        assert!(group.hits[1].column > group.hits[0].column);
        let d = definition(db, &group.item, Some(group.digest)).await?;
        assert!(
            d.source
                .lines()
                .nth(group.hits[0].line)
                .unwrap()
                .contains(&term.term)
        );
        assert!(definition(db, &group.item, Some([0; 32])).await.is_err());
        if group.item.kind == "Procedure" {
            assert_eq!(group.hits[0].line, 2001)
        }
    }
    let ddl = Filter {
        term: "DatabaseTriggerMarker".into(),
        kind: 4,
        ..Default::default()
    };
    let hits = search(db, &ddl).await?;
    assert_eq!(hits.count, 1);
    let g = &hits.groups[0];
    assert_eq!(g.item.label(), "DATABASE::[TrackSchema]");
    assert!(
        definition(db, &g.item, Some(g.digest))
            .await?
            .source
            .contains(&ddl.term)
    );
    assert_eq!(
        search(
            db,
            &Filter {
                schema: "sales".into(),
                ..ddl
            }
        )
        .await?
        .count,
        0
    );
    let trigger = search(
        db,
        &Filter {
            schema: "sales".into(),
            kind: 4,
            ..term.clone()
        },
    )
    .await?;
    assert_eq!(trigger.count, 2);
    assert_eq!(trigger.groups[0].item.kind, "Trigger");
    for (text, kind, n) in [
        ("FeeMarker", 3, 1),
        ("feemarker", 3, 0),
        ("ScaleMarker", 2, LIMIT),
    ] {
        let m = search(
            db,
            &Filter {
                term: text.into(),
                kind,
                ..Default::default()
            },
        )
        .await?;
        assert_eq!(m.count, n);
        assert_eq!(m.partial, n == LIMIT)
    }
    let links = dependencies(db, &summary).await?;
    assert!(links.inbound.iter().any(|o| o.name == "Report"));
    assert_eq!(links.outbound.len(), 1);
    assert_eq!(links.outbound[0].name, "Invoices");
    assert_eq!(
        dependencies(db, &item("sales", "Amounts", "View"))
            .await?
            .outbound
            .len(),
        1
    );
    let legacy = item("changes", "LegacyCaller", "Procedure");
    let calls = dependencies(db, &legacy).await?;
    assert!(calls.outbound.is_empty());
    assert_eq!(calls.possible_outbound.len(), 2);
    for schema in ["archive", "dbo"] {
        let target = dependencies(db, &item(schema, "MinProc", "Procedure")).await?;
        assert!(calls.possible_outbound.contains(&target.item));
        assert!(target.inbound.is_empty());
        assert_eq!(target.possible_inbound.len(), 2);
        assert!(target.possible_inbound.contains(&calls.item));
        assert!(
            target
                .possible_inbound
                .iter()
                .any(|o| o.name == "HiddenCaller")
        );
    }
    let l = dependencies(db, &invoice).await?;
    assert!(l.partial && l.inbound.len() == LIMIT);
    let cycle = dependencies(db, &procedure("CycleA")).await?;
    assert_eq!(cycle.outbound[0].name, "CycleB");
    assert!(dependencies(db, &cycle.outbound[0]).await?.outbound[0] == cycle.item);
    let recursive = dependencies(db, &procedure("RecursiveCall")).await?;
    assert!(recursive.outbound.contains(&recursive.item));
    assert!(
        dependencies(db, &procedure("Indirect"))
            .await?
            .outbound
            .is_empty()
    );
    let stats = cache(db, &summary).await?.data?.unwrap();
    let control = "SELECT SUM(execution_count),SUM(total_elapsed_time),SUM(total_worker_time),
            SUM(total_logical_reads),MAX(max_elapsed_time),MAX(max_worker_time),MAX(max_logical_reads)
            FROM sys.dm_exec_procedure_stats WHERE database_id=DB_ID() AND object_id=OBJECT_ID('sales.InvoiceSummary')";
    let rows = db.simple_query(control).await.unwrap().into_first_result();
    let value = |i: usize| rows[0].get::<i64, _>(i).unwrap();
    assert_eq!(value(0), 3);
    assert_eq!(stats.runs, 3);
    for i in 0..3 {
        let unit = if i < 2 { 1000. } else { 1. };
        assert_eq!(stats.average[i], value(i + 1) as f64 / 3. / unit);
        assert_eq!(stats.maximum[i], value(i + 4) as f64 / unit);
    }
    assert_eq!(cache(db, &other).await?.data?.unwrap().runs, 1);
    assert!(cache(db, &procedure("Report")).await?.data?.is_none());
    Ok(src.item)
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_inspection() {
    let mut a = isolated_sources();
    let mut profile = a.sources[0].profile.clone();
    let login = a.sources[0].login;
    profile.database = "radverk_inspect".into();
    profile.user = "radverk_live".into();
    let summary = procedure("InvoiceSummary");
    let other = item("archive", "InvoiceSummary", "Procedure");
    let term = Filter {
        term: "Å%_[".into(),
        ..Default::default()
    };
    let selected = db::read_using(&profile, login, check_metadata).unwrap();
    let history = |item: &Item, request| {
        store::fetch_scoped(&profile, login, Default::default(), request, Some(item)).unwrap()
    };
    let Response::Ranked(board) = history(&selected, Request::Rank(Default::default())) else {
        panic!()
    };
    assert!(board.queries.len() >= 2);
    assert!(
        !board
            .queries
            .iter()
            .any(|q| q.preview.contains("ArchiveOnly"))
    );
    let q = board
        .queries
        .iter()
        .find(|q| q.preview.contains("SUM("))
        .unwrap();
    assert_eq!(q.periods[0].runs, 3);
    assert_eq!(q.periods[1].runs, 0);
    let Response::Details(d) = history(&selected, Request::Inspect(board.windows, q.id)) else {
        panic!()
    };
    db::read_using(&profile, login, async |db| {
        let id = d.intervals[0].plan;
        let xml = store::plans(db, &selected, q.id, &[id, -1]).await?;
        assert!(xml.partial && !xml.choices.is_empty());
        assert!(store::plans(db, &selected, q.id, &[-1]).await.is_err());
        assert!(store::plans(db, &other, q.id, &[id]).await.is_err());
        Ok(())
    })
    .unwrap();
    let Response::Ranked(empty) = history(&procedure("Report"), Request::Rank(Default::default()))
    else {
        panic!()
    };
    assert!(empty.queries.is_empty());
    let mut limited = profile.clone();
    limited.user = "radverk_probe".into();
    db::read_using(&limited, login, async |db| {
        // Explicit DENY can hide the entire sys.objects row, even with EXECUTE.
        let secret = procedure("Secret");
        if let Ok(d) = definition(db, &secret, None).await {
            assert!(d.source.is_empty())
        }
        assert!(dependencies(db, &secret).await.is_err());
        let calls = dependencies(db, &item("changes", "LegacyCaller", "Procedure")).await?;
        let target = dependencies(db, &item("dbo", "MinProc", "Procedure")).await?;
        assert!(calls.outbound.is_empty() && target.inbound.is_empty());
        assert!(calls.possible_outbound == [target.item]);
        assert!(target.possible_inbound == [calls.item]);
        let refs = dependencies(db, &summary).await?;
        assert!(!refs.partial && refs.inbound.iter().any(|o| o.name == "Report"));
        assert!(!refs.inbound.iter().any(|o| o.name == "Secret"));
        let hits = search(
            db,
            &Filter {
                term: "RestrictedMarker".into(),
                ..Default::default()
            },
        )
        .await?;
        assert!(hits.hidden && hits.count == 0);
        assert!(cache(db, &summary).await?.data.is_err());
        Ok(())
    })
    .unwrap();
    let error = |p: &radverk::storage::Profile, i: &Item| {
        store::fetch_scoped(
            p,
            login,
            Default::default(),
            Request::Rank(Default::default()),
            Some(i),
        )
        .err()
        .unwrap()
        .message()
    };
    assert!(error(&limited, &summary).contains("VIEW DATABASE"));
    limited.database = "radverk_alt".into();
    assert!(error(&limited, &item("dbo", "OffProbe", "Procedure")).contains("OFF"));
    db::read_using(&limited, login, async |db| {
        let obj = item("dbo", "ExecuteOnly", "Procedure");
        let d = definition(db, &obj, None).await?;
        assert!(d.source.is_empty() && d.note.contains("VIEW DEFINITION"));
        assert!(d.parameters[0].contains("@amount"));
        assert!(dependencies(db, &obj).await.is_err());
        Ok(())
    })
    .unwrap();
    let stop = CancellationToken::new();
    stop.cancel();
    assert!(
        db::read_cancellable(&profile, login, stop, async |db| search(db, &term).await).is_err()
    );

    // A real connection for the tree, different from the active, dirty tab.
    a.sources[1].profile = profile.clone();
    a.sources[1].install(vec![summary.object().unwrap()].into());
    a.active().editor.insert("SELECT 42;");
    a.target = 1;
    a.table = 1;
    a.act(Focus(Pane::Objects));
    let wait = |a: &mut App| settle_with_timeout(a, Duration::from_secs(10));
    for change_target in [false, true] {
        key(&mut a, Char('F'));
        a.input(Event::Paste("ScaleMarker".into()));
        key(&mut a, Enter);
        key(&mut a, F(6));
        assert!(paint(&mut a, 80, 24).contains("Read cancelled"));
        key(&mut a, Enter);
        if change_target {
            a.target = 0
        } else {
            a.table = 0
        }
        a.inspection_tick();
        assert!(a.dialog.is_none());
        a.target = 1;
        a.table = 1;
    }
    // A second session changes only the disposable schema while the view is open.
    let change = |sql: &'static str| {
        db::read_using(&profile, login, async |db| {
            db.simple_query(sql).await.unwrap();
            Ok(())
        })
        .unwrap()
    };
    change("ALTER PROCEDURE changes.LegacyCaller AS EXEC dbo.MinProc;");
    db::read_using(&profile, login, async |db| {
        let calls = dependencies(db, &item("changes", "LegacyCaller", "Procedure")).await?;
        let target = dependencies(db, &item("dbo", "MinProc", "Procedure")).await?;
        let other = dependencies(db, &item("archive", "MinProc", "Procedure")).await?;
        assert!(calls.possible_outbound.is_empty() && calls.outbound == [target.item]);
        assert!(other.inbound.is_empty() && target.inbound == [calls.item]);
        for possible in [target.possible_inbound, other.possible_inbound] {
            assert_eq!(possible.len(), 1);
            assert_eq!(possible[0].name, "HiddenCaller");
        }
        Ok(())
    })
    .unwrap();
    let revision = item("changes", "Revise", "Procedure");
    a.sources[1].install(vec![revision.object().unwrap()].into());
    key(&mut a, Char('o'));
    wait(&mut a);
    assert!(paint(&mut a, 80, 24).contains("BeforeRevision"));
    let old = db::read_using(&profile, login, async |db| {
        let hits = search(
            db,
            &Filter {
                term: "BeforeRevision".into(),
                ..Default::default()
            },
        )
        .await?;
        Ok(hits.groups.into_iter().next().unwrap())
    })
    .unwrap();
    change("ALTER PROCEDURE changes.Revise AS SELECT 2 AS AfterRevision;");
    key(&mut a, Char('r'));
    wait(&mut a);
    assert!(paint(&mut a, 80, 24).contains("AfterRevision"));
    db::read_using(&profile, login, async |db| {
        assert!(definition(db, &old.item, Some(old.digest)).await.is_err());
        Ok(())
    })
    .unwrap();
    change("EXEC sys.sp_rename N'changes.Revise',N'Renamed',N'OBJECT'");
    key(&mut a, Char('r'));
    wait(&mut a);
    assert!(paint(&mut a, 80, 24).contains("Object changed"));
    key(&mut a, Esc);
    a.sources[1].install(vec![item("changes", "Renamed", "Procedure").object().unwrap()].into());
    key(&mut a, Char('o'));
    wait(&mut a);
    assert!(paint(&mut a, 80, 24).contains("AfterRevision"));
    change("DROP PROCEDURE changes.Renamed");
    key(&mut a, Char('r'));
    wait(&mut a);
    assert!(paint(&mut a, 80, 24).contains("Object changed"));
    key(&mut a, Esc);
    a.sources[1].install(vec![summary.object().unwrap()].into());
    key(&mut a, Char('o'));
    wait(&mut a);
    assert!(paint(&mut a, 80, 24).contains("p Parameters"));
    click(&mut a, C::Show(View::Dependencies));
    wait(&mut a);
    assert!(paint(&mut a, 80, 24).contains("Referenced by"));
    key(&mut a, Esc);
    key(&mut a, Char('u'));
    wait(&mut a);
    assert!(paint(&mut a, 80, 24).contains("3 calls"));
    key(&mut a, Enter);
    wait(&mut a);
    assert!(paint(&mut a, 80, 24).contains("Statements"));
    for _ in 0..3 {
        key(&mut a, Esc)
    }
    key(&mut a, Char('F'));
    a.input(Event::Paste(term.term.clone()));
    key(&mut a, Enter);
    wait(&mut a);
    let Some(Dialog::Inspection(p)) = &a.dialog else {
        panic!()
    };
    let Body::Search(s) = &p.page.body else {
        panic!()
    };
    assert_eq!(s.results.as_ref().unwrap().count, 4);
    key(&mut a, Enter);
    wait(&mut a);
    assert!(paint(&mut a, 80, 24).contains("Read only"));
    key(&mut a, Esc);
    key(&mut a, Esc);
    key(&mut a, Char('o'));
    wait(&mut a);
    key(&mut a, Char('s'));
    key(&mut a, Char('a'));
    wait(&mut a);
    assert_eq!(a.tabs.len(), 2);
    assert_eq!(a.tab().target, 1);
    assert!(a.tab().editor.text().contains("ALTER PROCEDURE"));
    assert_eq!(a.tabs[0].editor.text(), "SELECT 42;");
    db::read_using(&profile, login, async |db| {
        assert_eq!(cache(db, &summary).await?.data?.unwrap().runs, 3);
        Ok(())
    })
    .unwrap()
}
