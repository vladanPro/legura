//! Native database access for the loopback PostgreSQL profile.
use axonyx_runtime::{
    backend::{AxDataTransport, AxDatabaseDriver, AxEnv},
    native::AxNativeError,
};
use postgres::{
    config::{Host, SslMode},
    Config, GenericClient, NoTls,
};
use r2d2::{Pool, PooledConnection};
use r2d2_postgres::PostgresConnectionManager;
use std::{net::IpAddr, time::Duration};

type Manager = PostgresConnectionManager<NoTls>;

#[derive(Clone)]
pub struct Database(Pool<Manager>);

pub(crate) fn rejected(_: impl std::error::Error) -> AxNativeError {
    AxNativeError::Rejected
}

impl Database {
    pub fn from_env(env: &AxEnv) -> Result<Option<Self>, AxNativeError> {
        let Some(config) = local_config(env)? else {
            return Ok(None);
        };
        let pool = Pool::builder()
            .max_size(8)
            .min_idle(Some(1))
            .connection_timeout(Duration::from_secs(5))
            .build(PostgresConnectionManager::new(config, NoTls))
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
