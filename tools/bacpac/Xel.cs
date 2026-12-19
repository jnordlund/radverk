using Microsoft.SqlServer.XEvent.XELite;
using System.Text.Json;

internal static class Xel
{
    // This mode accepts only a local file, never a connection or a stream URL.
    internal static async Task<int> Read()
    {
        try
        {
            string path = JsonSerializer.Deserialize<string>(Console.ReadLine()!)!;
            using var file = File.OpenRead(path);
            if (file.Length is 0 or > 67108864) return 20;
            var stream = new XEFileEventStreamer(file);
            using var stop = new CancellationTokenSource(TimeSpan.FromSeconds(25));
            var events = new List<object>();
            bool truncated = false;
            await stream.ReadEventStream(e =>
            {
                if (events.Count == 1000)
                {
                    truncated = true;
                    // Keep the first 1000 records. Skip further allocations.
                    return Task.CompletedTask;
                }
                object? Get(string name) => e.Fields.GetValueOrDefault(name) ?? e.Actions.GetValueOrDefault(name);
                long? Int(string name) => long.TryParse(Get(name)?.ToString(), out long n) ? n : null;
                bool clipped = false;
                string Text(object? value, int limit)
                {
                    var s = value?.ToString() ?? "";
                    if (s.Length <= limit) return s;
                    clipped = true;
                    return s[..(char.IsHighSurrogate(s[limit - 1]) ? limit - 1 : limit)];
                }
                events.Add(new {
                    utc = e.Timestamp.UtcDateTime.ToString("O"), name = Text(e.Name, 128),
                    session = Int("session_id"), application = Text(Get("client_app_name"), 256),
                    duration_us = Int("duration"), cpu_us = Int("cpu_time"), reads = Int("logical_reads"),
                    sql = Text(Get("batch_text") ?? Get("statement") ?? Get("sql_text") ?? Get("message"), 400),
                    clipped
                });
                return Task.CompletedTask;
            }, stop.Token);
            stop.Token.ThrowIfCancellationRequested();
            events.Reverse();
            JsonSerializer.Serialize(Console.OpenStandardOutput(), new {events, truncated, dropped=0, dropped_buffers=0, omitted=0});
            return 0;
        }
        catch (Exception) { return 20; }
    }
}
