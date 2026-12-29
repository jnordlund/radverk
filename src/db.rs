//! SQL Server adapter. A preview is always generated from an object, never from editor text.
mod batches;
pub mod browse;
pub mod connection_test;
pub mod designer;
pub mod edit;
pub mod execution;
pub mod inspection;
pub mod kerberos;
pub mod live;
mod login_wait;
pub use login_wait::LoginWait;
pub mod metadata;
pub mod parameters;
pub mod password;
pub mod plan;
pub mod procedure;
pub mod profiler;
pub mod provision;
pub mod schema;
pub mod script;
pub mod sqlcmd;
pub mod store;
use crate::{
    diagnostics::Diagnostics,
    grid::{Column, Grid, Value},
    storage::{Profile, Result, Secret},
};
use futures_util::TryStreamExt;
use mssql_rs::{AuthMethod, Client, ColumnValues as Cell, EncryptionLevel, QueryItem};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Object {
    pub schema: String,
    pub name: String,
    pub columns: Vec<(String, String)>,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Table,
    View,
    Procedure,
    Function,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Database {
    pub name: String,
    pub accessible: bool,
    pub change_key: Option<String>,
    pub owner: String,
    pub status: String,
}

pub fn quote(s: &str) -> String {
    format!("[{}]", s.replace(']', "]]"))
}
impl Object {
    pub fn label(&self) -> String {
        format!("{}.{}", self.schema, self.name)
    }
    pub fn quoted_name(&self) -> String {
        format!("{}.{}", quote(&self.schema), quote(&self.name))
    }
    fn qualified_name(&self) -> Result<String> {
        if !matches!(self.kind, Kind::Table | Kind::View) {
            return Err("Only tables and views support previews.".into());
        }
        Ok(self.quoted_name())
    }
    pub fn preview_sql(&self) -> Result<String> {
        Ok(format!(
            "SELECT TOP ({}) *\nFROM {};",
            browse::SIZE,
            self.qualified_name()?
        ))
    }
}

// Keep the verified certificate snapshot alive until the driver finishes connecting.
pub struct Config {
    driver: mssql_rs::Config,
    diagnostics: Diagnostics,
    _certificate: Option<tempfile::NamedTempFile>,
}
impl std::ops::Deref for Config {
    type Target = mssql_rs::Config;
    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}
impl std::ops::DerefMut for Config {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

pub type Login = fn(&Profile) -> Result<Config>;

pub fn login(profile: &Profile) -> Result<Config> {
    profile.validate()?;
    if profile.kerberos {
        return kerberos::config(profile, || kerberos::check(&Diagnostics::default()));
    }
    if profile.entra.is_some() {
        let token = crate::entra::token(profile)?;
        return authenticated(profile, AuthMethod::aad_token(token.to_string()));
    }
    config(profile, &profile.password()?)
}

fn server_host(p: &Profile) -> &str {
    if p.trust_server_certificate && p.host.eq_ignore_ascii_case("localhost") {
        "127.0.0.1"
    } else {
        &p.host
    }
}

pub fn config(p: &Profile, password: &Secret) -> Result<Config> {
    if !p.uses_password() {
        return Err("This authentication method cannot use SQL passwords.".into());
    }
    authenticated(
        p,
        AuthMethod::sql_server(p.user.clone(), password.to_string()),
    )
}

fn authenticated(p: &Profile, auth: AuthMethod) -> Result<Config> {
    p.validate()?;
    let mut cfg = mssql_rs::Config::new();
    // Keep unchecked localhost connections on loopback regardless of DNS or the hosts file.
    let host = server_host(p);
    cfg.host(host);
    if let Some(instance) = &p.instance {
        cfg.instance_name(instance);
    } else if let Some(port) = p.port {
        cfg.port(port);
    }
    cfg.database(&p.database)
        .authentication(auth)
        .encryption(EncryptionLevel::Required);
    if p.trust_server_certificate {
        cfg.trust_cert();
    }
    let certificate = p
        .server_certificate
        .as_ref()
        .map(|pin| pin.snapshot())
        .transpose()?;
    if let Some(file) = &certificate {
        cfg.trust_cert_ca(file.path());
    }
    Ok(Config {
        driver: cfg,
        diagnostics: Diagnostics::default(),
        _certificate: certificate,
    })
}

const CATALOG: &str = r#"
SELECT o.object_id, s.name, o.name, m.name, t.name, RTRIM(o.type),
       k.pk, k.uq, CAST(CASE WHEN EXISTS (
           SELECT 1 FROM sys.foreign_key_columns f
           WHERE f.parent_object_id=o.object_id AND f.parent_column_id=m.col
       ) THEN 1 ELSE 0 END AS bit), m.output_param, m.is_nullable, m.max_length, m.precision, m.scale,
       TRY_CONVERT(nvarchar(512), ep.value)
FROM sys.objects o JOIN sys.schemas s ON o.schema_id=s.schema_id
OUTER APPLY (
    SELECT c.column_id AS col, c.name, c.user_type_id, CAST(0 AS bit) AS output_param, c.is_nullable,
           c.max_length, c.precision, c.scale
    FROM sys.columns c WHERE c.object_id=o.object_id AND c.is_hidden=0 AND o.type IN ('U','V')
    UNION ALL
    SELECT -p.parameter_id, CASE WHEN p.parameter_id=0 THEN N'RETURNS' ELSE p.name END,
           p.user_type_id, p.is_output, CAST(NULL AS bit), p.max_length, p.precision, p.scale
    FROM sys.parameters p WHERE p.object_id=o.object_id AND o.type NOT IN ('U','V')
) m
LEFT JOIN sys.types t ON m.user_type_id=t.user_type_id
LEFT JOIN sys.extended_properties ep ON ep.class=1 AND ep.major_id=o.object_id
    AND ep.minor_id=m.col AND ep.name=N'MS_Description' AND m.col>0
LEFT JOIN (
    SELECT i.object_id, ic.column_id, MAX(CONVERT(int,i.is_primary_key)) pk,
           MAX(CONVERT(int,i.is_unique_constraint)) uq
    FROM sys.indexes i JOIN sys.index_columns ic
      ON ic.object_id=i.object_id AND ic.index_id=i.index_id
    WHERE (i.is_primary_key=1 OR i.is_unique_constraint=1) AND ic.key_ordinal>0
    GROUP BY i.object_id, ic.column_id
) k ON k.object_id=o.object_id AND k.column_id=m.col
WHERE o.type IN ('U','V','P','PC','FN','IF','TF','FS','FT') AND o.is_ms_shipped=0
ORDER BY s.name, o.name, o.object_id, ABS(m.col);"#;

// Use the same catalog expression when listing and immediately before DDL.
// Database IDs can be reused. Include the exact name, creation time and broker ID.
const CHANGE_KEY: &str = r#"CASE WHEN database_id > 4 AND database_id <> 32767
    AND source_database_id IS NULL AND state = 0 AND is_distributor = 0
    AND HAS_DBACCESS(name) = 1
    THEN CONVERT(nvarchar(64), HASHBYTES('SHA2_256', CONCAT(
        database_id, N':', CONVERT(nvarchar(23), create_date, 121), N':',
        CONVERT(nvarchar(36),service_broker_guid), N':', name)), 2) END"#;

pub async fn databases(client: &mut Client) -> Result<Vec<Database>> {
    let mut stream = client
        .simple_query_compat(format!(
            "SELECT name, HAS_DBACCESS(name), {CHANGE_KEY}, SUSER_SNAME(owner_sid), state_desc
             FROM sys.databases ORDER BY name;"
        ))
        .into_row_stream();
    let mut names = vec![];
    while let Some(row) = stream
        .try_next()
        .await
        .map_err(|_| "Cannot list databases.")?
    {
        if let Some(name) = row
            .get::<&str, _>(0)
            .filter(|s| !s.chars().any(char::is_control))
        {
            names.push(Database {
                name: name.into(),
                accessible: row.get::<i32, _>(1) == Some(1),
                change_key: row.get::<&str, _>(2).map(str::to_owned),
                owner: row.get::<&str, _>(3).unwrap_or("Unknown").into(),
                status: match row.get::<&str, _>(4) {
                    Some("ONLINE") => "Normal",
                    state => state.unwrap_or("Unknown"),
                }
                .into(),
            });
        }
    }
    Ok(names)
}

// Resolve by a quoted, bound identifier. The current database belongs to this
// source's own metadata connection, never to an editor session.
const KEYS: &str = r#"
DECLARE @id int = OBJECT_ID(@P1, N'U');
IF @id IS NULL THROW 50000, 'Table unavailable', 1;
SELECT k.type, k.name, ic.key_ordinal AS ordinal, c.name, NULL AS reference
FROM sys.key_constraints k
JOIN sys.index_columns ic ON ic.object_id=k.parent_object_id AND ic.index_id=k.unique_index_id
JOIN sys.columns c ON c.object_id=ic.object_id AND c.column_id=ic.column_id
WHERE k.parent_object_id=@id AND ic.key_ordinal>0
UNION ALL
SELECT f.type, f.name, fc.constraint_column_id, c.name,
       QUOTENAME(OBJECT_SCHEMA_NAME(fc.referenced_object_id))+N'.'+
       QUOTENAME(OBJECT_NAME(fc.referenced_object_id))+N'.'+
       QUOTENAME(COL_NAME(fc.referenced_object_id,fc.referenced_column_id))
FROM sys.foreign_keys f
JOIN sys.foreign_key_columns fc ON fc.constraint_object_id=f.object_id
JOIN sys.columns c ON c.object_id=fc.parent_object_id AND c.column_id=fc.parent_column_id
WHERE f.parent_object_id=@id
ORDER BY 1,2,3;"#;

pub async fn keys(client: &mut Client, object: &Object) -> Result<Vec<String>> {
    if object.kind != Kind::Table {
        return Err("Select a table.".into());
    }
    let name = format!("{}.{}", quote(&object.schema), quote(&object.name));
    let rows = client
        .query(KEYS, &[&name])
        .await
        .map_err(|_| METADATA)?
        .into_first_result();
    metadata::Section::Keys.entries(&rows)
}

const METADATA: &str = "Cannot read schema. Check metadata permissions.";
const PREVIEW: crate::storage::Error = crate::storage::Error::Preview;
const VALUE: &str = "Cannot display a value of this type.";
pub(crate) const LIMIT: crate::storage::Error = crate::storage::Error::PreviewLimit;

pub async fn catalog(client: &mut Client) -> Result<Vec<Object>> {
    Ok(catalog_with_details(client, None).await?.objects)
}

pub(crate) async fn catalog_with_details(
    client: &mut Client,
    mut details: Option<&mut schema::Details>,
) -> Result<schema::Catalog> {
    let mut stream = client.simple_query_compat(CATALOG).into_row_stream();
    let mut objects: Vec<Object> = Vec::new();
    let mut last = None;
    let mut skipped = None;
    let mut descriptions = std::collections::HashMap::new();
    while let Some(row) = stream.try_next().await.map_err(|_| METADATA)? {
        let text = |i: usize| row.get::<&str, _>(i).map(str::to_owned).ok_or(METADATA);
        let id = row.get::<i32, _>(0).ok_or(METADATA)?;
        // Rows are contiguous by object. Drop the entire object if even one
        // identifier is unsafe, so no partial key or parameter list survives.
        if skipped == Some(id) {
            continue;
        }
        if (1..=4).any(|i| {
            row.get::<&str, _>(i)
                .is_some_and(|s| s.chars().any(char::is_control))
        }) {
            skipped = Some(id);
            if last == Some(id) {
                if let Some(o) = objects.pop() {
                    for col in 0..o.columns.len() {
                        descriptions.remove(&(objects.len(), col));
                    }
                }
                if let Some(details) = &mut details {
                    details.object_ids.pop();
                    details.fields.pop();
                }
            }
            if let Some(details) = &mut details {
                details.partial = true;
            }
            continue;
        }
        if last != Some(id) {
            objects.push(Object {
                schema: text(1)?,
                name: text(2)?,
                kind: match row.get::<&str, _>(5).ok_or(METADATA)? {
                    "U" => Kind::Table,
                    "V" => Kind::View,
                    "P" | "PC" => Kind::Procedure,
                    _ => Kind::Function,
                },
                columns: vec![],
            });
            if let Some(details) = &mut details {
                details.object_ids.push(id);
                details.fields.push(vec![]);
            }
            last = Some(id);
        }
        if row.get::<&str, _>(3).is_none() {
            continue;
        }
        let name = text(3)?;
        if details.is_none()
            && let Some(desc) = row.get::<&str, _>(14).filter(|s| !s.trim().is_empty())
        {
            descriptions.insert(
                (objects.len() - 1, objects.last().unwrap().columns.len()),
                desc.split_whitespace().collect::<Vec<_>>().join(" "),
            );
        }
        let field = schema::Field {
            ty: text(4).ok(),
            primary_key: row.get::<i32, _>(6) == Some(1),
            unique_constraint: row.get::<i32, _>(7) == Some(1),
            foreign_key: row.get::<bool, _>(8) == Some(true),
            output: row.get::<bool, _>(9) == Some(true) && name != "RETURNS",
            nullable: row.get(10),
            max_length_bytes: row.get(11),
            precision: row.get(12),
            scale: row.get(13),
        };
        objects
            .last_mut()
            .unwrap()
            .columns
            .push((name, field.label()));
        if let Some(details) = &mut details {
            details.partial |= field.ty.is_none();
            details.fields.last_mut().unwrap().push(field);
        }
    }
    Ok(schema::Catalog {
        objects,
        omitted_identifiers: skipped.is_some(),
        descriptions,
        ..Default::default()
    })
}

// SQL Server datetime ticks are thirds of a centisecond. Its parser
// accepts rounded milliseconds, not the driver's fractional ticks.
fn legacy_datetime(value: chrono::NaiveDateTime) -> String {
    use chrono::SubsecRound;
    value.round_subsecs(3).to_string()
}

#[test]
fn legacy_datetime_rounds_all_ticks_to_sql_server_milliseconds() {
    let second = chrono::NaiveDate::from_ymd_opt(2025, 3, 5)
        .unwrap()
        .and_hms_opt(12, 23, 34)
        .unwrap();
    for tick in 0..300 {
        let value = second + chrono::Duration::nanoseconds(tick * 1_000_000_000 / 300);
        let expected = second + chrono::Duration::milliseconds((tick * 10 + 1) / 3);
        assert_eq!(legacy_datetime(value), expected.to_string());
    }
}

fn money(v: i64) -> Value {
    Value::Decimal {
        units: v.into(),
        scale: 4,
    }
}

pub(crate) fn value(row: &mssql_rs::Row, i: usize, remaining: usize) -> Result<Value> {
    use Value::{Null, Number, Text};
    Ok(match row.raw_value(i).ok_or(VALUE)? {
        Cell::Null => Null,
        Cell::TinyInt(v) => Number((*v).into()),
        Cell::SmallInt(v) => Number((*v).into()),
        Cell::Int(v) => Number((*v).into()),
        Cell::BigInt(v) => Number(*v),
        Cell::Real(v) => Value::Real(*v),
        Cell::Float(v) => Value::Float(*v),
        Cell::Decimal(v) | Cell::Numeric(v) => {
            if v.scale > 38 || v.magnitude() >= 10_u128.pow(38) {
                return Err(VALUE.into());
            }
            let units = v.magnitude() as i128;
            Value::Decimal {
                units: if v.is_positive { units } else { -units },
                scale: v.scale,
            }
        }
        Cell::Uuid(v) => Text(v.to_string()),
        Cell::Bit(v) => Value::Bit(*v),
        Cell::SmallMoney(v) => money(v.int_val.into()),
        Cell::Money(v) => money(((v.msb_part as i64) << 32) | v.lsb_part as u32 as i64),
        Cell::Date(_) => Text(row.get::<chrono::NaiveDate, _>(i).ok_or(VALUE)?.to_string()),
        Cell::Time(_) => Text(row.get::<chrono::NaiveTime, _>(i).ok_or(VALUE)?.to_string()),
        Cell::DateTime(_) => Text(legacy_datetime(
            row.get::<chrono::NaiveDateTime, _>(i).ok_or(VALUE)?,
        )),
        Cell::SmallDateTime(_) | Cell::DateTime2(_) => Text(
            row.get::<chrono::NaiveDateTime, _>(i)
                .ok_or(VALUE)?
                .to_string(),
        ),
        Cell::DateTimeOffset(_) => Value::Instant(
            row.get::<chrono::DateTime<chrono::FixedOffset>, _>(i)
                .ok_or(VALUE)?,
        ),
        Cell::String(_) | Cell::Json(_) | Cell::Xml(_) => {
            let s = row.get::<&str, _>(i).ok_or(VALUE)?;
            if s.len() > remaining {
                return Err(LIMIT);
            }
            Text(s.to_owned())
        }
        Cell::Vector(vector) => {
            let components = vector.as_f32().ok_or(VALUE)?;
            if !components.iter().all(|v| v.is_finite()) {
                return Err(VALUE.into());
            }
            let text = serde_json::to_string(components).map_err(|_| VALUE)?;
            if text.len() > remaining {
                return Err(LIMIT);
            }
            Text(text)
        }
        Cell::Bytes(bytes) => {
            if bytes.len() > remaining / 2 {
                return Err(LIMIT);
            }
            use std::fmt::Write;
            let mut s = String::from("0x");
            for b in bytes {
                write!(s, "{b:02X}").unwrap();
            }
            Text(s)
        }
    })
}

#[test]
fn vector_results_preserve_components_nulls_and_the_display_budget() {
    use mssql_tds::datatypes::sql_vector::SqlVector;
    for vector in [
        SqlVector::try_from_f32(vec![0.5, -1.0, 2.25]).unwrap(),
        SqlVector::try_from_f16(vec![0.5, -1.0, 2.25]).unwrap(),
    ] {
        let row = mssql_rs::Row::from_tds(&[], vec![Cell::Null, Cell::Vector(vector)]);
        assert_eq!(value(&row, 0, 0).unwrap(), Value::Null);
        let expected = "[0.5,-1.0,2.25]";
        assert_eq!(value(&row, 1, expected.len()).unwrap().raw(), expected);
        assert_eq!(value(&row, 1, expected.len() - 1).unwrap_err(), LIMIT);
    }
}

pub async fn preview(client: &mut Client, obj: &Object) -> Result<Grid> {
    read_grid(client.simple_query_compat(obj.preview_sql()?), obj).await
}

async fn read_grid(mut stream: mssql_rs::compat::QueryStream<'_>, obj: &Object) -> Result<Grid> {
    let mut cols = vec![];
    let mut rows = vec![];
    let mut remaining = 64usize * 1024 * 1024;
    while let Some(item) = stream.try_next().await.map_err(|_| PREVIEW)? {
        match item {
            QueryItem::Metadata(meta) => {
                if !cols.is_empty() {
                    return Err(PREVIEW);
                }
                for col in meta.columns() {
                    let ty = obj
                        .columns
                        .iter()
                        .find(|(name, _)| name == col.name())
                        .map(|c| c.1.clone())
                        .unwrap_or_else(|| format!("{:?}", col.column_type()));
                    cols.push(Column::new(col.name(), &ty, 16));
                }
            }
            QueryItem::Row(row) => {
                if row.len() != cols.len() || rows.len() >= browse::SIZE {
                    return Err(PREVIEW);
                }
                let mut values = vec![];
                for i in 0..row.len() {
                    let v = value(&row, i, remaining)?;
                    let bytes = match &v {
                        Value::Text(s) => s.len(),
                        _ => 8,
                    };
                    remaining = remaining.checked_sub(bytes).ok_or(LIMIT)?;
                    values.push(v);
                }
                rows.push(values)
            }
        }
    }
    if cols.is_empty() {
        return Err(PREVIEW);
    }
    Ok(Grid::new(cols, rows))
}

// A fresh connection per read keeps metadata and preview requests independent.
// Dropping an in-flight read discards its connection, which is never pooled.
pub fn read<T>(profile: &Profile, action: impl AsyncFnOnce(&mut Client) -> Result<T>) -> Result<T> {
    read_using(profile, login, action)
}

pub fn read_using<T>(
    profile: &Profile,
    login: Login,
    action: impl AsyncFnOnce(&mut Client) -> Result<T>,
) -> Result<T> {
    read_cancellable(profile, login, CancellationToken::new(), action)
}

pub fn profile_test_login(profile: &Profile, diagnostics: &Diagnostics) -> Result<Config> {
    if !profile.kerberos {
        return login(profile);
    }
    profile.validate()?;
    let mut cfg = kerberos::config(profile, || kerberos::check(diagnostics))?;
    cfg.diagnostics = diagnostics.clone();
    Ok(cfg)
}

pub fn read_cancellable<T>(
    profile: &Profile,
    login: impl FnOnce(&Profile) -> Result<Config>,
    stop: CancellationToken,
    action: impl AsyncFnOnce(&mut Client) -> Result<T>,
) -> Result<T> {
    with_connection_until(
        profile,
        login,
        stop,
        profile.editor.connect_timeout(),
        "SQL read timed out. Connection discarded.",
        action,
    )
}

pub fn test_profile(profile: &Profile, password: &Secret) -> Result<()> {
    if profile.uses_password() {
        return connection_test::run_cancellable(
            config(profile, password)?,
            &profile.database,
            CancellationToken::new(),
            profile.editor.connect_timeout(),
        )
        .map_err(|failure| failure.reason);
    }
    with_connection(
        profile,
        login,
        profile.editor.connect_timeout(),
        "Connection test timed out.",
        async |_| Ok(()),
    )
}

fn with_connection<T>(
    profile: &Profile,
    login: impl FnOnce(&Profile) -> Result<Config>,
    limit: Duration,
    timeout: &'static str,
    action: impl AsyncFnOnce(&mut Client) -> Result<T>,
) -> Result<T> {
    with_connection_until(
        profile,
        login,
        CancellationToken::new(),
        limit,
        timeout,
        action,
    )
}

pub(crate) fn with_connection_until<T>(
    profile: &Profile,
    login: impl FnOnce(&Profile) -> Result<Config>,
    stop: CancellationToken,
    limit: Duration,
    timeout: &'static str,
    action: impl AsyncFnOnce(&mut Client) -> Result<T>,
) -> Result<T> {
    if stop.is_cancelled() {
        return Err("SQL read cancelled.".into());
    }
    let cfg = login(profile)?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "Cannot start SQL worker.")?
        .block_on(async {
            let work = async {
                let mut db = Client::connect(&cfg).await.map_err(|e| {
                    if profile.uses_password()
                        && let mssql_rs::Error::Tds(err) = &e
                        && let Some(message) = password::reason(err)
                    {
                        return message;
                    }
                    if cfg.diagnostics.enabled()
                        && let mssql_rs::Error::Tds(error) = &e
                    {
                        kerberos::diagnose(&cfg.diagnostics, error);
                    }
                    kerberos::connection_error(
                        profile.kerberos,
                        e,
                        "Connection failed. Check host, TLS, database and login.",
                    ).into()
                })?;
                if !db
                    .inner_mut()
                    .database()
                    .eq_ignore_ascii_case(&profile.database)
                {
                    return Err("Unexpected database after login.".into());
                }
                action(&mut db).await
            };
            tokio::select! {
                biased;
                _ = stop.cancelled() => Err("SQL read cancelled.".into()),
                result = tokio::time::timeout(limit, work) => result.map_err(|_|crate::storage::Error::Timeout(timeout))?,
            }
        })
}
