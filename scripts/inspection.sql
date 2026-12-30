-- Only for the disposable test-mssql.py server. Warm the cache before the
-- read-only tests and check the same call count again after inspection.
CREATE DATABASE radverk_inspect;
GO
ALTER DATABASE radverk_inspect SET QUERY_STORE = ON
    (OPERATION_MODE = READ_WRITE, QUERY_CAPTURE_MODE = ALL);
GO
USE radverk_inspect;
GO
CREATE USER radverk_live FOR LOGIN radverk_live;
CREATE USER radverk_probe FOR LOGIN radverk_probe;
GRANT VIEW DEFINITION TO radverk_live, radverk_probe;
GRANT VIEW DATABASE PERFORMANCE STATE TO radverk_live;
GRANT SELECT ON sys.sql_expression_dependencies TO radverk_live, radverk_probe;
GO
CREATE SCHEMA sales;
GO
CREATE SCHEMA archive;
GO
CREATE SCHEMA changes;
GO
CREATE PROCEDURE dbo.MinProc AS SELECT 1;
GO
CREATE PROCEDURE archive.MinProc AS SELECT 2;
GO
CREATE PROCEDURE changes.LegacyCaller AS EXEC MinProc;
GO
CREATE PROCEDURE sales.HiddenCaller AS EXEC MinProc;
GO
DENY VIEW DEFINITION ON OBJECT::sales.HiddenCaller TO radverk_probe;
GRANT EXECUTE ON OBJECT::sales.HiddenCaller TO radverk_probe;
DENY VIEW DEFINITION ON OBJECT::archive.MinProc TO radverk_probe;
GRANT EXECUTE ON OBJECT::archive.MinProc TO radverk_probe;
GO
CREATE PROCEDURE changes.Revise AS SELECT 1 AS BeforeRevision;
GO
GRANT ALTER ON SCHEMA::changes TO radverk_live;
GO
CREATE TABLE sales.Invoices (Id int PRIMARY KEY, Amount decimal(12,2), InvoiceStatus nvarchar(12));
INSERT sales.Invoices VALUES(1,12,N'Paid'),(2,15,N'Open');
GO
CREATE VIEW sales.Amounts AS SELECT Id,Amount,InvoiceStatus FROM sales.Invoices;
GO
CREATE FUNCTION sales.Fee(@v int) RETURNS int AS BEGIN RETURN @v+1; /* FeeMarker */ END;
GO
CREATE TRIGGER TrackSchema ON DATABASE FOR CREATE_SYNONYM AS
BEGIN
    SET NOCOUNT ON;
    -- DatabaseTriggerMarker
