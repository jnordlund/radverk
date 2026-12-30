using Microsoft.SqlServer.TransactSql.ScriptDom;
using Kind = Microsoft.SqlServer.TransactSql.ScriptDom.TSqlTokenType;

// Refine individual tokens, never whole expressions (including their arguments).
// The editor owns styling and resolves eligible names against its local catalog.
sealed class Highlighting : TSqlFragmentVisitor
{
    readonly Dictionary<int, object> roles = new();
    bool localDatabase = true;

    void Mark(TSqlFragment? node, object role)
    {
        if (node != null && node.FirstTokenIndex == node.LastTokenIndex)
            roles[node.FirstTokenIndex] = role;
    }

    public override void Visit(UseStatement node) => localDatabase = false;
    public override void Visit(TableReferenceWithAlias node) => Mark(node.Alias, "alias");
    public override void Visit(SchemaObjectFunctionTableReference node) => Mark(node.SchemaObject.BaseIdentifier, "function");
    public override void Visit(BuiltInFunctionTableReference node) => Mark(node.Name, "function");
    public override void Visit(CastCall node) => roles[node.FirstTokenIndex] = "function";
    public override void Visit(TryCastCall node) => roles[node.FirstTokenIndex] = "function";
    public override void Visit(ConvertCall node) => roles[node.FirstTokenIndex] = "function";
    public override void Visit(TryConvertCall node) => roles[node.FirstTokenIndex] = "function";
    public override void Visit(CoalesceExpression node) => roles[node.FirstTokenIndex] = "function";
    public override void Visit(NullIfExpression node) => roles[node.FirstTokenIndex] = "function";
    public override void Visit(FunctionCall node) => Mark(node.FunctionName, "function");
    public override void Visit(SqlDataTypeReference node) => Mark(node.Name?.BaseIdentifier, "type");
    public override void Visit(UserDataTypeReference node) => Mark(node.Name?.BaseIdentifier, "type");
    public override void Visit(SelectScalarExpression node) => Mark(node.ColumnName?.Identifier, "alias");

    public override void Visit(NamedTableReference node)
    {
        var name = node.SchemaObject;
        // A bare name can refer to a CTE. A three-part name can target another database.
        if (localDatabase && name.Identifiers.Count == 2 && name.SchemaIdentifier != null
            && !name.BaseIdentifier.Value.Contains('\n'))
            Mark(name.BaseIdentifier, new { relation = new[] { name.SchemaIdentifier.Value, name.BaseIdentifier.Value } });
        else
            Mark(name.BaseIdentifier, "table");
    }

    public override void Visit(ColumnReferenceExpression node)
    {
        var parts = node.MultiPartIdentifier?.Identifiers;
        if (parts == null || parts.Count == 0) return;
        Mark(parts[^1], "column");
        if (parts.Count == 2) Mark(parts[0], "qualifier");
    }

    static string? Lexical(TSqlParserToken token) => token.TokenType switch
    {
        Kind.SingleLineComment or Kind.MultilineComment => "comment",
        Kind.AsciiStringLiteral or Kind.UnicodeStringLiteral => "string",
        Kind.Integer or Kind.Numeric or Kind.Real or Kind.HexLiteral or Kind.Money => "number",
        Kind.Variable => "variable",
        Kind.Go => "keyword",
        _ when token.IsKeyword() => "keyword",
        Kind.Identifier when token.Text.ToUpperInvariant() is "APPLY" or "PARTITION" or "ROWS" or "OFFSET" => "keyword",
        _ when token.Text.Length > 0 && "+-*/%=<>!~^&|".Contains(token.Text[0]) => "operator",
        _ => null
    };

    public static List<object[]> Build(TSqlFragment tree, string sql)
    {
        // Bound both the visitor and wire response for dense scripts. The Rust
        // lexer can render the whole document when we omit these optional spans.
        const int Limit = 65536;
        var tokens = tree.ScriptTokenStream;
        if (tokens == null || tokens.Count > 2 * Limit) return [];
        var visitor = new Highlighting();
        tree.Accept(visitor);
        var spans = new List<object[]>();
        // Zero-based scalar columns, exclusive ends. Scan UTF-16 once, splitting
        // multiline tokens so the renderer can seek directly to a visible row.
        int offset = 0, row = 0, col = 0;
        for (int i = 0; i < tokens.Count; i++)
        {
            var token = tokens[i];
            if (token.TokenType == Kind.EndOfFile) break;
            if (!visitor.roles.TryGetValue(i, out var role)) role = Lexical(token);
            int start = col;
            int end = token.Offset + token.Text.Length;
            while (offset < end)
            {
                char c = sql[offset++];
                if (c == '\n')
                {
                    if (role != null && col > start) spans.Add([row, start, col, role]);
                    row++;
                    start = col = 0;
                }
                else if (!char.IsLowSurrogate(c) && !(c == '\r' && offset < sql.Length && sql[offset] == '\n')) col++;
                if (spans.Count > Limit) return [];
            }
            if (role != null && col > start) spans.Add([row, start, col, role]);
        }
        return spans;
    }
}
