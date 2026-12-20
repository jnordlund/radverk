-- Use native catalog widths, never the abbreviated types displayed in Objects.
IF NOT EXISTS (SELECT 1 FROM sys.objects WHERE object_id=@P1)
    THROW 51040, 'Object unavailable', 1;
WITH fields AS (
    SELECT column_id AS ordinal, name, user_type_id, max_length, precision, scale,
           xml_collection_id, CAST(0 AS bit) AS is_output
    FROM sys.columns WHERE object_id=@P1 AND @P2=0
    UNION ALL
    SELECT parameter_id, name, user_type_id, max_length, precision, scale,
           xml_collection_id, is_output
    FROM sys.parameters WHERE object_id=@P1 AND @P2=1 AND parameter_id>0
), typed AS (
    SELECT f.ordinal, f.name, f.is_output, t.name AS type_name, t.is_user_defined,
        CASE
          WHEN f.xml_collection_id<>0 OR t.name IN ('cursor','vector') THEN NULL
          WHEN t.is_user_defined=1 THEN QUOTENAME(SCHEMA_NAME(t.schema_id))+N'.'+QUOTENAME(t.name)
          ELSE QUOTENAME(t.name) + CASE
            WHEN t.name IN ('nvarchar','nchar','varchar','char','binary','varbinary')
              THEN N'(' + CASE WHEN f.max_length=-1 THEN N'max'
                ELSE CONVERT(nvarchar(10),f.max_length/CASE WHEN t.name IN ('nvarchar','nchar') THEN 2 ELSE 1 END) END + N')'
            WHEN t.name IN ('numeric','decimal')
              THEN CONCAT(N'(',f.precision,N',',f.scale,N')')
            WHEN t.name IN ('datetime2','datetimeoffset','time') THEN CONCAT(N'(',f.scale,N')')
            ELSE N'' END
        END AS datatype
    FROM fields f LEFT JOIN sys.types t ON f.user_type_id=t.user_type_id
)
SELECT f.name, CASE
    WHEN @P2=1 THEN f.datatype
    WHEN f.is_user_defined=0 AND f.type_name IN ('text','ntext') THEN NULL
    WHEN t.is_memory_optimized=1 OR t.temporal_type<>0 OR t.is_filetable=1 OR t.is_external=1
      OR c.is_hidden=1 OR c.is_filestream=1 OR c.is_sparse=1 OR c.is_column_set=1
      OR c.is_masked=1 OR c.encryption_type IS NOT NULL OR c.generated_always_type<>0
      OR c.rule_object_id<>0 OR c.is_ansi_padded=0 AND c.collation_name IS NOT NULL
      THEN NULL
    WHEN c.is_computed=1 THEN N'AS '+cc.definition
      + CASE WHEN cc.is_persisted=1 AND c.is_nullable=0 THEN N' PERSISTED NOT NULL'
             WHEN cc.is_persisted=1 THEN N' PERSISTED'
             ELSE N'' END
    ELSE CONVERT(nvarchar(max),f.datatype)
      + CASE WHEN f.is_user_defined=0 AND c.collation_name IS NOT NULL THEN N' COLLATE '+c.collation_name COLLATE DATABASE_DEFAULT ELSE N'' END
      + CASE WHEN c.is_identity=1 THEN N' IDENTITY('+CONVERT(nvarchar(50),i.seed_value)+N','+
        CONVERT(nvarchar(50),i.increment_value)+N')'+CASE WHEN i.is_not_for_replication=1 THEN N' NOT FOR REPLICATION' ELSE N'' END ELSE N'' END
      + CASE WHEN c.is_rowguidcol=1 THEN N' ROWGUIDCOL' ELSE N'' END
      + CASE WHEN c.is_nullable=1 THEN N' NULL' ELSE N' NOT NULL' END
      + CASE WHEN c.default_object_id<>0 THEN N' CONSTRAINT '+QUOTENAME(d.name)+N' DEFAULT '+d.definition ELSE N'' END
    END AS definition, f.is_output, CASE WHEN f.is_user_defined=0 THEN f.type_name END AS type_name
FROM typed f
LEFT JOIN sys.tables t ON t.object_id=@P1
LEFT JOIN sys.columns c ON c.object_id=@P1 AND c.column_id=f.ordinal
LEFT JOIN sys.computed_columns cc ON cc.object_id=c.object_id AND cc.column_id=c.column_id
LEFT JOIN sys.identity_columns i ON i.object_id=c.object_id AND i.column_id=c.column_id
LEFT JOIN sys.default_constraints d ON d.object_id=c.default_object_id
ORDER BY f.ordinal;
