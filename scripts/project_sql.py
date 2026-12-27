"""Build only this trusted synthetic project. Publish only to our disposable database."""
import subprocess

from installed_sql import F6, installed_terminal, profile


def check_project(path, port, password, sqlcmd):
    def sql(text):
        subprocess.run(sqlcmd, input=(text + "\nGO\n").encode(), timeout=45, check=True)

    sql("""CREATE DATABASE rv_project;
GO
ALTER AUTHORIZATION ON DATABASE::rv_project TO radverk_probe;""")
    binary = path / "cargo/bin/radverk"
    settings = path / "project-settings"
    with profile(binary, settings, port, password), installed_terminal(binary, settings) as t:
        root = settings / "Order Store"
        (root / "Tables").mkdir(parents=True)
        (root / "Views").mkdir()
        (root / "Store.sqlproj").write_text("""<Project Sdk="Microsoft.Build.Sql/2.4.0">
  <PropertyGroup>
    <DSP>Microsoft.Data.Tools.Schema.Sql.Sql160DatabaseSchemaProvider</DSP>
  </PropertyGroup>
</Project>""")
        table = root / "Tables/Orders.sql"
        table.write_text("CREATE TABLE dbo.Orders (Id int NOT NULL PRIMARY KEY);")
        view = root / "Views/OrderList.sql"
        broken = "CREATE VIEW dbo.OrderList AS\nSELECT Id FROM dbo.Missing;"
        view.write_text(broken)
        t.resize(80, 24)
        t.expect("DEV / radverk_test", "dbo.", "LIVE SQL", timeout=30)
        t.send("\x0f")
        t.expect("Open UTF-8 SQL")
        t.paste("Order Store/Store.sqlproj")
        t.send("\r")
        t.expect("No build started", "Tables/Orders.sql", "Views/OrderList.sql")
        assert not (root / "obj").exists()
        t.click("b Build")
        t.expect("y Trust once")
        t.click("y Trust once")
        t.expect("Building SQL project", "F6 Cancel")
        t.send(F6)
        t.expect("Cancelled. No package", timeout=15)
        t.send("b")
        t.expect("y Trust once")
        t.click("y Trust once")
        t.expect("SQL71501", "OrderList.sql:2:", "Unresolved reference", timeout=150)
        t.click("Enter Edit")
        t.expect("OrderList.sql", "Missing", "INSERT")
        t.send("\x01")
        t.paste(broken.replace("Missing", "Orders"))
        t.send("\x1b")
        t.expect("Orders;", absent=("INSERT",))
        t.send("\x02b")
        t.expect("Save project scripts")
        t.send("\x1b")
        t.expect("Orders;", absent=("SQL project",))
        t.send("\x13")
        t.expect("Saved OrderList.sql")
        assert "dbo.Orders" in view.read_text()
        t.send("\x02")
        t.expect("a Analyze")
        t.click("a Analyze")
        t.expect("y Trust once")
        t.click("y Trust once")
        t.expect("Analysis succeeded", "Store.dacpac", timeout=90)
        # A failed rebuild must invalidate the preceding successful output.
        original = table.read_text()
        table.write_text("CREATE TABLE dbo.Other (Id int);")
        t.send("b")
        t.expect("y Trust once")
        t.click("y Trust once")
        t.expect("SQL71501", "Unresolved reference", absent=("Store.dacpac",), timeout=90)
        t.send("p")
        t.expect("Build successfully before publishing")
        table.write_text(original)
        t.send("b")
        t.expect("y Trust once")
        t.click("y Trust once")
        t.expect("Build succeeded", "Store.dacpac", timeout=90)
        t.send("\x1b")
        t.expect("Orders;", absent=("SQL project",))
        t.send("2d")
        t.expect("a Publish", "master", timeout=20)
        t.send("/rv_project\r\x02")
        t.expect("DEV / r05 / rv_project", "p Review deploy")
        table.write_text(original + "\n-- changed after build")
        t.click("p Review deploy")
        t.expect("Project or DACPAC changed", "Enter  Close", timeout=30)
        t.send("\r")
        t.expect("a Publish")
        table.write_text(original)
        t.send("\x02")
        t.expect("DEV / r05 / rv_project", "p Review deploy")
        t.click("p Review deploy")
        t.expect("Review DACPAC deployment", "UPDATE", "rv_project", timeout=90)
        t.send("\x1b[F")
        t.expect("y  Publish DACPAC")
        sql("USE rv_project; IF OBJECT_ID('dbo.Orders') IS NOT NULL THROW 51000, 'Premature write', 1;")
        t.click("y  Publish DACPAC")
        t.expect("DACPAC published", "Enter  Close", timeout=90)
        t.send("\r")
        t.expect("a Publish", timeout=20)
        sql("""USE rv_project;
GO
INSERT dbo.Orders VALUES(42);
IF NOT EXISTS (SELECT 1 FROM dbo.OrderList WHERE Id=42) THROW 51000, 'View missing', 1;""")
    print("PASS  SQL project, cancel, diagnostics, edit, analysis, failed rebuild and reviewed publication", flush=True)
