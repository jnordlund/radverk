# Radverk 0.5.0

## Native ARM64 Linux support

- Install Radverk on ARM64 Linux with the same [installation command](https://jnordlund.github.io/radverk/docs/getting-started/#linux) as on x86-64. The installer selects the matching binary and .NET runtime. SQL formatting and BACPAC/DACPAC tools run natively on both architectures.
- For an offline ARM64 installation, download `radverk-linux-aarch64.sh`. On Arch Linux ARM, use `PKGBUILD-aarch64` with the matching archive. The existing x86-64 filenames and update command are unchanged.
- Both Linux builds require glibc 2.34 or newer. Local SQL Server containers still require amd64 emulation on ARM64. Connecting to a remote SQL Server needs no emulation.

## Verification

- GitHub Actions now tests installation, updates, the demo, clipboard and keyring on both Linux architectures. The release workflow checks all ten Linux files against their Sigstore attestations.
- The SQL Server integration suite now uses Microsoft's Rust driver throughout. New tests cover large BACPAC transfers and cancelling native backups and restores in progress.

# Radverk 0.4.1

## Review and confirmation

- After you resize the terminal or scroll a SQL review, Radverk enables approval only when the current page shows SQL and the confirmation button. If the SQL cannot be displayed, approval stays disabled.
- Creating a database, importing or exporting a BACPAC and creating a table from CSV now require the review to appear before you can confirm.
- When a dialog opens, closes or switches to a review step, clicks on controls from the previous screen no longer carry over. This also applies when a background job opens the review.

## Maintenance

The terminal UI now groups rendering, input handling and tests by feature. Existing profiles, keyboard shortcuts, CLI commands and MCP tools work as before. No migration is needed when upgrading from 0.4.0.

# Radverk 0.4.0

## Work with a coding agent

- Find tables, columns and foreign keys from the command line. For example, `radverk context "customer invoice" --profile billing --budget 2000 --json` returns relevant objects and join predicates within a byte budget. Check `partial` before relying on the result.
- Run bounded reads with `radverk query` or request an estimated plan with `radverk explain`. Both accept SQL from a file or stdin. Custom reads require a separate grant and a dedicated, restricted SQL login. Radverk blocks custom agent queries on PROD.
- Start a local MCP server with `radverk mcp`. It reuses catalog snapshots for related requests, supports batched object descriptions and can trace dependencies or compare two schemas. Schema comparison requires the matching DacFx helper.
- Press `Ctrl+P` and choose **Agents** to pair a local client. Preview and share selected SQL, schema details or a plan summary. Inspect activity, cancel a request or revoke access. Review, edit or reject proposed SQL before it runs. Execution requires explicit approval in Radverk.

## SQL Server sign-in

- Change an expired SQL login password during interactive sign-in or `radverk profile test`. Radverk updates the saved credential after SQL Server accepts the change. Non-interactive clients report the error without prompting.

## Upgrading

Existing profiles stay private. To opt in, start with metadata access to a test database and check the visible targets with `radverk profile list --json`. SQL Server permissions determine what the login can read. Local grants cannot isolate an agent with unrestricted access to your shell.

If you have a profile named `mcp`, open it with `radverk --profile mcp`. Running `radverk mcp` now starts the MCP server.

See the [agent guide](https://jnordlund.github.io/radverk/docs/agents/) for setup, the [Radverk skill](https://github.com/jnordlund/radverk/tree/main/.agents/skills/radverk) and a synthetic billing example.

# Radverk 0.3.0

## Connections and local development

- Sign in to Azure SQL with Microsoft Entra device authentication or Azure CLI. Use an existing Kerberos ticket for SQL Server on macOS and Linux. Kerberos requires a trusted server with a verified certificate because the driver requests delegation.
- Organize profiles in collapsible groups with inherited colors.
- Create a local SQL Server Developer container, check its status and review a LOCAL profile before saving it. This requires Docker and acceptance of Microsoft's license terms.

## Writing and running SQL

- Search objects and columns with `/`. In the SQL library, use `Ctrl+K` to assign a Quick Query. In navigation mode, press `Space` then `1`–`9` to run it against the selected database. Spaces in the editor still insert text.
- See local syntax errors as you type. Enable SQLCMD per tab to review expanded scripts before execution and follow errors back to included files.
- Keep working while a file on a slow network share loads during workspace restoration.

## Performance

- Explore estimated and actual plans as trees, compare operators across tabs and track row counts during execution.
- Compare Query Store history across adjacent time windows. Filter concurrent Extended Events captures, export JSON or open a local XEL file.

## Schema and data

- Compare two live database schemas, review selected changes and publish trusted DACPACs to new or existing databases.
- Design tables or create a table from a CSV preview. Open trusted SDK-style SQL projects to build, analyze and review deployments.

## Upgrading

Update the optional SQL and DacFx tools together with Radverk. Older helpers lack live syntax checks and the new deployment and XEL features. Homebrew and the full Linux installer handle the tools automatically. Manual builds should use the same revision for the client and both tools.

See the [manual](https://jnordlund.github.io/radverk/docs/) for authentication prerequisites, supported SQLCMD commands and deployment safeguards.
