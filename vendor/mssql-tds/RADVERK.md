# Radverk patch for mssql-tds 0.5.0

Source is the [MIT-licensed crate](https://crates.io/crates/mssql-tds/0.5.0) at [94d62aa](https://github.com/microsoft/mssql-rs/tree/94d62aa677840de74891e9dcd323488f60e4966b/mssql-tds). Archive SHA-256 is `da2868effee59c48ec437410b27617333a1f8500bcfbf97b5500c179475fb883`. The copy includes src, build.rs, README, LICENSE and the normalized manifest with publishing disabled, a single license declaration and trailing whitespace removed.

SQL Server sends DONE tokens even for statements with NOCOUNT ON. The original 10,000-token limit disconnects a legitimate loop partway through its writes. The private response walker in [tds_client.rs](src/connection/tds_client.rs) yields every 1,000 tokens and allows up to 10,000,000 iterations between result boundaries for commands with a cancellation handle. Uncancellable requests keep the original limit. The limit on draining failed statements is unchanged.

Remove this path patch when upstream supports long cancellable batches. Run the SQL Server execution tests in [mssql.rs](../../tests/mssql.rs), including the loop, timeout and cancellation cases, before upgrading.

During ATTENTION, [network_transport.rs](src/connection/transport/network_transport.rs) retains one representative of each consecutive run of plain DONE_MORE tokens for reset acknowledgement. The client does not apply other side effects from these tokens. This keeps a backlog of loop completions from exhausting the 1,024-token settlement budget. Control tokens, errors, counts, the final acknowledgement and overflow checks remain intact.
