use chrono::Utc;
use quick_xml::{events::Event, Reader};
use sqlx::PgPool;
use std::time::Duration;

#[derive(Debug, Clone)]
struct FeedOffer {
    external_id: String,
    name: String,
    vendor: Option<String>,
    model: Option<String>,
    gtin: Option<String>,
    url: String,
    image_url: Option<String>,
    price: f64,
    currency: String,
    available: Option<bool>,
}

fn normalize(input: &str) -> String {
    let mut normalized = String::new();
    let mut previous_is_alpha = false;
    for character in input.to_lowercase().chars() {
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

fn text_of(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let start = xml.find(&open)?;
    let after_open = xml[start..].find('>')? + start + 1;
    let close = format!("</{tag}>");
    let end = xml[after_open..].find(&close)? + after_open;
    Some(xml[after_open..end].trim().to_string())
}

fn attr_of(xml: &str, attr: &str) -> Option<String> {
    let needle = format!(r#"{attr}=""#);
    let start = xml.find(&needle)? + needle.len();
    let end = xml[start..].find('"')? + start;
    Some(xml[start..end].to_string())
}

fn parse_yml(xml: &str) -> anyhow::Result<Vec<FeedOffer>> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut offers = Vec::new();
    let mut current = String::new();
    let mut inside_offer = false;

    loop {
        match reader.read_event_into(&mut buf)? {
            Event::Start(e) if e.name().as_ref() == b"offer" => {
                inside_offer = true;
                current.clear();
                current.push_str("<offer");
                for attr in e.attributes().flatten() {
                    let key = String::from_utf8_lossy(attr.key.as_ref());
                    let value = attr.unescape_value()?.to_string();
                    current.push_str(&format!(r#" {key}="{value}""#));
                }
                current.push('>');
            }
            Event::End(e) if e.name().as_ref() == b"offer" => {
                current.push_str("</offer>");
                inside_offer = false;
                let id = attr_of(&current, "id").unwrap_or_default();
                let name = text_of(&current, "name").unwrap_or_default();
                let url = text_of(&current, "url").unwrap_or_default();
                let price = text_of(&current, "price")
                    .and_then(|v| v.replace(',', ".").parse::<f64>().ok());
                if !id.is_empty() && !name.is_empty() && !url.is_empty() {
                    if let Some(price) = price.filter(|p| p.is_finite() && *p >= 0.0) {
                        offers.push(FeedOffer {
                            external_id: id,
                            name,
                            vendor: text_of(&current, "vendor"),
                            model: text_of(&current, "model"),
                            gtin: text_of(&current, "barcode")
                                .or_else(|| text_of(&current, "gtin")),
                            url,
                            image_url: text_of(&current, "picture"),
                            price,
                            currency: text_of(&current, "currencyId")
                                .unwrap_or_else(|| "BYN".into()),
                            available: attr_of(&current, "available")
                                .map(|v| v == "true" || v == "1"),
                        });
                    }
                }
                current.clear();
            }
            Event::Text(e) if inside_offer => {
                let decoded = e.unescape()?;
                current.push_str(&decoded);
            }
            Event::CData(e) if inside_offer => {
                current.push_str(&String::from_utf8_lossy(e.as_ref()));
            }
            Event::Start(e) if inside_offer => {
                current.push('<');
                current.push_str(&String::from_utf8_lossy(e.name().as_ref()));
                current.push('>');
            }
            Event::End(e) if inside_offer => {
                current.push_str("</");
                current.push_str(&String::from_utf8_lossy(e.name().as_ref()));
                current.push('>');
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    Ok(offers)
}

pub async fn import_store_feed(
    pool: &PgPool,
    store_id: uuid::Uuid,
    feed_url: &str,
) -> anyhow::Result<usize> {
    let parsed_feed_url = reqwest::Url::parse(feed_url)?;
    if parsed_feed_url.scheme() != "https" {
        anyhow::bail!("Only HTTPS feed URLs are accepted");
    }

    let run_id = uuid::Uuid::new_v4();
    sqlx::query("UPDATE stores SET last_attempt_at = NOW(), last_error = NULL WHERE id = $1")
        .bind(store_id)
        .execute(pool)
        .await?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(45))
        .user_agent("PriceBY/0.1 (+price comparison aggregator)")
        .build()?;
    let response = client.get(feed_url).send().await?.error_for_status()?;
    let body = response.text().await?;
    if body.len() > 50 * 1024 * 1024 {
        anyhow::bail!("Feed exceeds 50 MiB limit");
    }
    let offers = parse_yml(&body)?;
    if offers.is_empty() {
        anyhow::bail!("Feed contains no valid offers; refusing to deactivate existing offers");
    }
    let mut tx = pool.begin().await?;
    let mut imported = 0usize;

    for item in offers {
        let image_url = item.image_url.as_deref().and_then(|value| {
            let url = parsed_feed_url.join(value).ok()?;
            if url.scheme() != "https"
                || url.host_str().is_none()
                || !url.username().is_empty()
                || url.password().is_some()
            {
                return None;
            }
            Some(url.to_string())
        });
        let product_url = parsed_feed_url.join(&item.url).ok().filter(|url| {
            url.scheme() == "https"
                && url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
        });
        let Some(product_url) = product_url else {
            continue;
        };
        let title = item.name.trim();
        let brand = item.vendor.as_deref().filter(|v| !v.trim().is_empty());
        let model = item.model.as_deref().filter(|v| !v.trim().is_empty());
        let normalized = normalize(&format!(
            "{} {} {}",
            brand.unwrap_or(""),
            title,
            model.unwrap_or("")
        ));
        if normalized.is_empty() || item.currency.len() != 3 {
            continue;
        }

        let gtin = item.gtin.as_deref().map(|v| v.trim()).filter(|v| {
            !v.is_empty() && v.chars().all(|c| c.is_ascii_digit()) && (8..=14).contains(&v.len())
        });

        // Strong identity first: GTIN/barcode. If absent or unknown, use exact normalized title.
        let existing_by_gtin: Option<uuid::Uuid> = if let Some(code) = gtin {
            sqlx::query_scalar("SELECT id FROM products WHERE gtin = $1")
                .bind(code)
                .fetch_optional(&mut *tx)
                .await?
        } else {
            None
        };

        let product_id: uuid::Uuid = if let Some(id) = existing_by_gtin {
            sqlx::query(
                r#"UPDATE products SET
                    title = CASE WHEN length($2) > length(title) THEN $2 ELSE title END,
                    brand = COALESCE(brand, $3),
                    model = COALESCE(model, $4),
                    updated_at = NOW()
                   WHERE id = $1"#,
            )
            .bind(id)
            .bind(title)
            .bind(brand)
            .bind(model)
            .execute(&mut *tx)
            .await?;
            id
        } else {
            let id: uuid::Uuid = sqlx::query_scalar(
                r#"
                INSERT INTO products (title, brand, model, normalized_title, gtin)
                VALUES ($1, $2, $3, $4, $5)
                ON CONFLICT (normalized_title) DO UPDATE SET
                    title = CASE WHEN length(EXCLUDED.title) > length(products.title)
                                 THEN EXCLUDED.title ELSE products.title END,
                    brand = COALESCE(products.brand, EXCLUDED.brand),
                    model = COALESCE(products.model, EXCLUDED.model),
                    gtin = COALESCE(products.gtin, EXCLUDED.gtin),
                    updated_at = NOW()
                RETURNING id
                "#,
            )
            .bind(title)
            .bind(brand)
            .bind(model)
            .bind(&normalized)
            .bind(gtin)
            .fetch_one(&mut *tx)
            .await?;
            id
        };

        let availability = match item.available {
            Some(true) => "in_stock",
            Some(false) => "out_of_stock",
            None => "unknown",
        };
        sqlx::query(
            r#"
            INSERT INTO offers
                (product_id, store_id, external_id, price, currency, product_url, availability, image_url, is_active, checked_at, updated_at, last_seen_run)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, TRUE, $9, $9, $10)
            ON CONFLICT (store_id, external_id) DO UPDATE SET
                product_id = EXCLUDED.product_id,
                price = EXCLUDED.price,
                currency = EXCLUDED.currency,
                product_url = EXCLUDED.product_url,
                availability = EXCLUDED.availability,
                image_url = COALESCE(EXCLUDED.image_url, offers.image_url),
                is_active = TRUE,
                checked_at = EXCLUDED.checked_at,
                updated_at = EXCLUDED.updated_at,
                last_seen_run = EXCLUDED.last_seen_run
            "#
        )
        .bind(product_id)
        .bind(store_id)
        .bind(&item.external_id)
        .bind(item.price)
        .bind(item.currency.to_uppercase())
        .bind(product_url.as_str())
        .bind(availability)
        .bind(image_url)
        .bind(Utc::now())
        .bind(run_id)
        .execute(&mut *tx)
        .await?;
        imported += 1;
    }

    // A complete successful feed is a snapshot: deactivate offers not present in this run.
    sqlx::query(
        "UPDATE offers SET is_active = FALSE, updated_at = NOW() WHERE store_id = $1 AND last_seen_run IS DISTINCT FROM $2"
    )
    .bind(store_id).bind(run_id).execute(&mut *tx).await?;

    sqlx::query(
        "UPDATE stores SET last_success_at = NOW(), last_imported_count = $2, last_error = NULL, updated_at = NOW() WHERE id = $1"
    )
    .bind(store_id).bind(imported as i64).execute(&mut *tx).await?;

    tx.commit().await?;
    Ok(imported)
}

pub async fn refresh_all_feeds(pool: &PgPool) {
    let stores = sqlx::query_as::<_, (uuid::Uuid, String, String)>(
        "SELECT id, name, feed_url FROM stores WHERE is_active = TRUE AND feed_url IS NOT NULL",
    )
    .fetch_all(pool)
    .await;

    match stores {
        Ok(stores) => {
            for (id, name, url) in stores {
                match import_store_feed(pool, id, &url).await {
                    Ok(count) => tracing::info!("Imported {count} offers from {name}"),
                    Err(err) => {
                        let message = format!("{err:#}");
                        let _ = sqlx::query("UPDATE stores SET last_attempt_at = NOW(), last_error = $2 WHERE id = $1")
                            .bind(id).bind(&message).execute(pool).await;
                        tracing::warn!("Feed import failed for {name}: {message}");
                    }
                }
            }
        }
        Err(err) => tracing::error!("Could not load store feeds: {err}"),
    }
}

#[cfg(test)]
mod tests {
    use super::{normalize, parse_yml};

    #[test]
    fn splits_letters_and_digits_for_searchable_model_names() {
        assert_eq!(normalize("GeForce RTX3070 Ti"), "geforce rtx 3070 ti");
        assert_eq!(normalize("iPhone17Pro"), "iphone 17 pro");
    }

    #[test]
    fn parses_basic_yml_offer() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
        <yml_catalog date="2026-12-24">
          <shop><offers>
            <offer id="sku-1" available="true">
              <url>https://shop.by/item/1</url>
              <picture>https://cdn.shop.by/images/sku-1.jpg</picture>
              <price>123.45</price>
              <currencyId>BYN</currencyId>
              <name>Телефон &amp; аксессуары</name>
              <vendor>Brand</vendor>
              <model>Model X</model>
            </offer>
          </offers></shop>
        </yml_catalog>"#;
        let offers = parse_yml(xml).expect("valid YML");
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0].external_id, "sku-1");
        assert_eq!(offers[0].name, "Телефон & аксессуары");
        assert_eq!(offers[0].price, 123.45);
        assert_eq!(
            offers[0].image_url.as_deref(),
            Some("https://cdn.shop.by/images/sku-1.jpg")
        );
        assert_eq!(offers[0].available, Some(true));
    }

    #[test]
    fn missing_availability_is_unknown() {
        let xml = r#"<yml_catalog><shop><offers>
          <offer id="x"><url>https://shop.by/x</url><price>10</price>
          <currencyId>BYN</currencyId><name>Товар</name></offer>
        </offers></shop></yml_catalog>"#;
        let offers = parse_yml(xml).expect("valid YML");
        assert_eq!(offers[0].available, None);
    }
}
