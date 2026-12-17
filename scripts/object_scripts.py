"""Script synthetic objects from the installed client in a disposable Rex session."""
import subprocess

from installed_sql import installed_terminal, profile
from rex_terminal import F5


def check_scripts(path, port, password, sqlcmd):
    def sql(text):
        subprocess.run(sqlcmd, input=("USE radverk_test; SET QUOTED_IDENTIFIER ON; SET ANSI_NULLS ON;\nGO\n" + text + "\nGO\n").encode(),
                       check=True, timeout=30)

    sql("""CREATE OR ALTER PROC reports.Original @amount decimal(19,4), @text nvarchar(max) OUTPUT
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
CREATE VIEW dbo.SecretView WITH ENCRYPTION AS SELECT 1 AS id;
GO
GRANT SELECT ON dbo.SecretView TO radverk_probe;""")
    binary = path / "cargo/bin/radverk"
    settings = path / "settings"
    with profile(binary, settings, port, password), installed_terminal(binary, settings) as t:
        t.resize(140, 42)
        t.expect("DEV / radverk_test", "dbo.", "LIVE SQL", timeout=30)

        def menu(name):
            t.send("2/" + name + "\r")
            t.expect("s Script as", name, absent=("Find object",))
            t.click("s Script as")
            t.expect("Script as", "c  CREATE", "d  DROP", "Esc  Close")

        def save(filename):
            t.expect("Not executed", "DEV / radverk_test", "Ready", timeout=20)
            t.send("\x07")
            t.expect("Save SQL as")
            t.send(filename + "\r")
            t.expect("Saved " + filename)
            return (settings / filename).read_text()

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
        menu("Example")
        t.expect("c  CREATE", absent=("a  ALTER", "e  EXEC"))
        t.click("c  CREATE")
        table = save("table.sql")
        if not all(s in table for s in ("IDENTITY(3,2)", "[n]]ote] [nvarchar](36)", "DEFAULT",
                                        "[id] DESC, [other] ASC", "PERSISTED", "CHECK", "FOREIGN KEY")):
            raise RuntimeError("Incomplete table template")
        sql("DROP TABLE reports.Example; SET QUOTED_IDENTIFIER OFF;\nGO\n" + table)
        t.resize(80, 24)
        t.send("2/Example\rs")
        t.expect("c  CREATE", "d  DROP")
        t.click("d  DROP")
        if save("drop.sql") != "DROP TABLE [reports].[Example];":
            raise RuntimeError("Unexpected DROP script")
        sql("""IF OBJECT_ID('reports.Example','U') IS NULL THROW 51012, 'Unexpected DROP', 1;""")
        print("PASS  Recreated synthetic table, DROP only opened a tab at 80 x 24", flush=True)
