# Agentic use

[Install Radverk](getting-started.md) and start with **metadata** to follow foreign keys without reading rows. The [offline demo](getting-started.md#start-the-demo) uses samples. Agent database commands connect to the selected SQL Server profile.

## Choose a starting point

- [Explain selected SQL](agent-tui.md#share-selected-context) with a masked preview in the offline demo.
- [Connect a local agent in Rex](rex.md) or [pair an MCP client](agent-tui.md#pair-through-mcp).
- [Review a proposal](agent-review.md) before deciding whether to run it.
- For database access, use the dedicated login below. [Rex also requires session approval](rex.md#approve-database-access-in-rex).

## Set up a target

Use a dedicated test login. This example connects profile `billing` to `Billing` in `DEV`. If you have a [saved password](agent-permissions.md#upgrade-a-saved-password), start at step 2.

1. Substitute your server and login. Enter the password only at Radverk’s hidden prompt.

    **macOS** uses Keychain.

    ```sh
    radverk profile add billing DEV --host sql.example.test --port 1433 --database Billing --user billing_reader
    ```

    **Linux** needs an unlocked desktop keyring with Secret Service.

    ```sh
    radverk profile add billing DEV --host sql.example.test --port 1433 --database Billing --user billing_reader --secret-service
    ```

2. Test the login. Check the target and type `billing` to authorize metadata, including visible SQL definitions.

    ```sh
    radverk profile test billing &&
      radverk profile access billing metadata &&
      radverk profile list --json
    ```

3. Check all four fields in `data`.

    ```json
    {"profile":"billing","database":"Billing","environment":"DEV","access":"metadata"}
    ```

If the list is empty or the target differs, [check the setup](agent-troubleshooting.md) before continuing. To remove future access, run `radverk profile access billing off`.

## Ask the first question

> On profile `billing` in DEV, use metadata only. How are customers, invoices and delivery attempts related in Billing? Show the foreign keys and tell me if any relationship is missing or ambiguous.

The [skill](agent-skill.md#how-the-agent-chooses-a-connection) chooses the connection. For the [CLI](agent-cli.md), run

```sh
radverk context "customer invoice" --profile billing -d Billing --budget 2000 --json
```

In the [synthetic example](#reproduce-the-billing-example), `data.joins` connects `Invoices.CustomerId` to `Customers.Id` and `InvoiceQueue.InvoiceId` to `Invoices.Id`. Check `ok`, `target` and `partial`. If a join is missing, [follow up within the metadata budget](agent-skill.md#recover-missing-schema-metadata). The agent should never infer a join from similar column names alone.

## Choose how the agent works

- [CLI and JSON](agent-cli.md) · [MCP configuration](agent-mcp.md) · [Agent skill](agent-skill.md)
- [Permissions](agent-permissions.md) · [Share and monitor](agent-tui.md) · [Review proposed SQL](agent-review.md)

## Try a real workflow

### Review database design

> On the billing DEV profile, review invoice delivery using metadata only. Which rules does the schema enforce and which does the application assume?

Verify the target with `radverk profile list --json` or MCP `list_profiles`. Stop on a mismatch. Without a starting table, use [CLI overview](agent-cli.md#review-a-database-without-a-search-term) or [MCP overview](agent-mcp.md#review-a-database). Follow foreign keys from `dbo.Invoices`. [Request both indexes together](agent-cli.md#describe-several-objects-or-select-fields) within the [follow-up limit](agent-skill.md#recover-missing-schema-metadata).

```sh
radverk context "customer invoice" --profile billing -d Billing --budget 2000 --json
radverk describe dbo.Invoices dbo.InvoiceQueue --fields indexes --budget 2000 --profile billing -d Billing --json
```

Alternatively, use [MCP](agent-mcp.md) `get_context` with the same terms, target and 2,000-byte budget. If all three tables need further inspection, request the missing fields in one `describe_objects` call.

```json
{"profile":"billing","database":"Billing","names":["dbo.Customers","dbo.Invoices","dbo.InvoiceQueue"],"fields":["columns","foreign_keys","indexes"],"budget":2000}
```

Check `target`, `partial`, missing objects and individual errors. Compare keys and nullability with the application’s assumptions. Review index order, included columns and uniqueness. Filter predicates may be missing. A sample cannot establish that an index is safe to drop. [Try the offline exercise](agent-skill.md#try-an-offline-design-review).

### Investigate a failed delivery

With [read access](agent-permissions.md#enable-reads-deliberately), [investigate invoice 501](agent-cli.md#investigate-invoice-501). The example records three attempts and a final “Mailbox unavailable” error. The cause remains unknown.

### Compare DEV and STAGE

[Compare schemas](agent-cli.md#trace-a-procedure-and-compare-schemas) using two approved profiles and DacFx. With DEV as source and STAGE as target, an addition means STAGE lacks that object.

### Review a slow query

[Pair a client](agent-tui.md) and preview the SQL and plan summary before sharing. If they use different tabs, let the client read each share before replacing it. [Review proposed changes](agent-review.md) on the intended database.

## Reproduce the billing example

On Linux, use a local Docker Engine with `linux/amd64` support (emulation on ARM64), stable Rust, OpenSSL development files, Python with `pexpect`, `dbus-run-session`, GNOME Keyring and `secret-tool` (Ubuntu package `libsecret-tools`). Each command starts a fresh SQL Server 2022 Developer container on loopback and removes it after the test. Run these commands only if you accept Microsoft's SQL Server Developer license terms.

```sh
docker pull --platform linux/amd64 mcr.microsoft.com/mssql/server:2022-latest
ACCEPT_EULA=Y python3 scripts/test-mssql.py --agent-cli
```

The example uses a private keyring and a synthetic Billing database.

To exercise MCP and live schema comparison, also install the .NET 10 SDK and run the following under the same license terms.

```sh
ACCEPT_EULA=Y python3 scripts/test-mssql.py --agent-mcp
```

This compares two temporary databases in both directions.

To exercise the approval flow on Linux, also install the Python `pyte` package and run the following under the same license terms.

```sh
ACCEPT_EULA=Y python3 scripts/test-mssql.py --agent-tui
```

The terminal example uses two MCP clients and a disposable database. Only the operator has ALTER permission.
