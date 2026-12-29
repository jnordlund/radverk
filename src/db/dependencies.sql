DECLARE @id int = OBJECT_ID(@P1);
IF @id IS NULL OR @id<>@P2 THROW 50000, 'Object unavailable', 1;
IF HAS_PERMS_BY_NAME(DB_NAME(), 'DATABASE', 'VIEW DEFINITION')=1
   AND HAS_PERMS_BY_NAME(@P1, 'OBJECT', 'VIEW DEFINITION')=1
   AND HAS_PERMS_BY_NAME('sys.sql_expression_dependencies', 'OBJECT', 'SELECT')=1
    SELECT DISTINCT TOP (@P3) s.name, o.name, RTRIM(o.type),
           CASE WHEN a.object_id=b.object_id THEN 'self'
                WHEN a.object_id=@id THEN 'outbound' ELSE 'inbound' END, o.object_id,
           CASE WHEN d.is_caller_dependent=1 THEN 'possible' ELSE 'confirmed' END
    FROM sys.sql_expression_dependencies d
    JOIN sys.objects a ON a.object_id=d.referencing_id
    CROSS APPLY (
        SELECT d.referenced_id WHERE d.is_caller_dependent=0
        UNION ALL
        -- EXEC without a schema resolves at run time. Keep every local candidate.
        SELECT p.object_id FROM sys.procedures p
        WHERE d.is_caller_dependent=1 AND d.referenced_id IS NULL
          AND d.referenced_schema_name IS NULL AND p.name=d.referenced_entity_name
          AND p.type IN ('P','PC') AND (a.object_id=@id OR p.object_id=@id)
    ) candidate(object_id)
    JOIN sys.objects b ON b.object_id=candidate.object_id
    JOIN sys.objects o ON o.object_id=CASE WHEN a.object_id=@id THEN b.object_id ELSE a.object_id END
    JOIN sys.schemas s ON s.schema_id=o.schema_id
    WHERE (a.object_id=@id OR b.object_id=@id) AND a.is_ms_shipped=0 AND b.is_ms_shipped=0
      AND HAS_PERMS_BY_NAME(QUOTENAME(s.name)+N'.'+QUOTENAME(o.name), 'OBJECT', 'VIEW DEFINITION')=1
      AND d.referencing_class=1 AND d.referenced_class=1 AND d.is_ambiguous=0
      AND d.referenced_database_name IS NULL AND d.referenced_server_name IS NULL
    ORDER BY 6, 1, 2, 4
ELSE SELECT NULL, NULL, NULL, NULL, NULL, NULL;
