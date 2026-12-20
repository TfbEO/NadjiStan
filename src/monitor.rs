use super::*;
use axum::{extract::Request, middleware::Next, response::Response};
use prometheus::{Histogram, IntCounter, IntCounterVec, TextEncoder};
use std::sync::LazyLock;
static STATUS: LazyLock<IntCounterVec> = LazyLock::new(|| {
    prometheus::register_int_counter_vec!("nadji_requests_total", "API responses", &["code"])
        .unwrap()
});
static LATENCY: LazyLock<Histogram> = LazyLock::new(|| {
    prometheus::register_histogram!("nadji_request_seconds", "Time until response headers").unwrap()
});
static STORAGE: LazyLock<IntCounter> = LazyLock::new(|| {
    prometheus::register_int_counter!("nadji_photo_errors_total", "Object store errors").unwrap()
});
static MAIL: LazyLock<IntCounter> = LazyLock::new(|| {
    prometheus::register_int_counter!("nadji_mail_errors_total", "Final SMTP failures").unwrap()
});
pub(super) fn storage_failure() {
    STORAGE.inc()
}
pub(super) fn mail_failure() {
    MAIL.inc()
}
pub(super) async fn observe(req: Request, next: Next) -> Response {
    let timer = LATENCY.start_timer();
    let response = next.run(req).await;
    timer.observe_duration();
    STATUS
        .with_label_values(&[response.status().as_str()])
        .inc();
    response
}
async fn scrape(State(s): State<App>) -> ([(&'static str, &'static str); 1], String) {
    let ok = matches!(
        tokio::time::timeout(
            std::time::Duration::from_secs(3),
            sqlx::query("SELECT 1").execute(&s.db)
        )
        .await,
        Ok(Ok(_))
    );
    let mut body = TextEncoder::new()
        .encode_to_string(&prometheus::gather())
        .unwrap();
    body.push_str(&format!(
        "nadji_db_up {}\nnadji_db_connections {}\nnadji_ws_connections {}\n",
        u8::from(ok),
        s.db.size(),
        500 - s.sockets.available_permits()
    ));
    for metric in ["last_success", "failed"] {
        let value = tokio::fs::read_to_string(format!("/status/{metric}"))
            .await
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(0);
        body.push_str(&format!("nadji_backup_{metric} {value}\n"));
    }
    ([("content-type", "text/plain; version=0.0.4")], body)
}
pub(super) async fn start(s: App) {
    LazyLock::force(&MAIL);
    LazyLock::force(&STORAGE);
    let listener = tokio::net::TcpListener::bind("0.0.0.0:9091").await.unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().route("/metrics", get(scrape)).with_state(s),
        )
        .await
        .unwrap()
    });
}
