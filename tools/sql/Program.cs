// SQL stays on stdin/stdout. Offsets on the wire count Unicode scalars like EdTUI.
// ScriptDom uses UTF-16 code units internally.
using System.Buffers.Binary;
using System.Text;
using System.Text.Json;
using Microsoft.SqlServer.TransactSql.ScriptDom;
using Token = Microsoft.SqlServer.TransactSql.ScriptDom.TSqlParserToken;
using Kind = Microsoft.SqlServer.TransactSql.ScriptDom.TSqlTokenType;

try
{
    Console.InputEncoding = Console.OutputEncoding = new UTF8Encoding(false);
    var parser = new TSql160Parser(initialQuotedIdentifiers: true);
    if (args is ["worker"])
        return Worker(parser, Console.OpenStandardInput(), Console.OpenStandardOutput());

    using var input = new StreamReader(Console.OpenStandardInput(), Console.InputEncoding, false);
    if (args is ["agent-read"])
    {
        // Exit status only. Never return SQL or parser diagnostics to the agent.
        var script = (TSqlScript)parser.Parse(input, out var errors);
        if (errors.Count != 0) return 3;
        if (script.Batches.Count != 1 || script.Batches[0].Statements.Count == 0 ||
            script.Batches[0].Statements.Any(s => s is not SelectStatement { Into: null }))
            return 4;
        var guard = new ReadGuard();
        script.Accept(guard);
        return guard.Denied ? 4 : 0;
    }
    var result = Analyze(parser, args[0], input.ReadToEnd(),
        args[0] == "diagnostics" ? 0 : int.Parse(args[1]),
        args[0] == "diagnostics" ? 0 : int.Parse(args[2]));
    if (result.status == 0) Console.Write(JsonSerializer.Serialize(result.data));
    return result.status;
}
catch (Exception) { return 1; }

// One big-endian byte count followed by exactly that many UTF-8 JSON bytes.
// Only EOF between frames is a clean shutdown. Never try to resync a broken pipe.
static int Worker(TSqlParser parser, Stream input, Stream output)
{
    const int MaxFrame = 8 * 1024 * 1024;
    Span<byte> header = stackalloc byte[4];
    var options = new JsonSerializerOptions { RespectRequiredConstructorParameters = true };
    // A non-expandable stream caps serialization before writing any response bytes.
    var buffer = new byte[MaxFrame];
    using var response = new MemoryStream(buffer);
    while (true)
    {
        int count = input.ReadAtLeast(header, 4, throwOnEndOfStream: false);
        if (count == 0) return 0;
        if (count != 4) return 1;
        int size = BinaryPrimitives.ReadInt32BigEndian(header);
        if (size is <= 0 or > MaxFrame) return 1;
        var body = new byte[size];
        input.ReadExactly(body);
        var request = JsonSerializer.Deserialize<Request>(body, options);
        if (request is null || request.id <= 0 || request.sql is null ||
            request.operation is not ("diagnostics" or "format" or "statement") || request.start < 0 ||
            request.end < request.start || (request.end > 0 && request.end > request.sql.EnumerateRunes().Count()))
            return 1;

        var result = Analyze(parser, request.operation, request.sql, request.start, request.end);
        response.SetLength(0);
        JsonSerializer.Serialize(response, new { request.id, result.status, result.data });
        BinaryPrimitives.WriteInt32BigEndian(header, (int)response.Length);
        output.Write(header);
        output.Write(buffer, 0, (int)response.Length);
        output.Flush();
    }
}

static Result Analyze(TSqlParser parser, string operation, string sql, int first, int last)
{
    try
    {
        return Run(parser, operation, sql, first, last);
    }
    catch (InvalidDataException) { return new(3); }
}

