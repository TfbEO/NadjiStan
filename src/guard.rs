use super::*;
use axum::{
    extract::{ConnectInfo, Request},
    middleware::Next,
    response::Response,
};
use std::{net::SocketAddr, time::Duration};
pub(super) async fn quota(s: &App, key: String, max: i32) -> Api<()> {
    let n:i32=sqlx::query_scalar("INSERT INTO limits VALUES($1,1,now()+interval '1 minute')
 ON CONFLICT(bucket) DO UPDATE SET hits=CASE WHEN limits.until_at<=now() THEN 1 ELSE limits.hits+1 END,
 until_at=CASE WHEN limits.until_at<=now() THEN excluded.until_at ELSE limits.until_at END RETURNING hits")
 .bind(key).fetch_one(&s.db).await?;
    if n > max {
        return Err(Error(StatusCode::TOO_MANY_REQUESTS));
    }
    Ok(())
}
pub(super) async fn middleware(
    State(s): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    req: Request,
    next: Next,
) -> Api<Response> {
    let path = req.uri().path();
    let auth = matches!(
        path,
        "/login"
            | "/register"
            | "/google"
            | "/verify"
            | "/verify/resend"
            | "/password/forgot"
            | "/password/reset"
    );
    if req.method() != "GET" || path.ends_with("/ws") {
        let ip = if identity::production() {
            req.headers()
                .get("x-real-ip")
                .and_then(|v| v.to_str().ok()?.parse().ok())
                .ok_or(BAD)?
        } else {
            peer.ip()
        };
        quota(&s, format!("{auth}:{ip}"), if auth { 25 } else { 180 }).await?;
    }
    let mut response = tokio::time::timeout(Duration::from_secs(25), next.run(req))
        .await
        .map_err(|_| Error(StatusCode::REQUEST_TIMEOUT))?;
    response
        .headers_mut()
        .insert("cache-control", "no-store".parse().unwrap());
    response
        .headers_mut()
        .insert("x-content-type-options", "nosniff".parse().unwrap());
    Ok(response)
}
pub(super) async fn cleanup(db: PgPool) {
    loop {
        for sql in [
            "DELETE FROM limits WHERE until_at<now()",
            "DELETE FROM sessions WHERE expires<now()",
            "DELETE FROM challenges WHERE expires<now()",
        ] {
            if sqlx::query(sql).execute(&db).await.is_err() {
                eprintln!("Expired rows cleanup failed")
            }
        }
        tokio::time::sleep(Duration::from_secs(600)).await;
    }
}
pub(super) async fn shutdown() {
    let mut term =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).unwrap();
    tokio::select! {_=term.recv()=>{},_=tokio::signal::ctrl_c()=>{}}
}
