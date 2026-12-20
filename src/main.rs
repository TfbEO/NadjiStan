mod google;
mod market;
mod rentals;
mod social;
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
    cpu: Arc<Semaphore>,
}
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
        "SELECT account FROM sessions WHERE token=sha256(convert_to($1,'UTF8')) AND expires>now()",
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
        if !valid(&email, 254)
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
    let hash = compute(&s, move || {
        let salt = SaltString::generate(&mut argon2::password_hash::rand_core::OsRng);
        Argon2::default()
            .hash_password(c.password.as_bytes(), &salt)
            .map(|v| v.to_string())
            .map_err(|_| BAD)
    })
    .await?;
    let id: i32 = sqlx::query_scalar(
        "INSERT INTO accounts(email,name,password_hash) VALUES($1,$2,$3) RETURNING id",
    )
    .bind(email)
    .bind(name.trim())
    .bind(hash)
    .fetch_one(&s.db)
    .await?;
    Ok(Json(json!({"id":id})))
}
async fn login(State(s): State<App>, Json(c): Json<Credentials>) -> Api {
    let (id, hash): (i32, String) = sqlx::query_as(
        "SELECT id,password_hash FROM accounts WHERE email=$1 AND password_hash IS NOT NULL",
    )
    .bind(c.address()?)
    .fetch_optional(&s.db)
    .await?
    .ok_or(AUTH)?;
    compute(&s, move || {
        Argon2::default()
            .verify_password(
                c.password.as_bytes(),
                &PasswordHash::new(&hash).map_err(|_| AUTH)?,
            )
            .map_err(|_| AUTH)
    })
    .await?;
    session(&s, id).await
}
async fn session(s: &App, id: i32) -> Api {
    let key = uuid::Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO sessions(account,token) VALUES($1,sha256(convert_to($2,'UTF8')))")
        .bind(id)
        .bind(&key)
        .execute(&s.db)
        .await?;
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
    sqlx::migrate!().run(&db).await.unwrap();
    use tower_http::cors::{Any, CorsLayer};
    let origin: axum::http::HeaderValue =
        std::env::var("FRONTEND_ORIGIN").unwrap().parse().unwrap();
    let api = Router::new()
        .route("/register", post(register))
        .route("/login", post(login))
        .route("/logout", post(logout))
        .route("/google", post(google::login))
        .merge(rentals::routes())
        .merge(market::routes())
        .merge(social::routes());
    let app = Router::new()
        .route("/health", get(health))
        .nest("/api/v1", api)
        .layer(
            CorsLayer::new()
                .allow_origin(origin)
                .allow_methods(Any)
                .allow_headers(Any),
        )
        .with_state(App {
            db,
            cpu: Arc::new(Semaphore::new(3)),
        });
    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
