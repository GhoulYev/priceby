use axum::{
    extract::{ConnectInfo, Path, Query, State},
    http::{Request, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{postgres::PgPoolOptions, PgPool};
use std::{
    collections::{HashMap, VecDeque},
    env,
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{Mutex, RwLock};
use tower_http::{
    cors::{AllowOrigin, CorsLayer},
    trace::TraceLayer,
};
use uuid::Uuid;
mod feed_import;
mod marketplace_parser;
mod product_identity;

#[derive(Clone)]
struct AppState {
    db: PgPool,
    http: reqwest::Client,
    rate_cache: Arc<RwLock<Option<CachedUsdRate>>>,
}

#[derive(Clone)]
struct RateLimiter {
    requests: Arc<Mutex<HashMap<IpAddr, VecDeque<Instant>>>>,
}

impl RateLimiter {
    const WINDOW: Duration = Duration::from_secs(60);
    const MAX_REQUESTS: usize = 120;
    const MAX_TRACKED_IPS: usize = 10_000;

    fn new() -> Self {
        Self {
            requests: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    async fn allow(&self, ip: IpAddr) -> bool {
        let now = Instant::now();
        let mut requests = self.requests.lock().await;

        if let Some(history) = requests.get_mut(&ip) {
            while history
                .front()
                .is_some_and(|timestamp| now.duration_since(*timestamp) >= Self::WINDOW)
            {
                history.pop_front();
            }
            if history.len() >= Self::MAX_REQUESTS {
                return false;
            }
            history.push_back(now);
            return true;
        }

        if requests.len() >= Self::MAX_TRACKED_IPS {
            requests.retain(|_, history| {
                while history
                    .front()
                    .is_some_and(|timestamp| now.duration_since(*timestamp) >= Self::WINDOW)
                {
                    history.pop_front();
                }
                !history.is_empty()
            });
            if requests.len() >= Self::MAX_TRACKED_IPS {
                return false;
            }
        }

        requests.insert(ip, VecDeque::from([now]));
        true
    }
}

async fn rate_limit(
    State(limiter): State<RateLimiter>,
    request: Request<axum::body::Body>,
    next: Next,
) -> Response {
    if request.uri().path().starts_with("/health") {
        return next.run(request).await;
    }

    let Some(ConnectInfo(address)) = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .copied()
    else {
        tracing::error!(
            "Rate limiter requires socket ConnectInfo; refusing request without peer IP"
        );
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };

    if limiter.allow(address.ip()).await {
        next.run(request).await
    } else {
        (
            StatusCode::TOO_MANY_REQUESTS,
            [("retry-after", "60")],
            Json(ErrorResponse {
                error: "Слишком много запросов. Повторите попытку позже.".to_owned(),
            }),
        )
            .into_response()
    }
}

#[derive(Clone)]
struct CachedUsdRate {
    usd_to_byn: f64,
    date: String,
    fetched_at: DateTime<Utc>,
}

#[derive(Deserialize)]
struct NbrbRate {
    #[serde(rename = "Cur_OfficialRate")]
    official_rate: f64,
    #[serde(rename = "Cur_Scale")]
    scale: f64,
    #[serde(rename = "Date")]
    date: String,
}

#[derive(Serialize)]
struct UsdRateResponse {
    usd_to_byn: f64,
    date: String,
    source: &'static str,
}

#[derive(Serialize)]
struct Health {
    status: &'static str,
}

#[derive(Deserialize)]
struct SearchParams {
    q: String,
    sort: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
}

#[derive(Serialize)]
struct ProductResult {
    id: Uuid,
    title: String,
    brand: Option<String>,
    model: Option<String>,
    lowest_price: Option<f64>,
    currency: String,
    offers_count: i64,
    image_url: Option<String>,
    image_source: Option<String>,
}

#[derive(Serialize)]
struct OfferResult {
    id: Uuid,
    store_name: String,
    store_domain: String,
    price: f64,
    currency: String,
    product_url: String,
    availability: String,
    image_url: Option<String>,
    checked_at: DateTime<Utc>,
}

#[derive(Serialize)]
struct SearchResponse {
    query: String,
    total: i64,
    items: Vec<ProductResult>,
}

#[derive(Serialize)]
struct OfferSearchResult {
    id: Uuid,
    product_id: Uuid,
    title: String,
    brand: Option<String>,
    model: Option<String>,
    store_name: String,
    store_domain: String,
    price: f64,
    currency: String,
    product_url: String,
    availability: String,
    image_url: Option<String>,
    checked_at: DateTime<Utc>,
}

#[derive(Serialize)]
struct OfferSearchResponse {
    query: String,
    total: i64,
    items: Vec<OfferSearchResult>,
}

#[derive(Serialize)]
struct ErrorResponse {
    error: String,
}

#[derive(Serialize)]
struct SourceStatus {
    name: String,
    domain: String,
    is_active: bool,
    requires_partner_access: bool,
    last_attempt_at: Option<DateTime<Utc>>,
    last_success_at: Option<DateTime<Utc>>,
    last_imported_count: i64,
    last_error: Option<String>,
}

fn parse_cors_origins(configured: &str) -> anyhow::Result<Vec<axum::http::HeaderValue>> {
    let mut origins = Vec::new();

    for raw_origin in configured
        .split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let parsed = reqwest::Url::parse(raw_origin)
            .map_err(|_| anyhow::anyhow!("Invalid CORS origin: {raw_origin}"))?;
        if !matches!(parsed.scheme(), "http" | "https")
            || parsed.host_str().is_none()
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.path() != "/"
            || parsed.query().is_some()
            || parsed.fragment().is_some()
        {
            anyhow::bail!("CORS entries must be bare http(s) origins: {raw_origin}");
        }

        let serialized_origin = parsed.origin().ascii_serialization();
        let origin = axum::http::HeaderValue::from_str(&serialized_origin)
            .map_err(|_| anyhow::anyhow!("Invalid CORS origin header: {raw_origin}"))?;
        origins.push(origin);
    }

    Ok(origins)
}

fn cors_layer_from_env() -> anyhow::Result<CorsLayer> {
    let configured = env::var("CORS_ALLOWED_ORIGINS").unwrap_or_default();
    let origins = parse_cors_origins(&configured)?;

    // Same-origin requests do not require CORS. An empty list therefore
    // disables cross-origin browser access by default.
    Ok(if origins.is_empty() {
        CorsLayer::new()
    } else {
        CorsLayer::new().allow_origin(AllowOrigin::list(origins))
    })
}

async fn health() -> Json<Health> {
    Json(Health { status: "ok" })
}

async fn readiness(
    State(state): State<AppState>,
) -> Result<Json<Health>, (StatusCode, Json<ErrorResponse>)> {
    match sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&state.db)
        .await
    {
        Ok(1) => Ok(Json(Health { status: "ok" })),
        Ok(_) => Err(api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Database readiness check failed",
        )),
        Err(error) => {
            tracing::warn!("Database readiness check failed: {error}");
            Err(api_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "Database is unavailable",
            ))
        }
    }
}

async fn search(
    State(state): State<AppState>,
    Query(params): Query<SearchParams>,
) -> Result<Json<SearchResponse>, (StatusCode, Json<ErrorResponse>)> {
    let query = params.q.trim();
    if query.is_empty() {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "Параметр q не должен быть пустым",
        ));
    }
    if query.len() > 200 {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "Поисковый запрос слишком длинный",
        ));
    }

    let normalized_query = query
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    let limit = params.limit.unwrap_or(20).clamp(1, 100);
    let offset = params.offset.unwrap_or(0).max(0);
    let sort = params.sort.as_deref().unwrap_or("relevance");

    let order_by = match sort {
        "price_asc" => "lowest_price ASC NULLS LAST, relevance DESC, p.title ASC",
        "price_desc" => "lowest_price DESC NULLS LAST, relevance DESC, p.title ASC",
        _ => "relevance DESC, lowest_price ASC NULLS LAST, p.title ASC",
    };

    let total: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)::bigint
        FROM products p
        WHERE p.search_vector @@ websearch_to_tsquery('simple', $1)
           OR p.normalized_title % $2
           OR p.normalized_title ILIKE '%' || $2 || '%'
           OR p.title ILIKE '%' || $2 || '%'
           OR COALESCE(p.brand, '') ILIKE '%' || $2 || '%'
           OR COALESCE(p.model, '') ILIKE '%' || $2 || '%'
           OR p.category = priceby_category_from_query($1)
        "#,
    )
    .bind(query)
    .bind(&normalized_query)
    .fetch_one(&state.db)
    .await
    .map_err(internal_error)?;

    let sql = format!(
        r#"
        SELECT p.id, p.title, p.brand, p.model,
               MIN(o.price) FILTER (WHERE o.currency = 'BYN')::float8 AS lowest_price,
               'BYN'::text AS currency,
               COUNT(o.id) FILTER (WHERE o.currency = 'BYN')::bigint AS offers_count,
               (SELECT oi.image_url FROM offers oi WHERE oi.product_id = p.id AND oi.is_active = TRUE AND oi.currency = 'BYN' AND oi.image_url IS NOT NULL ORDER BY oi.price ASC LIMIT 1) AS image_url,
               (SELECT si.domain FROM offers oi JOIN stores si ON si.id = oi.store_id WHERE oi.product_id = p.id AND oi.is_active = TRUE AND oi.currency = 'BYN' AND oi.image_url IS NOT NULL ORDER BY oi.price ASC LIMIT 1) AS image_source,
               (
                   ts_rank(p.search_vector, websearch_to_tsquery('simple', $1))
                   + similarity(p.normalized_title, $2)
               )::float8 AS relevance
        FROM products p
        LEFT JOIN offers o ON o.product_id = p.id AND o.is_active = TRUE
        WHERE p.search_vector @@ websearch_to_tsquery('simple', $1)
           OR p.normalized_title % $2
           OR p.normalized_title ILIKE '%' || $2 || '%'
           OR p.title ILIKE '%' || $2 || '%'
           OR COALESCE(p.brand, '') ILIKE '%' || $2 || '%'
           OR COALESCE(p.model, '') ILIKE '%' || $2 || '%'
           OR p.category = priceby_category_from_query($1)
        GROUP BY p.id
        ORDER BY {order_by}
        LIMIT $3 OFFSET $4
        "#
    );

    let rows = sqlx::query_as::<
        _,
        (
            Uuid,
            String,
            Option<String>,
            Option<String>,
            Option<f64>,
            String,
            i64,
            Option<String>,
            Option<String>,
            f64,
        ),
    >(&sql)
    .bind(query)
    .bind(&normalized_query)
    .bind(limit)
    .bind(offset)
    .fetch_all(&state.db)
    .await
    .map_err(internal_error)?;

    let items = rows
        .into_iter()
        .map(|r| ProductResult {
            id: r.0,
            title: r.1,
            brand: r.2,
            model: r.3,
            lowest_price: r.4,
            currency: r.5,
            offers_count: r.6,
            image_url: r.7,
            image_source: r.8,
        })
        .collect();

    Ok(Json(SearchResponse {
        query: query.to_string(),
        total,
        items,
    }))
}

