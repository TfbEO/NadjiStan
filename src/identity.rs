use super::*;
use lettre::{
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
    transport::smtp::authentication::Credentials as SmtpCredentials,
};
use std::{env, time::Duration};
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/verify", post(verify))
        .route("/verify/resend", post(resend))
        .route("/password/forgot", post(forgot))
        .route("/password/reset", post(reset))
}
pub(super) fn production() -> bool {
    env::var("APP_ENV").as_deref() == Ok("production")
}
pub(super) fn transport() -> AsyncSmtpTransport<Tokio1Executor> {
    let host = env::var("SMTP_HOST").unwrap();
    let builder = if host == "mailpit" && !production() {
        AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(host).port(1025)
    } else {
        let required = |key| {
            env::var(key)
                .ok()
                .filter(|v| !v.is_empty())
                .expect("SMTP credentials required")
        };
        AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&host)
            .expect("SMTP TLS")
            .credentials(SmtpCredentials::new(
                required("SMTP_USER"),
                required("SMTP_PASSWORD"),
            ))
    };
    builder.timeout(Some(Duration::from_secs(8))).build()
}
pub(super) fn email_ok(email: &str) -> bool {
    valid(email, 254)
        && email.parse::<lettre::Address>().is_ok()
        && email.split_once('@').is_some_and(|(_, d)| d.contains('.'))
}
pub(super) async fn issue(s: &App, email: String, purpose: &'static str) -> Api<()> {
    let key = uuid::Uuid::new_v4().to_string();
    let row=sqlx::query("INSERT INTO challenges(account,purpose,digest,expires)
 SELECT id,$2,sha256(convert_to($3,'UTF8')),now()+CASE WHEN $2='verify' THEN interval '24 hours' ELSE interval '20 minutes' END
 FROM accounts WHERE email=$1 AND NOT suspended AND password_hash IS NOT NULL AND verified=($2='reset')
 ON CONFLICT(account,purpose) DO UPDATE SET digest=excluded.digest,issued=now(),expires=excluded.expires
 WHERE challenges.issued<now()-interval '60 seconds' RETURNING account")
 .bind(&email).bind(purpose).bind(&key).fetch_optional(&s.db).await?;
    if row.is_none() {
        return Ok(());
    }
    let origin = env::var("FRONTEND_ORIGIN").unwrap();
    let title = if purpose == "verify" {
        "Potvrda adrese"
    } else {
        "Promjena lozinke"
    };
    let msg=Message::builder().from(env::var("MAIL_FROM").unwrap().parse().unwrap())
 .to(email.parse().map_err(|_|BAD)?).subject(format!("NađiStan | {title}"))
 .body(format!("{title}\n{origin}/{purpose}#token={key}\nAko niste poslali zahtjev, zanemarite ovu poruku.")).map_err(|_|BAD)?;
    let smtp = s.smtp.clone();
    tokio::spawn(async move {
        for delay in [0, 2, 10] {
            tokio::time::sleep(Duration::from_secs(delay)).await;
            if smtp.send(msg.clone()).await.is_ok() {
                return;
            }
        }
        monitor::mail_failure();
        eprintln!("SMTP delivery failed after retries")
    });
    Ok(())
}
#[derive(Deserialize)]
struct Address {
    email: String,
}
async fn resend(State(s): State<App>, Json(a): Json<Address>) -> Api<StatusCode> {
    issue(&s, a.email.trim().to_ascii_lowercase(), "verify").await?;
    Ok(StatusCode::ACCEPTED)
}
async fn forgot(State(s): State<App>, Json(a): Json<Address>) -> Api<StatusCode> {
    issue(&s, a.email.trim().to_ascii_lowercase(), "reset").await?;
    Ok(StatusCode::ACCEPTED)
}
#[derive(Deserialize)]
struct Proof {
    token: String,
}
#[derive(Deserialize)]
struct Reset {
    token: String,
    password: String,
}
async fn verify(State(s): State<App>, Json(p): Json<Proof>) -> Api<StatusCode> {
    consume(&s, p.token, None).await
}
async fn reset(State(s): State<App>, Json(p): Json<Reset>) -> Api<StatusCode> {
    if !(12..=128).contains(&p.password.len()) {
        return Err(BAD);
    }
    consume(&s, p.token, Some(p.password)).await
}
async fn consume(s: &App, key: String, password: Option<String>) -> Api<StatusCode> {
    if !valid(&key, 64) {
        return Err(BAD);
    }
    let mut tx = s.db.begin().await?;
    let uid:i32=sqlx::query_scalar("DELETE FROM challenges WHERE digest=sha256(convert_to($1,'UTF8')) AND purpose=$2 AND expires>now() RETURNING account")
 .bind(key).bind(if password.is_some(){"reset"}else{"verify"}).fetch_optional(&mut *tx).await?.ok_or(BAD)?;
    if let Some(pass) = password {
        let hash = hash_password(s, pass).await?;
        sqlx::query("UPDATE accounts SET password_hash=$2 WHERE id=$1")
            .bind(uid)
            .bind(hash)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM sessions WHERE account=$1")
            .bind(uid)
            .execute(&mut *tx)
            .await?;
    } else {
        sqlx::query("UPDATE accounts SET verified=true WHERE id=$1")
            .bind(uid)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
pub(super) async fn hash_password(s: &App, password: String) -> Api<String> {
    compute(s, move || {
        let salt = SaltString::generate(&mut argon2::password_hash::rand_core::OsRng);
        Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .map(|v| v.to_string())
            .map_err(|_| BAD)
    })
    .await
}
