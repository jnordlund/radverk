-- Read native sizes and object identity in the same statement. Never infer
-- definitions from the shortened labels shown in Objects.
SELECT c.name, ty.name + CASE
    WHEN ty.name IN ('nvarchar','nchar','varchar','char','binary','varbinary')
      THEN CONCAT('(',CASE WHEN c.max_length=-1 THEN 'max' ELSE CONVERT(varchar(10),
        c.max_length/CASE WHEN ty.name IN ('nvarchar','nchar') THEN 2 ELSE 1 END) END,')')
    WHEN ty.name IN ('numeric','decimal') THEN CONCAT('(',c.precision,',',c.scale,')')
    WHEN ty.name IN ('datetime2','datetimeoffset','time') THEN CONCAT('(',c.scale,')')
    ELSE '' END,
    c.is_nullable, c.is_identity, d.name, d.definition, CONVERT(int,pk.key_ordinal),
    t.object_id, CONVERT(nvarchar(23), t.modify_date, 121),
    CASE WHEN t.temporal_type<>0 OR t.is_memory_optimized=1 OR t.is_filetable=1 OR t.is_external=1
      OR c.is_computed=1 OR c.is_hidden=1 OR c.generated_always_type<>0 OR c.is_filestream=1
      OR c.is_sparse=1 OR c.is_column_set=1 OR c.is_rowguidcol=1 OR c.is_masked=1
      OR c.encryption_type IS NOT NULL OR c.rule_object_id<>0 OR ty.is_user_defined=1
      OR c.xml_collection_id<>0 OR (c.default_object_id<>0 AND d.definition IS NULL)
      OR (c.collation_name IS NOT NULL AND (c.is_ansi_padded=0 OR c.collation_name<>CONVERT(sysname,DATABASEPROPERTYEX(DB_NAME(),'Collation'))))
      THEN 1 ELSE 0 END,
    CASE WHEN EXISTS (SELECT 1 FROM sys.indexes WHERE object_id=t.object_id AND index_id>0 AND is_primary_key=0)
      OR EXISTS (SELECT 1 FROM sys.check_constraints WHERE parent_object_id=t.object_id)
      OR EXISTS (SELECT 1 FROM sys.foreign_keys WHERE parent_object_id=t.object_id OR referenced_object_id=t.object_id)
      OR EXISTS (SELECT 1 FROM sys.triggers WHERE parent_id=t.object_id)
      THEN 1 ELSE 0 END
FROM sys.tables t
JOIN sys.columns c ON c.object_id=t.object_id
JOIN sys.types ty ON ty.user_type_id=c.user_type_id
LEFT JOIN sys.default_constraints d ON d.object_id=c.default_object_id
LEFT JOIN sys.indexes i ON i.object_id=t.object_id AND i.is_primary_key=1
LEFT JOIN sys.index_columns pk ON pk.object_id=t.object_id AND pk.index_id=i.index_id
    AND pk.column_id=c.column_id AND pk.key_ordinal>0
WHERE t.object_id=OBJECT_ID(@P1,'U') AND t.is_ms_shipped=0
  AND HAS_PERMS_BY_NAME(@P1,'OBJECT','VIEW DEFINITION')=1
  AND SCHEMA_NAME(t.schema_id) COLLATE Latin1_General_100_BIN2=@P2
  AND t.name COLLATE Latin1_General_100_BIN2=@P3
ORDER BY c.column_id;
