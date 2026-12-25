using Microsoft.Data.SqlClient;
using Microsoft.SqlServer.Dac.Compare;
using Microsoft.SqlServer.Dac.Model;
using System.Text;
using System.Text.Json;

// Only the private Radverk pipe handles credentials, definitions and generated SQL.
// Keep the original result alive so exclusions always refer to the reviewed model.
internal static class LiveSchema
{
    record Endpoint(string Host, int? Port, string? Instance, string Database, string User, string Password, JsonElement Trust, bool Diagnostics = false)
    {
        public SqlConnectionStringBuilder Connection => SqlTarget.Connection(SqlTarget.DataSource(Host, Port, Instance),
            Database, User, Password, Trust, "Radverk Schema Compare");
    }

    record PackageRequest(string Package, Endpoint Target);
    record Command(string Action, int Index);

    static void Send(object message)
    {
        var line = JsonSerializer.Serialize(message);
        if (line.Length > 32 * 1024 * 1024) throw new InvalidDataException();
        Console.WriteLine(line);
    }

    static string Definition(TSqlObject? obj)
    {
        if (obj == null) return "Absent";
        return obj.TryGetScript(out var text) ? text : "Definition unavailable";
    }

    internal static int Run()
    {
        Console.InputEncoding = Console.OutputEncoding = new UTF8Encoding(false);
        try
        {
            var input = Console.ReadLine()!;
            var package = input.StartsWith('{') ? JsonSerializer.Deserialize<PackageRequest>(input) : null;
            var endpoints = package == null ? JsonSerializer.Deserialize<Endpoint[]>(input)! : [package.Target];
            if (package == null && endpoints.Length != 2) return 10;
            if (package != null && (!Path.IsPathFullyQualified(package.Package) ||
                !package.Package.EndsWith(".dacpac", StringComparison.OrdinalIgnoreCase))) return 10;
            Diagnostics.Enabled = endpoints.All(e => e.Diagnostics);
            var builders = endpoints.Select(e => e.Connection).ToArray();
            DacTls.Require(builders);
            var connections = builders.Select(b => b.ConnectionString).ToArray();
            for (int i = 0; i < endpoints.Length; i++)
            {
                Send(new { phase = i == 0 && package == null ? "source" : "target" });
                using var db = new SqlConnection(connections[i]);
                db.Open();
                using var check = db.CreateCommand();
                check.CommandText = "SELECT HAS_PERMS_BY_NAME(DB_NAME(), 'DATABASE', 'VIEW DEFINITION')";
                if (check.ExecuteScalar() is not 1) return 22;
            }
            Send(new { phase = "comparing" });
            var target = new SchemaCompareDatabaseEndpoint(connections[^1]);
            var comparison = package == null
                ? new SchemaComparison(new SchemaCompareDatabaseEndpoint(connections[0]), target)
                : new SchemaComparison(new SchemaCompareDacpacEndpoint(package.Package), target);
            var result = comparison.Compare();
            if (!result.IsValid) return 20;
            var nodes = new List<SchemaDifference>();
            void Collect(SchemaDifference diff)
            {
                if (diff.DifferenceType != SchemaDifferenceType.Object) return;
                if (nodes.Count >= 10000) throw new InvalidDataException();
                nodes.Add(diff);
                if (diff.UpdateAction == SchemaUpdateAction.Change)
                    foreach (var child in diff.Children) Collect(child);
            }
            foreach (var difference in result.Differences
                .OrderBy(d => (d.SourceObject ?? d.TargetObject)?.Name?.Parts.FirstOrDefault(), StringComparer.Ordinal)
                .ThenBy(d => (d.SourceObject ?? d.TargetObject)?.ObjectType.Name, StringComparer.Ordinal)
                .ThenBy(d => (d.SourceObject ?? d.TargetObject)?.Name?.ToString(), StringComparer.Ordinal))
                Collect(difference);

            // A column can be reported separately but scripted only with its table.
            static SchemaDifference Owner(SchemaDifference node)
            {
                while (!node.IsExcludable && node.Parent != null) node = node.Parent;
                return node;
            }
            if (!result.IsEqual && nodes.Count == 0) return 20;
            Send(new { changes = nodes.Select(d => {
                var obj = d.SourceObject ?? d.TargetObject;
                return new { action = d.UpdateAction.ToString(), kind = obj?.ObjectType.Name ?? "Object",
                    name = obj?.Name?.ToString() ?? d.Name, included = Owner(d).Included, selectable = d.IsExcludable };
            }) });
            while (Console.ReadLine() is string line)
            {
                var cmd = JsonSerializer.Deserialize<Command>(line)!;
                if (cmd.Action == "script")
                {
                    var scripts = result.GenerateScript(endpoints[^1].Database);
                    if (!scripts.Success || !string.IsNullOrWhiteSpace(scripts.MasterScript)
                        || string.IsNullOrWhiteSpace(scripts.Script)) Send(new { error = "script" });
                    else
                    {
                        // Conservative hints only. Even apparently additive SQL needs review.
                        var destructive = new[] { "DROP ", "TRUNCATE ", "ALTER COLUMN", "DATA LOSS" }
                            .Any(word => scripts.Script.Contains(word, StringComparison.OrdinalIgnoreCase));
                        Send(new { script = scripts.Script, destructive });
                    }
                    continue;
                }
                var node = nodes[cmd.Index];
                if (cmd.Action == "toggle")
                {
                    if (!node.IsExcludable) return 10;
                    var ok = node.Included ? result.Exclude(node) : result.Include(node);
                    Send(new { states = nodes.Select(d => Owner(d).Included), ok });
                }
                else if (cmd.Action == "detail")
                {
                    var parent = node;
                    while (parent.Parent != null) parent = parent.Parent;
                    Send(new { source = Definition(parent.SourceObject), target = Definition(parent.TargetObject) });
                }
                else return 10;
            }
            return 0;
        }
        catch (InvalidDataException) { return 23; }
        catch (Exception e) { return Diagnostics.Fail(20, e); }
    }
}
