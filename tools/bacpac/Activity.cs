using Microsoft.SqlServer.Dac;
using System.Text.RegularExpressions;

// DacFx diagnostics can contain SQL, values or connection details. Send
// fixed tokens only, plus simple, fully qualified table identifiers.
static partial class Activity
{
    public static DacServices Observe(DacServices service)
    {
        service.ProgressChanged += (_, e) =>
        {
            var status = e.Status switch
            {
                DacOperationStatus.Running => "start",
                DacOperationStatus.Completed => "done",
                DacOperationStatus.Faulted => "error",
                _ => null
            };
            if (status != null) Emit(status, e.Message);
        };
        service.Message += (_, e) =>
        {
            switch (e.Message.MessageType)
            {
                case DacMessageType.Warning: Console.WriteLine("activity warning provider"); break;
                case DacMessageType.Error: Console.WriteLine("activity error provider"); break;
                case DacMessageType.Message:
                    // Keep the high-level catalog stages, not every metadata query.
                    if (e.Message.Message is "Gathering schemas" or "Gathering functions" or
                        "Gathering procedures" or "Gathering tables" or "Gathering foreign keys" or
                        "Gathering views" or "Gathering indexes" ||
                        e.Message.Message.StartsWith("Creating Table ", StringComparison.OrdinalIgnoreCase))
                        Emit("start", e.Message.Message);
                    break;
            }
        };
        return service;
    }

    [GeneratedRegex(@"^(?:Processing Table '|Processing table: |Extracting data from table |Creating Table )\[?([a-zA-Z0-9_]{1,128})\]?\.\[?([a-zA-Z0-9_]{1,128})\]?'?\z", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
    private static partial Regex Table();

    private static void Emit(string status, string? message)
    {
        var step = message?.TrimEnd('.') switch
        {
            "Initializing deployment" => "initialize",
            "Initializing data schema model" => "model",
            "Creating deployment plan" => "plan",
            "Analyzing deployment plan" => "analyze",
            "Verifying deployment plan" => "verify",
            "Importing package schema and data into database" => "package",
            "Processing Import" => "load",
            "Processing Export" => "save",
            "Gathering schemas" => "schemas",
            "Gathering functions" => "functions",
            "Gathering procedures" => "procedures",
            "Gathering tables" => "readtables",
            "Gathering foreign keys" => "references",
            "Gathering views" => "views",
            "Gathering indexes" => "indexes",
            "Deploying package to database" => "deploy",
            "Updating database" => "update",
            "Exporting database objects" => "objects",
            "Extracting schema" => "schema",
            "Extracting schema from database" => "catalog",
            "Resolving references in schema model" => "resolve",
            "Validating schema" => "validate",
            "Validating schema model" => "validatemodel",
            "Validating schema model for data package" => "validatepackage",
            "Processing tables for data extraction" => "tables",
            "Extracting tables data from database to external storage" => "extract",
            "Importing data" => "import",
            "Exporting data" => "export",
            "Exporting data from database" => "database",
            "Disabling indexes" => "disable",
            "Enabling indexes" => "enable",
            string s when s.StartsWith("Processing Table '", StringComparison.Ordinal)
                       || s.StartsWith("Processing table: ", StringComparison.Ordinal) => "table",
            string s when s.StartsWith("Extracting data from table ", StringComparison.Ordinal) => "extract",
            string s when s.StartsWith("Creating Table ", StringComparison.OrdinalIgnoreCase) => "create",
            _ => "step"
        };
        if (step is "table" or "extract" or "create" && message != null && message.Length < 320
            && Table().Match(message.TrimEnd('.')) is { Success: true } match)
            step += $" {match.Groups[1].Value}.{match.Groups[2].Value}";
        Console.WriteLine($"activity {status} {step}");
    }
}
