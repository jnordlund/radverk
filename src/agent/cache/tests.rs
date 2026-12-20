use super::*;
use crate::storage::Environment;

fn fixture(database: &str) -> Profile {
    let mut profile = Profile::import(
        "lab".into(),
        Environment::Dev,
        "Local".into(),
        "Server=localhost;Database=Sample;UID=fixture_reader;Pwd=discard-me",
    )
    .unwrap()
    .0;
    profile.database = database.into();
    profile
}

fn key(p: &Profile, password: &str) -> Key {
    Key::new(
        p,
        &Secret::new(password.into()),
        [None, None],
        &uuid::Uuid::nil(),
    )
    .unwrap()
}

fn entry(p: &Profile) -> Entry<String> {
    Entry {
        key: key(p, "saved"),
        created: Instant::now(),
        client: p.database.clone(),
        identity: "login".into(),
        connection_id: uuid::Uuid::new_v4(),
        snapshot: Snapshot::default(),
        heap_bytes: 0,
    }
}

#[test]
fn separate_profiles_and_databases_never_exchange_sessions() {
    let a = fixture("one");
    let mut b = fixture("two");
    b.name = "other".into();
    let mut pool = Pool::default();
    pool.put(entry(&a));
    pool.put(entry(&b));
    for profile in [&a, &b, &a, &b] {
        let session = pool.take(&profile.id).unwrap();
        assert_eq!(session.client, profile.database);
        assert!(session.reusable(&key(profile, "saved"), false));
        assert!(pool.take(&profile.id).is_none());
        pool.put(session);
    }
    let session = pool.take(&a.id).unwrap();
    let changed_database = Profile {
        database: b.database.clone(),
        ..a.clone()
    };
    let changed_login = Profile {
        user: "new_login".into(),
        ..a.clone()
    };
    let changed_host = Profile {
        host: "elsewhere".into(),
        ..a.clone()
    };
    for changed in [&b, &changed_database, &changed_login, &changed_host] {
        assert!(!session.reusable(&key(changed, "saved"), false));
    }
    assert!(!session.reusable(&key(&a, "rotated"), false));
    assert!(!session.reusable(&key(&a, "saved"), true));
}

#[test]
fn grant_replacement_invalidates_even_if_reenabled_with_identical_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let grants = dir.path().join("grants");
    let p = fixture("one");
    std::fs::write(&grants, "metadata").unwrap();
    let mut session = entry(&p);
    session.key.revisions[1] = policy::Revision::of(&grants).unwrap();
    // Hold the original open so the file identity cannot be recycled.
    let _original = std::fs::File::open(&grants).unwrap();
    std::fs::remove_file(&grants).unwrap();
    assert!(!session.reusable(&key(&p, "saved"), false));
    std::fs::write(&grants, "metadata").unwrap();
    let mut next = key(&p, "saved");
    next.revisions[1] = policy::Revision::of(&grants).unwrap();
    assert!(!session.reusable(&next, false));
}

#[test]
fn capacity_expiry_and_size_are_hard_limits() {
    let profiles = (0..=CAPACITY)
        .map(|i| fixture(&format!("db{i}")))
        .collect::<Vec<_>>();
    let mut pool = Pool::default();
    for p in &profiles {
        pool.put(entry(p));
    }
    assert_eq!(pool.0.len(), CAPACITY);
    assert!(pool.take(&profiles[0].id).is_none());
    let p = &profiles[1];
    let mut oversized = pool.take(&p.id).unwrap();
    oversized.heap_bytes = MAX_BYTES + 1;
    pool.put(oversized);
    assert!(pool.take(&p.id).is_none());
    let mut expired = entry(p);
    expired.created -= TTL;
    assert!(!expired.reusable(&key(p, "saved"), false));
    pool.put(expired);
    assert!(pool.take(&p.id).is_none());
}

#[test]
fn access_probe_rejects_lost_visibility_transactions_and_database_changes() {
    use mssql_rs::{
        ColumnValues::{Int, Null, String as Sql},
        Row,
    };
    use mssql_tds::datatypes::sql_string::SqlString;
    let string = |v: &str| Sql(SqlString::from_utf8_string(v.into()));
    let row =
        |db, tx, access, stamp| Row::from_tds(&[], vec![string(db), Int(tx), Int(access), stamp]);
    let stamp = "B".repeat(64);
    assert_eq!(
        verified_identity(&[row("sample", 0, 1, string(&stamp))], "sample").unwrap(),
        stamp
    );
    assert!(verified_identity(&[], "sample").is_err());
    for r in [
        row("Sample", 0, 1, string(&stamp)),
        row("sample", 1, 1, string(&stamp)),
        row("sample", 0, 0, string(&stamp)),
        row("sample", 0, 1, Null),
    ] {
        assert_eq!(
            verified_identity(&[r], "sample").unwrap_err().code,
            "forbidden"
        );
    }
}

#[test]
fn cancelled_before_checkout_never_attempts_credentials_or_sql() {
    let cache = Arc::new(Cache::default());
    let stop = CancellationToken::new();
    stop.cancel();
    let request = Request::Describe("dbo.orders");
    let worker =
        std::thread::spawn(move || cache.discover(&fixture("one"), None, request, false, stop));
    assert_eq!(worker.join().unwrap().unwrap_err().code, "cancelled");
}
