use super::super::{Peer, Process, encode_for_lua};
use super::*;
use crate::app::{Action, App};
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use radverk::storage::{Environment, Profile, Profiles};
use std::{env, fs};

fn grant(name: &str, read: bool) -> Grant {
    let profile = Profile::import(
        name.into(),
        Environment::Dev,
        String::new(),
        "Server=localhost;Database=Billing;UID=reader;Pwd=placeholder",
    )
    .unwrap()
    .0;
    Grant {
        scope: Scope::Profile(Box::new(profile)),
        bits: if read { QUERY } else { META },
        mask: true,
    }
}

#[test]
fn permissions_are_independent_and_match_exact_targets() {
    let mut db = Permissions::default();
    let mut first = grant("one", false);
    db.apply(first.clone());
    assert!(target(&db.grants, &json!({}), META).is_ok());
    assert!(target(&db.grants, &json!({}), QUERY).is_err());
    first.bits |= QUERY;
    db.apply(first.clone());
    db.apply(grant("two", false));
    assert_eq!(
        target(&db.grants, &json!({}), META).err().unwrap().code,
        "ambiguous"
    );
    assert!(
        target(
            &db.grants,
            &json!({"profile":"one","database":"Billing"}),
            QUERY
        )
        .is_ok()
    );
    for args in [
        json!({"profile":"two"}),
        json!({"database":"billing"}),
        json!({"profile":null}),
    ] {
        assert!(target(&db.grants, &args, QUERY).is_err());
    }
    assert!(target(&db.grants, &json!({}), EXPLAIN).is_err());
    first.bits = META | EXPLAIN;
    db.apply(first);
    assert!(target(&db.grants, &json!({"profile":"one"}), META).is_ok());
    assert!(target(&db.grants, &json!({}), QUERY).is_err());
    assert!(target(&db.grants, &json!({}), EXPLAIN).is_ok());
    db.revoke();
    assert!(db.grants.is_empty());
}

#[test]
fn database_calls_are_typed_bounded_and_never_accept_files_or_extra_flags() {
    for (name, args) in [
        ("list_tables", json!({"limit":101})),
        ("overview", json!({"budget":1})),
        ("describe", json!({"name":" "})),
        ("search_schema", json!({"term":2})),
        ("find_join_path", json!({"from":"dbo.T"})),
        ("query", json!({"file":"x.sql"})),
        ("query", json!({"sql":"SELECT 1","access":"read"})),
        ("query", json!({"sql":"SELECT 1","summary":1})),
        ("query", json!({"sql":"SELECT 1","limit":0})),
        ("query", json!({"sql":"SELECT 1","timeout":5})),
        ("explain", json!({"sql":"SELECT 1","max_bytes":131073})),
        ("execute", json!({"sql":"SELECT 1"})),
    ] {
        assert!(operation(name, &args).is_err(), "{name}");
    }
    assert!(matches!(
        operation(
            "explain",
            &json!({"sql":"SELECT 1","limit":5,"summary":true})
        ),
        Ok(Operation::Sql {
            estimate: true,
            limits: Limits {
                rows: 5,
                summary: true,
                ..
            },
            ..
        })
    ));
    assert!(matches!(
        operation("query", &json!({"sql":"SELECT 1"})),
        Ok(Operation::Sql {
            estimate: false,
            ..
        })
    ));
    assert!(matches!(
        operation("list_tables", &json!({"offset":2})),
        Ok(Operation::Discover(Request::Tables {
            offset: 2,
            limit: 100
        }))
    ));
    for method in METHODS {
        assert!(
            include_str!("../../../../scripts/rex/radverk.lua").contains(&format!("{method} = "))
        );
    }
}

#[test]
fn null_and_empty_arrays_survive_lua_without_rewriting_text() {
    let mut reply = json!({"rows":[[null,"null",null,"[]",null],[]],"x":null,"fields":{}});
    encode_for_lua(&mut reply);
    let null_marker = json!({"$radverk":"null"});
    assert_eq!(
        reply,
        json!({"rows":[[null_marker,"null",null_marker,"[]",null_marker],{"$radverk":"array"}],"x":null_marker,"fields":{}})
    );
}

#[test]
fn revocation_suppresses_even_a_completed_but_undelivered_read() {
    let mut hub = Hub::default();
    let (peer, _input, mut output) = Peer::channels();
    hub.add_rex(
        peer,
        "Codex",
        Process::lookup(std::process::id()).unwrap().0,
    );
    let (tx, rx) = mpsc::channel();
    let token = CancellationToken::new();
    let db = &mut hub.clients[0].database;
    db.apply(grant("one", true));
    db.job = Some(Job {
        id: "1".into(),
        stop: token.clone(),
        until: Instant::now() + super::super::delivery::LIMIT,
        reply: rx,
        task: Task::Database(None),
    });
    assert!(tx.send(Ok((json!({"rows":["secret"]}), None))).is_ok());
    db.revoke();
    assert!(token.is_cancelled());
    hub.finish_database(0, &mut App::new()).unwrap();
    let reply: Value = serde_json::from_slice(&output.try_recv().unwrap()).unwrap();
    assert_eq!(reply["data"]["error"]["code"], "cancelled");
    assert!(!reply.to_string().contains("secret"));
}

