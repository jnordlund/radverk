// SQL stays on stdin/stdout. Offsets on the wire count Unicode scalars like EdTUI.
// ScriptDom uses UTF-16 code units internally.
using System.Text;
using System.Text.Json;
using Microsoft.SqlServer.TransactSql.ScriptDom;
using Token = Microsoft.SqlServer.TransactSql.ScriptDom.TSqlParserToken;
using Kind = Microsoft.SqlServer.TransactSql.ScriptDom.TSqlTokenType;

try
{
    Console.InputEncoding = Console.OutputEncoding = new UTF8Encoding(false);
    using var input = new StreamReader(Console.OpenStandardInput(), Console.InputEncoding, false);
    string sql = input.ReadToEnd();
    var parser = new TSql160Parser(initialQuotedIdentifiers: true);

    if (args[0] == "diagnostics")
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
        Console.Write(JsonSerializer.Serialize(diagnostics));
        return 0;
    }

    int first = Offset(sql, int.Parse(args[1])), last = Offset(sql, int.Parse(args[2]));
    if (args[0] == "statement")
    {
        var script = Parse(parser, sql);
        var statements = script.Batches.SelectMany(b => b.Statements);
        // Prefer the following token at a shared boundary. Never guess across whitespace.
        var statement = statements.FirstOrDefault(s =>
            s.StartOffset <= first && first < s.StartOffset + s.FragmentLength)
            ?? statements.FirstOrDefault(s => s.StartOffset + s.FragmentLength == first);
        if (statement is null) return 2;
        // A cursor inside e.g. a procedure body or an IF must not run the outer statement.
        var guard = new NestedStatement(statement, first);
        statement.Accept(guard);
        if (guard.Found) return 5;
        int start = statement.StartOffset, end = start + statement.FragmentLength;
        var isolated = Parse(parser, sql[start..end]).Batches.SelectMany(b => b.Statements);
        if (isolated.SingleOrDefault()?.GetType() != statement.GetType()) return 2;
        Console.Write(JsonSerializer.Serialize(new { start = Position(sql, start), end = Position(sql, end) }));
        return 0;
    }
    if (args[0] != "format") return 1;
    bool selection = first != last;
    int left = selection ? first : 0, right = selection ? last : sql.Length;
    var original = Tokens(parser, sql);
    if (original.Any(t => Inside(t, left) || Inside(t, right))) return 4;
    var part = sql[left..right];
    var scriptPart = Parse(parser, part);
    if (!scriptPart.Batches.Any(b => b.Statements.Count > 0)) return 2;

    var generator = new Sql160ScriptGenerator(new SqlScriptGeneratorOptions {
        PreserveComments = true, AlignClauseBodies = false, MultilineSelectElementsList = false
    });
    generator.GenerateScript(scriptPart, out string layout);
    var before = Tokens(parser, part);
    var after = Tokens(parser, layout);
    // Apply spacing and keyword casing only. ScriptDom may add AS, terminators,
    // explicit defaults, or even rewrite a literal. Never accept those rewrites.
    var output = new StringBuilder(part[..before[0].Offset]);
    int cursor = first, j = 0;
    foreach (var token in before)
    {
        while (j < after.Length && !Same(token, after[j]) && after[j].TokenType is Kind.Semicolon or Kind.As)
            j++;
        bool matched = j < after.Length && Same(token, after[j]);
        if (!matched && token.TokenType != Kind.Semicolon) return 4;
        if (matched && j > 0)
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
    if (original.Length != check.Length || !original.Zip(check, Same).All(equal => equal)) return 4;
    Parse(parser, formatted);
    Console.Write(JsonSerializer.Serialize(new { formatted, cursor = selection ? 0 : Position(formatted, cursor) }));
    return 0;
}
catch (InvalidDataException) { return 3; }
catch (Exception) { return 1; }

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

sealed class NestedStatement(TSqlStatement root, int position) : TSqlFragmentVisitor
{
    public bool Found { get; private set; }

    public override void Visit(TSqlStatement node)
    {
        if (node != root && node.StartOffset <= position && position <= node.StartOffset + node.FragmentLength)
            Found = true;
    }
}
