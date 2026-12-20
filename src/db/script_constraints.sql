-- Require complete definitions before presenting a table template.
IF ISNULL(HAS_PERMS_BY_NAME(QUOTENAME(OBJECT_SCHEMA_NAME(@P1))+N'.'+QUOTENAME(OBJECT_NAME(@P1)), 'OBJECT', 'VIEW DEFINITION'),0)=0
    THROW 51041, 'Cannot read constraints', 1;
SELECT N'CONSTRAINT '+QUOTENAME(k.name)+CASE k.type WHEN 'PK' THEN N' PRIMARY KEY ' ELSE N' UNIQUE ' END
    + CASE i.type WHEN 1 THEN N'CLUSTERED' WHEN 2 THEN N'NONCLUSTERED' END
    + N' ('+cols.names+N')'
    + CASE WHEN i.ignore_dup_key=1 THEN N' WITH (IGNORE_DUP_KEY = ON)' ELSE N'' END AS definition
FROM sys.key_constraints k
JOIN sys.indexes i ON i.object_id=k.parent_object_id AND i.index_id=k.unique_index_id
CROSS APPLY (
    SELECT STRING_AGG(CONVERT(nvarchar(max),QUOTENAME(COL_NAME(ic.object_id,ic.column_id)))
        + CASE WHEN ic.is_descending_key=1 THEN N' DESC' ELSE N' ASC' END,N', ')
        WITHIN GROUP (ORDER BY ic.key_ordinal) AS names
    FROM sys.index_columns ic
    WHERE ic.object_id=i.object_id AND ic.index_id=i.index_id AND ic.key_ordinal>0
) cols
WHERE k.parent_object_id=@P1
UNION ALL
SELECT CASE WHEN is_disabled=0 AND is_not_trusted=0 THEN
    N'CONSTRAINT '+QUOTENAME(name)+N' CHECK '+CASE WHEN is_not_for_replication=1 THEN N'NOT FOR REPLICATION ' ELSE N'' END+definition END
FROM sys.check_constraints WHERE parent_object_id=@P1
UNION ALL
SELECT CASE WHEN f.is_disabled=0 AND f.is_not_trusted=0 THEN
    N'CONSTRAINT '+QUOTENAME(f.name)+N' FOREIGN KEY ('+cols.src+N') REFERENCES '
    +QUOTENAME(OBJECT_SCHEMA_NAME(f.referenced_object_id))+N'.'+QUOTENAME(OBJECT_NAME(f.referenced_object_id))
    +N' ('+cols.dst+N') ON DELETE '+REPLACE(f.delete_referential_action_desc COLLATE DATABASE_DEFAULT,'_',' ')
    +N' ON UPDATE '+REPLACE(f.update_referential_action_desc COLLATE DATABASE_DEFAULT,'_',' ')
    +CASE WHEN f.is_not_for_replication=1 THEN N' NOT FOR REPLICATION' ELSE N'' END END
FROM sys.foreign_keys f
CROSS APPLY (
    SELECT STRING_AGG(CONVERT(nvarchar(max),QUOTENAME(COL_NAME(c.parent_object_id,c.parent_column_id))),N', ')
           WITHIN GROUP (ORDER BY c.constraint_column_id) AS src,
           STRING_AGG(CONVERT(nvarchar(max),QUOTENAME(COL_NAME(c.referenced_object_id,c.referenced_column_id))),N', ')
           WITHIN GROUP (ORDER BY c.constraint_column_id) AS dst
    FROM sys.foreign_key_columns c WHERE c.constraint_object_id=f.object_id
) cols
WHERE f.parent_object_id=@P1
ORDER BY 1;
