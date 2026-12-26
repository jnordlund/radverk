"""Publish only to disposable databases inside the SQL Server fixture."""
import subprocess

from installed_sql import F6, installed_terminal, profile


def check_publish(path, port, password, sqlcmd):
    def sql(text):
        subprocess.run(sqlcmd, input=(text + "\nGO\n").encode(), timeout=45, check=True)

    sql("""GRANT CREATE ANY DATABASE TO radverk_probe;
GO
CREATE DATABASE rv_package;
GO
ALTER AUTHORIZATION ON DATABASE::rv_package TO radverk_probe;
USE rv_package;
CREATE TABLE dbo.Orders(id int PRIMARY KEY, city nvarchar(10));""")
    binary = path / "cargo/bin/radverk"
    settings = path / "publish-settings"
    with profile(binary, settings, port, password), installed_terminal(binary, settings) as t:
        t.resize(80, 24)
        t.expect("DEV / radverk_test", "dbo.", "LIVE SQL", timeout=30)
        t.click("d DBs")
        t.expect("a Publish", "s DACPAC")
        t.send("/rv_package\rs")
        t.expect("Export DACPAC", "rv_package")
        t.paste("orders.dacpac")
        t.send("\r")
        t.expect("Confirm DACPAC export")
        t.send("\x1b[6~" * 10)
        t.expect("y  Export")
        t.send("y")
        t.expect("DACPAC exported", timeout=90)
        t.send("\r")

        def prepare(*, update=False, file="orders.dacpac"):
            t.expect("a Publish")
            if update:
                t.send("/rv_publish\ra")
            else:
                t.click("a Publish")
            t.expect("Create new database", "F3  Update selected")
            t.paste(file)
            if update:
                t.click("F3  Update selected")
                t.expect("Update existing database", "rv_publish")
            else:
                t.send("\trv_publish")
            t.click("Enter  Review")

        def review(action, *, update=False, blocked=False):
            prepare(update=update)
            t.expect("Review DACPAC deployment", "DEV", "rv_publish",
                     "UPDATE" if update else "CREATE", timeout=90)
            t.send("\x1b[F")
            if blocked:
                t.expect(action, "Publish blocked", absent=("y  Publish DACPAC",))
            else:
                t.expect(action, "y  Publish DACPAC")

        def approve(result="DACPAC published"):
            t.click("y  Publish DACPAC")
            t.expect(result, "Enter  Close", timeout=90)
            t.send("\r")
            t.expect("a Publish", timeout=20)

        (settings / "bad.dacpac").write_bytes(b"invalid")
        prepare(file="bad.dacpac")
        t.expect("Cannot read DACPAC", timeout=30)
        t.send("\r")
        prepare()
        t.expect("F6  Cancel review")
        t.send(F6)
        t.expect("cancelled", timeout=30)
        t.send("\r")
        review("SqlTable")
        t.click("F4 Filter")
        t.send("sqltable")
        t.expect("matching lines", "SqlTable", absent=("y  Publish DACPAC",))
        t.click("Esc Full report")
        t.expect("Review DACPAC deployment", "F5 SQL", absent=("Esc Full report",))
        t.click("F5 SQL")
        t.expect("SQL preview", "read only", absent=("y  Publish DACPAC", "Unavailable for blocked"))
        t.send("y")
        t.expect("SQL preview")
        t.click("Esc Full report")
        t.expect("Review DACPAC deployment")
        t.send("\x1b")
        t.expect("a Publish")
        sql("IF DB_ID('rv_publish') IS NOT NULL THROW 51000, 'Review wrote to server', 1;")

        review("SqlTable")
        package = settings / "orders.dacpac"
        original = package.read_bytes()
        package.write_bytes(original + b"changed")
        approve("Package or target changed")
        package.write_bytes(original)
        sql("IF DB_ID('rv_publish') IS NOT NULL THROW 51000, 'Changed package accepted', 1;")

        review("SqlTable")
        approve()
        prepare()
        t.expect("Package or target changed", "Enter  Close", timeout=30)
        t.send("\r")
        sql("""USE rv_publish;
IF ISNULL(COL_LENGTH('dbo.Orders','city'),0)<>20 THROW 51000, 'Missing column', 1;
ALTER TABLE dbo.Orders DROP COLUMN city;""")
        review("Alter", update=True)
        sql("USE rv_publish; ALTER TABLE dbo.Orders ADD city nvarchar(10);")
        approve("Package or target changed")
        sql("USE rv_publish; ALTER TABLE dbo.Orders DROP COLUMN city;")
        review("Alter", update=True)
        approve()
        review("No schema changes", update=True)
        approve()
        sql("USE rv_publish; CREATE TABLE dbo.KeepMe(id int PRIMARY KEY);")
        review("KeepMe", update=True, blocked=True)
        t.send("\x1b")
        t.expect("a Publish")
        sql("USE rv_publish; DROP TABLE dbo.KeepMe;")
        sql("""USE rv_publish;
IF ISNULL(COL_LENGTH('dbo.Orders','city'),0)<>20 THROW 51000, 'Update failed', 1;
ALTER TABLE dbo.Orders ALTER COLUMN city nvarchar(50);
INSERT dbo.Orders VALUES(1,N'Long city name');""")
        review("DataIssue", update=True, blocked=True)
        t.send("y")
        t.expect("Publish blocked", absent=("y  Publish DACPAC",))
        t.send("\x1b")
        t.expect("a Publish")
        sql("""USE rv_publish;
IF COL_LENGTH('dbo.Orders','city')<>100 OR NOT EXISTS
(SELECT 1 FROM dbo.Orders WHERE city=N'Long city name') THROW 51000, 'Data loss', 1;""")
    print("PASS  DACPAC create, update, repeat, cancellation, stale reviews and blocked data loss", flush=True)
