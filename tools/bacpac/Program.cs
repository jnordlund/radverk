// The only input is a private pipe from Radverk. Never relay provider messages,
// connection strings or package contents to the terminal.
using System.Reflection;
using System.Security.Authentication;
using System.Text;
using System.Text.Json;
using Microsoft.Data.SqlClient;
using Microsoft.SqlServer.Dac;
using Microsoft.SqlServer.Dac.Compare;

if (args is ["--live-schema"]) return LiveSchema.Run();

if (args is ["--xel"])
{
    // Homebrew and Linux launch with SqlPackage's deps file. Keep its older
    // Hashing assembly unchanged for all database operations.
    var extra = Path.Combine(AppContext.BaseDirectory, "xel");
    if (Directory.Exists(extra))
    {
        var loader = new System.Runtime.Loader.AssemblyLoadContext("XEL");
        loader.LoadFromAssemblyPath(Path.Combine(extra, "System.IO.Hashing.dll"));
        var xelite = loader.LoadFromAssemblyPath(Path.Combine(extra, "Microsoft.SqlServer.XEvent.XELite.dll"));
        System.Runtime.Loader.AssemblyLoadContext.Default.Resolving += (_, name) =>
            name.Name == xelite.GetName().Name ? xelite : null;
    }
    return await Xel.Read();
}

if (args is ["--self-test"])
{
    // Exercise the same provider and connection parser without opening a socket.
    var builder = new SqlConnectionStringBuilder { DataSource = SqlTarget.DataSource("127.0.0.1", 1433, null), InitialCatalog = "test" };
    _ = new DacServices(builder.ConnectionString);
    if (OperatingSystem.IsLinux() || OperatingSystem.IsMacOS())
    {
        var path = typeof(SqlConnection).Assembly.Location;
        var pinned = SqlTarget.Connection(builder.DataSource, "test", "user", "pwd",
            JsonSerializer.SerializeToElement(path), "Radverk");
        var parsed = new SqlConnectionStringBuilder(pinned.ConnectionString);
        if (parsed.ServerCertificate != path || parsed.TrustServerCertificate
            || parsed.Encrypt != SqlConnectionEncryptOption.Mandatory) return 10;
        _ = new SchemaCompareDatabaseEndpoint(parsed.ConnectionString);
        DacTls.Require(parsed);
        _ = DacTls.Service(parsed);
        // An empty connection cannot reach a server. The pre-open guard must
        // catch the missing pin before SqlClient checks for a data source.
        using var unpinned = new SqlConnection();
        try { unpinned.Open(); return 10; }
        catch (AuthenticationException) { }
    }
    builder.DataSource = SqlTarget.DataSource("sql.example.test", null, "SQLEXPRESS");
    if (new SqlConnectionStringBuilder(builder.ConnectionString).DataSource != @"tcp:sql.example.test\SQLEXPRESS") return 10;
    _ = new DacServices(builder.ConnectionString);
    if (Diagnostics.Classify(new Exception("private", new System.Security.Authentication.AuthenticationException("secret"))) != "tls"
        || Diagnostics.Classify(new NotSupportedException("private")) != "unsupported"
        || Diagnostics.Classify(new Exception("Password=private")) != "unknown") return 10;
    if (Activity.Classify("Enabling index 'IX_Child'.") != "enableindex IX_Child"
        || Activity.Classify("Disabling index 'IX_2'") != "disableindex IX_2"
        || Activity.Classify("Enabling index 'IX_Child'. SELECT private") != "step"
        || Activity.Classify("Enabling index 'IX_Child\n'") != "step"
        || Activity.Classify("Processing Table '[dbo].[Child]'.") != "table dbo.Child"
        || Activity.Classify("private") != "step"
        || ImportMonitor.Sample("ALTER TABLE", "LCK_M_SCH_M") != "alter lock"
        || ImportMonitor.Sample("BULK INSERT", "PAGEIOLATCH_SH") != "bulk io"
        || ImportMonitor.Sample("SELECT private", "private") != "other other") return 10;
    Console.WriteLine("DacFx ready");
    return 0;
}

