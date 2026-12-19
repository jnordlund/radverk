"""Generate and run table designer scripts only on the synthetic test database."""
import subprocess

from installed_sql import installed_terminal, profile
from rex_terminal import F5


def check_designer(path, port, password, sqlcmd):
    def sql(text):
        batch = "USE radverk_test;\nGO\n" + text + "\nGO\n"
        subprocess.run(sqlcmd, input=batch.encode(), check=True, timeout=30)

    sql("""GRANT CREATE TABLE TO radverk_probe;
GRANT ALTER ON SCHEMA::reports TO radverk_probe;
CREATE TABLE reports.DsgnComputed (id int, value AS id+1);""")
    binary = path / "cargo/bin/radverk"
    settings = path / "designer-settings"
    with profile(binary, settings, port, password), installed_terminal(binary, settings) as t:
        t.resize(80, 24)
        t.expect("DEV / radverk_test", "dbo.", "LIVE SQL", timeout=30)
        t.send("2")
        t.expect("g Design")
        t.click("g Design")
        t.expect("Table designer", "n  New table")
        t.click("n  New table")
        t.expect("Enter Continue")
        t.send("Dsgn]Orders\t\x15reports\r")
        t.expect("CREATE", "[reports].[Dsgn]]Orders]", "a Add")

        def add(name, datatype, options=""):
            t.click("a Add")
            t.expect("Add column", "Enter Save column")
            t.send(name + "\t" + datatype + options + "\r")
            t.expect("Table designer · Columns", name, "a Add")

        def save(file):
            t.expect("Not executed", "DEV / radverk_test", timeout=15)
            t.send("\x07")
            t.expect("Save SQL as")
            t.send(file + "\r")
            t.expect("Saved " + file)
            return (settings / file).read_text()

        def existing():
            t.send("2/Dsgn]Orders\rg")
            t.expect("e  Edit selected", "reports.Dsgn]Orders")
            t.click("e  Edit selected")
            t.expect("ALTER", "Primary key", "g Review SQL", timeout=20)

        add("tenant", "int", "\t\t\t\t ")
        add("id", "bigint", "\t\t \t\t ")
        add("ci]ty", "nvarchar(50)", "\t\t\tN'Malmo'")
        t.expect("Primary key  [tenant], [id]")
        t.click("g Review SQL")
        create = save("designer-create.sql")
        assert "CREATE TABLE [reports].[Dsgn]]Orders]" in create
        assert "PRIMARY KEY ([tenant], [id])" in create and "IDENTITY(1,1)" in create
        assert "[ci]]ty] nvarchar(50) NULL DEFAULT (N'Malmo')" in create
        sql("IF OBJECT_ID('reports.[Dsgn]]Orders]') IS NOT NULL THROW 51000, 'Auto-create', 1;")
        t.send(F5)
        t.expect("Done", "0 result sets", timeout=30)
        sql("""INSERT reports.[Dsgn]]Orders](tenant) VALUES(1);
IF NOT EXISTS(SELECT 1 FROM reports.[Dsgn]]Orders] WHERE id=1 AND [ci]]ty]=N'Malmo')
THROW 51000, 'Wrong default or identity', 1;""")
        existing()
        add("amount", "decimal(12,2)")
        t.send("g")
        alter = save("designer-alter.sql")
        assert "ADD [amount] decimal(12,2) NULL" in alter and "DROP" not in alter
        t.send(F5)
        t.expect("Done", "0 result sets", timeout=30)
        sql("""IF COL_LENGTH('reports.[Dsgn]]Orders]','amount') IS NULL OR NOT EXISTS
(SELECT 1 FROM reports.[Dsgn]]Orders] WHERE tenant=1 AND id=1 AND [ci]]ty]=N'Malmo')
THROW 51000, 'Wrong additive change', 1;""")
        existing()
        t.click("ci]ty")
        t.click("Enter Edit")
        t.expect("Edit column", "nvarchar(50)")
        t.send("\x15nvarchar(2)\r")
        t.expect("Possible data loss", "nvarchar(2)")
        t.send("g")
        unsafe = save("designer-risk.sql")
        assert "WARNING" in unsafe and "ALTER COLUMN [ci]]ty] nvarchar(2)" in unsafe
        # A concurrent change must invalidate the risky script, even if the
        # table name is unchanged. The guard runs before the first ALTER.
        sql("ALTER TABLE reports.[Dsgn]]Orders] ADD extra int;")
        t.send(F5)
        t.expect("Failed", "Table changed", timeout=30)
        existing()
        t.send("a")
        t.expect("Add column")
        t.send("cancelled\tint\r")
        t.expect("cancelled", "g Review SQL")
        t.send("\x1b")
        t.expect("g Design")
        t.send("/DsgnComputed\rge")
        t.expect("Unsupported table metadata", timeout=15)
        t.send("\x1b")
        t.expect("g Design")
        sql("""IF COL_LENGTH('reports.[Dsgn]]Orders]','cancelled') IS NOT NULL
OR ISNULL(COL_LENGTH('reports.[Dsgn]]Orders]','ci]ty'),0)<>100
OR NOT EXISTS (SELECT 1 FROM reports.[Dsgn]]Orders] WHERE [ci]]ty]=N'Malmo')
THROW 51000, 'Unreviewed change', 1;""")
        sql("""ALTER TABLE reports.[Dsgn]]Orders] ADD CONSTRAINT chk_amount CHECK(amount >= 0);""")
        existing()
        t.expect("Dependencies detected")
        t.send("\r")
        t.expect("Only new columns can be edited")
        t.send("\x1b")
        t.expect("g Design")
    print("PASS  Table designer, explicit F5, catalog refresh, protected changes and cancellation", flush=True)
