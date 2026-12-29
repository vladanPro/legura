//! Native PostgreSQL access. Offline maintenance remains loopback-only.
use axonyx_runtime::{
    backend::{AxDataTransport, AxDatabaseDriver, AxEnv},
    native::AxNativeError,
};
use postgres::{
    config::{Host, SslMode},
    Config, GenericClient,
};
use r2d2::{Pool, PooledConnection};
use r2d2_postgres::PostgresConnectionManager;
use std::{fs::File, io::BufReader, net::IpAddr, sync::Arc, time::Duration};
use tokio_postgres_rustls::MakeRustlsConnect;

type Manager = PostgresConnectionManager<MakeRustlsConnect>;

#[derive(Clone)]
pub struct Database(Pool<Manager>);

pub(crate) fn rejected(_: impl std::error::Error) -> AxNativeError {
    AxNativeError::Rejected
}

impl Database {
    pub fn from_env(env: &AxEnv) -> Result<Option<Self>, AxNativeError> {
        let Some((config, connector)) = native_config(env)? else {
            return Ok(None);
        };
        let pool = Pool::builder()
            .max_size(8)
            .min_idle(Some(1))
            .connection_timeout(Duration::from_secs(5))
            .build(PostgresConnectionManager::new(config, connector))
            .map_err(rejected)?;
        let database = Self(pool);
        if !database
            .connect()?
            .query_one("SELECT current_schema() = 'legura'", &[])
            .map_err(rejected)?
            .get::<_, bool>(0)
        {
            return Err(AxNativeError::Rejected);
        }
        Ok(Some(database))
    }

    pub(crate) fn connect(&self) -> Result<PooledConnection<Manager>, AxNativeError> {
        self.0.get().map_err(rejected)
    }
}

fn native_config(env: &AxEnv) -> Result<Option<(Config, MakeRustlsConnect)>, AxNativeError> {
    let db = env.database_config().map_err(rejected)?;
    if db.driver != AxDatabaseDriver::Postgres {
        return Ok(None);
    }
    if db.transport != AxDataTransport::Direct {
        return Err(AxNativeError::Rejected);
    }
    let raw = db.url.as_deref().ok_or(AxNativeError::Rejected)?;
    let mut roots = rustls::RootCertStore::empty();
    let mut config = if let Ok(mut url) = url::Url::parse(raw) {
        if url
            .query_pairs()
            .any(|(key, value)| key == "sslmode" && value == "verify-full")
        {
            let mut has_mode = false;
            let mut ca = None;
            for (key, value) in url.query_pairs() {
                match key.as_ref() {
                    "sslmode" if !has_mode && value == "verify-full" => has_mode = true,
                    "sslrootcert" if ca.is_none() && !value.is_empty() => {
                        ca = Some(value.into_owned())
                    }
                    _ => return Err(AxNativeError::Rejected),
                }
            }
            if !matches!(url.scheme(), "postgres" | "postgresql") || url.fragment().is_some() {
                return Err(AxNativeError::Rejected);
            }
            let mut pem =
                BufReader::new(File::open(ca.ok_or(AxNativeError::Rejected)?).map_err(rejected)?);
            for cert in rustls_pemfile::certs(&mut pem) {
                roots.add(cert.map_err(rejected)?).map_err(rejected)?;
            }
            if roots.is_empty() {
                return Err(AxNativeError::Rejected);
            }
            // rustls checks both trust and server identity; the driver must never fall back.
            url.set_query(Some("sslmode=require"));
            let config = url.as_str().parse::<Config>().map_err(rejected)?;
            if !matches!(config.get_hosts(), [Host::Tcp(host)] if !host.is_empty()) {
                return Err(AxNativeError::Rejected);
            }
            config
        } else {
            local_config(env)?.ok_or(AxNativeError::Rejected)?
        }
    } else {
        local_config(env)?.ok_or(AxNativeError::Rejected)?
    };
    config.connect_timeout(Duration::from_secs(5));
    let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(rejected)?
    .with_root_certificates(roots)
    .with_no_client_auth();
    Ok(Some((config, MakeRustlsConnect::new(tls))))
}

pub(crate) fn local_config(env: &AxEnv) -> Result<Option<Config>, AxNativeError> {
    let config = env.database_config().map_err(rejected)?;
    if config.driver != AxDatabaseDriver::Postgres {
        return Ok(None);
    }
    if config.transport != AxDataTransport::Direct {
        return Err(AxNativeError::Rejected);
    }
    let mut config = config
        .url
        .ok_or(AxNativeError::Rejected)?
        .parse::<Config>()
        .map_err(rejected)?;
    if config.get_ssl_mode() != SslMode::Disable
        || config.get_hosts().len() != 1
        || !matches!(&config.get_hosts()[0], Host::Tcp(host) if host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback()))
        || config
            .get_hostaddrs()
            .iter()
            .any(|address| !address.is_loopback())
    {
        return Err(AxNativeError::Rejected);
    }
    config.connect_timeout(Duration::from_secs(5));
    Ok(Some(config))
}

pub(crate) fn active_role(
    db: &mut impl GenericClient,
    actor: &str,
    lock: bool,
) -> Result<Option<String>, postgres::Error> {
    let sql = if lock {
        "SELECT role FROM legura_users WHERE id=$1 AND status='active' FOR SHARE"
    } else {
        "SELECT role FROM legura_users WHERE id=$1 AND status='active'"
    };
    db.query_opt(sql, &[&actor])
        .map(|row| row.map(|row| row.get(0)))
}