// Classify resource strings consistently on hosts with different locales.
System.Globalization.CultureInfo.DefaultThreadCurrentUICulture = System.Globalization.CultureInfo.GetCultureInfo("en-US");
Console.InputEncoding = Console.OutputEncoding = Encoding.UTF8;
using var stop = new CancellationTokenSource();
var token = stop.Token;
int failure = 10;
try
{
    var request = JsonSerializer.Deserialize<Request>(Console.ReadLine()!);
    if (request is null || new[] { request.Path, request.ExportPath, request.ExtractPath, request.ComparePath, request.Publication?.File }
        .Count(path => path != null) != 1) return failure;
    Diagnostics.Enabled = request.Diagnostics;
    // EOF means cancellation or parent exit. Loading a package itself has no token.
    var cancellation = new Thread(() => { Console.ReadLine(); stop.Cancel(); }) { IsBackground = true };
    cancellation.Start();
    failure = 11;
    var connection = SqlTarget.Connection(SqlTarget.DataSource(request.Host, request.Port, request.Instance),
        request.Path is null ? request.Database : "master", request.User, request.Password,
        request.Trust, "Radverk BACPAC");
    DacTls.Require(connection);
    if (request.Publication is Publication publish)
    {
        int outcome = publish.Run(connection, request.Database, token);
        if (outcome != 0) return outcome;
    }
    else if (request.ExtractPath is string output)
    {
        failure = 19;
        Console.WriteLine("extracting");
        using (var stream = new FileStream(output, FileMode.Open, FileAccess.ReadWrite, FileShare.None))
        {
            if (stream.Length != 0) return failure;
            var service = DacTls.Service(connection);
            service.Extract(stream, request.Database, "Radverk", new Version(1, 0), null, null,
                new DacExtractOptions { ExtractAllTableData = false }, token);
        }
        token.ThrowIfCancellationRequested();
        Console.WriteLine("checkschema");
        using var check = DacPackage.Load(output);
    }
    else if (request.ComparePath is string source)
    {
        failure = 20;
        Console.WriteLine("comparing");
        var comparison = new SchemaComparison(new SchemaCompareDacpacEndpoint(source),
            new SchemaCompareDatabaseEndpoint(connection.ConnectionString));
        var result = comparison.Compare(token);
        if (!result.IsValid) return failure;
        // Only return structured object metadata. Never publish or send scripts.
        Console.WriteLine("report");
        int count = 0;
        void WriteDifference(SchemaDifference diff)
        {
            token.ThrowIfCancellationRequested();
            // Added and removed objects include every default property. List
            // the whole object once, and expand only changed objects.
            if (diff.DifferenceType != SchemaDifferenceType.Object) return;
            var obj = diff.SourceObject ?? diff.TargetObject;
            var name = obj?.Name?.ToString() ?? diff.Name;
            if (++count <= 500)
                Console.WriteLine("difference " + JsonSerializer.Serialize(new[] {
                    diff.UpdateAction.ToString(), obj?.ObjectType.Name ?? diff.DifferenceType.ToString(), name }));
            if (diff.UpdateAction == SchemaUpdateAction.Change)
                foreach (var child in diff.Children) WriteDifference(child);
        }
        foreach (var difference in result.Differences) WriteDifference(difference);
        if (!result.IsEqual && count == 0) return failure;
        if (request.ScriptPath is string scriptPath)
        {
            failure = 21;
            Console.WriteLine("script");
            var scripts = result.GenerateScript(request.Database, token);
            if (!scripts.Success || !string.IsNullOrWhiteSpace(scripts.MasterScript)
                || string.IsNullOrWhiteSpace(scripts.Script)) return failure;
            using var stream = new FileStream(scriptPath, FileMode.Open, FileAccess.Write, FileShare.None);
            if (stream.Length != 0) return failure;
            using var writer = new StreamWriter(stream, new UTF8Encoding(false));
            writer.Write(scripts.Script);
        }
        Console.WriteLine($"differences {count}");
    }
    else if (request.ExportPath is string destination)
    {
        // Rust owns the temporary file and only publishes it on success.
        failure = 17;
        using (var file = new FileStream(destination, FileMode.Open, FileAccess.ReadWrite, FileShare.None))
        {
            if (file.Length != 0) return failure;
            token.ThrowIfCancellationRequested();
            Console.WriteLine("exporting");
            var options = new DacExportOptions
            {
                TempDirectoryForTableData = Path.GetDirectoryName(destination),
            };
            var service = DacTls.Service(connection);
            token.ThrowIfCancellationRequested();
            service.ExportBacpac(file, request.Database, options, tables: null, cancellationToken: token);
        }
        token.ThrowIfCancellationRequested();
        failure = 18;
        Console.WriteLine("checking");
        using var check = BacPackage.Load(destination);
    }
    else
    {
        failure = 10;
        Console.WriteLine("loading");
        using var package = BacPackage.Load(request.Path!);
        token.ThrowIfCancellationRequested();
        failure = 11;
        // Set up the provider's pin handler before creating anything on the server.
        var service = DacTls.Service(connection);
        // DacFx also accepts empty databases. Reject occupied names just before
        // import. This check cannot reserve the name against a concurrent CREATE.
        Console.WriteLine("target");
        using (var db = new SqlConnection(connection.ConnectionString))
        {
            await db.OpenAsync(token);
            using var command = db.CreateCommand();
            failure = 12;
            command.CommandText = """
                SELECT CASE
                    WHEN EXISTS (SELECT 1 FROM sys.databases WHERE name = @name) THEN 15
                    WHEN HAS_PERMS_BY_NAME(DB_NAME(), 'DATABASE', 'CREATE DATABASE') = 1 THEN 0
                    ELSE 16
                END;
                """;
            command.Parameters.AddWithValue("@name", request.Database);
            if (await command.ExecuteScalarAsync(token) is not int status) return failure;
            if (status != 0) return status;
        }
        failure = 13;
        token.ThrowIfCancellationRequested();
        Console.WriteLine("importing");
        using var monitor = CancellationTokenSource.CreateLinkedTokenSource(token);
        _ = ImportMonitor.Watch(service, connection, monitor.Token);
        try { service.ImportBacpac(package, request.Database, token); }
        finally { await monitor.CancelAsync(); }
    }
    Console.WriteLine("complete");
    return 0;
}
catch (Exception) when (token.IsCancellationRequested) { return 14; }
catch (Exception e) { return Diagnostics.Fail(failure, e); }

