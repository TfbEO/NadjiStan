use super::*;
use axum::routing::{delete, put};
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/favorites", get(favorites))
        .route("/favorites/{id}", put(add).delete(remove))
        .route("/searches", get(searches).post(save))
        .route("/searches/{id}", delete(drop_search))
        .route("/searches/{id}/results", get(run))
        .route("/notifications", get(feed))
        .route("/notifications/{id}/read", put(read))
        .route("/reports", post(report))
        .route("/admin/reports", get(queue))
        .route("/admin/reports/{id}", put(decide))
}
#[derive(Deserialize)]
struct Page {
    before: Option<i32>,
}
type Rows = Api<Json<Vec<Value>>>;
async fn favorites(State(s): State<App>, h: HeaderMap, Query(p): Query<Page>) -> Rows {
    Ok(Json(sqlx::query_scalar("SELECT to_jsonb(c) FROM catalog c JOIN favorites f ON f.listing_id=c.id WHERE f.account=$1 AND c.active AND ($2::int IS NULL OR c.id<$2) ORDER BY c.id DESC LIMIT 30").bind(user(&s,&h).await?).bind(p.before).fetch_all(&s.db).await?))
}
async fn add(State(s): State<App>, h: HeaderMap, Path(id): Path<i32>) -> Api<StatusCode> {
    sqlx::query("INSERT INTO favorites(account,listing_id) SELECT $1,id FROM listings WHERE id=$2 AND active ON CONFLICT(account,listing_id) DO UPDATE SET account=excluded.account RETURNING listing_id").bind(user(&s,&h).await?).bind(id).fetch_one(&s.db).await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn remove(State(s): State<App>, h: HeaderMap, Path(id): Path<i32>) -> Api<StatusCode> {
    sqlx::query("DELETE FROM favorites WHERE account=$1 AND listing_id=$2")
        .bind(user(&s, &h).await?)
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
#[derive(Deserialize)]
struct Saved {
    name: String,
    filters: market::Filter,
}
async fn save(State(s): State<App>, h: HeaderMap, Json(mut data): Json<Saved>) -> Api {
    let uid = user(&s, &h).await?;
    if !valid(&data.name, 80) {
        return Err(BAD);
    }
    data.filters.before = None;
    let mut f = serde_json::to_value(&data.filters).map_err(|_| BAD)?;
    f.as_object_mut().ok_or(BAD)?.retain(|_, v| !v.is_null());
    let _ = market::search(State(s.clone()), Query(data.filters)).await?;
    Ok(Json(sqlx::query_scalar("INSERT INTO searches(account,name,filters) VALUES($1,$2,$3) RETURNING to_jsonb(searches)").bind(uid).bind(data.name.trim()).bind(f).fetch_one(&s.db).await?))
}
async fn searches(State(s): State<App>, h: HeaderMap, Query(p): Query<Page>) -> Rows {
    Ok(Json(sqlx::query_scalar("SELECT to_jsonb(q) FROM searches q WHERE account=$1 AND ($2::int IS NULL OR id<$2) ORDER BY id DESC LIMIT 30").bind(user(&s,&h).await?).bind(p.before).fetch_all(&s.db).await?))
}
async fn run(
    State(s): State<App>,
    h: HeaderMap,
    Path(id): Path<i32>,
    Query(p): Query<Page>,
) -> Rows {
    let data: Value = sqlx::query_scalar("SELECT filters FROM searches WHERE id=$1 AND account=$2")
        .bind(id)
        .bind(user(&s, &h).await?)
        .fetch_one(&s.db)
        .await?;
    let mut f: market::Filter = serde_json::from_value(data).map_err(|_| BAD)?;
    f.before = p.before;
    market::search(State(s), Query(f)).await
}
async fn drop_search(State(s): State<App>, h: HeaderMap, Path(id): Path<i32>) -> Api<StatusCode> {
    sqlx::query("DELETE FROM searches WHERE id=$1 AND account=$2 RETURNING id")
        .bind(id)
        .bind(user(&s, &h).await?)
        .fetch_one(&s.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn feed(State(s): State<App>, h: HeaderMap, Query(p): Query<Page>) -> Rows {
    Ok(Json(sqlx::query_scalar("SELECT to_jsonb(n) FROM notifications n WHERE account=$1 AND ($2::int IS NULL OR id<$2) ORDER BY id DESC LIMIT 50").bind(user(&s,&h).await?).bind(p.before).fetch_all(&s.db).await?))
}
async fn read(State(s): State<App>, h: HeaderMap, Path(id): Path<i32>) -> Api<StatusCode> {
    sqlx::query("UPDATE notifications SET seen=true WHERE id=$1 AND account=$2 RETURNING id")
        .bind(id)
        .bind(user(&s, &h).await?)
        .fetch_one(&s.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
#[derive(Deserialize)]
struct Report {
    kind: String,
    target: i32,
    reason: String,
}
async fn report(State(s): State<App>, h: HeaderMap, Json(r): Json<Report>) -> Api {
    let uid = user(&s, &h).await?;
    if !valid(&r.reason, 1000) {
        return Err(BAD);
    }
    Ok(Json(sqlx::query_scalar("INSERT INTO reports(reporter,kind,target,reason) SELECT $1,$2,$3,$4 WHERE
 ($2='listing' AND EXISTS(SELECT FROM listings WHERE id=$3 AND active)) OR
 ($2='feedback' AND EXISTS(SELECT FROM feedback WHERE id=$3 AND NOT hidden)) OR
 ($2='account' AND EXISTS(SELECT FROM accounts WHERE id=$3 AND id<>$1)) RETURNING to_jsonb(reports)").bind(uid).bind(r.kind).bind(r.target).bind(r.reason).fetch_one(&s.db).await?))
}
async fn queue(State(s): State<App>, h: HeaderMap, Query(p): Query<Page>) -> Rows {
    rentals::admin(&s, &h).await?;
    Ok(Json(sqlx::query_scalar("SELECT to_jsonb(r) FROM reports r WHERE ($1::int IS NULL OR id<$1) ORDER BY id DESC LIMIT 50").bind(p.before).fetch_all(&s.db).await?))
}
#[derive(Deserialize)]
struct Decision {
    decision: String,
}
async fn decide(
    State(s): State<App>,
    h: HeaderMap,
    Path(id): Path<i32>,
    Json(d): Json<Decision>,
) -> Api {
    let admin = rentals::admin(&s, &h).await?;
    let mut tx = s.db.begin().await?;
    let (kind, target): (String, i32) = sqlx::query_as(
        "SELECT kind,target FROM reports WHERE id=$1 AND decision IS NULL FOR UPDATE",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    match (kind.as_str(), d.decision.as_str()) {
        (_, "dismiss") => (),
        ("listing", "remove") => {
            sqlx::query("UPDATE listings SET active=false,removed=true WHERE id=$1")
                .bind(target)
                .execute(&mut *tx)
                .await?;
        }
        ("feedback", "remove") => {
            sqlx::query("UPDATE feedback SET hidden=true WHERE id=$1")
                .bind(target)
                .execute(&mut *tx)
                .await?;
        }
        ("account", "suspend" | "restore") => {
            let suspend = d.decision == "suspend";
            sqlx::query(
                "UPDATE accounts SET suspended=$2 WHERE id=$1 AND NOT is_admin RETURNING id",
            )
            .bind(target)
            .bind(suspend)
            .fetch_one(&mut *tx)
            .await?;
            if suspend {
                sqlx::query("DELETE FROM sessions WHERE account=$1")
                    .bind(target)
                    .execute(&mut *tx)
                    .await?;
                sqlx::query("UPDATE listings SET active=false WHERE owner_id=$1")
                    .bind(target)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        _ => return Err(BAD),
    }
    let result=sqlx::query_scalar("UPDATE reports SET decision=$2,reviewer=$3,reviewed_at=now() WHERE id=$1 RETURNING to_jsonb(reports)").bind(id).bind(d.decision).bind(admin).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(result))
}
