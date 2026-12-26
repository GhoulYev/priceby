use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::get,
    Json, Router,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{postgres::PgPoolOptions, PgPool};
use std::{env, net::SocketAddr};
use tower_http::{cors::CorsLayer, trace::TraceLayer};
use uuid::Uuid;
mod feed_import;
mod marketplace_parser;

#[derive(Clone)]
struct AppState {
    db: PgPool,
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
    checked_at: DateTime<Utc>,
}

#[derive(Serialize)]
struct SearchResponse {
    query: String,
    total: i64,
    items: Vec<ProductResult>,
}

#[derive(Serialize)]
struct ErrorResponse {
    error: String,
}

async fn health() -> Json<Health> {
    Json(Health { status: "ok" })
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
               (
                   ts_rank(p.search_vector, websearch_to_tsquery('simple', $1))
                   + similarity(p.normalized_title, $2)
               )::float8 AS relevance
        FROM products p
        LEFT JOIN offers o ON o.product_id = p.id AND o.is_active = TRUE
        WHERE p.search_vector @@ websearch_to_tsquery('simple', $1)
           OR p.normalized_title % $2
           OR p.normalized_title ILIKE '%' || $2 || '%'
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
        })
        .collect();

    Ok(Json(SearchResponse {
        query: query.to_string(),
        total,
        items,
    }))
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
            DateTime<Utc>,
        ),
    >(
        r#"
        SELECT o.id, s.name, s.domain, o.price::float8, o.currency,
               o.product_url, o.availability, o.checked_at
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
                checked_at: r.7,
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

    let state = AppState { db };
    let app = Router::new()
        .route("/health", get(health))
        .route("/api/v1/search", get(search))
        .route("/api/v1/products/{id}/offers", get(product_offers))
        .with_state(state)
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http());

    let host = env::var("HOST").unwrap_or_else(|_| "0.0.0.0".into());
    let port: u16 = env::var("PORT").unwrap_or_else(|_| "8080".into()).parse()?;
    let addr: SocketAddr = format!("{host}:{port}").parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("PriceBY API listening on {addr}");
    axum::serve(listener, app).await?;
    Ok(())
}
