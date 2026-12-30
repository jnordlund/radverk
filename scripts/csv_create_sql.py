"""Verify create-from-CSV on the disposable SQL Server used by --scripts."""
import subprocess

from installed_sql import installed_terminal, profile


def check_csv_create(path, port, password, sqlcmd):
    def sql(text):
        batch = "USE radverk_test;\nGO\n" + text + "\nGO\n"
        subprocess.run(sqlcmd, input=batch.encode(), check=True, timeout=30)

    sql("""GRANT CREATE TABLE TO radverk_probe;
GRANT ALTER, SELECT, INSERT ON SCHEMA::reports TO radverk_probe;""")
    binary = path / "cargo/bin/radverk"
    settings = path / "csv-settings"
    with profile(binary, settings, port, password), installed_terminal(binary, settings) as t:
        t.resize(80, 24)
        t.expect("DEV / radverk_test", "dbo.", "LIVE SQL", timeout=30)
        t.send("2")
        t.expect("[CSV]")
        csv = settings / "orders.csv"
        csv.write_text('code;ci]ty;amount;active;day\n001;"Å;ö\n東京";12.30;true;2024-02-29\n002;;0.14;false;2026-01-01\n')

        def preview(name):
            t.click("[CSV]")
            t.expect("File and destination", "Comma (,)")
            t.send("orders.csv\t\x15reports\t" + name)
            t.click("Comma (,)")
            t.expect("Semicolon (;)")
            t.click("Enter Preview")
            t.expect("Validate & review", "nvarchar(3)", "decimal(4,2)", "001", "東京")

        def review():
            t.click("Validate & review")
            t.expect("All rows validated", "y Create table", "CREATE TABLE [reports]", "2 rows")

        preview("Csv]Orders")
        t.click("ci]ty")
        t.click("Enter Edit")
        t.expect("Edit column", "SQL type")
        t.send("\t\x15nvarchar(20)\r")
        t.expect("nvarchar(20)", "Validate & review")
        review()
        sql("IF OBJECT_ID('reports.[Csv]]Orders]') IS NOT NULL THROW 51000, 'Premature write', 1;")
        t.send("\x1b")
        t.expect("Validate & review")
        t.send("r")
        t.expect("All rows validated", "y Create table")
        t.click("y Create table")
        t.expect("Table created and all rows imported.", timeout=30)
        sql("""IF (SELECT COUNT(*) FROM reports.[Csv]]Orders]) <> 2
OR NOT EXISTS (SELECT 1 FROM reports.[Csv]]Orders] WHERE code=N'001'
AND [ci]]ty]=N'Å;ö'+NCHAR(10)+N'東京' AND amount=12.30 AND active=1 AND [day]='20240229')
OR NOT EXISTS (SELECT 1 FROM reports.[Csv]]Orders] WHERE code=N'002' AND [ci]]ty] IS NULL AND active=0)
THROW 51000, 'Incorrect CSV data', 1;""")
        t.send("\x1b")
        t.expect("[CSV]")
        for name, matching, race in (("CsvMatch", True, False), ("CsvMatchLate", True, True),
                                     ("CsvOccupied", False, False), ("CsvConcurrent", False, True)):
            if matching:
                create = f"SELECT * INTO reports.{name} FROM reports.[Csv]]Orders] WHERE code=N'001';"
                sentinel = "code=N'001'"
            else:
                create = f"CREATE TABLE reports.{name} (old_col int); INSERT reports.{name} VALUES (42);"
                sentinel = "old_col=42"
            if not race:
                sql(create)
            preview(name)
            review()
            if race:
                sql(create)
            t.send("y")
            t.expect("Name already in use", timeout=20)
            t.send("\x1b")
            t.expect("[CSV]")
            sql(f"""IF (SELECT COUNT(*) FROM reports.{name}) <> 1
OR NOT EXISTS (SELECT 1 FROM reports.{name} WHERE {sentinel})
THROW 51000, 'Existing CSV destination changed', 1;""")
        print("PASS  CSV name conflicts with matching or different columns before and after review", flush=True)
        # Distinct Unicode sequences can be equal under the catalog collation.
        (settings / "headers.csv").write_text("é,e\u0301\n100,200\n")
        t.send("\x10create a new table from csv\r")
        t.expect("File and destination")
        t.send("headers.csv\t\x15reports\tHeaderTest\r")
        t.expect("Validate & review")
        t.send("r")
        t.expect("All rows validated", "y Create table")
        t.send("y")
        t.expect("SQL Server treats columns 1 and 2 as the same name", "Enter Edit", timeout=20)
        sql("IF OBJECT_ID('reports.HeaderTest') IS NOT NULL THROW 51000, 'Partial table', 1;")
        t.send("\r")
        t.expect("Edit column")
        t.send("\x15SecondValue\r")
        t.expect("Validate & review", "SecondValue")
        t.send("r")
        t.expect("All rows validated", "y Create table")
        t.send("y")
        t.expect("Table created and all rows imported.", timeout=20)
        sql("""IF NOT EXISTS (SELECT 1 FROM reports.HeaderTest WHERE [é]=100 AND SecondValue=200)
    THROW 51000, 'Renamed columns lost values', 1;""")
        t.send("\x1b")
        t.expect("[CSV]")
        print("PASS  Catalog-equivalent CSV names can be corrected and reviewed again", flush=True)
        # A conflicting value outside the inference window must stop review.
        (settings / "late.csv").write_text(
            "OrderCode,City,Amount,Delivered\n"
            + "00124,Malmö,129.50,true\n00125,Uppsala,58.00,false\n"
              "00126,,92.25,false\n00127,Örebro,415.00,true\n"
            + "00128,Lund,34.90,true\n" * 96 + "00224,Lund,unknown,false\n")
        t.send("\x10create a new table from csv\r")
        t.expect("File and destination")
        t.send("late.csv\t\x15reports\tOrders\r")
        t.expect("101 rows", "OrderCode", "decimal(5,2)", "Validate & review")
        t.send("r")
        t.expect("Data row 101, column 3", "Amount", "Value does not fit.", "unknown", "3/4")
        t.click("Enter Edit")
        t.expect("SQL type")
        t.send("\t\x15nvarchar(12)\r")
        t.expect("nvarchar(12)", "Validate & review")
        t.send("r")
        t.expect("All rows validated", "101 rows", "[Amount] nvarchar(12)")
        for label in ("Validate & review", "File and destination", "[CSV]"):
            t.send("\x1b")
            t.expect(label)
        sql("IF OBJECT_ID('reports.Orders') IS NOT NULL THROW 51000, 'Cancelled import', 1;")
        preview("CsvRollback")
        review()
        # Force failure after CREATE by denying the INSERT in this test schema.
        sql("DENY INSERT ON SCHEMA::reports TO radverk_probe;")
        t.send("y")
        t.expect("permissions", timeout=20)
        sql("""IF OBJECT_ID('reports.CsvRollback') IS NOT NULL OR (SELECT COUNT(*) FROM reports.[Csv]]Orders]) <> 2
THROW 51000, 'Rollback or overwrite protection failed', 1;""")
        t.send("\x1b")
        t.expect("[CSV]")
    print("PASS  CSV create, Unicode, quoted records, override, existing target and rollback", flush=True)
