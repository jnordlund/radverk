SELECT DB_NAME() AS db, DB_ID() AS db_id, o.object_id AS id,
       s.name AS [schema], o.name, o.create_date, o.modify_date,
       (SELECT p.name, t.name AS kind, p.max_length AS bytes,
               p.precision, p.scale, p.is_output AS [output],
               p.has_default_value AS optional, p.user_type_id,
               CAST(CASE WHEN t.is_user_defined=0 AND p.is_readonly=0
                       AND p.encryption_type IS NULL AND p.is_cursor_ref=0
                    THEN 1 ELSE 0 END AS bit) AS builtin
        FROM sys.parameters p LEFT JOIN sys.types t ON t.user_type_id=p.user_type_id
        WHERE p.object_id=o.object_id AND p.parameter_id>0
        ORDER BY p.parameter_id FOR JSON PATH) AS args,
       CONVERT(varchar(64),HASHBYTES('SHA2_256',OBJECT_DEFINITION(o.object_id)),2) AS body
FROM sys.procedures o JOIN sys.schemas s ON o.schema_id=s.schema_id
WHERE o.object_id=OBJECT_ID(@rv_name) AND o.type IN ('P','PC') AND o.is_ms_shipped=0
FOR JSON PATH, WITHOUT_ARRAY_WRAPPER
