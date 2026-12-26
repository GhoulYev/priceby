//! Parser for public product pages that expose Schema.org Product JSON-LD.
//! It deliberately does not bypass login, CAPTCHA, bot protection or paywalls.

use reqwest::Url;
use scraper::{Html, Selector};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ParsedMarketplaceOffer {
    pub external_id: String,
    pub title: String,
    pub brand: Option<String>,
    pub model: Option<String>,
    pub gtin: Option<String>,
    pub price: f64,
    pub currency: String,
    pub product_url: String,
    pub availability: String,
}

fn text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
        Value::Number(n) => Some(n.to_string()),
        Value::Object(o) => o.get("name").and_then(|v| text(Some(v))),
        _ => None,
    }
}

fn type_is_product(v: &Value) -> bool {
    let Some(t) = v.get("@type") else {
        return false;
    };
    match t {
        Value::String(s) => s == "Product" || s.ends_with(":Product"),
        Value::Array(a) => a.iter().any(|x| {
            x.as_str()
                .is_some_and(|s| s == "Product" || s.ends_with(":Product"))
        }),
        _ => false,
    }
}

fn collect_products(v: &Value, out: &mut Vec<Value>) {
    match v {
        Value::Array(items) => {
            for item in items {
                collect_products(item, out);
            }
        }
        Value::Object(map) => {
            if type_is_product(v) {
                out.push(v.clone());
            }
            for (key, value) in map {
                if key == "@graph" || key == "mainEntity" || key == "itemListElement" {
                    collect_products(value, out);
                }
            }
        }
        _ => {}
    }
}

fn availability(value: Option<&Value>) -> &'static str {
    let s = text(value).unwrap_or_default().to_lowercase();
    if s.contains("instock") || s.contains("limitedavailability") {
        "in_stock"
    } else if s.contains("outofstock") || s.contains("soldout") || s.contains("discontinued") {
        "out_of_stock"
    } else {
        "unknown"
    }
}

fn offer_objects(value: &Value) -> Vec<&Value> {
    match value {
        Value::Array(items) => items.iter().collect(),
        Value::Object(_) => vec![value],
        _ => vec![],
    }
}