async fn search_offers(
    State(state): State<AppState>,
    Query(params): Query<SearchParams>,
) -> Result<Json<OfferSearchResponse>, (StatusCode, Json<ErrorResponse>)> {
    let query = params.q.trim();
    if query.is_empty() || query.len() > 200 {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "Укажите поисковый запрос длиной до 200 символов",
        ));
    }
    let normalized_query = normalize_search_query(query);
    if normalized_query.is_empty() {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "Поисковый запрос должен содержать буквы или цифры",
        ));
    }
    let compact_query = normalized_query.replace(' ', "");
    let limit = params.limit.unwrap_or(100).clamp(1, 200);
    let offset = params.offset.unwrap_or(0).max(0);
    let sort = params.sort.as_deref().unwrap_or("relevance");
    let order_by = match sort {
        "price_asc" => "o.price ASC, relevance DESC, p.title ASC",
        "price_desc" => "o.price DESC, relevance DESC, p.title ASC",
        _ => "relevance DESC, o.price ASC, p.title ASC",
    };

    let total: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)::bigint
        FROM products p
        JOIN offers o ON o.product_id = p.id AND o.is_active = TRUE AND o.currency = 'BYN'
        WHERE (p.search_vector @@ websearch_to_tsquery('simple', $1)
           OR p.normalized_title % $2
           OR p.normalized_title ILIKE '%' || $3 || '%'
               OR p.title ILIKE '%' || $3 || '%'
               OR COALESCE(p.brand, '') ILIKE '%' || $2 || '%'
               OR COALESCE(p.model, '') ILIKE '%' || $2 || '%'
           OR p.category = priceby_category_from_query($1)
           OR NOT EXISTS (
               SELECT 1 FROM unnest(string_to_array($2, ' ')) AS tokens(token)
               WHERE length(token) > 0
                 AND p.normalized_title NOT ILIKE '%' || token || '%'
           ))
        "#,
    )
    .bind(query)
    .bind(&normalized_query)
    .bind(&compact_query)
    .fetch_one(&state.db)
    .await
    .map_err(internal_error)?;

    let sql = format!(
        r#"
        SELECT o.id, p.id, p.title, p.brand, p.model, s.name, s.domain,
               o.price::float8, o.currency, o.product_url, o.availability,
               COALESCE(o.image_url, (
                   SELECT oi.image_url FROM offers oi
                   WHERE oi.product_id = p.id AND oi.is_active = TRUE
                     AND oi.currency = 'BYN' AND oi.image_url IS NOT NULL
                   ORDER BY oi.price ASC LIMIT 1
               )) AS image_url,
               o.checked_at,
               (
                   ts_rank(p.search_vector, websearch_to_tsquery('simple', $1))
                   + similarity(p.normalized_title, $2)
               )::float8 AS relevance
        FROM products p
        JOIN offers o ON o.product_id = p.id
        JOIN stores s ON s.id = o.store_id
        WHERE o.is_active = TRUE AND o.currency = 'BYN'
          AND (
               p.search_vector @@ websearch_to_tsquery('simple', $1)
               OR p.normalized_title % $2
               OR p.normalized_title ILIKE '%' || $3 || '%'
               OR p.title ILIKE '%' || $3 || '%'
               OR COALESCE(p.brand, '') ILIKE '%' || $2 || '%'
               OR COALESCE(p.model, '') ILIKE '%' || $2 || '%'
           OR p.category = priceby_category_from_query($1)
               OR NOT EXISTS (
                   SELECT 1 FROM unnest(string_to_array($2, ' ')) AS tokens(token)
                   WHERE length(token) > 0
                     AND p.normalized_title NOT ILIKE '%' || token || '%'
               )
          )
        ORDER BY {order_by}
        LIMIT $4 OFFSET $5
        "#
    );

    let rows = sqlx::query_as::<
        _,
        (
            Uuid,
            Uuid,
            String,
            Option<String>,
            Option<String>,
            String,
            String,
            f64,
            String,
            String,
            String,
            Option<String>,
            DateTime<Utc>,
            f64,
        ),
    >(&sql)
    .bind(query)
    .bind(&normalized_query)
    .bind(&compact_query)
    .bind(limit)
    .bind(offset)
    .fetch_all(&state.db)
    .await
    .map_err(internal_error)?;

    let items = rows
        .into_iter()
        .map(|r| OfferSearchResult {
            id: r.0,
            product_id: r.1,
            title: r.2,
            brand: r.3,
            model: r.4,
            store_name: r.5,
            store_domain: r.6,
            price: r.7,
            currency: r.8,
            product_url: r.9,
            availability: r.10,
            image_url: r.11,
            checked_at: r.12,
        })
        .collect();

    Ok(Json(OfferSearchResponse {
        query: query.to_string(),
        total,
        items,
    }))
}

