using Microsoft.Data.SqlClient;
using Microsoft.SqlServer.Dac;

// Sample one active request, preferring a blocked worker. Only the import's
// connections get this per-run tag. DacFx replaces the original application name.
static class ImportMonitor
{
    public static async Task Watch(DacServices service, SqlConnectionStringBuilder target, CancellationToken stop)
    {
        var tag = $"Radverk import {Guid.NewGuid():N}";
        service.SqlConnectionCreated += (_, db) =>
        {
            // Only tag unopened connections. Leave any untaggable worker unobserved.
            if (db.State != System.Data.ConnectionState.Closed) return;
            try
            {
                var options = new SqlConnectionStringBuilder(db.ConnectionString) { ApplicationName = tag };
                db.ConnectionString = options.ConnectionString;
            }
            catch (Exception ex) when (ex is ArgumentException or InvalidOperationException) { }
        };

        try
        {
            var observer = new SqlConnectionStringBuilder(target.ConnectionString)
            {
                ApplicationName = "Radverk import monitor", ConnectTimeout = 2, ConnectRetryCount = 0
            };
            using var db = new SqlConnection(observer.ConnectionString);
            while (true)
            {
                await Task.Delay(2000, stop);
                var last = Activity.LastEvent;
                if (Environment.TickCount64 - last < 3000)
                {
                    db.Close();
                    continue;
                }
                if (db.State == System.Data.ConnectionState.Closed) await db.OpenAsync(stop);
                using var query = db.CreateCommand();
                query.CommandTimeout = 2;
                query.CommandText = """
                    SELECT TOP (1) r.command, r.wait_type
                    FROM sys.dm_exec_requests r
                    JOIN sys.dm_exec_sessions s ON s.session_id = r.session_id
                    WHERE s.program_name = @tag AND s.original_login_name = ORIGINAL_LOGIN()
                      AND r.session_id <> @@SPID
                    ORDER BY CASE WHEN r.blocking_session_id > 0 THEN 0
                                  WHEN r.wait_type IS NOT NULL THEN 1 ELSE 2 END,
                             r.total_elapsed_time DESC;
                    """;
                query.Parameters.AddWithValue("@tag", tag);
                using var rows = await query.ExecuteReaderAsync(stop);
                var sample = await rows.ReadAsync(stop)
                    ? Sample(rows.GetString(0), rows.IsDBNull(1) ? null : rows.GetString(1))
                    : "unavailable";
                if (!stop.IsCancellationRequested && last == Activity.LastEvent)
                    Console.WriteLine($"activity server {sample}");
            }
        }
        catch (Exception)
        {
            // Optional, including on servers with restricted DMV permissions.
            // The UI expires old samples even if cancellation interrupts a read.
        }
    }

    internal static string Sample(string command, string? wait)
    {
        var operation = command switch
        {
            "BULK INSERT" or "INSERT BULK" => "bulk",
            "ALTER TABLE" or "ALTER TABLE (STATMAN)" => "alter",
            "CREATE TABLE" => "create",
            "CREATE INDEX" or "ALTER INDEX" => "index",
            "CREATE DATABASE" or "ALTER DATABASE" => "database",
            "SELECT" => "read",
            "INSERT" => "insert",
            "UPDATE STATISTICS" => "statistics",
            _ => "other"
        };
        var category = wait switch
        {
            null => "none",
            string w when w.StartsWith("LCK_", StringComparison.Ordinal) => "lock",
            string w when w.StartsWith("PAGEIOLATCH_", StringComparison.Ordinal) => "io",
            "WRITELOG" or "IO_COMPLETION" or "ASYNC_IO_COMPLETION" or "PREEMPTIVE_OS_FLUSHFILEBUFFERS" => "io",
            "ASYNC_NETWORK_IO" => "network",
            "RESOURCE_SEMAPHORE" => "memory",
            _ => "other"
        };
        return $"{operation} {category}";
    }
}