/// Extract product offers from JSON-LD blocks on an allowed public product page.
pub fn parse_product_page(
    html: &str,
    page_url: &str,
) -> anyhow::Result<Vec<ParsedMarketplaceOffer>> {
    let base = Url::parse(page_url)?;
    if base.scheme() != "https" {
        anyhow::bail!("Product page URL must use HTTPS");
    }
    let document = Html::parse_document(html);
    let selector = Selector::parse(r#"script[type="application/ld+json"]"#)
        .map_err(|_| anyhow::anyhow!("Invalid JSON-LD selector"))?;
    let mut products = Vec::new();
    for node in document.select(&selector) {
        let raw = node.text().collect::<String>();
        if let Ok(value) = serde_json::from_str::<Value>(&raw) {
            collect_products(&value, &mut products);
        }
    }

    let mut result = Vec::new();
    for product in products {
        let Some(title) = text(product.get("name")) else {
            continue;
        };
        let brand = text(product.get("brand"));
        let model = text(product.get("model").or_else(|| product.get("mpn")));
        let gtin = ["gtin", "gtin13", "gtin14", "gtin12", "gtin8", "barcode"]
            .iter()
            .find_map(|k| text(product.get(*k)));
        let sku = text(product.get("sku")).or_else(|| text(product.get("productID")));
        let product_url = text(product.get("url"))
            .and_then(|u| base.join(&u).ok())
            .filter(|u| u.scheme() == "https" && u.host_str() == base.host_str())
            .unwrap_or_else(|| base.clone());

        let Some(offers) = product.get("offers") else {
            continue;
        };
        for (index, offer) in offer_objects(offers).into_iter().enumerate() {
            let price = text(offer.get("price").or_else(|| offer.get("lowPrice")))
                .and_then(|p| p.replace(',', ".").parse::<f64>().ok())
                .filter(|p| p.is_finite() && *p > 0.0);
            let Some(price) = price else { continue };
            let currency = text(offer.get("priceCurrency"))
                .unwrap_or_else(|| "BYN".into())
                .to_uppercase();
            if currency.len() != 3 || !currency.chars().all(|c| c.is_ascii_uppercase()) {
                continue;
            }
            let url = text(offer.get("url"))
                .and_then(|u| base.join(&u).ok())
                .filter(|u| u.scheme() == "https" && u.host_str() == base.host_str())
                .unwrap_or_else(|| product_url.clone());
            let offer_id = text(offer.get("sku"))
                .or_else(|| text(offer.get("@id")))
                .or_else(|| sku.clone())
                .unwrap_or_else(|| format!("{}-{index}", url));
            result.push(ParsedMarketplaceOffer {
                external_id: offer_id,
                title: title.clone(),
                brand: brand.clone(),
                model: model.clone(),
                gtin: gtin.clone(),
                price,
                currency,
                product_url: url.to_string(),
                availability: availability(offer.get("availability")).to_owned(),
            });
        }
    }
    Ok(result)
}

fn normalize_title(input: &str) -> String {
    input
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Fetch and import an explicitly configured list of product URLs for an approved source.
/// URLs are restricted to the store's own HTTPS host; redirects are disabled.
pub async fn import_configured_pages(
    pool: &PgPool,
    store_id: uuid::Uuid,
    domain: &str,
    page_urls: &[String],
) -> anyhow::Result<usize> {
    if page_urls.is_empty() {
        anyhow::bail!("No product_urls configured for this source");
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(25))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("PriceBY/0.1 (+price comparison; contact: admin@priceby.local)")
        .build()?;
    let mut imported = 0usize;
    for page in page_urls.iter().take(500) {
        let parsed = Url::parse(page)?;
        if parsed.scheme() != "https" || parsed.host_str() != Some(domain) {
            anyhow::bail!("Product URL is outside approved HTTPS host {domain}");
        }
        let response = client.get(page).send().await?.error_for_status()?;
        let html = response.text().await?;
        if html.len() > 5 * 1024 * 1024 {
            anyhow::bail!("Product page exceeds 5 MiB limit");
        }
        let offers = parse_product_page(&html, page)?;
        for item in offers {
            let normalized = normalize_title(&format!(
                "{} {} {}",
                item.brand.as_deref().unwrap_or(""),
                item.title,
                item.model.as_deref().unwrap_or("")
            ));
            if normalized.is_empty() {
                continue;
            }
            let mut tx = pool.begin().await?;
            let product_id: uuid::Uuid = if let Some(gtin) = item
                .gtin
                .as_deref()
                .filter(|v| v.chars().all(|c| c.is_ascii_digit()) && (8..=14).contains(&v.len()))
            {
                if let Some(id) = sqlx::query_scalar("SELECT id FROM products WHERE gtin = $1")
                    .bind(gtin)
                    .fetch_optional(&mut *tx)
                    .await?
                {
                    id
                } else {
                    sqlx::query_scalar(r#"INSERT INTO products (title, brand, model, normalized_title, gtin)
                        VALUES ($1,$2,$3,$4,$5) ON CONFLICT (normalized_title) DO UPDATE SET
                        brand=COALESCE(products.brand,EXCLUDED.brand), model=COALESCE(products.model,EXCLUDED.model),
                        gtin=COALESCE(products.gtin,EXCLUDED.gtin), updated_at=NOW() RETURNING id"#)
                        .bind(&item.title).bind(&item.brand).bind(&item.model).bind(&normalized).bind(gtin)
                        .fetch_one(&mut *tx).await?
                }
            } else {
                sqlx::query_scalar(r#"INSERT INTO products (title, brand, model, normalized_title)
                    VALUES ($1,$2,$3,$4) ON CONFLICT (normalized_title) DO UPDATE SET
                    brand=COALESCE(products.brand,EXCLUDED.brand), model=COALESCE(products.model,EXCLUDED.model),
                    updated_at=NOW() RETURNING id"#)
                    .bind(&item.title).bind(&item.brand).bind(&item.model).bind(&normalized)
                    .fetch_one(&mut *tx).await?
            };
            sqlx::query(r#"INSERT INTO offers
                (product_id,store_id,external_id,price,currency,product_url,availability,is_active,checked_at,updated_at)
                VALUES ($1,$2,$3,$4,$5,$6,$7,TRUE,NOW(),NOW())
                ON CONFLICT (store_id,external_id) DO UPDATE SET product_id=EXCLUDED.product_id,
                price=EXCLUDED.price,currency=EXCLUDED.currency,product_url=EXCLUDED.product_url,
                availability=EXCLUDED.availability,is_active=TRUE,checked_at=NOW(),updated_at=NOW()"#)
                .bind(product_id).bind(store_id).bind(&item.external_id).bind(item.price).bind(&item.currency)
                .bind(&item.product_url).bind(&item.availability).execute(&mut *tx).await?;
            tx.commit().await?;
            imported += 1;
        }
    }
    sqlx::query("UPDATE stores SET last_attempt_at=NOW(),last_success_at=NOW(),last_imported_count=$2,last_error=NULL,updated_at=NOW() WHERE id=$1")
        .bind(store_id).bind(imported as i64).execute(pool).await?;
    Ok(imported)
}

pub async fn refresh_schema_sources(pool: &PgPool) {
    let rows = sqlx::query_as::<_, (uuid::Uuid, String, Value)>(
        "SELECT id, domain, adapter_config FROM stores WHERE is_active=TRUE AND requires_partner_access=FALSE AND source_kind='schema_product'")
        .fetch_all(pool).await;
    match rows {
        Ok(sources) => {
            for (id, domain, config) in sources {
                let urls = config
                    .get("product_urls")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                if urls.is_empty() {
                    continue;
                }
                if let Err(err) = import_configured_pages(pool, id, &domain, &urls).await {
                    let message = format!("{err:#}");
                    let _ = sqlx::query(
                        "UPDATE stores SET last_attempt_at=NOW(),last_error=$2 WHERE id=$1",
                    )
                    .bind(id)
                    .bind(&message)
                    .execute(pool)
                    .await;
                    tracing::warn!("Schema.org import failed for {domain}: {message}");
                }
            }
        }
        Err(err) => tracing::error!("Could not load Schema.org sources: {err}"),
    }
}

#[cfg(test)]
mod tests {
    use super::parse_product_page;

    #[test]
    fn parses_schema_product_offer() {
        let html = r#"<html><script type="application/ld+json">
        {"@context":"https://schema.org","@type":"Product","name":"Phone X",
         "sku":"abc-1","brand":{"@type":"Brand","name":"Brand"},"gtin13":"1234567890123",
         "offers":{"@type":"Offer","price":"1299.90","priceCurrency":"BYN",
         "availability":"https://schema.org/InStock","url":"https://shop.by/p/1"}}
        </script></html>"#;
        let offers = parse_product_page(html, "https://shop.by/p/1").unwrap();
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0].title, "Phone X");
        assert_eq!(offers[0].price, 1299.90);
        assert_eq!(offers[0].availability, "in_stock");
        assert_eq!(offers[0].gtin.as_deref(), Some("1234567890123"));
    }

    #[test]
    fn rejects_http_product_page() {
        assert!(parse_product_page("", "http://shop.by/p/1").is_err());
    }
}
