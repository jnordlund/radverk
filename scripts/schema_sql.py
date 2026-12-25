"""Read-only schema comparison between two synthetic databases in the Rex fixture."""
import os
import subprocess
from installed_sql import F6, installed_terminal, profile, save_profile


def check_live_schema(path, port, password, sqlcmd):
    def sql(text):
        subprocess.run(sqlcmd, input=(text + "\nGO\n").encode(), timeout=45, check=True)

    for name, length, amount in [("rv_blue", 50, 2), ("rv_green", 20, 1), ("rv_twin", 20, 1)]:
        sql(f"""CREATE DATABASE {name};
GO
ALTER AUTHORIZATION ON DATABASE::{name} TO radverk_probe;
USE {name};
CREATE TABLE dbo.Orders(id int NOT NULL, City nvarchar({length}));
GO
CREATE PROCEDURE dbo.Total AS SELECT {amount} AS Qty;""")
    sql("USE rv_blue; CREATE TABLE dbo.NewTable(id int NOT NULL);")
    binary = path / "cargo/bin/radverk"
    settings = path / "schema-settings"
    env = dict(os.environ, RADVERK_CONFIG_DIR=str(settings))
    with profile(binary, settings, port, password):
        save_profile(binary, env, port, password, "add", "--trust-server-certificate",
                     name="staging", environment="LOCAL")
        try:
            with installed_terminal(binary, settings) as t:
                run_comparison(t, settings)
        finally:
            subprocess.run([binary, "profile", "remove", "staging"], env=env, check=True, timeout=30)
    for name, length, amount, missing in [("rv_blue", 100, 2, "NULL"), ("rv_green", 40, 1, "NOT NULL")]:
        sql(f"""USE {name};
IF OBJECT_ID('dbo.NewTable') IS {missing} OR ISNULL(COL_LENGTH('dbo.Orders','City'),0)<>{length}
OR ISNULL(OBJECT_DEFINITION(OBJECT_ID('dbo.Total')), '') NOT LIKE '%SELECT {amount} AS Qty%'
THROW 51000, 'Database changed', 1;""")
    print("PASS  Live schema comparison, exclusions, cancellation and unchanged databases", flush=True)


def run_comparison(t, settings):
    def target(profile_name, database):
        t.click("b Target")
        t.expect("Choose saved profile")
        t.send(profile_name + "\r")
        t.expect("Choose database", "Type to filter", timeout=25)
        t.send(database + "\r")
        t.expect("Enter Compare", database)

    t.resize(80, 24)
    t.expect("DEV / radverk_test", "dbo.", "LIVE SQL", timeout=30)
    t.click("d DBs")
    t.expect("l Diff")
    t.send("/rv_blue\rl")
    t.expect("Live schema compare", "rv_blue", "b Target")
    target("staging", "rv_green")
    t.expect("DEV · 127.0.0.1", "LOCAL · 127.0.0.1")
    t.send("\r")
    t.expect("F6 Cancel")
    t.send(F6)
    t.expect("Cancelled. No changes applied.")
    t.click("Enter Compare")
    t.expect("Schema differences", "Add", "NewTable", "Procedure", "Column", "City", timeout=90)
    t.click("/ Filter")
    t.paste("NewTable")
    t.send("\r")
    t.expect("NewTable", absent=("Procedure",))
    t.send("g")
    t.expect("F4 Clear filters")
    t.click("F4 Clear")
    t.expect("Procedure", "Column")
    t.click("Column")
    t.send(" ")
    t.expect("Grouped by DacFx")
    t.click("[dbo].[Orders]")
    t.send(" ")
    t.expect("2/4 included", "[ ]!~", "Related selections updated")
    t.send(" ")
    t.expect("4/4 included", "[x]!~")
    t.click("Procedure")
    t.send("\r")
    t.expect("Object definitions", "SELECT 2 AS Qty", "SELECT 1 AS Qty")
    t.send("\x1b")
    t.expect("Space Toggle")
    t.click("Space Toggle")
    t.expect("3/4 included", "[ ]")
    t.click("g Review SQL")
    t.expect("Review target SQL", "s Save SQL", timeout=60)
    t.click("s Save SQL")
    t.expect("Enter Save")
    t.paste("review.sql")
    t.send("\r")
    t.expect("SQL saved. No changes applied.")
    file = settings / "review.sql"
    script = file.read_text()
    assert "NewTable" in script and "City" in script and "Total" not in script
    assert not file.stat().st_mode & 0o077
    t.send("s")
    t.expect("Enter Save")
    t.paste("review.sql")
    t.send("\r")
    t.expect("File already exists")
    assert file.read_text() == script
    t.send("\x1b")
    t.expect("Review target SQL")
    t.send("\x1b")
    t.expect("Schema differences")
    t.send("\x1b")
    t.expect("w Swap")
    t.click("w Swap")
    t.expect("Enter Compare")
    t.send("\r")
    t.expect("Delete", "NewTable", "[x]!", "possible data loss", timeout=90)
    t.send("g")
    t.expect("Review target SQL", "Possible data loss", timeout=60)
    t.send("s")
    t.expect("Enter Save")
    t.paste("reverse.sql")
    t.send("\r")
    t.expect("SQL saved.")
    assert "DROP TABLE [dbo].[NewTable]" in (settings / "reverse.sql").read_text()
    t.send("\x1b")
    t.expect("Schema differences")
    t.send("\x1b")
    t.expect("b Target")
    target("staging", "rv_twin")
    t.send("\r")
    t.expect("No schema differences found", timeout=90)
    t.send("\x1b")
    t.expect("b Target")
    target("r05", "radverk_test")
    t.send("\r")
    t.expect("VIEW DEFINITION required", timeout=30)
    t.send("\x1b")
    t.expect("l Diff", absent=("Live schema compare",))
