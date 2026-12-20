use super::*;
use axum::body::Bytes;
use object_store::{
    ObjectStore, ObjectStoreExt, aws::AmazonS3Builder, local::LocalFileSystem, path::Path as Key,
};
use std::{env, time::Duration};
pub(super) type Store = Arc<dyn ObjectStore>;
pub(super) fn open() -> Store {
    match env::var("PHOTO_BACKEND").as_deref() {
        Ok("local") => Arc::new(LocalFileSystem::new_with_prefix("/photos").expect("photo volume")),
        Ok("s3") => {
            let value = |k| {
                env::var(k)
                    .ok()
                    .filter(|s| !s.is_empty())
                    .expect("Missing S3 configuration")
            };
            let mut builder = AmazonS3Builder::new()
                .with_bucket_name(value("PHOTO_BUCKET"))
                .with_region(value("PHOTO_REGION"))
                .with_access_key_id(value("PHOTO_ACCESS_KEY"))
                .with_secret_access_key(value("PHOTO_SECRET_KEY"));
            if let Some(endpoint) = env::var("PHOTO_ENDPOINT").ok().filter(|v| !v.is_empty()) {
                assert!(
                    !identity::production() || endpoint.starts_with("https://"),
                    "HTTPS required"
                );
                builder = builder
                    .with_endpoint(endpoint)
                    .with_allow_http(!identity::production());
            }
            Arc::new(builder.build().expect("S3 configuration"))
        }
        _ => panic!("Set PHOTO_BACKEND to local or s3"),
    }
}
fn unavailable(_: object_store::Error) -> Error {
    monitor::storage_failure();
    Error(StatusCode::SERVICE_UNAVAILABLE)
}
pub(super) async fn read(store: &Store, key: &str) -> Api<Bytes> {
    let obj = store.get(&Key::from(key)).await.map_err(unavailable)?;
    if obj.meta.size > 16 * 1024 * 1024 {
        return Err(Error(StatusCode::SERVICE_UNAVAILABLE));
    }
    obj.bytes().await.map_err(unavailable)
}
pub(super) async fn stage(db: &PgPool, store: &Store, data: Vec<u8>) -> Api<(String, String)> {
    let key = format!("{}.jpg", uuid::Uuid::new_v4());
    let hash: String = sqlx::query_scalar(
        "INSERT INTO photo_gc(object_key) VALUES($1) RETURNING encode(sha256($2::bytea),'hex')",
    )
    .bind(&key)
    .bind(&data)
    .fetch_one(db)
    .await?;
    let bytes = Bytes::from(data);
    store
        .put(&Key::from(key.as_str()), bytes.clone().into())
        .await
        .map_err(unavailable)?;
    if read(store, &key).await? != bytes {
        return Err(Error(StatusCode::SERVICE_UNAVAILABLE));
    }
    Ok((key, hash))
}
pub(super) async fn commit(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>, key: &str) -> Api<()> {
    sqlx::query("DELETE FROM photo_gc WHERE object_key=$1 RETURNING object_key")
        .bind(key)
        .fetch_one(&mut **tx)
        .await?;
    Ok(())
}
pub(super) async fn migrate(db: &PgPool, store: &Store) -> Api<()> {
    // Catch an empty or wrongly mounted store before accepting traffic.
    if let Some(key) = sqlx::query_scalar::<_, String>(
        "SELECT object_key FROM photos WHERE object_key IS NOT NULL ORDER BY id LIMIT 1",
    )
    .fetch_optional(db)
    .await?
    {
        read(store, &key).await?;
    }
    while let Some((id, data)) = sqlx::query_as::<_, (i32, Vec<u8>)>(
        "SELECT id,data FROM photos WHERE data IS NOT NULL ORDER BY id LIMIT 1",
    )
    .fetch_optional(db)
    .await?
    {
        let (key, hash) = stage(db, store, data).await?;
        let mut tx = db.begin().await?;
        let changed=sqlx::query("UPDATE photos SET data=NULL,object_key=$1,checksum=$2 WHERE id=$3 AND data IS NOT NULL AND sha256(data)=decode($2,'hex')").bind(&key).bind(hash).bind(id).execute(&mut *tx).await?;
        if changed.rows_affected() == 1 {
            commit(&mut tx, &key).await?;
        }
        tx.commit().await?;
    }
    Ok(())
}
pub(super) async fn collect(db: PgPool, store: Store) {
    loop {
        if let Ok(keys)=sqlx::query_scalar::<_,String>("SELECT object_key FROM photo_gc WHERE due<=now() AND NOT EXISTS(SELECT FROM photos p WHERE p.object_key=photo_gc.object_key) ORDER BY due LIMIT 500").fetch_all(&db).await{
 for key in keys{
 match store.delete(&Key::from(key.as_str())).await{
 Ok(())|Err(object_store::Error::NotFound{..})=>{let _=sqlx::query("DELETE FROM photo_gc WHERE object_key=$1").bind(key).execute(&db).await;},
 Err(_)=>monitor::storage_failure()
 }
 }
 }
        tokio::time::sleep(Duration::from_secs(300)).await;
    }
}