#[test]
fn session_approval_requires_saved_policy_and_never_follows_a_replaced_profile() {
    if env::var_os("RADVERK_REX_DB_TEST").is_none() {
        let dir = tempfile::tempdir().unwrap();
        let status=std::process::Command::new(env::current_exe().unwrap())
            .env("RADVERK_REX_DB_TEST","yes").env("HOME",dir.path())
            .env("RADVERK_CONFIG_DIR",dir.path()).env_remove("XDG_CONFIG_HOME")
            .args(["--exact","collab::rex::database::tests::session_approval_requires_saved_policy_and_never_follows_a_replaced_profile"])
            .status().unwrap();
        assert!(status.success());
        return;
    }
    let a = grant("one", false);
    let profile = a.scope.profile().unwrap();
    let path = Profiles::path().unwrap();
    let save = |p: Profile| {
        fs::write(
            &path,
            toml::to_string(&Profiles {
                profiles: vec![p],
                ..Default::default()
            })
            .unwrap(),
        )
        .unwrap()
    };
    save(profile.clone());
    let mut app = App::new();
    app.sources = vec![Source::new(profile.clone())];
    app.tabs = vec![app.blank(0, "Original", "SELECT 123")];
    app.act(Action::Agents);
    let (peer, _incoming, _outgoing) = Peer::channels();
    app.agents.add_rex(
        peer,
        "Codex",
        Process::lookup(std::process::id()).unwrap().0,
    );
    let press =
        |app: &mut App, key| app.agent_input(Event::Key(KeyEvent::new(key, KeyModifiers::NONE)));
    let confirm = |app: &mut App, key| {
        app.act(Action::Agents);
        press(app, KeyCode::Enter);
        let start = Instant::now();
        while app.agents.access.as_ref().unwrap().busy() {
            assert!(start.elapsed() < Duration::from_secs(3));
            app.poll_agents();
        }
        press(app, KeyCode::Char(key));
        press(app, KeyCode::Enter);
        while app.agents.access.is_some() {
            assert!(start.elapsed() < Duration::from_secs(3));
            app.poll_agents();
        }
    };
    confirm(&mut app, 'a');
    assert_eq!(app.agents.clients[0].database.grants[0].bits, DRAFT);
    let file = tempfile::NamedTempFile::new_in(path.parent().unwrap()).unwrap();
    fs::write(
        file.path(),
        format!(
            "[{}]\naccess='metadata'\ntarget='{}'\n",
            profile.id,
            policy::target(profile).unwrap()
        ),
    )
    .unwrap();
    file.persist(path.with_file_name("agent-access.toml"))
        .unwrap();
    confirm(&mut app, 'a');
    assert!(!app.agents.clients[0].database.grants[0].allows(QUERY));
    confirm(&mut app, 'm');
    assert_eq!(app.agents.clients[0].database.grants[0].bits, META | DRAFT);
    let grants = &app.agents.clients[0].database.grants;
    assert_eq!(
        list(grants, &mut vec![]).unwrap()["data"][0]["metadata"],
        true
    );
    let mut read = a.clone();
    read.bits = QUERY;
    assert_eq!(
        execute(
            "query",
            &json!({"sql":"SELECT 123 FROM Other.dbo.PrivateTable"}),
            &[read],
            CancellationToken::new(),
            &mut vec![]
        )
        .unwrap_err()
        .code,
        "forbidden"
    );
    let audit = fs::read_to_string(path.with_file_name("agent-audit.jsonl")).unwrap();
    let event: Value = serde_json::from_str(audit.lines().last().unwrap()).unwrap();
    assert_eq!(event["operation"], "query");
    assert_eq!(event["outcome"], "forbidden");
    assert_eq!(event["database"], "Billing");
    assert!(!audit.contains("PrivateTable"));
    assert_eq!(
        execute(
            "query",
            &json!({"sql":"SELECT 123"}),
            grants,
            CancellationToken::new(),
            &mut vec![]
        )
        .unwrap_err()
        .code,
        "forbidden"
    );
    let mut other = profile.clone();
    other.host = "changed.example".into();
    save(other.clone());
    // The replacement has its own valid grant. The session approval must not follow it.
    fs::write(
        path.with_file_name("agent-access.toml"),
        format!(
            "[{}]\naccess='metadata'\ntarget='{}'\n",
            other.id,
            policy::target(&other).unwrap()
        ),
    )
    .unwrap();
    assert!(policy::check(&other, None, false).is_ok());
    assert_eq!(list(grants, &mut vec![]).unwrap()["data"], json!([]));
    assert_eq!(
        execute(
            "overview",
            &json!({}),
            grants,
            CancellationToken::new(),
            &mut vec![]
        )
        .unwrap_err()
        .code,
        "forbidden"
    );
    app.act(Action::Agents);
    press(&mut app, KeyCode::Char('r'));
    assert!(app.agents.clients[0].database.grants.is_empty());
    assert!(
        !fs::read_to_string(path.with_file_name("agent-audit.jsonl"))
            .unwrap()
            .contains("SELECT 123")
    );
}

#[test]
fn query_and_estimate_require_their_own_right_and_a_local_context() {
    let mut g = grant("one", true);
    for (name, allowed, other) in [("query", QUERY, EXPLAIN), ("explain", EXPLAIN, QUERY)] {
        assert_eq!(required(name), allowed);
        g.bits = other;
        assert!(target(std::slice::from_ref(&g), &json!({}), required(name)).is_err());
        for sql in [
            "SELECT * FROM Other.dbo.Probe",
            "SELECT * FROM [Other] /* db */ . [dbo] . [Probe]",
            "SELECT * FROM Other..Probe",
            "SELECT * FROM Other.översikt.Probe",
            "SELECT * FROM Other.a$b.Probe",
            "USE Other; SELECT 1",
            "EXEC statement",
        ] {
            assert!(operation(name, &json!({"sql":sql})).is_err());
        }
        assert!(
            operation(
                name,
                &json!({"sql":"SELECT p.id, 'USE Other' FROM dbo.Probe p -- Other.dbo.Probe"})
            )
            .is_ok()
        );
    }
}
