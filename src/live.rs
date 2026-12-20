use super::*;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use tokio::{
    sync::broadcast,
    time::{Duration, timeout},
};
pub(super) fn routes() -> Router<App> {
    Router::new().route("/threads/{id}/ws", get(upgrade))
}
pub(super) async fn listen(db: &PgPool) -> broadcast::Sender<i32> {
    let mut listener = sqlx::postgres::PgListener::connect_with(db).await.unwrap();
    listener.listen("chat").await.unwrap();
    let (tx, _) = broadcast::channel(1024);
    let sender = tx.clone();
    tokio::spawn(async move {
        loop {
            match listener.recv().await {
                Ok(event) => {
                    if let Ok(id) = event.payload().parse() {
                        let _ = sender.send(id);
                    }
                }
                Err(_) => tokio::time::sleep(Duration::from_secs(1)).await,
            }
        }
    });
    tx
}
async fn upgrade(
    State(s): State<App>,
    Path(id): Path<i32>,
    h: HeaderMap,
    ws: WebSocketUpgrade,
) -> Api<axum::response::Response> {
    if let Some(origin) = h.get("origin") {
        if origin != std::env::var("FRONTEND_ORIGIN").unwrap().as_str() {
            return Err(Error(StatusCode::FORBIDDEN));
        }
    }
    let permit = s
        .sockets
        .clone()
        .try_acquire_owned()
        .map_err(|_| Error(StatusCode::TOO_MANY_REQUESTS))?;
    Ok(ws
        .max_message_size(16384)
        .max_frame_size(16384)
        .on_upgrade(move |socket| async move {
            let _permit = permit;
            let _ = conversation(socket, s, id).await;
        }))
}
#[derive(Deserialize)]
struct Hello {
    token: String,
    after: Option<i32>,
}
async fn push(ws: &mut WebSocket, value: Value) -> Api<()> {
    timeout(
        Duration::from_secs(5),
        ws.send(Message::Text(value.to_string().into())),
    )
    .await
    .map_err(|_| BAD)?
    .map_err(|_| BAD)
}
async fn conversation(mut ws: WebSocket, s: App, id: i32) -> Api<()> {
    let Ok(Some(Ok(Message::Text(first)))) = timeout(Duration::from_secs(5), ws.recv()).await
    else {
        return Err(AUTH);
    };
    let hello: Hello = serde_json::from_str(&first).map_err(|_| BAD)?;
    let mut h = HeaderMap::new();
    h.insert(
        "authorization",
        format!("Bearer {}", hello.token)
            .parse()
            .map_err(|_| AUTH)?,
    );
    let mut events = s.events.subscribe();
    let mut cursor = hello.after.unwrap_or(0);
    if cursor < 0 {
        return Err(BAD);
    }
    let mut ready = false;
    let mut timer = tokio::time::interval(Duration::from_secs(20));
    loop {
        let Json(batch) = social::messages(
            State(s.clone()),
            h.clone(),
            Path(id),
            Query(social::Cursor {
                after: Some(cursor),
            }),
        )
        .await?;
        if !ready {
            push(&mut ws, json!({"type":"ready"})).await?;
            ready = true;
        }
        let more = batch.len() == 100;
        for msg in batch {
            cursor = msg["id"].as_i64().ok_or(BAD)? as i32;
            push(&mut ws, json!({"type":"message","message":msg})).await?;
        }
        if more {
            continue;
        }
        loop {
            tokio::select! {
            event=events.recv()=>{if event.ok().is_none_or(|thread|thread==id){break}},
            _=timer.tick()=>{ws.send(Message::Ping(vec![].into())).await.map_err(|_|BAD)?;break},
            frame=ws.recv()=>match frame{
            Some(Ok(Message::Text(text)))=>{
            let m: social::Message=serde_json::from_str(&text).map_err(|_|BAD)?;
            if let Err(e)=social::send(State(s.clone()),h.clone(),Path(id),Json(m)).await{
            push(&mut ws,json!({"type":"error","status":e.0.as_u16()})).await?;
            return Err(e)
            }
            break
            },
            Some(Ok(Message::Ping(_) | Message::Pong(_)))=>(),
            _=>return Ok(())
            }
            }
        }
    }
}
