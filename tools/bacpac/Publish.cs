using Microsoft.Data.SqlClient;
using Microsoft.SqlServer.Dac;
using System.Security.Cryptography;
using System.IO.Compression;
using System.Text.Json;
using System.Xml.Linq;

// The review and the write run in separate processes. Never deploy from a
// reopened path after checking the digest. DacFx reads the same frozen bytes.
record Publication(string File, string? TargetKey, string? Approval)
{
    static string Digest(byte[] bytes) => Convert.ToHexString(SHA256.HashData(bytes));

    string? Identity(SqlConnection db, string name)
    {
        using var check = db.CreateCommand();
        // Keep the database identity in sync with CHANGE_KEY in src/db.rs.
        check.CommandText = """
            SELECT CONVERT(nvarchar(128), SERVERPROPERTY('ServerName')),
                CONVERT(nvarchar(36), service_broker_guid)
            FROM sys.databases WHERE database_id = 1;
            SELECT CASE WHEN database_id > 4 AND database_id <> 32767
                AND source_database_id IS NULL AND state = 0 AND is_distributor = 0
                AND HAS_DBACCESS(name) = 1
                THEN CONVERT(nvarchar(64), HASHBYTES('SHA2_256', CONCAT(
                    database_id, N':', CONVERT(nvarchar(23), create_date, 121), N':',
                    CONVERT(nvarchar(36),service_broker_guid), N':', name)), 2) END
            FROM sys.databases WHERE name = @name;
            -- An empty user database can return NULL for the JSON subquery.
            SELECT HASHBYTES('SHA2_256', ISNULL((
                SELECT object_id, schema_id, name, modify_date FROM sys.objects
                WHERE is_ms_shipped = 0 ORDER BY object_id FOR JSON PATH
            ), N'[]'));
            """;
        check.Parameters.AddWithValue("@name", name);
        using var rows = check.ExecuteReader();
        if (!rows.Read()) return null;
        string server = rows.GetString(0) + "/" + rows.GetString(1);
        if (!rows.NextResult()) return null;
        if (!rows.Read()) return TargetKey == null ? server : null;
        if (TargetKey == null || rows.IsDBNull(0) || rows.GetString(0) != TargetKey) return null;
        if (!rows.NextResult() || !rows.Read()) return null;
        return server + "/" + TargetKey + "/" + Convert.ToHexString((byte[])rows.GetValue(0));
    }

    static (string Text, bool Blocked) Describe(string xml)
    {
        var root = XElement.Parse(xml);
        XNamespace ns = "http://schemas.microsoft.com/sqlserver/dac/DeployReport/2012/02";
        if (root.Name != ns + "DeploymentReport") throw new InvalidDataException();
        var rows = new List<string>();
        bool blocked = false;
        foreach (var alert in root.Element(ns + "Alerts")!.Elements())
        {
            blocked = true;
            rows.Add($"! {alert.Attribute("Name")?.Value} · Check the package and target.");
        }
        foreach (var operation in root.Element(ns + "Operations")?.Elements() ?? [])
        {
            var action = operation.Attribute("Name")!.Value;
            var destructive = action.Contains("Drop", StringComparison.OrdinalIgnoreCase)
                || action.Contains("Delete", StringComparison.OrdinalIgnoreCase)
                || action.Contains("Truncate", StringComparison.OrdinalIgnoreCase);
            blocked |= destructive;
            foreach (var item in operation.Elements())
            {
                var kind = item.Attribute("Type")?.Value;
                var name = item.Attribute("Value")!.Value;
                if (name.Any(char.IsControl)) throw new InvalidDataException();
                rows.Add($"{(destructive ? "! " : "")}{action}  {kind}  {name}");
            }
            if (!operation.HasElements) rows.Add(action);
        }
        return (rows.Count == 0 ? "No schema changes." : string.Join("\n", rows), blocked);
    }

    internal int Run(SqlConnectionStringBuilder connection, string name, CancellationToken token)
    {
        int failure = 30;
        try
        {
            Console.WriteLine("checkschema");
            using var file = new FileStream(File, FileMode.Open, FileAccess.Read, FileShare.Read);
            if (file.Length is <= 0 or > 128 * 1024 * 1024) return 30;
            byte[] bytes = new byte[file.Length];
            file.ReadExactly(bytes);
            string hash = Digest(bytes);
            using var stream = new MemoryStream(bytes, writable: false);
            using (var zip = new ZipArchive(stream, ZipArchiveMode.Read, leaveOpen: true))
            {
                if (zip.Entries.Any(e => e.FullName.EndsWith(".bcp", StringComparison.OrdinalIgnoreCase)))
                    return 31;
            }
            stream.Position = 0;
            using var package = DacPackage.Load(stream);
            // A pre-plan script can run even when only generating a report.
            if (package.PrePlanScript != null || package.PreDeploymentScript != null || package.PostDeploymentScript != null) return 31;
            token.ThrowIfCancellationRequested();

            // Keep the reviewed database open during an update. A missing target
            // must never silently become a request to create a database.
            failure = 32;
            bool update = TargetKey != null;
            connection.InitialCatalog = update ? name : "master";
            connection.ApplicationName = "Radverk DACPAC Publish";
            using var db = new SqlConnection(connection.ConnectionString);
            db.Open();
            string? identity = Identity(db, name);
            if (identity == null) return 33;
            failure = 34;
            var options = new DacDeployOptions {
                BlockOnPossibleDataLoss = true, ScriptDatabaseOptions = false,
                IncludeTransactionalScripts = true, DropObjectsNotInSource = true
            };
            var service = DacTls.Service(connection);
            Console.WriteLine("deployreport");
            string xml = service.GenerateDeployReport(package, name, options, token);
            var (summary, blocked) = Describe(xml);
            if (summary.Length > 24000 || summary.Count(c => c == '\n') > 500) return 35;
            string stamp = Digest(JsonSerializer.SerializeToUtf8Bytes(new {
                hash, identity, connection.DataSource, connection.UserID, name, xml
            }));
            token.ThrowIfCancellationRequested();
            if (Identity(db, name) != identity) return 33;
            if (Approval == null)
            {
                // Illustrative only. Approval always rechecks the package, identity
                // and deployment report. Never run text displayed by the terminal.
                string? script = null;
                if (!blocked)
                {
                    var preview = service.GenerateDeployScript(package, name, options, token);
                    if (preview.Length <= 131072 && preview.Count(c => c == '\n') <= 4000)
                        script = preview;
                }
                Console.WriteLine("deployment " + JsonSerializer.Serialize(new { hash, stamp, summary, blocked, script }));
                return 0;
            }
            if (blocked || stamp != Approval) return 33;
            token.ThrowIfCancellationRequested();
            failure = 36;
            Console.WriteLine("publishing");
            service.Deploy(package, name, update, options, token);
            return 0;
        }
        catch (Exception) when (token.IsCancellationRequested) { return 37; }
        catch (Exception e) { return Diagnostics.Fail(failure, e); }
    }
}
