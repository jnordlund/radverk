using Microsoft.Data.SqlClient;
using Microsoft.SqlServer.Dac;
using System.Security.Authentication;

// This process handles one request. Only protocol tags and typed error numbers
// cross the private pipe. Never serialize exception text, Data or SQL.
internal static class Diagnostics
{
    internal static bool Enabled { get; set; }

    internal static int Fail(int stage, Exception error)
    {
        if (Enabled)
            Console.WriteLine($"diagnostic {stage} {Classify(error)}");
        return stage;
    }

    internal static string Classify(Exception error)
    {
        string? reason = null;
        for (Exception? e = error; e != null; e = e.InnerException)
        {
            if (e is AuthenticationException || e.Message.Contains("certificate chain", StringComparison.OrdinalIgnoreCase)
                || e.Message.Contains("SSL Provider", StringComparison.OrdinalIgnoreCase))
                return "tls";
            if (e is SqlException sql && sql.Number > 0) return $"sql {sql.Number}";
            if (e is FileNotFoundException or DirectoryNotFoundException) return "missing";
            if (e is TimeoutException) return "timeout";
            if (e is NotSupportedException) return "unsupported";
            if (e is UnauthorizedAccessException) return "access";
            if (e is InvalidDataException) return "package";
            if (e is DacServicesException dac)
            {
                var message = dac.Messages?.FirstOrDefault(m => m.MessageType == DacMessageType.Error);
                if (message?.Number > 0) reason = $"dac {message.Number}";
                else reason ??= "validation";
            }
        }
        return reason ?? "unknown";
    }
}
