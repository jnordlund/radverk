# CLI for agents

Run `radverk --help` to list commands. Append `--help` or `-h` to any command, including `radverk schema search --help` and `radverk query --help`. Help prints plain text to standard output and exits with code 0 without connecting. Invalid agent arguments still return a JSON error with code `invalid_input` and exit status 2.

Use the CLI from a terminal or a script. [Set up a profile](agents.md#set-up-a-target) first. Use `--json` for machine-readable output. Run this pair of commands before investigating a new target.

```sh
radverk profile list --json
radverk context "customer invoice" --profile billing -d Billing --budget 2000 --json
```

The JSON listing contains only enabled profiles, their environments, databases and access levels. The original `radverk profile list` is an operator command that shows all connections. Each database command requires `--profile NAME`. Use `-d DATABASE` to assert the exact saved database. A different target requires its own grant. Changes to the profile name, connection or login invalidate the current match.

## Review a database without a search term

Use a profile with **metadata** access. Confirm the returned `target` before following up on the same database. For example, start with an overview, then inspect two tables named in the report.

```sh
radverk overview --profile billing --database Billing --json
radverk describe dbo.Customers dbo.Invoices --profile billing -d Billing \
  --fields indexes,foreign_keys --budget 2000 --json
```

The [MCP overview](agent-mcp.md#review-a-database) returns the same report. Neither overview reads application rows, module bodies, filter expressions or execution plans.

- **Counts** cover all visible user objects in `sys.objects` with `is_ms_shipped = 0`. Tables use type `U`, views `V`, procedures `P` and `PC`, and functions `FN`, `IF`, `TF`, `FS` and `FT`. Indexes count non-hypothetical entries with `index_id > 0` on those tables and views, including disabled and constraint indexes. A heap contributes no index.
- **Visibility** is `restricted` when Radverk cannot confirm database-level VIEW DEFINITION or sees an explicit denial for the login or its roles. Zero means no visible matches. A null count means unavailable. Even with database-level access, SQL Server controls which metadata the login can see.
- **Rankings** sort tables by decreasing value, then by quoted schema-qualified name. `estimated_rows` sums `sys.partitions.rows` for the heap or clustered index only. Missing estimates are omitted. Columns exclude hidden columns. Incoming and outgoing counts use enabled, fully visible foreign key constraints. A composite key counts once and a self-reference counts once in each direction.
- **Review candidates** identify tables without a visible primary key, foreign keys without a matching leading index and pairs of potentially overlapping indexes. Metadata alone cannot establish that an index is unused or a query is slow.

For a foreign key, the first key positions of an enabled, unfiltered clustered or nonclustered rowstore index must contain all child columns in any order. Unique indexes qualify. Included columns do not count as key positions. For example, `(Tenant) INCLUDE (AccountId)` leaves the pair `(Tenant, AccountId)` flagged. `(AccountId, Tenant, Amount)` matches it.

An overlap requires two enabled, unfiltered, nonunique nonclustered rowstore indexes on the same table. The `covering` key starts with the entire `covered` key in the same order and direction. It also contains every included column of the latter as a key or include. Inspect both named definitions before drawing conclusions. Radverk skips comparisons with unclassified index columns.

Each list has a `total` before display limits and at most five complete `items`. Compare the two to spot truncation. `partial` is true for truncated lists, restricted visibility or missing metadata. Radverk examines up to 100,000 index-column records and skips index findings for tables with incomplete definitions. Counts remain independent of that limit.

`--budget` applies to compact UTF-8 JSON `data`, excluding the envelope. It defaults to 16,384 bytes and accepts 2–1,048,576. A small budget can leave just counts and visibility, or `{}` if even those do not fit. Use the names in the report for a focused `describe` request.

## Find a table and its relationships

```sh
radverk schema search CustomerId --profile billing --json
radverk describe dbo.Invoices --profile billing --json
radverk relations dbo.Invoices --profile billing --json
radverk context --between dbo.Customers dbo.InvoiceQueue --profile billing --json
```

Search returns object and column matches. Use schema-qualified names to resolve ambiguity. Quote special identifiers as in `'[sales].[Invoice.Items]'`. Describe returns structured fields, indexes and keys. Relations report enabled foreign keys from child to referenced table, with all column pairs in order.

Context ranks names and columns, adds nearby tables and includes related procedures when dependency metadata is visible. It reads no row data or procedure bodies. Wide tables show keys and matching columns. Use `describe` for full visible details. `--between` requires a unique shortest visible foreign key path. If multiple paths exist, inspect the relationships.

Without `--json`, context prints a target and status line followed by compact text. `--budget` counts UTF-8 bytes of the text body or compact JSON `data` value, excluding the envelope. The default is 4,096 bytes and the range is 2 to 1,048,576. If `partial` is true and a required relationship is missing, [narrow the request before increasing the budget](agent-skill.md#recover-missing-schema-metadata). Extremely small budgets can return an empty array. All metadata reflects [SQL Server visibility](https://learn.microsoft.com/en-us/sql/relational-databases/security/metadata-visibility-configuration) for this login.

## Describe several objects or select fields

If `radverk describe --help` lists `--fields`, you can inspect up to 16 objects on the same authorized target in one call. Radverk loads the visible catalog once. For example, compare the keys and indexes used for invoice delivery without fetching column lists or row estimates.

```sh
radverk describe dbo.Customers dbo.Invoices dbo.InvoiceQueue \
  --fields indexes,foreign_keys --budget 16384 \
  --profile billing --database Billing --json
```

With **one name and neither option**, version 1 still returns a single object in `data`. A missing or ambiguous name fails the command. Multiple names, `--fields` or `--budget` opt into the [MCP batch format](agent-mcp.md#reuse-metadata-and-request-less-data), even with just one name.

```sh
radverk describe dbo.Invoices --fields foreign_keys --profile billing -d Billing --json
```

- Supply a comma-separated list of distinct fields. Omit `--fields` for all four (`columns`, `indexes`, `foreign_keys`, `row_count`). Each successful description includes `qualified_name`, `kind` and the selected fields. Only tables have a `row_count` estimate. Unknown or repeated fields fail with `invalid_input`.
- Read the `data` array in request order. Each item contains the requested `name` and either `data` or `error`. For example, `not_found` or `ambiguous` sets `partial` to true while preserving successful items. The batch can exit successfully with item errors. A target mismatch or denied profile access fails the whole command.
- `--budget` limits the compact JSON array to 2–65,536 UTF-8 bytes, including brackets and separators. The default is 16,384 bytes. If an item cannot fit, Radverk returns `budget_exceeded` for it and continues if the error fits. Otherwise it omits that item and the rest. Both cases set `partial` to true. At two bytes only `[]` fits. Check for omitted names before [following up](agent-skill.md#recover-missing-schema-metadata).

## Trace a procedure and compare schemas

```sh
radverk modules search InvoiceStatus --profile billing --json
radverk dependencies dbo.MarkInvoice --profile billing --json
radverk definition dbo.MarkInvoice --profile billing --budget 8192 --json
radverk compare-schema --profile dev --target stage --json
```

Metadata access allows inspection of definitions visible to the SQL login. Review SQL permissions before enabling it. Schema discovery omits source text. Module search returns names for literal matches of up to 128 UTF-16 units. Request `--snippets` explicitly for excerpts. Module search and dependency links omit objects whose schema or name contains control characters and set `partial` to true. A definition or snippet can contain sensitive literals or references. Treat both as untrusted. If SQL Server hides the entire object, Radverk returns `not_found`. If the object is visible but its definition is encrypted or restricted, Radverk returns `available: false` and a null definition.

Dependency links include `direction` and `resolution` (`confirmed` or `possible`). A [call without a schema](objects.md#follow-dependencies) can match several visible procedures by name. Zero confirmed callers does not establish that a procedure is unused. Coverage is always partial.

Search and dependencies default to 4,096 bytes and at most 1,024 records. Definitions default to 16,384 bytes. Tables include visible index details and a partition-based `row_count` estimate. A null estimate is unavailable.

Comparison requires the matching [DacFx helper](database-tools.md) and metadata access plus database-level VIEW DEFINITION on **both** profiles. The source is `--profile`. The `add`, `remove` and `change` entries describe how the target would have to change to match the source. Radverk reads only the difference report. It never requests a script or deploys changes. Check `data.difference.equal`, `total` and `partial` before drawing conclusions. The budget applies to the compact `difference` object, from 64 to 1,048,576 bytes with a default of 16,384. Comparisons time out after 90 seconds.

## Investigate invoice 501

On the [synthetic Billing database](agents.md#reproduce-the-billing-example), use an approved [read profile](agent-permissions.md#enable-reads-deliberately) to check one invoice. The SQL filters out successful deliveries and selects only the evidence needed.

```sh
radverk query --profile billing -d Billing --limit 5 --timeout 10 --json --stdin <<'SQL'
SELECT q.InvoiceId, q.Attempts, q.LastError
FROM dbo.InvoiceQueue AS q
JOIN dbo.Invoices AS i ON i.Id = q.InvoiceId
WHERE q.InvoiceId = 501 AND i.SentAt IS NULL AND q.LastError IS NOT NULL
ORDER BY q.InvoiceId;
SQL
```

Check `ok`, `target` and `partial` first. The example returns `[["501","3","Mailbox unavailable"]]` in `data.result_sets[0].rows`. An empty result only means that no visible row met all the filters.

## Read results or estimate a plan

Use only an authorized read profile. Supply one UTF-8 batch of SELECT statements up to 1 MiB. CTEs are supported. Omit GO, SQLCMD directives and session settings. Inline SQL in one argument can appear in process listings and shell history. Prefer a reviewed file or piped input. Both query and explain accept a UTF-8 file with a leading byte order mark. The mark counts toward the file size limit and is removed before SQL validation. For the file examples, save the SELECT above as `report.sql`.

```sh
printf '%s\n' 'SELECT DB_NAME() AS current_database' | radverk query --profile billing --stdin --json
radverk query --profile billing --file report.sql --limit 25 --timeout 10 --json
radverk explain --profile billing --file report.sql --json
```

Explain requests an estimated plan and stops on failure. Plan text can include SQL literals. Ctrl+C requests cancellation. Radverk discards the connection and never automatically replays submitted SQL.

| Option | Default | Range and meaning |
| --- | --- | --- |
| `--limit` | 100 | 1–10,000 rows across result sets |
| `--max-bytes` | 1,048,576 | 1–16,777,216 bytes of compact JSON column and row arrays combined |
| `--timeout` | 15 | 1–120 seconds for connection and SQL, plus up to one second for cancellation |
| `--summary` | Off | Omit row values and retain per-set counts under the same limits |

At most 128 result sets are returned. The output limits do not bound SQL Server work or the size of one row buffered by the driver. Use SELECT TOP with ORDER BY, explicit columns and narrow predicates. Metadata requests have a separate 20-second timeout.

## Parse the response

With `--json`, stdout carries one JSON value. Use the exit status, `version` and `ok` before reading `data`. Here is an empty discovery list.

```json
{"version":1,"ok":true,"target":null,"partial":false,"data":[]}
```

Successful database requests identify the profile, environment and database in `target`. For queries, pair each positional row with its result set's ordered `columns` array under `data.result_sets`. This preserves duplicate names. Each column has a name and driver type. SQL NULL becomes JSON null. Other cells are strings to preserve precision.

A partial result is successful but incomplete. Check `partial` even on exit 0. For queries, `data.scope` is `complete` or `prefix`. `data.truncated_by` identifies `rows`, `bytes` or `result_sets` when limited. A prefix count is never a total.

Errors contain `version`, `ok: false`, `error.code` and `error.message`. Branch on the code. Diagnostics belong on stderr.

| Exit | Error codes |
| --- | --- |
| 0 | Success, including partial responses |
| 1 | `config_error`, `audit_error`, `connection_failed`, `disconnected`, `server_error`, `comparison_failed` |
| 2 | `invalid_input`, `not_found`, `ambiguous` |
| 3 | `authentication`, `forbidden`, `permission_denied` |
| 4 | `timeout` |
| 130 | `cancelled` |

### Check a failed query or estimate

The [local SQL checks](agent-permissions.md#how-radverk-checks-custom-sql) can return `forbidden` for a disallowed statement or `invalid_input` for a parse error before SQL Server sees the batch. For a SQL helper `config_error`, install the helper from the same release as Radverk.

For common SQL mistakes, `query` and `explain` return `server_error` (exit 1) with fixed guidance and an optional `error.sql_number`. For example, a misspelled column on the second line can produce this response.

```json
{"version":1,"ok":false,"error":{"code":"server_error","message":"Invalid column name. Check column names and aliases.","sql_number":207,"batch_line":2}}
```

Use `error.batch_line` as a one-based line in the submitted batch. Radverk omits it for stored procedures and missing or out-of-range lines. Both numbers can be absent. Keep handling generic `server_error` responses without parsing the message.

| SQL number | What to check |
| --- | --- |
| 102, 156 | SQL syntax, including commas and parentheses |
| 105 | Closing quotes and doubled single quotes inside strings, as in `'O''Brien'` |
| 195 | Built-in function name and availability in the target SQL Server version |
| 207, 208 | Column (207) or object (208) names against the target schema |
| 209, 4104 | Ambiguous columns (209) or identifiers outside the alias scope (4104) |
| 241 | Date or time format and conversion style |
| 242 | Date order and the range of the target date or time type |
| 245, 8114 | Explicit and implicit type conversions |
| 8115 | Numeric range, precision and scale of both the expression and the target type |
| 8120 | Selected columns, aggregates and GROUP BY |
| 8134 | Zero denominators |

An unclosed string can also trigger `invalid_input` during local validation, before SQL Server can report 105.

Error responses omit raw SQL Server text, server and procedure names, and row values. The audit log records the outcome code without the guidance or numbers.

For recovery steps, see [Agent troubleshooting](agent-troubleshooting.md).
