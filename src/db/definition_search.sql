-- Only transfer matching definitions. Limit both the number and cumulative
-- size before driver buffering. A NULL source marker signals coverage gaps.
WITH modules AS (
    SELECT s.name AS schema_name, o.name, RTRIM(o.type) AS kind, o.object_id,
           m.definition AS body
    FROM sys.objects o JOIN sys.schemas s ON o.schema_id=s.schema_id
    LEFT JOIN sys.sql_modules m ON m.object_id=o.object_id
    WHERE o.is_ms_shipped=0 AND o.type IN ('P','V','FN','IF','TF','TR')
      AND (DATALENGTH(@P2)=0 OR s.name=@P2)
      AND (@P3='' OR @P3=CASE WHEN o.type IN ('FN','IF','TF') THEN 'F' ELSE RTRIM(o.type) END)
    UNION ALL
    -- Database DDL triggers have no schema and no sys.objects row.
    SELECT N'', t.name, RTRIM(t.type), t.object_id, m.definition
    FROM sys.triggers t LEFT JOIN sys.sql_modules m ON m.object_id=t.object_id
    WHERE t.parent_class=0 AND t.is_ms_shipped=0 AND t.type='TR'
      AND DATALENGTH(@P2)=0 AND @P3 IN ('','TR')
), hits AS (
    SELECT TOP (501) *, SUM(CASE WHEN DATALENGTH(body)<=1048576 THEN DATALENGTH(body) ELSE 0 END)
        OVER (ORDER BY schema_name,name,object_id ROWS UNBOUNDED PRECEDING) AS bytes_seen
    FROM modules WHERE CHARINDEX(@P1 COLLATE Latin1_General_100_BIN2,body COLLATE Latin1_General_100_BIN2)>0
    ORDER BY schema_name,name,object_id
)
SELECT schema_name,name,kind,object_id,
    CASE WHEN bytes_seen<=8388608 AND DATALENGTH(body)<=1048576 THEN body END
FROM hits
UNION ALL SELECT NULL,NULL,NULL,NULL,NULL
WHERE EXISTS (SELECT 1 FROM modules WHERE body IS NULL)
   OR ISNULL(HAS_PERMS_BY_NAME(DB_NAME(),'DATABASE','VIEW DEFINITION'),0)<>1
ORDER BY 1,2,4;
