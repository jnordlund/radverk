# Agentic use

Ask an AI agent how two tables relate, trace a failed invoice or review a proposed index in Radverk. Start with **metadata**. The agent can follow foreign keys without reading customer rows.

[Install Radverk](getting-started.md) and use a real SQL Server test database. The interactive demo returns fixed sample rows. Agent commands connect to the database in the selected profile.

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

An agent with shell access can answer with [one CLI call](agent-cli.md). You can also try it yourself.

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

The runner uses a private keyring and a synthetic Billing database. It checks the failed delivery for invoice 501, three attempts and a mailbox error. It reports call count, elapsed time and response size for separate discovery, context and the evidence query. It also checks estimated plans, private profiles, PROD restrictions, locked and session-only credentials, and revocation. Direct SQL probes verify that the reader cannot update the queue or read a hidden column through an alias.

To exercise MCP and live schema comparison, also install the .NET 10 SDK and run the following under the same license terms.

```sh
ACCEPT_EULA=Y python3 scripts/test-mssql.py --agent-mcp
```

The runner compares two temporary databases in both directions. It checks query parity, restricted definitions, catalog changes and revocation. It repeats context, search, batch description and join discovery with a cold cache, a warm cache and forced refresh on every call. Each pass reports elapsed time, bytes of JSON-RPC replies, successful SQL logins and application-level SQL round trips. Counts include resets and visibility checks. They exclude transport packets and TLS negotiation.

To exercise the approval flow on Linux, also install the Python `pyte` package and run the following under the same license terms.

```sh
ACCEPT_EULA=Y python3 scripts/test-mssql.py --agent-tui
```

The test drives an 80×24 terminal and two MCP clients against a disposable database. It verifies private sharing, rejection and repeated proposal IDs. Revoking access during review blocks confirmation. After access is restored and the operator confirms again, a separate SQL session checks that only the edited index was created and the rows are unchanged. Only the operator's SQL login has ALTER on the test table. The agent grant is metadata only.
