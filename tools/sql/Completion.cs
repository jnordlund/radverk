using Microsoft.SqlServer.TransactSql.ScriptDom;

// Only inspect the editor copy. The cursor points at a stand-in identifier,
// so a trailing dot can have a parse tree without changing the user's SQL.
sealed class Completion(string sql, int cursor) : TSqlFragmentVisitor
{
    readonly Dictionary<string, string[]> locals = new(StringComparer.OrdinalIgnoreCase);
    readonly List<string[]> variables = new();
    readonly List<QuerySpecification> scopes = new();

    bool Contains(TSqlFragment node) =>
        node.StartOffset <= cursor && cursor < node.StartOffset + node.FragmentLength;

    bool Before(TSqlFragment node) => node.StartOffset + node.FragmentLength <= cursor;

    public static Result Analyze(TSqlParser parser, string sql, int offset)
    {
        if (sql.Length > 1024 * 1024) return new(3);
        var script = (TSqlScript)parser.Parse(new StringReader(sql), out var errors);
        if (errors.Count != 0 || script.ScriptTokenStream.Count > 65536) return new(3);
        var visitor = new Completion(sql, offset);
        foreach (var batch in script.Batches)
        {
            if (batch.StartOffset > offset) break;
            visitor.variables.Clear();
            batch.Accept(visitor);
        }
        // Only SELECT scopes are modeled here. Keep the editor's bindings
        // for other statements such as UPDATE ... FROM.
        if (visitor.scopes.Count == 0) return new(2);
        var names = visitor.locals.Select(pair => new object[] { pair.Key, pair.Value });
        return new(0, new { completion = new { locals = names, visitor.variables, sources = visitor.Sources() } });
    }

    public override void Visit(DeclareVariableElement node)
    {
        if (Before(node) && node.DataType is { } type)
            variables.Add([node.VariableName.Value, sql.Substring(type.StartOffset, type.FragmentLength)]);
    }

    public override void Visit(CreateTableStatement node)
    {
        var name = node.SchemaObjectName.BaseIdentifier.Value;
        if (Before(node) && name.StartsWith('#') && node.Definition != null)
            locals[name] = node.Definition.ColumnDefinitions.Select(c => c.ColumnIdentifier.Value).ToArray();
    }

    public override void Visit(DropTableStatement node)
    {
        if (Before(node))
            foreach (var name in node.Objects) locals.Remove(name.BaseIdentifier.Value);
    }

    public override void Visit(StatementWithCtesAndXmlNamespaces node)
    {
        if (!Contains(node) || node.WithCtesAndXmlNamespaces == null) return;
        foreach (var cte in node.WithCtesAndXmlNamespaces.CommonTableExpressions)
        {
            if (Before(cte) || (cte.Columns.Count != 0 && InRecursiveMember(cte.QueryExpression)))
                locals[cte.ExpressionName.Value] = Projection(cte.Columns, cte.QueryExpression);
            if (!Before(cte)) break;
        }
    }

    bool InRecursiveMember(QueryExpression query)
    {
        // Set operators are left-associative. Visit only the arm containing the cursor.
        while (query is BinaryQueryExpression binary)
        {
            if (Contains(binary.SecondQueryExpression))
                return binary.BinaryQueryExpressionType == BinaryQueryExpressionType.Union && binary.All;
            query = binary.FirstQueryExpression;
        }
        return false;
    }

    public override void Visit(QueryDerivedTable node)
    {
        if (Contains(node)) scopes.Clear();
    }

    public override void Visit(QuerySpecification node)
    {
        if (Contains(node)) scopes.Add(node);
    }

    static string[] Projection(IList<Identifier> fields, QueryExpression query)
    {
        if (fields.Count != 0) return fields.Select(f => f.Value).ToArray();
        // A set expression takes its output names from the first arm.
        while (true)
        {
            if (query is QueryParenthesisExpression parens) query = parens.QueryExpression;
            else if (query is BinaryQueryExpression binary) query = binary.FirstQueryExpression;
            else break;
        }
        if (query is not QuerySpecification select) return [];
        return select.SelectElements.OfType<SelectScalarExpression>()
            .Select(c => c.ColumnName?.Value ??
                (c.Expression as ColumnReferenceExpression)?.MultiPartIdentifier?.Identifiers.LastOrDefault()?.Value)
            .OfType<string>().ToArray();
    }

    sealed record Source(string table, string? alias, string? schema, string[]? columns, bool outer);

    IEnumerable<Source> Sources()
    {
        var hidden = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        for (int i = scopes.Count - 1; i >= 0; i--)
        {
            if (scopes[i].FromClause is not { } from) continue;
            bool outer = i != scopes.Count - 1;
            var current = new List<string>();
            var stack = new Stack<TableReference>(from.TableReferences.Reverse());
            while (stack.TryPop(out var table))
            {
                if (table is JoinTableReference join)
                {
                    stack.Push(join.SecondTableReference);
                    stack.Push(join.FirstTableReference);
                    continue;
                }
                if (table is JoinParenthesisTableReference grouped)
                {
                    stack.Push(grouped.Join);
                    continue;
                }
                Source? source = table switch
                {
                    NamedTableReference t when !Contains(t.SchemaObject) && t.SchemaObject.Identifiers.Count <= 2 =>
                        new(t.SchemaObject.BaseIdentifier.Value, t.Alias?.Value, t.SchemaObject.SchemaIdentifier?.Value, null, outer),
                    QueryDerivedTable d when d.Alias != null =>
                        new(d.Alias.Value, null, null, Projection(d.Columns, d.QueryExpression), outer),
                    InlineDerivedTable d when d.Alias != null =>
                        new(d.Alias.Value, null, null, d.Columns.Select(c => c.Value).ToArray(), outer),
                    _ => null
                };
                if (source == null) continue;
                string name = source.alias ?? source.table;
                if (!hidden.Contains(name)) yield return source;
                current.Add(name);
            }
            hidden.UnionWith(current);
        }
    }
}
