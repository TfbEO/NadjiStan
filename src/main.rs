mod sqlx {
    pub use sqlx_core::{
        error::Error, query::query, query_as::query_as, query_scalar::query_scalar,
        transaction::Transaction,
    };
    pub use sqlx_postgres::{self as postgres, PgPool, Postgres};
}
mod community;
mod google;
mod guard;
mod identity;
mod live;
mod market;
mod monitor;
mod rentals;
mod social;
mod storage;
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::sync::Arc;
use tokio::sync::Semaphore;

#[derive(Clone)]
struct App {
    db: PgPool,
    store: storage::Store,
    smtp: Arc<lettre::AsyncSmtpTransport<lettre::Tokio1Executor>>,
    events: tokio::sync::broadcast::Sender<i32>,
    sockets: Arc<Semaphore>,
    cpu: Arc<Semaphore>,
}
#[derive(Debug)]
struct Error(StatusCode);
impl axum::response::IntoResponse for Error {
    fn into_response(self) -> axum::response::Response {
        (self.0, Json(json!({"error":self.0.canonical_reason()}))).into_response()
    }
}
impl From<sqlx::Error> for Error {
    fn from(e: sqlx::Error) -> Self {
        use StatusCode as S;
        match e {
            sqlx::Error::RowNotFound => Error(S::NOT_FOUND),
            sqlx::Error::Database(ref d)
                if d.is_unique_violation() || d.code().as_deref() == Some("23P01") =>
            {
                Error(S::CONFLICT)
            }
            sqlx::Error::Database(ref d)
                if d.is_foreign_key_violation() || d.is_check_violation() =>
            {
                BAD
            }
            _ => {
                eprintln!(
                    "Database operation failed: {:?}",
                    e.as_database_error().and_then(|d| d.code())
                );
                Error(S::INTERNAL_SERVER_ERROR)
            }
        }
    }
}
type Api<T = Json<Value>> = Result<T, Error>;
const BAD: Error = Error(StatusCode::BAD_REQUEST);
const AUTH: Error = Error(StatusCode::UNAUTHORIZED);
fn valid(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.chars().count() <= max && !s.contains('\0')
}
async fn compute<T: Send + 'static>(
    s: &App,
    f: impl FnOnce() -> Api<T> + Send + 'static,
) -> Api<T> {
    let permit = s
        .cpu
        .clone()
        .try_acquire_owned()
        .map_err(|_| Error(StatusCode::TOO_MANY_REQUESTS))?;
    tokio::task::spawn_blocking(move || {
        let _guard = permit;
        f()
    })
    .await
    .map_err(|_| Error(StatusCode::INTERNAL_SERVER_ERROR))?
}
fn token(h: &HeaderMap) -> Api<&str> {
    h.get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or(AUTH)
}
async fn user(s: &App, h: &HeaderMap) -> Api<i32> {
    sqlx::query_scalar(
        "SELECT account FROM sessions JOIN accounts ON accounts.id=account WHERE verified AND NOT suspended AND token=sha256(convert_to($1,'UTF8')) AND expires>now()",
    )
    .bind(token(h)?)
    .fetch_optional(&s.db)
    .await?
    .ok_or(AUTH)
}
#[derive(Deserialize)]
struct Credentials {
    email: String,
    password: String,
    name: Option<String>,
}
impl Credentials {
    fn address(&self) -> Api<String> {
        let email = self.email.trim().to_ascii_lowercase();
        if !identity::email_ok(&email)
            || email.contains(char::is_whitespace)
            || !email
                .split_once('@')
                .is_some_and(|(a, b)| !a.is_empty() && b.contains('.') && !b.contains('@'))
            || !(12..=128).contains(&self.password.len())
        {
            return Err(BAD);
        }
        Ok(email)
    }
}
async fn register(State(s): State<App>, Json(c): Json<Credentials>) -> Api {
    let email = c.address()?;
    let name = c.name.filter(|v| valid(v, 60)).ok_or(BAD)?;
    let hash = identity::hash_password(&s, c.password).await?;
    let id: i32 = sqlx::query_scalar(
        "INSERT INTO accounts(email,name,password_hash) VALUES($1,$2,$3) RETURNING id",
    )
    .bind(&email)
    .bind(name.trim())
    .bind(hash)
    .fetch_one(&s.db)
    .await?;
    identity::issue(&s, email, "verify").await?;
    Ok(Json(json!({"id":id})))
}
async fn login(State(s): State<App>, Json(c): Json<Credentials>) -> Api {
    let (id, hash,verified): (i32, String,bool) = sqlx::query_as(
        "SELECT id,password_hash,verified FROM accounts WHERE email=$1 AND password_hash IS NOT NULL",
    )
    .bind(c.address()?)
    .fetch_optional(&s.db)
    .await?
    .ok_or(AUTH)?;
    guard::quota(&s, format!("login:{id}"), 10).await?;
    let saved = hash.clone();
    compute(&s, move || {
        Argon2::default()
            .verify_password(
                c.password.as_bytes(),
                &PasswordHash::new(&hash).map_err(|_| AUTH)?,
            )
            .map_err(|_| AUTH)
    })
    .await?;
    if !verified {
        return Err(Error(StatusCode::FORBIDDEN));
    }
    session(&s, id, Some(saved)).await
}
async fn session(s: &App, id: i32, hash: Option<String>) -> Api {
    let key = uuid::Uuid::new_v4().to_string();
    let mut tx = s.db.begin().await?;
    sqlx::query("SELECT id FROM accounts WHERE id=$1 AND verified AND NOT suspended AND password_hash IS NOT DISTINCT FROM $2 FOR UPDATE").bind(id).bind(hash).fetch_optional(&mut *tx).await?.ok_or(AUTH)?;
    sqlx::query("INSERT INTO sessions(account,token) VALUES($1,sha256(convert_to($2,'UTF8')))")
        .bind(id)
        .bind(&key)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(json!({"id":id,"token":key})))
}
async fn logout(State(s): State<App>, h: HeaderMap) -> Api<StatusCode> {
    sqlx::query("DELETE FROM sessions WHERE token=sha256(convert_to($1,'UTF8'))")
        .bind(token(&h)?)
        .execute(&s.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn health(State(s): State<App>) -> Api {
    sqlx::query("SELECT 1").execute(&s.db).await?;
    Ok(Json(json!({"status":"ok"})))
}
#[tokio::main]
async fn main() {
    if std::env::args().nth(1).as_deref() == Some("health") {
        use std::io::{Read, Write};
        let mut sock = std::net::TcpStream::connect("127.0.0.1:8080").unwrap();
        sock.write_all(b"GET /health HTTP/1.0\r\n\r\n").unwrap();
        let mut buf = [0; 12];
        sock.read_exact(&mut buf).unwrap();
        assert_eq!(&buf[9..], b"200");
        return;
    }
    tracing_subscriber::fmt::init();
    let db = PgPool::connect(&std::env::var("DATABASE_URL").unwrap())
        .await
        .unwrap();
    if !identity::production() || std::env::args().nth(1).as_deref() == Some("migrate") {
        sqlx_core::migrate::Migrator::new(std::path::Path::new("/migrations"))
            .await
            .unwrap()
            .run(&db)
            .await
            .unwrap();
        if std::env::args().nth(1).as_deref() == Some("migrate") {
            return;
        }
    } else {
        let safe:bool=sqlx::query_scalar("SELECT NOT rolsuper AND NOT rolcreatedb AND NOT rolcreaterole AND NOT has_table_privilege(current_user,'accounts','UPDATE') FROM pg_roles WHERE rolname=current_user").fetch_one(&db).await.unwrap();
        assert!(
            safe && std::env::var("FRONTEND_ORIGIN")
                .unwrap()
                .starts_with("https://"),
            "Production requires restricted database role and HTTPS"
        );
    }
    let store = storage::open();
    storage::migrate(&db, &store)
        .await
        .expect("Photo migration failed");
    tokio::spawn(storage::collect(db.clone(), store.clone()));
    let _from: lettre::message::Mailbox = std::env::var("MAIL_FROM").unwrap().parse().unwrap();
    tokio::spawn(guard::cleanup(db.clone()));
    let events = live::listen(&db).await;
    let state = App {
        store,
        db,
        cpu: Arc::new(Semaphore::new(3)),
        smtp: Arc::new(identity::transport()),
        events,
        sockets: Arc::new(Semaphore::new(500)),
    };
    monitor::start(state.clone()).await;
    use tower_http::cors::{Any, CorsLayer};
    let origin: axum::http::HeaderValue =
        std::env::var("FRONTEND_ORIGIN").unwrap().parse().unwrap();
    let mut origins = vec![origin];
    if !identity::production() {
        origins.extend([
            "http://127.0.0.1:8089".parse().unwrap(),
            "http://localhost:8089".parse().unwrap(),
        ]);
    }
    let api = Router::new()
        .route("/register", post(register))
        .route("/login", post(login))
        .route("/logout", post(logout))
        .route("/google", post(google::login))
        .merge(rentals::routes())
        .merge(market::routes())
        .merge(social::routes())
        .merge(community::routes())
        .merge(identity::routes())
        .merge(live::routes())
        .layer(DefaultBodyLimit::max(32768))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            guard::middleware,
        ))
        .layer(tower::limit::ConcurrencyLimitLayer::new(100))
        .layer(axum::middleware::from_fn(monitor::observe));
    let app = Router::new()
        .route("/health", get(health))
        .route(
            "/openapi.json",
            get(|| async {
                (
                    [("content-type", "application/json")],
                    include_str!("openapi.json"),
                )
            }),
        )
        .nest("/api/v1", api)
        .layer(
            CorsLayer::new()
                .allow_origin(origins)
                .allow_methods(Any)
                .allow_headers(Any),
        )
        .with_state(state);
    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await.unwrap();
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(guard::shutdown())
    .await
    .unwrap();
}