// An export must never supply an import path, even to an older helper.
record Request(string? Path, string Database, string Host, int? Port, string? Instance, string User, string Password,
               JsonElement Trust, string? ExportPath, string? ExtractPath, string? ComparePath, string? ScriptPath,
               Publication? Publication, bool Diagnostics = false);

internal static class SqlTarget
{
    internal static SqlConnectionStringBuilder Connection(string source, string database, string user,
        string password, JsonElement trust, string application)
    {
        var builder = new SqlConnectionStringBuilder
        {
            DataSource = source, InitialCatalog = database, UserID = user, Password = password,
            Encrypt = SqlConnectionEncryptOption.Mandatory, TrustServerCertificate = false,
            Pooling = false, ApplicationName = application
        };
        // A pin replaces the legacy boolean, so a request cannot also enable bypass.
        if (trust.ValueKind == JsonValueKind.String)
        {
            // Packaged installs resolve the provider from SqlPackage's deps file.
            // Only use the managed SNI version with unconditional exact matching.
            var version = typeof(SqlConnection).Assembly
                .GetCustomAttribute<AssemblyInformationalVersionAttribute>()?.InformationalVersion.Split('+')[0];
            if (!(OperatingSystem.IsLinux() || OperatingSystem.IsMacOS()) || version != "6.1.8")
                throw new NotSupportedException();
            var path = trust.GetString()!;
            if (!Path.IsPathFullyQualified(path) || !File.Exists(path)) throw new InvalidDataException();
            builder.ServerCertificate = path;
        }
        else
        {
            builder.TrustServerCertificate = trust.GetBoolean();
        }
        return builder;
    }

    internal static string DataSource(string host, int? port, string? instance) =>
        (port, instance) switch
        {
            (>= 1 and <= 65535, null) => $"tcp:{host},{port}",
            (null, { Length: > 0 }) => $@"tcp:{host}\{instance}",
            _ => throw new InvalidDataException()
        };
}
