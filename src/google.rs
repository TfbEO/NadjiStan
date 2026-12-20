use super::*;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header, jwk::JwkSet};
use std::time::{Duration, Instant};
use tokio::sync::Mutex;
static KEYS: Mutex<Option<(Instant, JwkSet)>> = Mutex::const_new(None);
const UNAVAILABLE: Error = Error(StatusCode::SERVICE_UNAVAILABLE);
#[derive(Deserialize)]
pub(super) struct Input {
    credential: String,
}
#[derive(Deserialize)]
struct Profile {
    email: String,
    email_verified: bool,
    sub: String,
    name: Option<String>,
}
async fn signing_key(kid: &str) -> Api<DecodingKey> {
    let mut cache = KEYS.lock().await;
    if cache
        .as_ref()
        .is_none_or(|(expiry, _)| *expiry <= Instant::now())
    {
        let response = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .map_err(|_| UNAVAILABLE)?
            .get("https://www.googleapis.com/oauth2/v3/certs")
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|_| UNAVAILABLE)?;
        let ttl = response
            .headers()
            .get("cache-control")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| {
                v.split(',')
                    .find_map(|s| s.trim().strip_prefix("max-age=")?.parse::<u64>().ok())
            })
            .unwrap_or(300)
            .min(3600);
        let keys = response.json::<JwkSet>().await.map_err(|_| UNAVAILABLE)?;
        *cache = Some((Instant::now() + Duration::from_secs(ttl), keys));
    }
    let key = cache
        .as_ref()
        .and_then(|(_, keys)| keys.find(kid))
        .ok_or(AUTH)?;
    DecodingKey::from_jwk(key).map_err(|_| AUTH)
}
pub(super) async fn login(State(s): State<App>, Json(input): Json<Input>) -> Api {
    let client = std::env::var("GOOGLE_CLIENT_ID")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .ok_or(UNAVAILABLE)?;
    if input.credential.len() > 16384 {
        return Err(AUTH);
    }
    let header = decode_header(&input.credential).map_err(|_| AUTH)?;
    if header.alg != Algorithm::RS256 {
        return Err(AUTH);
    }
    let key = signing_key(&header.kid.ok_or(AUTH)?).await?;
    let mut rules = Validation::new(Algorithm::RS256);
    rules.set_issuer(&["accounts.google.com", "https://accounts.google.com"]);
    rules.set_audience(&[client]);
    rules.set_required_spec_claims(&["aud", "iss", "exp", "sub"]);
    rules.leeway = 0;
    let p = decode::<Profile>(&input.credential, &key, &rules)
        .map_err(|_| AUTH)?
        .claims;
    if !p.email_verified || !valid(&p.email, 254) || !valid(&p.sub, 255) {
        return Err(AUTH);
    }
    let name = p
        .name
        .filter(|v| valid(v, 60))
        .unwrap_or_else(|| "Korisnik".into());
    // The Google subject is stable. Never merge accounts solely by email.
    let id:i32=sqlx::query_scalar("INSERT INTO accounts(email,name,google_sub,verified) VALUES($1,$2,$3,true) ON CONFLICT(google_sub) DO UPDATE SET google_sub=excluded.google_sub RETURNING id").bind(p.email.to_ascii_lowercase()).bind(name).bind(p.sub).fetch_one(&s.db).await?;
    session(&s, id, None).await
}