static Result Run(TSqlParser parser, string operation, string sql, int firstPosition, int lastPosition)
{
    if (operation == "diagnostics")
    {
        parser.Parse(new StringReader(sql), out var errors);
        // Convert UTF-16 offsets in one forward pass, including supplementary
        // characters and all GO batches. Positions on the wire are one-based.
        int offset = 0, line = 1, column = 1;
        var diagnostics = new List<object>();
        foreach (var error in errors.OrderBy(e => e.Offset).Take(100))
        {
            while (offset < error.Offset && offset < sql.Length)
            {
                if (sql[offset] == '\n') { line++; column = 1; }
                else if (!char.IsLowSurrogate(sql[offset])) column++;
                offset++;
            }
            diagnostics.Add(new { line, column, message = error.Message });
        }
        return new(0, diagnostics);
    }

    int first = Offset(sql, firstPosition), last = Offset(sql, lastPosition);
    if (operation == "statement")
    {
        var script = Parse(parser, sql);
        var statements = script.Batches.SelectMany(b => b.Statements);
        // Prefer the following token at a shared boundary. Never guess across whitespace.
        var statement = statements.FirstOrDefault(s =>
            s.StartOffset <= first && first < s.StartOffset + s.FragmentLength)
            ?? statements.FirstOrDefault(s => s.StartOffset + s.FragmentLength == first);
        if (statement is null) return new(2);
        // A cursor inside e.g. a procedure body or an IF must not run the outer statement.
        var guard = new NestedStatement(statement, first);
        statement.Accept(guard);
        if (guard.Found) return new(5);
        int start = statement.StartOffset, end = start + statement.FragmentLength;
        var isolated = Parse(parser, sql[start..end]).Batches.SelectMany(b => b.Statements);
        if (isolated.SingleOrDefault()?.GetType() != statement.GetType()) return new(2);
        return new(0, new { start = Position(sql, start), end = Position(sql, end) });
    }
    if (operation != "format") return new(1);
    bool selection = first != last;
    int left = selection ? first : 0, right = selection ? last : sql.Length;
    var original = Tokens(parser, sql);
    if (original.Any(t => Inside(t, left) || Inside(t, right))) return new(4);
    var part = sql[left..right];
    var scriptPart = Parse(parser, part);
    if (!scriptPart.Batches.Any(b => b.Statements.Count > 0)) return new(2);

    var generator = new Sql160ScriptGenerator(new SqlScriptGeneratorOptions {
        PreserveComments = true, AlignClauseBodies = false, MultilineSelectElementsList = false
    });
    var before = Tokens(parser, part);
    // ScriptDom may move a comma ahead of a trailing line comment. Hide
    // just those comments from the layout pass and restore their original
    // gaps below. The complete token stream is still checked before use.
    var beforeComma = new bool[before.Length];
    char[]? masked = null;
    for (int i = before.Length - 2; i >= 0; i--)
    {
        if (before[i].TokenType is not (Kind.SingleLineComment or Kind.MultilineComment) ||
            !(beforeComma[i + 1] || before[i + 1].TokenType == Kind.Comma)) continue;
        beforeComma[i] = true;
        Array.Fill(masked ??= part.ToCharArray(), ' ', before[i].Offset, before[i].Text.Length);
    }
    if (masked != null) scriptPart = Parse(parser, new string(masked));
    generator.GenerateScript(scriptPart, out string layout);
    var after = Tokens(parser, layout);
    // Apply spacing and keyword casing only. ScriptDom may add AS, terminators,
    // explicit defaults, or even rewrite a literal. Never accept those rewrites.
    var output = new StringBuilder(part[..before[0].Offset]);
    int cursor = first, j = 0;
    for (int i = 0; i < before.Length; i++)
    {
        var token = before[i];
        bool comment = beforeComma[i];
        while (!comment && j < after.Length && !Same(token, after[j]) && after[j].TokenType is Kind.Semicolon or Kind.As)
            j++;
        bool matched = !comment && j < after.Length && Same(token, after[j]);
        if (!matched && !comment && token.TokenType != Kind.Semicolon) return new(4);
        if (i > 0 && (comment || beforeComma[i - 1]))
            output.Append(part[(before[i - 1].Offset + before[i - 1].Text.Length)..token.Offset]);
        else if (matched && j > 0)
        {
            int gap = after[j - 1].Offset + after[j - 1].Text.Length;
            output.Append(layout[gap..after[j].Offset].Replace("\r\n", "\n").Replace("\n\n\n", "\n\n"));
        }
        if (first >= token.Offset)
            cursor = output.Length + Math.Min(first - token.Offset, token.Text.Length);
        output.Append(token.IsKeyword() ? token.Text.ToUpperInvariant() : token.Text);
        if (matched) j++;
    }
    output.Append(part[(before[^1].Offset + before[^1].Text.Length)..]);
    string formatted = output.ToString();
    var complete = sql[..left] + formatted + sql[right..];
    var check = Tokens(parser, complete);
    if (original.Length != check.Length || !original.Zip(check, Same).All(equal => equal)) return new(4);
    Parse(parser, formatted);
    return new(0, new { formatted, cursor = selection ? 0 : Position(formatted, cursor) });
}

static int Offset(string sql, int position) =>
    sql.EnumerateRunes().Take(position).Sum(r => r.Utf16SequenceLength);
static int Position(string sql, int offset) => sql[..offset].EnumerateRunes().Count();
static bool Inside(Token t, int i) => t.Offset < i && i < t.Offset + t.Text.Length;
static bool Same(Token a, Token b) => a.TokenType == b.TokenType &&
    a.Text.Equals(b.Text, a.IsKeyword() || a.TokenType == Kind.Go ? StringComparison.OrdinalIgnoreCase : StringComparison.Ordinal);

static TSqlScript Parse(TSqlParser parser, string sql)
{
    var script = parser.Parse(new StringReader(sql), out var errors);
    if (errors.Count != 0) throw new InvalidDataException();
    return (TSqlScript)script;
}

static Token[] Tokens(TSqlParser parser, string sql)
{
    var tokens = parser.GetTokenStream(new StringReader(sql), out var errors);
    if (errors.Count != 0) throw new InvalidDataException();
    return tokens.Where(t => t.TokenType is not (Kind.WhiteSpace or Kind.EndOfFile)).ToArray();
}

sealed record Request(long id, string operation, string sql, int start, int end);
sealed record Result(int status, object? data = null);

// A SELECT can still contain a nested write, assign a variable or advance a sequence.
sealed class ReadGuard : TSqlFragmentVisitor
{
    public bool Denied { get; private set; }

    public override void Visit(DataModificationTableReference node) => Denied = true;
    public override void Visit(SelectSetVariable node) => Denied = true;
    public override void Visit(NextValueForExpression node) => Denied = true;
}

sealed class NestedStatement(TSqlStatement root, int position) : TSqlFragmentVisitor
{
    public bool Found { get; private set; }

    public override void Visit(TSqlStatement node)
    {
        if (node != root && node.StartOffset <= position && position <= node.StartOffset + node.FragmentLength)
            Found = true;
    }
}