fn normalize_search_query(query: &str) -> String {
    let mut normalized = String::new();
    let mut previous_is_alpha = false;
    for character in query.to_lowercase().chars() {
        if character.is_alphanumeric() {
            let is_alpha = character.is_alphabetic();
            if !normalized.is_empty() && is_alpha != previous_is_alpha {
                normalized.push(' ');
            }
            normalized.push(character);
            previous_is_alpha = is_alpha;
        } else {
            normalized.push(' ');
            previous_is_alpha = false;
        }
    }
    normalized.split_whitespace().collect::<Vec<_>>().join(" ")
}

async fn usd_rate(
    State(state): State<AppState>,
) -> Result<Json<UsdRateResponse>, (StatusCode, Json<ErrorResponse>)> {
    if let Some(cached) = state.rate_cache.read().await.clone() {
        if Utc::now() - cached.fetched_at.clone() < ChronoDuration::hours(1) {
            return Ok(Json(UsdRateResponse {
                usd_to_byn: cached.usd_to_byn,
                date: cached.date,
                source: "National Bank of the Republic of Belarus",
            }));
        }
    }

    let response = state
        .http
        .get("https://api.nbrb.by/exrates/rates/USD?parammode=2")
        .send()
        .await
        .and_then(reqwest::Response::error_for_status);
    match response {
        Ok(response) => {
            let data = response.json::<NbrbRate>().await.map_err(internal_error)?;
            if !data.official_rate.is_finite()
                || data.official_rate <= 0.0
                || !data.scale.is_finite()
                || data.scale <= 0.0
            {
                return Err(api_error(
                    StatusCode::BAD_GATEWAY,
                    "Нацбанк вернул некорректный курс USD",
                ));
            }
            let cached = CachedUsdRate {
                usd_to_byn: data.official_rate / data.scale,
                date: data.date,
                fetched_at: Utc::now(),
            };
            *state.rate_cache.write().await = Some(cached.clone());
            Ok(Json(UsdRateResponse {
                usd_to_byn: cached.usd_to_byn,
                date: cached.date,
                source: "National Bank of the Republic of Belarus",
            }))
        }
        Err(error) => {
            if let Some(cached) = state.rate_cache.read().await.clone() {
                tracing::warn!("NBRB rate request failed; returning cached rate: {error}");
                Ok(Json(UsdRateResponse {
                    usd_to_byn: cached.usd_to_byn,
                    date: cached.date,
                    source: "National Bank of the Republic of Belarus (cached)",
                }))
            } else {
                tracing::error!("NBRB rate request failed: {error}");
                Err(api_error(
                    StatusCode::BAD_GATEWAY,
                    "Не удалось получить официальный курс USD у Нацбанка",
                ))
            }
        }
    }
}

