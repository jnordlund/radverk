// Only used by test-mssql.py against a disposable loopback server.
using Microsoft.Data.SqlClient;
using Microsoft.SqlServer.Dac;

var connection = new SqlConnectionStringBuilder
{
    DataSource = $"tcp:127.0.0.1,{ushort.Parse(args[0])}",
    InitialCatalog = "radverk_source",
    UserID = "radverk_probe",
    Password = Console.ReadLine(),
    Encrypt = SqlConnectionEncryptOption.Mandatory,
    TrustServerCertificate = true,
};
try
{
    new DacServices(connection.ConnectionString).ExportBacpac(args[1], "radverk_source");
    return 0;
}
catch (Exception e)
{
    Console.Error.WriteLine($"Fixture export failed ({e.GetType().Name}).");
    return 1;
}
