use super::*;
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/listings/{id}/threads", post(start))
        .route("/threads", get(inbox))
        .route("/threads/{id}/messages", get(messages).post(send))
        .route("/listings/{id}/feedback", get(feedback).post(publish))
}
#[derive(Deserialize)]
pub(super) struct Cursor {
    pub(super) after: Option<i32>,
}
#[derive(Deserialize)]
pub(super) struct Message {
    pub(super) body: String,
}
#[derive(Deserialize)]
struct Feedback {
    body: String,
    rating: Option<i32>,
}
async fn start(State(s): State<App>, h: HeaderMap, Path(id): Path<i32>) -> Api {
    let tid:i32=sqlx::query_scalar("INSERT INTO threads(listing_id,buyer) SELECT id,$2 FROM listings WHERE active AND id=$1 AND owner_id<>$2 ON CONFLICT(listing_id,buyer) DO UPDATE SET buyer=excluded.buyer RETURNING id").bind(id).bind(user(&s,&h).await?).fetch_one(&s.db).await?;
    Ok(Json(json!({"id":tid})))
}
#[derive(Deserialize)]
struct InboxPage {
    offset: Option<u32>,
}
async fn inbox(
    State(s): State<App>,
    h: HeaderMap,
    Query(p): Query<InboxPage>,
) -> Api<Json<Vec<Value>>> {
    Ok(Json(sqlx::query_scalar("SELECT to_jsonb(i) FROM (SELECT t.*,l.title,l.owner_id,l.active,a.name peer_name,(SELECT max(id) FROM messages WHERE thread_id=t.id) last_message_id FROM threads t JOIN listings l ON l.id=t.listing_id JOIN accounts a ON a.id=CASE WHEN buyer=$1 THEN owner_id ELSE buyer END WHERE $1 IN (buyer,owner_id)) i ORDER BY last_message_id DESC NULLS LAST,id DESC LIMIT 50 OFFSET $2").bind(user(&s,&h).await?).bind(i64::from(p.offset.unwrap_or(0))).fetch_all(&s.db).await?))
}
pub(super) async fn messages(
    State(s): State<App>,
    h: HeaderMap,
    Path(id): Path<i32>,
    Query(c): Query<Cursor>,
) -> Api<Json<Vec<Value>>> {
    sqlx::query("SELECT t.id FROM threads t JOIN listings l ON l.id=t.listing_id WHERE t.id=$1 AND $2 IN (buyer,owner_id)").bind(id).bind(user(&s,&h).await?).fetch_one(&s.db).await?;
    Ok(Json(
        sqlx::query_scalar(
            "SELECT to_jsonb(m) FROM messages m WHERE thread_id=$1 AND id>$2 ORDER BY id LIMIT 100",
        )
        .bind(id)
        .bind(c.after.unwrap_or(0))
        .fetch_all(&s.db)
        .await?,
    ))
}
pub(super) async fn send(
    State(s): State<App>,
    h: HeaderMap,
    Path(id): Path<i32>,
    Json(m): Json<Message>,
) -> Api {
    if !valid(&m.body, 2000) {
        return Err(BAD);
    }
    let uid = user(&s, &h).await?;
    guard::quota(&s, format!("chat:{uid}"), 60).await?;
    let mut tx = s.db.begin().await?;
    // Serialize sends per conversation so after=id follows commit order.
    sqlx::query("SELECT t.id FROM threads t JOIN listings l ON l.id=t.listing_id WHERE t.id=$1 AND $2 IN (buyer,owner_id) AND active FOR UPDATE OF t").bind(id).bind(uid).fetch_one(&mut *tx).await?;
    let msg = sqlx::query_scalar(
        "INSERT INTO messages(thread_id,author,body) VALUES($1,$2,$3) RETURNING to_jsonb(messages)",
    )
    .bind(id)
    .bind(uid)
    .bind(m.body.trim())
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(msg))
}
async fn feedback(
    State(s): State<App>,
    Path(id): Path<i32>,
    Query(c): Query<Cursor>,
) -> Api<Json<Vec<Value>>> {
    Ok(Json(sqlx::query_scalar("SELECT to_jsonb(f)||jsonb_build_object('name',a.name) FROM feedback f JOIN accounts a ON f.author=a.id WHERE NOT hidden AND listing_id=$1 AND f.id>$2 ORDER BY f.id LIMIT 100").bind(id).bind(c.after.unwrap_or(0)).fetch_all(&s.db).await?))
}
async fn publish(
    State(s): State<App>,
    h: HeaderMap,
    Path(id): Path<i32>,
    Json(f): Json<Feedback>,
) -> Api {
    let uid = user(&s, &h).await?;
    if !valid(&f.body, 2000) {
        return Err(BAD);
    }
    let item = sqlx::query_scalar(
        "INSERT INTO feedback(listing_id,author,body,rating)
 SELECT l.id,$2,$3,$4 FROM listings l WHERE l.id=$1 AND NOT l.removed AND
 ((active AND $4::int IS NULL) OR ($4 IS NOT NULL AND EXISTS(
 SELECT 1 FROM threads t JOIN messages m ON m.thread_id=t.id
 WHERE t.listing_id=l.id AND buyer=$2 GROUP BY t.id HAVING count(DISTINCT m.author)=2)))
 RETURNING to_jsonb(feedback)",
    )
    .bind(id)
    .bind(uid)
    .bind(f.body.trim())
    .bind(f.rating)
    .fetch_optional(&s.db)
    .await?
    .ok_or(Error(StatusCode::FORBIDDEN))?;
    Ok(Json(item))
}