async fn sources(
    State(state): State<AppState>,
) -> Result<Json<Vec<SourceStatus>>, (StatusCode, Json<ErrorResponse>)> {
    let rows = sqlx::query_as::<
        _,
        (
            String,
            String,
            bool,
            bool,
            Option<DateTime<Utc>>,
            Option<DateTime<Utc>>,
            i64,
            Option<String>,
        ),
    >(
        "SELECT name, domain, is_active, requires_partner_access, last_attempt_at, last_success_at, last_imported_count, last_error FROM stores ORDER BY name",
    )
    .fetch_all(&state.db)
    .await
    .map_err(internal_error)?;

    Ok(Json(
        rows.into_iter()
            .map(|row| SourceStatus {
                name: row.0,
                domain: row.1,
                is_active: row.2,
                requires_partner_access: row.3,
                last_attempt_at: row.4,
                last_success_at: row.5,
                last_imported_count: row.6,
                last_error: row.7,
            })
            .collect(),
    ))
}

async fn product_offers(
    State(state): State<AppState>,
    Path(product_id): Path<Uuid>,
) -> Result<Json<Vec<OfferResult>>, (StatusCode, Json<ErrorResponse>)> {
    let rows = sqlx::query_as::<
        _,
        (
            Uuid,
            String,
            String,
            f64,
            String,
            String,
            String,
            Option<String>,
            DateTime<Utc>,
        ),
    >(
        r#"
        SELECT o.id, s.name, s.domain, o.price::float8, o.currency,
               o.product_url, o.availability, o.image_url, o.checked_at
        FROM offers o
        JOIN stores s ON s.id = o.store_id
        WHERE o.product_id = $1 AND o.is_active = TRUE AND o.currency = 'BYN'
        ORDER BY o.price ASC, s.name ASC
        "#,
    )
    .bind(product_id)
    .fetch_all(&state.db)
    .await
    .map_err(internal_error)?;

    Ok(Json(
        rows.into_iter()
            .map(|r| OfferResult {
                id: r.0,
                store_name: r.1,
                store_domain: r.2,
                price: r.3,
                currency: r.4,
                product_url: r.5,
                availability: r.6,
                image_url: r.7,
                checked_at: r.8,
            })
            .collect(),
    ))
}

