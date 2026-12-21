"""Script synthetic objects from the installed client in a disposable Rex session."""
import json
import subprocess

from installed_sql import expect_value, installed_terminal, profile, script
from rex_terminal import F5


def check_scripts(path, port, password, sqlcmd, *, vectors=False):
    def sql(text):
        subprocess.run(sqlcmd, input=("USE radverk_test; SET QUOTED_IDENTIFIER ON; SET ANSI_NULLS ON;\nGO\n" + text + "\nGO\n").encode(),
                       check=True, timeout=30)

    def check_computed_columns():
        sql("""BEGIN TRY
    INSERT reports.ComputedSample (id) VALUES (NULL);
    THROW 51015, 'Required computed column accepted NULL', 1;
END TRY
BEGIN CATCH
    IF ERROR_NUMBER() <> 515 THROW;
END CATCH;
INSERT reports.ComputedSample (id, amount) VALUES (3, NULL);
IF NOT EXISTS (SELECT 1 FROM reports.ComputedSample WHERE score=6 AND total IS NULL AND fallback=0)
    THROW 51016, 'Unexpected computed values', 1;
IF (SELECT COUNT(*) FROM sys.computed_columns WHERE object_id=OBJECT_ID('reports.ComputedSample')
    AND ((name='score' AND is_persisted=1 AND is_nullable=0)
      OR (name='total' AND is_persisted=1 AND is_nullable=1)
      OR (name='fallback' AND is_persisted=0 AND is_nullable=0))) <> 3
    THROW 51017, 'Unexpected computed column metadata', 1;""")

    if vectors:
        sql("""CREATE TABLE reports.FeatureVec (id int PRIMARY KEY, payload vector(3) NULL, wide vector(12) NULL);
INSERT reports.FeatureVec VALUES (1,NULL,NULL),(2,N'[0.5,-1,2.25]',N'[1,2,3,4,5,6,7,8,9,10,11,12]'),(3,NULL,NULL);
GRANT SELECT ON reports.FeatureVec TO radverk_probe;""")
    aliases = ["cursor"] if vectors else ["cursor", "vector"]
    for alias in aliases:
        sql(f"""CREATE TYPE reports.[{alias}] FROM nvarchar(10) NULL;
GO
CREATE TABLE reports.Alias_{alias} (v reports.[{alias}] NULL);
GO
CREATE PROCEDURE reports.Use_{alias} @arg reports.[{alias}] AS SELECT @arg AS Value;
GO
GRANT EXECUTE ON reports.Use_{alias} TO radverk_probe;""")
    sql("""SET ANSI_NULL_DFLT_ON ON;
CREATE TABLE reports.PriceInput (
    price smallmoney, dollars AS ROUND(price,2) PERSISTED,
    rounded AS ROUND(price,1), PRIMARY KEY(price)
);
GO
CREATE TYPE reports.CodeX FROM varchar(8) NULL;
GO
CREATE TYPE reports.WideX FROM nvarchar(10) NULL;
GO
CREATE TYPE reports.FixedX FROM char(3) NULL;
GO
CREATE TYPE reports.PriceX FROM decimal(10,2) NULL;
GO
CREATE TABLE reports.AliasKeys (
    id int NOT NULL, other int NOT NULL,
    code reports.CodeX NULL, wide reports.WideX NOT NULL, fixed_code reports.FixedX NULL,
    price reports.PriceX NULL, label sysname NULL, plain nvarchar(8) COLLATE Latin1_General_BIN2 NULL,
    CONSTRAINT PK_Alias PRIMARY KEY (id) WITH (IGNORE_DUP_KEY=ON),
    CONSTRAINT UQ_Alias UNIQUE (other) WITH (IGNORE_DUP_KEY=ON)
);
CREATE TABLE reports.StrictKeys (
    id int PRIMARY KEY WITH (IGNORE_DUP_KEY=OFF),
    other int UNIQUE WITH (IGNORE_DUP_KEY=OFF)
);
GRANT CREATE TABLE TO radverk_probe;
GRANT ALTER, REFERENCES ON SCHEMA::reports TO radverk_probe;
SELECT column_id,name,user_type_id,max_length,collation_name,is_nullable INTO dbo.ExpectedColumns
FROM sys.columns WHERE object_id=OBJECT_ID('reports.AliasKeys');
CREATE TABLE reports.LegacyText (body text);
CREATE TABLE reports.LegacyWide (body ntext);
CREATE TABLE dbo.RestrictedTable (body text);
GRANT SELECT ON dbo.RestrictedTable TO radverk_probe;
GO
CREATE PROC reports.OptionalArg @qty int=42, @result int OUTPUT AS SET @result=ISNULL(@qty,-1);
GO
GRANT EXECUTE ON reports.OptionalArg TO radverk_probe;
GO
CREATE OR ALTER PROC reports.Original @amount decimal(19,4), @text nvarchar(max) OUTPUT
AS
BEGIN
    SET @text=N'CREATE PROC reports.Original';
END
GO
EXEC sp_rename N'reports.Original', N'CurrentProc';
GRANT ALTER, EXECUTE ON reports.CurrentProc TO radverk_probe;
GO
CREATE TABLE reports.Example (
    id int IDENTITY(3,2), other int NOT NULL, [n]]ote] nvarchar(36) DEFAULT N'Malmö',
    amount decimal(12,4) CHECK (amount >= 0), total AS amount*2 PERSISTED,
    CONSTRAINT PK_Example PRIMARY KEY (id DESC, other),
    CONSTRAINT FK_Example FOREIGN KEY (other) REFERENCES dbo.Probe(id)
);
GO
CREATE VIEW reports.VisibleView AS SELECT 1 AS id;
GO
CREATE TABLE reports.ComputedSample (
    id int NULL, amount int NULL,
    score AS (id*2) PERSISTED NOT NULL,
    total AS (amount*3) PERSISTED,
    fallback AS ISNULL(amount,0),
    CONSTRAINT CK_Score CHECK (score>0)
);
GO
CREATE VIEW dbo.SecretView WITH ENCRYPTION AS SELECT 1 AS id;
GO
GRANT SELECT ON dbo.SecretView TO radverk_probe;
GO
-- Build mixed line endings on the server so sqlcmd cannot translate the fixture.
DECLARE @literal nvarchar(32) = N'N''A' + NCHAR(13) + NCHAR(10) + N'B' + NCHAR(10) + N'C''';
EXEC(N'CREATE VIEW reports.LineView AS SELECT ' + @literal + N' AS v;');
EXEC(N'CREATE PROCEDURE reports.LineProc AS SELECT ' + @literal + N' AS v;');
EXEC(N'CREATE FUNCTION reports.LineFn() RETURNS nvarchar(32) AS BEGIN RETURN ' + @literal + N'; END;');
EXEC(N'ALTER TABLE reports.Example ADD marker nvarchar(32) DEFAULT ' + @literal + N';');
GRANT ALTER ON reports.LineView TO radverk_probe;
GRANT ALTER ON reports.LineProc TO radverk_probe;
GRANT ALTER ON reports.LineFn TO radverk_probe;""")
    binary = path / "cargo/bin/radverk"
    settings = path / "settings"
    with profile(binary, settings, port, password), installed_terminal(binary, settings) as t:
        t.resize(140, 42)
        t.expect("DEV / radverk_test", "dbo.", "LIVE SQL", timeout=30)

        def menu(name):
            # The name may already be visible. Wait for the search to open and
            # close before clicking a footer that moves between object types.
            t.send("2/" + name)
            t.expect("Find object", name)
            t.send("\r")
            t.expect("s Script as", name, absent=("Find object",))
            t.click("s Script as")
            t.expect("Script as", "c  CREATE", "d  DROP", "Esc  Close")

        def save(filename):
            t.expect("Not executed", "DEV / radverk_test", "Ready", timeout=20)
            t.send("\x07")
            t.expect("Save SQL as")
            t.send(filename + "\r")
            t.expect("Saved " + filename)
            # Text mode would silently turn CRLF into LF.
            return (settings / filename).read_bytes().decode("utf-8")

        for name, message in (("RestrictedTable", "requires VIEW DEFINITION"),
                              ("LegacyText", "column [body] (text)"),
                              ("LegacyWide", "column [body] (ntext)")):
            menu(name)
            t.send("c")
            t.expect(message)
            t.send("\x1b")
        print("PASS  Missing permission and unsupported legacy columns have distinct diagnostics", flush=True)

        if vectors:
            menu("FeatureVec")
            t.send("c")
            t.expect("column [payload] (vector)")
            t.send("\x1b")
            script(t, "SELECT * FROM reports.FeatureVec ORDER BY id; SELECT 99 AS NextSet;")
            t.expect("Done", "1/2", "3 rows", absent=("Partial",))
            t.send("5x")
            t.expect("Export result")
            t.send("vectors.json\r")
            t.expect("Exported 3 rows")
            rows = json.loads((settings / "vectors.json").read_bytes())
            if (len(rows) != 3 or any(rows[i][col] is not None for i in (0, 2) for col in ("payload", "wide"))
                    or json.loads(rows[1]["payload"]) != [0.5, -1, 2.25]
                    or json.loads(rows[1]["wide"]) != list(range(1, 13))):
                raise RuntimeError("Vector export lost components or NULL values")
            t.send("]")
            t.expect("NextSet", "2/2", "1 row")
            expect_value(t, 99)
            t.send("2/FeatureVec\r")
            t.expect("reports.FeatureVec", absent=("Find object",))
            t.send("v")
            t.expect("Table preview", "[0.5,-1.0")
            t.send("\x1b")
            print("PASS  Native vectors, NULLs, export, later result sets and table preview", flush=True)

        def check_keys():
            sql("""INSERT reports.AliasKeys (id,other,wide) VALUES (1,1,N'a');
INSERT reports.AliasKeys (id,other,wide) VALUES (1,10,N'b'),(2,2,N'c');
INSERT reports.AliasKeys (id,other,wide) VALUES (11,1,N'd'),(3,3,N'e');
IF (SELECT COUNT(*) FROM reports.AliasKeys WHERE id=other) <> 3
    THROW 51018, 'Incorrect duplicate handling', 1;
INSERT reports.StrictKeys VALUES (1,1);""")
            for duplicate in ("(1,10)", "(10,1)"):
                sql(f"""BEGIN TRY
    INSERT reports.StrictKeys VALUES {duplicate},(2,2);
    THROW 51019, 'Strict key ignored a duplicate', 1;
END TRY
BEGIN CATCH
    IF ERROR_NUMBER() <> 2627 THROW;
END CATCH;
IF (SELECT COUNT(*) FROM reports.StrictKeys) <> 1
    THROW 51020, 'Strict key allowed a partial insert', 1;""")

        check_keys()
        for name in ("AliasKeys", "StrictKeys"):
            menu(name)
            t.send("c")
            t.expect("Not executed", "CREATE TABLE", "Ready")
            sql(f"DROP TABLE reports.{name};")
            t.send(F5)
            t.expect("Done", "0 result sets")
        sql("""IF EXISTS (SELECT * FROM dbo.ExpectedColumns EXCEPT
    SELECT column_id,name,user_type_id,max_length,collation_name,is_nullable FROM sys.columns
    WHERE object_id=OBJECT_ID('reports.AliasKeys'))
    THROW 51021, 'Alias, collation or nullability changed', 1;""")
        check_keys()
        print("PASS  CREATE preserves aliases, collations and duplicate handling for primary and unique keys", flush=True)

        for alias in aliases:
            menu("Alias_" + alias)
            t.send("c")
            table = save(alias + "-table.sql")
            menu("Use_" + alias)
            t.send("e")
            call = save(alias + "-call.sql")
            if any(f"[reports].[{alias}]" not in text for text in (table, call)):
                raise RuntimeError("System type restrictions hid a user-defined alias")
            sql(f"DROP TABLE reports.Alias_{alias};\nGO\n" + table + "\nGO\n" + call)
        print("PASS  Alias names that overlap built-in types in CREATE and EXEC", flush=True)

        menu("PriceInput")
        t.send("c")
        generated = save("computed-pk.sql")
        if "Review computed column nullability" not in generated:
            raise RuntimeError("Missing inferred nullability warning")
        sql("""SELECT name,is_nullable,is_persisted INTO dbo.ExpectedPrice
FROM sys.computed_columns WHERE object_id=OBJECT_ID('reports.PriceInput');
IF (SELECT COUNT(*) FROM dbo.ExpectedPrice WHERE is_nullable=1)<>2
    THROW 51022, 'Unexpected source nullability', 1;
DROP TABLE reports.PriceInput;
GO
SET ANSI_NULL_DFLT_ON ON;
GO
""" + generated + """
GO
IF EXISTS (SELECT * FROM dbo.ExpectedPrice EXCEPT
    SELECT name,is_nullable,is_persisted FROM sys.computed_columns
    WHERE object_id=OBJECT_ID('reports.PriceInput'))
    THROW 51023, 'Changed computed nullability for primary key input', 1;
INSERT reports.PriceInput(price) VALUES (17),(23);
IF (SELECT SUM(dollars) FROM reports.PriceInput)<>40
    THROW 51024, 'Changed computed values', 1;""")
        print("PASS  Computed columns with implicit primary key nullability", flush=True)

        menu("OptionalArg")
        t.send("e")
        template = save("defaults.sql")
        if "Uninitialized variables pass NULL" not in template or "pass DEFAULT or omit" not in template:
            raise RuntimeError("Missing explanation of procedure defaults")
        for arg, expected_value in (("@qty", -1), ("DEFAULT", 42), (None, 42), ("7", 7)):
            call = template.replace("@qty = @qty,", f"@qty = {arg}," if arg else "")
            script(t, call)
            t.expect("Done", "1 row", "@result")
            expect_value(t, expected_value)
        print("PASS  EXEC explains NULL and DEFAULT and preserves OUTPUT", flush=True)

        menu("SecretView")
        t.send("a")
        t.expect("Definition unavailable")
        t.send("\x1b")
        menu("CurrentProc")
        t.expect("a  ALTER", "e  EXEC")
        t.click("a  ALTER")
        alter = save("alter.sql")
        if ("ALTER PROCEDURE [reports].[CurrentProc]" not in alter
                or "N'CREATE PROC reports.Original'" not in alter):
            raise RuntimeError("Expected the current object name and the original literal")
        sql("""IF OBJECT_DEFINITION(OBJECT_ID('reports.CurrentProc')) NOT LIKE '%PROC reports.Original @%'
THROW 51010, 'Unexpected execution', 1;""")
        t.send(F5)
        t.expect("Done", "0 result sets")
        sql("""IF ISNULL(CHARINDEX(N'[reports].[CurrentProc]', OBJECT_DEFINITION(OBJECT_ID('reports.CurrentProc'))),0)=0
THROW 51011, 'ALTER did not run', 1;""")
        print("PASS  Hidden definition, renamed procedure and explicit F5", flush=True)
        menu("CurrentProc")
        t.send("e")
        template = save("exec.sql")
        if not all(s in template for s in ("[decimal](19,4)", "[nvarchar](max)", "@text = @text OUTPUT")):
            raise RuntimeError("Incomplete EXEC template")
        t.send(F5)
        t.expect("Done", "1 row", "CREATE PROC")
        t.send("5++++++++++++++++++++")
        t.expect("CREATE PROC reports.Original")
        menu("Tax")
        t.send("c")
        function = save("function.sql")
        if "CREATE FUNCTION [reports].[Tax]" not in function:
            raise RuntimeError("Missing function definition")
        print("PASS  EXEC with typed input and output, function CREATE", flush=True)
        menu("VisibleView")
        t.send("a")
        view = save("view.sql")
        if "ALTER VIEW [reports].[VisibleView]" not in view:
            raise RuntimeError("Missing view definition")
        value = "A\r\nB\nC"
        literal = f"N'{value}'"
        expected = "0x" + value.encode("utf-16le").hex()
        for name in ("LineView", "LineProc", "LineFn"):
            for action in ("CREATE", "ALTER"):
                menu(name)
                t.send(action[0].lower())
                generated = save(f"{name}-{action}.sql")
                if literal not in generated:
                    raise RuntimeError(f"{action} changed line endings in {name}")
                if action == "ALTER":
                    t.send(F5)
                    t.expect("Done", "0 result sets")
        sql(f"""DECLARE @values TABLE (v nvarchar(32));
INSERT @values SELECT v FROM reports.LineView;
INSERT @values EXEC reports.LineProc;
INSERT @values SELECT reports.LineFn();
IF (SELECT COUNT(*) FROM @values WHERE CONVERT(varbinary(64),v)={expected}) <> 3
    THROW 51013, 'ALTER changed a string literal', 1;""")
        print("PASS  Mixed line endings in saved CREATE and ALTER scripts and executed modules", flush=True)

        check_computed_columns()
        menu("ComputedSample")
        t.send("c")
        computed = save("computed.sql")
        sql("DROP TABLE reports.ComputedSample;\nGO\n" + computed)
        check_computed_columns()
        sql("GRANT INSERT, SELECT ON reports.ComputedSample TO radverk_probe;")
        script(t, "INSERT reports.ComputedSample (id) VALUES (NULL);")
        t.expect("Failed", "SQL 515")
        script(t, "SELECT score AS ComputedScore FROM reports.ComputedSample;")
        t.expect("Done", "1 row", "ComputedScore")
        expect_value(t, 6)
        print("PASS  CREATE preserves computed column nullability, persistence and values", flush=True)

        menu("Example")
        t.expect("c  CREATE", absent=("a  ALTER", "e  EXEC"))
        t.click("c  CREATE")
        table = save("table.sql")
        if not all(s in table for s in ("IDENTITY(3,2)", "[n]]ote] [nvarchar](36)", "DEFAULT",
                                        "[id] DESC, [other] ASC", "PERSISTED", "CHECK", "FOREIGN KEY")):
            raise RuntimeError("Incomplete table template")
        if literal not in table:
            raise RuntimeError("CREATE TABLE changed line endings in a default")
        sql("DROP TABLE reports.Example; SET QUOTED_IDENTIFIER OFF;\nGO\n" + table)
        sql(f"""INSERT reports.Example (other) VALUES (1);
IF NOT EXISTS (SELECT 1 FROM reports.Example WHERE CONVERT(varbinary(64),marker)={expected})
    THROW 51014, 'CREATE TABLE changed a default literal', 1;""")
        t.resize(80, 24)
        t.send("2/Example\rs")
        t.expect("c  CREATE", "d  DROP")
        t.click("d  DROP")
        if save("drop.sql") != "DROP TABLE [reports].[Example];":
            raise RuntimeError("Unexpected DROP script")
        sql("""IF OBJECT_ID('reports.Example','U') IS NULL THROW 51012, 'Unexpected DROP', 1;""")
        print("PASS  Recreated synthetic table, DROP only opened a tab at 80 x 24", flush=True)

        sql("""DECLARE @ddl nvarchar(max) =
    N'CREATE TABLE reports.Unusual (id int, [A'+NCHAR(9)+N'B] int, tail int);
      CREATE TABLE reports.[Odd'+NCHAR(10)+N'Name] (id int);';
EXEC sys.sp_executesql @ddl;""")
        t.resize(140, 42)
        t.send("2r")
        t.expect("Skipped objects with control characters", "dbo.", timeout=20)
        t.send("/Unusual")
        t.expect("Find object", absent=("reports.Unusual",))
        t.send("\x1b")
        menu("ComputedSample")
        t.send("\x1b")
        print("PASS  Unsafe names omit whole objects while ordinary objects remain available", flush=True)
