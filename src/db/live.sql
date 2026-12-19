SELECT TOP (257) CONVERT(int,r.session_id), r.request_id, r.status,
       r.statement_start_offset,
       CONVERT(nvarchar(512),SUBSTRING(t.text COLLATE Latin1_General_100_BIN2,
           1 + r.statement_start_offset / 2,
           CASE WHEN r.statement_end_offset >= r.statement_start_offset
                THEN 1 + (r.statement_end_offset - r.statement_start_offset) / 2
                ELSE 512 END)),
       p.node_id, p.physical_operator_name, p.observed, p.estimated,
       CONVERT(varchar(23),r.start_time,121), CONVERT(varchar(130),r.sql_handle,1)
FROM sys.dm_exec_requests r
JOIN sys.dm_exec_sessions s ON s.session_id = r.session_id
OUTER APPLY sys.dm_exec_sql_text(r.sql_handle) t
OUTER APPLY (
    SELECT node_id, physical_operator_name,
           SUM(row_count) observed, SUM(estimate_row_count) estimated
    FROM sys.dm_exec_query_profiles
    WHERE session_id = r.session_id AND request_id = r.request_id
    GROUP BY node_id, physical_operator_name
) p
WHERE s.program_name = @P1 AND s.original_login_name = ORIGINAL_LOGIN()
ORDER BY p.node_id
