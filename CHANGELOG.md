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
