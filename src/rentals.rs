use super::*;
use chrono::NaiveDate;
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/listings/{id}/calendar", get(calendar).post(block))
        .route("/calendar/{id}", axum::routing::delete(unblock))
        .route("/agency", get(mine).post(apply))
        .route("/admin/agencies", get(queue))
        .route("/admin/agencies/{id}", axum::routing::put(review))
}
#[derive(Deserialize)]
struct Stay {
    check_in: NaiveDate,
    check_out: NaiveDate,
}
pub(super) fn dates(
    start: Option<NaiveDate>,
    end: Option<NaiveDate>,
) -> Api<(Option<String>, Option<String>)> {
    match (start, end) {
        (None, None) => Ok((None, None)),
        (Some(a), Some(b))
            if a < b
                && a >= NaiveDate::from_ymd_opt(2000, 1, 1).unwrap()
                && b <= NaiveDate::from_ymd_opt(2100, 1, 1).unwrap() =>
        {
            Ok((Some(a.to_string()), Some(b.to_string())))
        }
        _ => Err(BAD),
    }
}
async fn calendar(State(s): State<App>, Path(id): Path<i32>) -> Api<Json<Vec<Value>>> {
    Ok(Json(sqlx::query_scalar("SELECT jsonb_build_object('id',b.id,'check_in',lower(stay),'check_out',upper(stay)) FROM blocks b JOIN listings l ON l.id=b.listing_id WHERE l.active AND l.offer='daily' AND l.id=$1 AND upper(stay)>(now() AT TIME ZONE 'Europe/Sarajevo')::date ORDER BY lower(stay)").bind(id).fetch_all(&s.db).await?))
}
async fn block(
    State(s): State<App>,
    Path(id): Path<i32>,
    h: HeaderMap,
    Json(d): Json<Stay>,
) -> Api {
    let (a, b) = dates(Some(d.check_in), Some(d.check_out))?;
    let uid = user(&s, &h).await?;
    let mut tx = s.db.begin().await?;
    sqlx::query("SELECT id FROM listings WHERE id=$1 AND owner_id=$2 AND active AND offer='daily' FOR UPDATE").bind(id).bind(uid).fetch_one(&mut *tx).await?;
    let bid:i32=sqlx::query_scalar("INSERT INTO blocks(listing_id,stay) SELECT $1,daterange($2::text::date,$3::text::date) WHERE $2::text::date >= (now() AT TIME ZONE 'Europe/Sarajevo')::date RETURNING id").bind(id).bind(a).bind(b).fetch_optional(&mut *tx).await?.ok_or(BAD)?;
    tx.commit().await?;
    Ok(Json(json!({"id":bid})))
}
async fn unblock(State(s): State<App>, Path(id): Path<i32>, h: HeaderMap) -> Api<StatusCode> {
    sqlx::query("DELETE FROM blocks b USING listings l WHERE l.id=b.listing_id AND b.id=$1 AND l.owner_id=$2 RETURNING b.id").bind(id).bind(user(&s,&h).await?).fetch_one(&s.db).await?;
    Ok(StatusCode::NO_CONTENT)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Agency {
    legal_name: String,
    registration: String,
}
async fn apply(State(s): State<App>, h: HeaderMap, Json(a): Json<Agency>) -> Api {
    if !valid(&a.legal_name, 150)
        || a.registration.len() != 13
        || !a.registration.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(BAD);
    }
    let result=sqlx::query_scalar("INSERT INTO agencies(account_id,legal_name,registration) VALUES($1,$2,$3)
 ON CONFLICT(account_id) DO UPDATE SET legal_name=excluded.legal_name,registration=excluded.registration,status='pending',reviewed_at=NULL,reviewed_by=NULL WHERE agencies.status='rejected' RETURNING to_jsonb(agencies)").bind(user(&s,&h).await?).bind(a.legal_name.trim()).bind(a.registration).fetch_optional(&s.db).await?.ok_or(Error(StatusCode::CONFLICT))?;
    Ok(Json(result))
}
async fn mine(State(s): State<App>, h: HeaderMap) -> Api {
    Ok(Json(
        sqlx::query_scalar("SELECT to_jsonb(g) FROM agencies g WHERE account_id=$1")
            .bind(user(&s, &h).await?)
            .fetch_one(&s.db)
            .await?,
    ))
}
pub(super) async fn admin(s: &App, h: &HeaderMap) -> Api<i32> {
    let uid = user(s, h).await?;
    sqlx::query_scalar("SELECT id FROM accounts WHERE id=$1 AND is_admin")
        .bind(uid)
        .fetch_optional(&s.db)
        .await?
        .ok_or(Error(StatusCode::FORBIDDEN))
}
async fn queue(State(s): State<App>, h: HeaderMap) -> Api<Json<Vec<Value>>> {
    admin(&s, &h).await?;
    Ok(Json(sqlx::query_scalar("SELECT to_jsonb(g) FROM agencies g WHERE status='pending' ORDER BY account_id LIMIT 100").fetch_all(&s.db).await?))
}
#[derive(Deserialize)]
struct Decision {
    verified: bool,
}
async fn review(
    State(s): State<App>,
    Path(id): Path<i32>,
    h: HeaderMap,
    Json(d): Json<Decision>,
) -> Api {
    let uid = admin(&s, &h).await?;
    if uid == id {
        return Err(Error(StatusCode::FORBIDDEN));
    }
    Ok(Json(sqlx::query_scalar("UPDATE agencies SET status=$1,reviewed_by=$2,reviewed_at=now() WHERE account_id=$3 AND (status='pending' OR (status='verified' AND $1='rejected')) RETURNING to_jsonb(agencies)").bind(if d.verified{"verified"}else{"rejected"}).bind(uid).bind(id).fetch_one(&s.db).await?))
}
