# Agentic use

Ask an AI agent how two tables relate, trace a failed invoice or review a proposed index in Radverk. Start with **metadata**. The agent can follow foreign keys without reading customer rows.

[Install Radverk](getting-started.md) and use a real SQL Server test database. The interactive demo returns fixed sample rows. Agent commands connect to the database in the selected profile.

## Choose a starting point

- [Explain selected SQL](agent-tui.md#share-selected-context) with a masked preview in the offline demo.
- [Connect a local agent in Rex](rex.md) or [pair an MCP client](agent-tui.md#pair-through-mcp).
- [Review a proposal](agent-review.md) before deciding whether to run it.
- For database questions, start with the dedicated login below.

## Set up a target

Run these steps yourself. The example uses a profile called `billing` for the `Billing` database in `DEV`. Substitute your own test server, database and dedicated SQL login. If you already have a [profile with a saved SQL password](agent-permissions.md), skip profile creation and [check whether the password needs upgrading](agent-permissions.md#upgrade-a-saved-password).

1. Create the profile using the command for your OS. Enter the password at Radverk's hidden prompt. Keep it out of prompts to your agent.

    **macOS** uses Keychain.

    ```sh
    radverk profile add billing DEV --host sql.example.test --port 1433 --database Billing --user billing_reader
    ```

    **Linux** needs an unlocked desktop keyring with Secret Service.

    ```sh
    radverk profile add billing DEV --host sql.example.test --port 1433 --database Billing --user billing_reader --secret-service
    ```

2. Test the login, then grant metadata access to this profile. Use an interactive terminal. Check the target and type `billing` when prompted. Profiles start private. Metadata may include SQL definitions visible to that login.

    ```sh
    radverk profile test billing &&
      radverk profile access billing metadata &&
      radverk profile list --json
    ```

3. Verify the profile, database, environment and access level in the list. A newly enabled profile appears as an entry like this in `data`.

    ```json
    {"profile":"billing","database":"Billing","environment":"DEV","access":"metadata"}
    ```

If the list is empty or the target differs, [check the setup](agent-troubleshooting.md) before continuing. To remove future access, run `radverk profile access billing off`.

## Ask the first question

> On profile `billing` in DEV, use metadata only. How are customers, invoices and delivery attempts related in Billing? Show the foreign keys and tell me if any relationship is missing or ambiguous.

The [Radverk skill](agent-skill.md#how-the-agent-chooses-a-connection) uses MCP or CLI in standard sessions. Inside Rex or a compatible session, it prefers the [Block API](rex.md#approve-database-access-in-rex). For a [CLI investigation](agent-cli.md), try the following command.

```sh
radverk context "customer invoice" --profile billing -d Billing --budget 2000 --json
```

In the [synthetic example](#reproduce-the-billing-example), `data.joins` connects `Invoices.CustomerId` to `Customers.Id` and `InvoiceQueue.InvoiceId` to `Invoices.Id`. Check `ok`, `target` and `partial`. If a join is missing, [follow up within the metadata budget](agent-skill.md#recover-missing-schema-metadata). The agent should never infer a join from similar column names alone.

## Choose how the agent works

| I want to… | Start here |
| --- | --- |
| Run a command from a shell or script | [CLI commands and JSON responses](agent-cli.md) |
| Connect an AI agent that supports MCP | [Configure the local MCP server](agent-mcp.md) |
| Give my agent a repeatable investigation workflow | [Install the Radverk skill](agent-skill.md) |
| Allow a limited read or withdraw access | [Permissions and security](agent-permissions.md) |
| Share a selection or monitor a client | [Pair a local agent with the TUI](agent-tui.md) |
| Inspect, edit or reject SQL from a paired agent | [Review a proposed change](agent-review.md) |

## Try a real workflow

### Review database design

> Review the design of Billing on the approved `billing` DEV profile. Use metadata only. Sample customer management and invoice delivery. Which rules does the schema enforce, and which does the application assume? Identify gaps in the evidence. Leave the database unchanged.

Start with `radverk profile list --json` or MCP `list_profiles`. Stop if the profile, database or environment differs. If you have no table name or search term, start with [`radverk overview`](agent-cli.md#review-a-database-without-a-search-term) or [MCP `overview`](agent-mcp.md#review-a-database). Choose a central table per workflow and follow its foreign keys to both parent and detail tables. In the billing example, `dbo.Invoices` links a customer to the delivery queue.

Use [at most two follow-ups](agent-skill.md#recover-missing-schema-metadata) across both tools. If context shows the customer relationship but you still need the invoice and queue indexes, [request both in one CLI call](agent-cli.md#describe-several-objects-or-select-fields).

```sh
radverk context "customer invoice" --profile billing -d Billing --budget 2000 --json
radverk describe dbo.Invoices dbo.InvoiceQueue --fields indexes --budget 2000 --profile billing -d Billing --json
```

Alternatively, use [MCP](agent-mcp.md) `get_context` with the same terms, target and 2,000-byte budget. If all three tables need further inspection, request the missing fields in one `describe_objects` call.

```json
{"profile":"billing","database":"Billing","names":["dbo.Customers","dbo.Invoices","dbo.InvoiceQueue"],"fields":["columns","foreign_keys","indexes"],"budget":2000}
```

Check the returned target, `partial` and each requested object for errors or omissions. Name the workflows and objects sampled and explain any visibility limits. Even a complete response for these three tables covers only a sample.

- **Relationships.** Compare primary keys, foreign keys and nullable columns with the migrations, ORM mappings and queries you have. If a query expects one match, which table enforces uniqueness? Does the key include the right tenant or account?
- **Repeated values.** An address copied when an invoice is issued and used on reprints preserves history. If two screens edit separate copies of the current address, check how the writes stay in sync.
- **Possible index overlap.** Compare key order, included columns, uniqueness and disabled status. A filtered index needs further evidence because the response omits the predicate. Index counts alone cannot show that writes are slow or an index is safe to drop.

Report schema facts, behavior reproduced in a separate test, suspected risks and incidents observed on the named target separately. Try the [offline design review exercise](agent-skill.md#try-an-offline-design-review) to check how your agent handles missing evidence.

### Investigate a failed delivery

> Use the approved read profile `billing` and investigate why invoice 501 was never delivered. Return the number of attempts and the last error. Stop if access is denied.

With [read access](agent-permissions.md#enable-reads-deliberately), the [billing query](agent-cli.md#investigate-invoice-501) finds three attempts, a null sent time and “Mailbox unavailable”. This identifies the recorded failure. It does not establish why the mailbox was unavailable.

### Compare DEV and STAGE

> Compare the schema of `dev` with `stage`. Which procedures, columns and indexes would need to change in STAGE to match DEV? Report any gaps in the comparison. Do not deploy anything.

Use two approved profiles and the [DacFx helper](agent-cli.md#trace-a-procedure-and-compare-schemas). The direction matters. An index listed as an addition is missing on the target.

### Review a slow query

> Inspect the query and plan summary I shared. Explain which operation might be expensive. If an index would help, propose it for review in Radverk and describe the write overhead.

[Pair a local client](agent-tui.md) and preview the SQL selection and plan summary before sharing. If the plan is in another tab, have the client read the SQL before you replace the share with the plan summary. [Review the proposed SQL](agent-review.md) against the active database. You can reject it without executing it.

## Reproduce the billing example

On Linux, use a local Docker Engine with `linux/amd64` support (emulation on ARM64), stable Rust, OpenSSL development files, Python with `pexpect`, `dbus-run-session`, GNOME Keyring and `secret-tool` (Ubuntu package `libsecret-tools`). Each command starts a fresh SQL Server 2022 Developer container on loopback and removes it after the test. Run these commands only if you accept Microsoft's SQL Server Developer license terms.

```sh
docker pull --platform linux/amd64 mcr.microsoft.com/mssql/server:2022-latest
ACCEPT_EULA=Y python3 scripts/test-mssql.py --agent-cli
```

The runner uses a private keyring and a synthetic Billing database. It checks the failed delivery for invoice 501, three attempts and a mailbox error. It reports call count, elapsed time and response size for separate discovery, batch description, context and the evidence query. It also checks estimated plans, private profiles, PROD restrictions, locked and session-only credentials, and revocation. Direct SQL probes verify that the reader cannot update the queue or read a hidden column through an alias.

To exercise MCP and live schema comparison, also install the .NET 10 SDK and run the following under the same license terms.

```sh
ACCEPT_EULA=Y python3 scripts/test-mssql.py --agent-mcp
```

The runner compares two temporary databases in both directions. It checks that CLI and MCP overviews agree with limited visibility, composite keys, overlapping indexes and small budgets. It compares CLI and MCP descriptions for single objects, batches, mixed errors and small budgets. It also checks query parity, restricted definitions, catalog changes and revocation. It repeats context, search, batch description and join discovery with a cold cache, a warm cache and forced refresh on every call. Each pass reports elapsed time, bytes of JSON-RPC replies, successful SQL logins and application-level SQL round trips. Counts include resets and visibility checks. They exclude transport packets and TLS negotiation.

To exercise the approval flow on Linux, also install the Python `pyte` package and run the following under the same license terms.

```sh
ACCEPT_EULA=Y python3 scripts/test-mssql.py --agent-tui
```

The test drives an 80×24 terminal and two MCP clients against a disposable database. It verifies private sharing, rejection and repeated proposal IDs. Revoking access during review blocks confirmation. After access is restored and the operator confirms again, a separate SQL session checks that only the edited index was created and the rows are unchanged. Only the operator's SQL login has ALTER on the test table. The agent grant is metadata only.
