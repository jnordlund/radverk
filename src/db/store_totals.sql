SUM(r.count_executions) AS runs,
    SUM(r.count_executions*r.avg_duration)/1000.0 AS duration_ms,
    SUM(r.count_executions*r.avg_cpu_time)/1000.0 AS cpu_ms,
    SUM(r.count_executions*r.avg_logical_io_reads) AS reads