fn api_error(status: StatusCode, message: &str) -> (StatusCode, Json<ErrorResponse>) {
    (
        status,
        Json(ErrorResponse {
            error: message.to_string(),
        }),
    )
}

fn internal_error<E: std::fmt::Display>(err: E) -> (StatusCode, Json<ErrorResponse>) {
    tracing::error!("request failed: {err}");
    api_error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Внутренняя ошибка сервера",
    )
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let database_url = env::var("DATABASE_URL")?;
    let db = PgPoolOptions::new()
        .max_connections(20)
        .connect(&database_url)
        .await?;

    sqlx::migrate!("./migrations").run(&db).await?;

    let worker_pool = db.clone();
    tokio::spawn(async move {
        // Give the API time to become ready before the first feed sweep.
        tokio::time::sleep(std::time::Duration::from_secs(10)).await;
        loop {
            feed_import::refresh_all_feeds(&worker_pool).await;
            marketplace_parser::refresh_schema_sources(&worker_pool).await;
            tokio::time::sleep(std::time::Duration::from_secs(30 * 60)).await;
        }
    });

    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .user_agent("PriceBY/0.1 (official exchange-rate lookup)")
        .build()?;
    let state = AppState {
        db,
        http,
        rate_cache: Arc::new(RwLock::new(None)),
    };
    let cors = cors_layer_from_env()?;
    let rate_limiter = RateLimiter::new();
    let app = Router::new()
        .route("/health", get(health))
        .route("/health/ready", get(readiness))
        .route("/api/v1/search", get(search))
        .route("/api/v1/search/offers", get(search_offers))
        .route("/api/v1/rates/usd", get(usd_rate))
        .route("/api/v1/sources", get(sources))
        .route("/api/v1/products/{id}/offers", get(product_offers))
        .with_state(state)
        .layer(middleware::from_fn_with_state(rate_limiter, rate_limit))
        .layer(cors)
        .layer(TraceLayer::new_for_http());

    let host = env::var("HOST").unwrap_or_else(|_| "0.0.0.0".into());
    let port: u16 = env::var("PORT").unwrap_or_else(|_| "8080".into()).parse()?;
    let addr: SocketAddr = format!("{host}:{port}").parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("PriceBY API listening on {addr}");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{normalize_search_query, parse_cors_origins};

    #[tokio::test]
    async fn rate_limiter_enforces_per_ip_window() {
        let limiter = super::RateLimiter::new();
        let ip = "192.0.2.10".parse().unwrap();
        for _ in 0..super::RateLimiter::MAX_REQUESTS {
            assert!(limiter.allow(ip).await);
        }
        assert!(!limiter.allow(ip).await);
    }

    #[tokio::test]
    async fn rate_limiter_tracks_clients_independently() {
        let limiter = super::RateLimiter::new();
        let first = "192.0.2.10".parse().unwrap();
        let second = "192.0.2.11".parse().unwrap();
        for _ in 0..super::RateLimiter::MAX_REQUESTS {
            assert!(limiter.allow(first).await);
        }
        assert!(limiter.allow(second).await);
    }

    #[test]
    fn search_splits_letters_and_digits_in_model_names() {
        assert_eq!(normalize_search_query("RTX3070"), "rtx 3070");
        assert_eq!(normalize_search_query("iPhone17Pro"), "iphone 17 pro");
    }

    #[test]
    fn search_keeps_cyrillic_product_names() {
        assert_eq!(normalize_search_query("Ноутбук 15Pro"), "ноутбук 15 pro");
    }
}
