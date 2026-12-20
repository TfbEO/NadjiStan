use super::*;
use axum::body::Bytes;
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/locations", get(locations))
        .route("/listings", get(search).post(create))
        .route("/mine", get(mine))
        .route("/listings/{id}", get(detail).put(update).delete(close))
        .route(
            "/listings/{id}/photos",
            post(upload).layer(DefaultBodyLimit::max(6 * 1024 * 1024)),
        )
        .route("/photos/{id}", get(photo).delete(remove))
}
async fn locations(State(s): State<App>) -> Api<Json<Vec<Value>>> {
    Ok(Json(
        sqlx::query_scalar("SELECT to_jsonb(p) FROM locations p ORDER BY id")
            .fetch_all(&s.db)
            .await?,
    ))
}
#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Filter {
    region: Option<String>,
    city: Option<String>,
    location_id: Option<i32>,
    offer: Option<String>,
    category: Option<String>,
    min_price: Option<i32>,
    max_price: Option<i32>,
    min_area: Option<i32>,
    max_area: Option<i32>,
    rooms: Option<i32>,
    furnished: Option<bool>,
    parking: Option<bool>,
    q: Option<String>,
    pub(super) before: Option<i32>,
    check_in: Option<chrono::NaiveDate>,
    check_out: Option<chrono::NaiveDate>,
    south: Option<f64>,
    west: Option<f64>,
    north: Option<f64>,
    east: Option<f64>,
    verified_agency: Option<bool>,
}
pub(super) async fn search(State(s): State<App>, Query(f): Query<Filter>) -> Api<Json<Vec<Value>>> {
    let (a, b) = rentals::dates(f.check_in, f.check_out)?;
    match (f.south, f.west, f.north, f.east) {
        (None, None, None, None) => (),
        (Some(s), Some(w), Some(n), Some(e))
            if -90. <= s && s < n && n <= 90. && -180. <= w && w < e && e <= 180. =>
        {
            ()
        }
        _ => return Err(BAD),
    }
    Ok(Json(sqlx::query_scalar("SELECT to_jsonb(c) FROM catalog c WHERE active
 AND ($1::text IS NULL OR region=$1) AND ($2::text IS NULL OR city=$2)
 AND ($3::int IS NULL OR location_id=$3) AND ($4::text IS NULL OR offer=$4)
 AND ($5::text IS NULL OR category=$5) AND price_bam BETWEEN coalesce($6,0) AND coalesce($7,2147483647)
 AND area_m2 BETWEEN coalesce($8,0) AND coalesce($9,2147483647)
 AND ($10::int IS NULL OR rooms=$10) AND ($11::bool IS NULL OR furnished=$11)
 AND ($12::bool IS NULL OR parking=$12) AND ($13::text IS NULL OR strpos(lower(title||' '||description),lower($13))>0)
 AND ($14::int IS NULL OR id<$14) AND ($15::text IS NULL OR (offer='daily' AND NOT EXISTS(SELECT 1 FROM blocks WHERE listing_id=c.id AND stay && daterange($15::text::date,$16::text::date))))
 AND ($17::float8 IS NULL OR (lat BETWEEN $17 AND $18 AND lon BETWEEN $19 AND $20))
 AND ($21::boolean IS NULL OR verified_agency=$21) ORDER BY id DESC LIMIT 30")
 .bind(f.region).bind(f.city).bind(f.location_id).bind(f.offer).bind(f.category).bind(f.min_price).bind(f.max_price).bind(f.min_area).bind(f.max_area).bind(f.rooms).bind(f.furnished).bind(f.parking).bind(f.q).bind(f.before).bind(a).bind(b).bind(f.south).bind(f.north).bind(f.west).bind(f.east).bind(f.verified_agency).fetch_all(&s.db).await?))
}
#[derive(Deserialize)]
struct Page {
    before: Option<i32>,
}
async fn mine(
    State(s): State<App>,
    h: HeaderMap,
    Query(page): Query<Page>,
) -> Api<Json<Vec<Value>>> {
    Ok(Json(
        sqlx::query_scalar("SELECT to_jsonb(c) FROM catalog c WHERE owner_id=$1 AND ($2::int IS NULL OR id<$2) ORDER BY id DESC LIMIT 30")
            .bind(user(&s, &h).await?).bind(page.before)
            .fetch_all(&s.db)
            .await?,
    ))
}
async fn detail(State(s): State<App>, Path(id): Path<i32>) -> Api {
    Ok(Json(
        sqlx::query_scalar("SELECT to_jsonb(c) FROM catalog c WHERE id=$1 AND active")
            .bind(id)
            .fetch_one(&s.db)
            .await?,
    ))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Listing {
    location_id: i32,
    title: String,
    description: String,
    category: String,
    offer: String,
    price_bam: i32,
    area_m2: i32,
    rooms: i32,
    floor: i32,
    furnished: bool,
    heating: String,
    parking: bool,
    lat: Option<f64>,
    lon: Option<f64>,
}
async fn create(State(s): State<App>, h: HeaderMap, Json(l): Json<Listing>) -> Api {
    save(&s, user(&s, &h).await?, None, l).await
}
async fn update(
    State(s): State<App>,
    h: HeaderMap,
    Path(id): Path<i32>,
    Json(l): Json<Listing>,
) -> Api {
    save(&s, user(&s, &h).await?, Some(id), l).await
}
async fn save(s: &App, uid: i32, id: Option<i32>, l: Listing) -> Api {
    if !valid(&l.title, 120)
        || !valid(&l.description, 5000)
        || !valid(&l.heating, 80)
        || !(-5..=200).contains(&l.floor)
        || l.rooms > 100
        || l.area_m2 > 10000
    {
        return Err(BAD);
    }
    let sql = if id.is_some() {
        "UPDATE listings SET location_id=$2,title=$3,description=$4,category=$5,offer=$6,price_bam=$7,area_m2=$8,rooms=$9,floor=$10,furnished=$11,heating=$12,parking=$13,lat=$14,lon=$15 WHERE owner_id=$1 AND id=$16 AND active RETURNING id"
    } else {
        "INSERT INTO listings(owner_id,location_id,title,description,category,offer,price_bam,area_m2,rooms,floor,furnished,heating,parking,lat,lon) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15) RETURNING id"
    };
    let mut query = sqlx::query_scalar(sql)
        .bind(uid)
        .bind(l.location_id)
        .bind(l.title.trim())
        .bind(l.description.trim())
        .bind(l.category)
        .bind(l.offer)
        .bind(l.price_bam)
        .bind(l.area_m2)
        .bind(l.rooms)
        .bind(l.floor)
        .bind(l.furnished)
        .bind(l.heating)
        .bind(l.parking)
        .bind(l.lat)
        .bind(l.lon);
    if let Some(i) = id {
        query = query.bind(i)
    }
    let saved: i32 = query.fetch_one(&s.db).await?;
    Ok(Json(json!({"id":saved})))
}
async fn close(State(s): State<App>, h: HeaderMap, Path(id): Path<i32>) -> Api<StatusCode> {
    sqlx::query(
        "UPDATE listings SET active=false WHERE id=$1 AND owner_id=$2 AND active RETURNING id",
    )
    .bind(id)
    .bind(user(&s, &h).await?)
    .fetch_one(&s.db)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}
fn normalize(bytes: Bytes) -> Api<Vec<u8>> {
    use image::{ImageReader, Limits, codecs::jpeg::JpegEncoder};
    let mut reader = ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| BAD)?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(4500);
    limits.max_image_height = Some(4500);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().map_err(|_| BAD)?;
    let mut jpeg = vec![];
    JpegEncoder::new_with_quality(&mut jpeg, 85)
        .encode_image(&img.thumbnail(1800, 1800).to_rgb8())
        .map_err(|_| BAD)?;
    Ok(jpeg)
}
async fn upload(
    State(s): State<App>,
    h: HeaderMap,
    Path(id): Path<i32>,
    request: axum::extract::Request,
) -> Api {
    let uid = user(&s, &h).await?;
    sqlx::query("SELECT id FROM listings WHERE id=$1 AND owner_id=$2 AND active AND (SELECT count(*) FROM photos WHERE listing_id=$1)<12")
        .bind(id)
        .bind(uid)
        .fetch_one(&s.db)
        .await?;
    guard::quota(&s, format!("upload:{uid}"), 24).await?;
    use axum::extract::FromRequest;
    let bytes = Bytes::from_request(request, &s)
        .await
        .map_err(|e| Error(e.status()))?;
    let data = compute(&s, move || normalize(bytes)).await?;
    let (key, hash) = storage::stage(&s.db, &s.store, data).await?;
    let mut tx = s.db.begin().await?;
    sqlx::query("SELECT id FROM listings WHERE id=$1 AND owner_id=$2 AND active FOR UPDATE")
        .bind(id)
        .bind(uid)
        .fetch_one(&mut *tx)
        .await?;
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM photos WHERE listing_id=$1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    if n >= 12 {
        return Err(BAD);
    }
    let pid: i32 = sqlx::query_scalar(
        "INSERT INTO photos(listing_id,object_key,checksum) VALUES($1,$2,$3) RETURNING id",
    )
    .bind(id)
    .bind(&key)
    .bind(hash)
    .fetch_one(&mut *tx)
    .await?;
    storage::commit(&mut tx, &key).await?;
    tx.commit().await?;
    Ok(Json(json!({"id":pid})))
}
async fn photo(
    State(s): State<App>,
    Path(id): Path<i32>,
) -> Api<([(&'static str, &'static str); 1], Bytes)> {
    let key:String = sqlx::query_scalar(
        "SELECT object_key FROM photos p JOIN listings l ON l.id=p.listing_id WHERE p.id=$1 AND active",
    )
    .bind(id)
    .fetch_one(&s.db)
    .await?;
    Ok((
        [("content-type", "image/jpeg")],
        storage::read(&s.store, &key).await?,
    ))
}
async fn remove(State(s): State<App>, h: HeaderMap, Path(id): Path<i32>) -> Api<StatusCode> {
    sqlx::query("DELETE FROM photos p USING listings l WHERE p.listing_id=l.id AND p.id=$1 AND l.owner_id=$2 RETURNING p.id").bind(id).bind(user(&s,&h).await?).fetch_one(&s.db).await?;
    Ok(StatusCode::NO_CONTENT)
}