END;
GO
CREATE TRIGGER sales.AuditInvoice ON sales.Invoices AFTER UPDATE AS
BEGIN
    SET NOCOUNT ON;
    -- Å%_[ Å%_[
END;
GO
CREATE PROCEDURE sales.InvoiceSummary @region nvarchar(12)=NULL, @total decimal(12,2)=NULL OUTPUT
AS
BEGIN
    SELECT @total=SUM(Amount) FROM sales.Invoices;
    IF @region IS NOT NULL SELECT Id,InvoiceStatus FROM sales.Invoices WHERE InvoiceStatus=@region;
END;
GO
GRANT EXECUTE ON sales.InvoiceSummary TO radverk_live;
GO
CREATE PROCEDURE archive.InvoiceSummary AS SELECT 1 AS ArchiveOnly;
GO
CREATE PROCEDURE sales.LegacyReport AS EXEC InvoiceSummary;
GO
CREATE PROCEDURE sales.Report AS EXEC sales.InvoiceSummary;
GO
CREATE PROCEDURE sales.Secret AS EXEC sales.InvoiceSummary; -- RestrictedMarker
GO
DENY VIEW DEFINITION ON OBJECT::sales.Secret TO radverk_probe;
GRANT EXECUTE ON OBJECT::sales.Secret TO radverk_probe;
GO
CREATE PROCEDURE sales.Sealed @x int WITH ENCRYPTION AS SELECT @x;
GO
CREATE PROCEDURE sales.Indirect AS EXEC(N'SELECT Id FROM sales.Invoices');
GO
CREATE PROCEDURE sales.CycleA AS SELECT 1;
GO
CREATE PROCEDURE sales.CycleB AS EXEC sales.CycleA;
GO
ALTER PROCEDURE sales.CycleA AS EXEC sales.CycleB;
GO
CREATE PROCEDURE sales.RecursiveCall AS EXEC sales.RecursiveCall;
GO
DECLARE @body nvarchar(max)=N'CREATE PROCEDURE sales.LongText AS'+NCHAR(13)+NCHAR(10)
    +REPLICATE(CONVERT(nvarchar(max),N'-- filler'+NCHAR(10)),2000)
    +N'SELECT 1; -- Å%_[ Å%_[';
EXEC sys.sp_executesql @body;
DECLARE @n int=0;
WHILE @n<510
BEGIN
    SET @body=CONCAT(N'CREATE VIEW archive.v',@n,N' AS SELECT Id FROM sales.Invoices; /* ScaleMarker */');
    EXEC sys.sp_executesql @body;
    SET @n+=1;
END;
GO
DECLARE @tries int=0;
WHILE NOT EXISTS(SELECT 1 FROM sys.query_store_query_text WHERE query_sql_text LIKE N'SELECT Id AS ReadyProbe%')
BEGIN
    IF @tries>=60 THROW 51001, 'Capture unavailable',1;
    SET @tries+=1;
    EXEC sys.sp_executesql N'SELECT Id AS ReadyProbe FROM sales.Invoices;';
    WAITFOR DELAY '00:00:00.250';
END;
GO
EXEC sales.InvoiceSummary N'Paid';
EXEC sales.InvoiceSummary N'Open';
EXEC sales.InvoiceSummary;
EXEC archive.InvoiceSummary;
EXEC sys.sp_query_store_flush_db;
GO
USE radverk_alt;
GO
CREATE PROCEDURE dbo.OffProbe AS SELECT 1;
GO
GRANT VIEW DEFINITION ON OBJECT::dbo.OffProbe TO radverk_probe;
GO
CREATE PROCEDURE dbo.ExecuteOnly @amount int AS SELECT @amount;
GO
GRANT EXECUTE ON OBJECT::dbo.ExecuteOnly TO radverk_probe;
GO
USE radverk_inspect;
GO
CREATE TABLE changes.Invocations (label nvarchar(60), optional int);
GO
CREATE PROCEDURE changes.RecordCall @label nvarchar(60), @amount decimal(10,2),
    @when date, @counter int OUTPUT, @optional int=73
AS
BEGIN
    SET NOCOUNT ON;
    INSERT changes.Invocations VALUES(@label,@optional);
    PRINT N'Recorded one invocation';
    SELECT @label AS label, @amount AS amount, @when AS [day];
    SELECT @optional AS optional;
    SET @counter+=1;
    RETURN 17;
END;
GO
CREATE PROCEDURE changes.NoArgs AS SELECT 42 AS Answer;
GO
GRANT EXECUTE ON SCHEMA::changes TO radverk_live;
GRANT SELECT ON changes.Invocations TO radverk_live;
GO
CREATE PROCEDURE changes.SlowCall AS
BEGIN
    WAITFOR DELAY '00:00:15';
    INSERT changes.Invocations VALUES('late',1);
END;
GO
CREATE PROCEDURE changes.TypedCall @legacy datetime, @precise datetime2(7),
    @amount money, @ratio float, @clock time(7), @small float(24), @payload xml = N'<default/>'
AS
BEGIN
    SET NOCOUNT ON;
    INSERT changes.Invocations VALUES('typed',1);
    SELECT CONVERT(varchar(23),@legacy,121), CONVERT(varchar(27),@precise,121),
           CONVERT(varchar(32),@amount,2), CONVERT(varchar(32),@ratio,3),
           CONVERT(varchar(16),@clock), @small, CONVERT(nvarchar(32),@payload);
END;
GO
