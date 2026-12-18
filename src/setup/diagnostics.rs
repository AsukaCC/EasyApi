use super::{Setup, SetupError};
use crate::proxies::null_default;
use axum::{
    Json, Router,
    body::Bytes,
    extract::{FromRequest, Request, State},
    routing::post,
};
use redis::{ConnectionAddr, ConnectionInfo, RedisConnectionInfo};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sqlx::{
    ConnectOptions, Connection, PgConnection,
    postgres::{PgConnectOptions, PgSslMode},
};
use std::{env, future::Future, time::Duration};

pub(crate) fn routes() -> Router<Setup> {
    Router::new()
        .route("/setup/test-db", post(database))
        .route("/setup/test-redis", post(redis))
}

#[derive(Deserialize)]
struct Endpoint {
    host: String,
    port: u16,
}

impl Endpoint {
    fn require_configured(&self, variable: &str) -> Result<(), SetupError> {
        let host = &self.host;
        if host.is_empty()
            || host.len() > 253
            || !host
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b':'))
            || (host.contains(':') && host.parse::<std::net::Ipv6Addr>().is_err())
        {
            return Err(SetupError::Invalid("Invalid hostname format"));
        }
        if self.port == 0 {
            return Err(SetupError::Invalid("Invalid port number"));
        }
        let address = if host.contains(':') {
            format!("[{host}]:{}", self.port)
        } else {
            format!("{host}:{}", self.port)
        };
        if !env::var(variable)
            .is_ok_and(|configured| address.eq_ignore_ascii_case(configured.trim()))
        {
            return Err(SetupError::Invalid(
                "Connection target is not configured for setup",
            ));
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct DatabaseCheck {
    #[serde(flatten)]
    endpoint: Endpoint,
    user: String,
    dbname: String,
    #[serde(default, deserialize_with = "null_default")]
    password: String,
    #[serde(default, deserialize_with = "null_default")]
    sslmode: String,
}

#[derive(Deserialize)]
struct RedisCheck {
    #[serde(flatten)]
    endpoint: Endpoint,
    #[serde(default, deserialize_with = "null_default")]
    username: String,
    #[serde(default, deserialize_with = "null_default")]
    password: String,
    #[serde(default, deserialize_with = "null_default")]
    db: i64,
    #[serde(default, deserialize_with = "null_default")]
    enable_tls: bool,
}

async fn input<T: DeserializeOwned>(setup: &Setup, req: Request) -> Result<T, SetupError> {
    setup.require_uninstalled().await?;
    let body = Bytes::from_request(req, setup)
        .await
        .map_err(|_| SetupError::Invalid("Invalid connection request"))?;
    serde_json::from_slice(&body).map_err(|_| SetupError::Invalid("Invalid connection request"))
}

async fn check<E>(
    setup: &Setup,
    probe: impl Future<Output = Result<(), E>>,
) -> Result<Json<Value>, SetupError> {
    // Do not queue connections behind a probe or start one after an installation commit.
    let _slot = setup
        .slot
        .try_lock()
        .map_err(|_| SetupError::Invalid("Setup is busy"))?;
    setup.require_uninstalled().await?;
    tokio::time::timeout(Duration::from_secs(5), probe)
        .await
        .map_err(|_| SetupError::Invalid("Connection timed out"))?
        .map_err(|_| SetupError::Invalid("Connection failed"))?;
    Ok(Json(
        json!({"code":0,"message":"success","data":{"message":"Connection successful"}}),
    ))
}

async fn database(State(setup): State<Setup>, req: Request) -> Result<Json<Value>, SetupError> {
    let body: DatabaseCheck = input(&setup, req).await?;
    body.endpoint
        .require_configured("EASYAPI_SETUP_PG_TARGET")?;
    let identifier = |s: &str| {
        !s.is_empty() && s.len() <= 63 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    };
    if !identifier(&body.user) {
        return Err(SetupError::Invalid("Invalid username format"));
    }
    if !identifier(&body.dbname) || !body.dbname.as_bytes()[0].is_ascii_alphabetic() {
        return Err(SetupError::Invalid("Invalid database name format"));
    }
    let ssl = match body.sslmode.as_str() {
        "" | "disable" => PgSslMode::Disable,
        "require" => PgSslMode::Require,
        "verify-ca" => PgSslMode::VerifyCa,
        "verify-full" => PgSslMode::VerifyFull,
        _ => return Err(SetupError::Invalid("Invalid SSL mode")),
    };
    // SQLx reads these process defaults even when pgpass is disabled. Do not attach
    // a service client identity or deployment SQL options to a wizard request.
    if ["PGSSLCERT", "PGSSLKEY", "PGOPTIONS"]
        .iter()
        .any(|key| env::var_os(key).is_some())
    {
        return Err(SetupError::Invalid(
            "Incompatible PostgreSQL client environment",
        ));
    }
    let options = PgConnectOptions::new_without_pgpass()
        .host(&body.endpoint.host)
        .port(body.endpoint.port)
        .username(&body.user)
        .password(&body.password)
        .database(&body.dbname)
        .ssl_mode(ssl)
        .application_name("easyapi-setup")
        .options([("default_transaction_read_only", "on")])
        .disable_statement_logging();
    check(&setup, async {
        let mut connection = PgConnection::connect_with(&options).await?;
        sqlx::query("SELECT 1").execute(&mut connection).await?;
        connection.close().await
    })
    .await
}

async fn redis(State(setup): State<Setup>, req: Request) -> Result<Json<Value>, SetupError> {
    let body: RedisCheck = input(&setup, req).await?;
    body.endpoint
        .require_configured("EASYAPI_SETUP_REDIS_TARGET")?;
    if !(0..=15).contains(&body.db) {
        return Err(SetupError::Invalid("Invalid Redis database number (0-15)"));
    }
    let username = body.username.trim();
    if username.len() > 128 {
        return Err(SetupError::Invalid("Invalid Redis username"));
    }
    let Endpoint { host, port } = body.endpoint;
    let addr = if body.enable_tls {
        ConnectionAddr::TcpTls {
            host,
            port,
            insecure: false,
            tls_params: None,
        }
    } else {
        ConnectionAddr::Tcp(host, port)
    };
    let info = ConnectionInfo {
        addr,
        redis: RedisConnectionInfo {
            db: body.db,
            username: (!username.is_empty()).then(|| username.to_owned()),
            password: (!body.password.is_empty() || !username.is_empty()).then_some(body.password),
            // Named ACLs require Redis 6+. RESP3 verifies the supplied identity
            // without the RESP2 driver fallback to password-only authentication.
            protocol: if username.is_empty() {
                redis::ProtocolVersion::RESP2
            } else {
                redis::ProtocolVersion::RESP3
            },
        },
    };
    check(&setup, async {
        let client = redis::Client::open(info).map_err(|_| ())?;
        let mut connection = client
            .get_multiplexed_async_connection()
            .await
            .map_err(|_| ())?;
        let pong: String = redis::cmd("PING")
            .query_async(&mut connection)
            .await
            .map_err(|_| ())?;
        if pong == "PONG" { Ok(()) } else { Err(()) }
    })
    .await
}
