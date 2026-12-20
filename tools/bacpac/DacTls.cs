using System.Diagnostics;
using System.Security.Authentication;
using Microsoft.Data.SqlClient;
using Microsoft.Data.SqlClient.Diagnostics;
using Microsoft.SqlServer.Dac;

// DacFx opens its own connections, including during script generation.
// In addition to SqlClient's TLS check, reject a reconstructed connection that
// lost its pin before Open. One helper process handles exactly one request.
internal sealed class DacTls : IObserver<DiagnosticListener>, IObserver<KeyValuePair<string, object?>>
{
    record Endpoint(string Source, string Database, string Certificate, bool Trust);
    readonly Endpoint[] endpoints;

    DacTls(SqlConnectionStringBuilder[] builders) =>
        endpoints = builders.Select(b => new Endpoint(b.DataSource, b.InitialCatalog,
            b.ServerCertificate, b.TrustServerCertificate)).ToArray();

    internal static void Require(params SqlConnectionStringBuilder[] endpoints)
    {
        if (endpoints.Any(e => e.ServerCertificate.Length != 0))
            DiagnosticListener.AllListeners.Subscribe(new DacTls(endpoints));
    }

    internal static DacServices Service(SqlConnectionStringBuilder target)
    {
        var service = new DacServices(target.ConnectionString);
        // DacServices 170.6.60 drops ServerCertificate when rebuilding connections.
        // Restore it on each new connection. The independent pre-open check below
        // also covers connections that never raise SqlConnectionCreated.
        if (target.ServerCertificate.Length != 0)
        {
            service.SqlConnectionCreated += (_, db) =>
            {
                var actual = new SqlConnectionStringBuilder(db.ConnectionString);
                if (actual.DataSource != target.DataSource || actual.TrustServerCertificate ||
                    actual.Encrypt != SqlConnectionEncryptOption.Mandatory ||
                    (actual.ServerCertificate.Length != 0 && actual.ServerCertificate != target.ServerCertificate))
                    throw new AuthenticationException();
                actual.ServerCertificate = target.ServerCertificate;
                db.ConnectionString = actual.ConnectionString;
            };
        }
        return Activity.Observe(service);
    }

    public void OnNext(DiagnosticListener listener)
    {
        if (listener.Name == "SqlClientDiagnosticListener")
            listener.Subscribe(this, name => name == SqlClientConnectionOpenBefore.Name);
    }

    public void OnNext(KeyValuePair<string, object?> entry)
    {
        if (entry.Key != SqlClientConnectionOpenBefore.Name) return;
        if (entry.Value is not SqlClientConnectionOpenBefore opening) throw new AuthenticationException();
        var actual = new SqlConnectionStringBuilder(opening.Connection.ConnectionString);
        if (actual.Encrypt != SqlConnectionEncryptOption.Mandatory || !endpoints.Any(e =>
            e.Source == actual.DataSource && e.Certificate == actual.ServerCertificate &&
            e.Trust == actual.TrustServerCertificate &&
            (e.Certificate.Length != 0 || e.Database == actual.InitialCatalog)))
            throw new AuthenticationException();
    }

    public void OnCompleted() { }
    public void OnError(Exception error) => throw new AuthenticationException();
}
