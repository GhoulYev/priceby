//! Parser for public product pages that expose Schema.org Product JSON-LD.
//! It deliberately does not bypass login, CAPTCHA, bot protection or paywalls.

use crate::product_identity::resolve_product;
use flate2::read::GzDecoder;
use futures_util::StreamExt;
use reqwest::Url;
use scraper::{Html, Selector};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;
use std::{collections::HashSet, io::Read, time::Duration};
use tokio::time::sleep;

// 21vek currently publishes roughly 1,600 child sitemap documents.
// Keep a hard ceiling, but leave enough headroom for catalogue growth.
const MAX_SITEMAP_DOCUMENTS: usize = 2_048;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ParsedMarketplaceOffer {
    pub external_id: String,
    pub title: String,
    pub brand: Option<String>,
    pub model: Option<String>,
    pub variant_key: String,
    pub gtin: Option<String>,
    pub price: f64,
    pub currency: String,
    pub product_url: String,
    pub availability: String,
    pub image_url: Option<String>,
}

fn text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
        Value::Number(n) => Some(n.to_string()),
        Value::Object(o) => o.get("name").and_then(|v| text(Some(v))),
        _ => None,
    }
}

fn external_image_url(value: Option<&Value>, base: &Url) -> Option<String> {
    let candidate = match value? {
        Value::String(value) => Some(value.as_str()),
        Value::Object(object) => object
            .get("url")
            .or_else(|| object.get("@id"))
            .and_then(Value::as_str),
        Value::Array(values) => {
            return values
                .iter()
                .find_map(|value| external_image_url(Some(value), base));
        }
        _ => None,
    }?;
    let url = base.join(candidate).ok()?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    Some(url.to_string())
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
        let variant_key = product_variant_key(&product, &title, brand.as_deref(), model.as_deref());
        let image_url = external_image_url(product.get("image"), &base);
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
                variant_key: variant_key.clone(),
                gtin: gtin.clone(),
                price,
                currency,
                product_url: url.to_string(),
                availability: availability(offer.get("availability")).to_owned(),
                image_url: image_url.clone(),
            });
        }
    }
    if result.is_empty() {
        let first_text = |selector: &str| -> Option<String> {
            Selector::parse(selector).ok().and_then(|selector| {
                document.select(&selector).next().and_then(|node| {
                    node.value()
                        .attr("content")
                        .map(str::trim)
                        .filter(|value| !value.is_empty())
                        .map(str::to_owned)
                })
            })
        };
        let title = document
            .select(&Selector::parse("h1").expect("valid selector"))
            .next()
            .map(|node| node.text().collect::<String>().trim().to_owned())
            .filter(|value| !value.is_empty())
            .or_else(|| first_text("meta[property='og:title'], meta[name='twitter:title']"));
        if let Some(title) = title {
            let mut page_text = document.root_element().text().collect::<Vec<_>>().join(" ");
            let meta_selector =
                Selector::parse("meta[name='description'], meta[property='og:description']")
                    .expect("valid meta selector");
            for meta in document.select(&meta_selector) {
                if let Some(content) = meta.value().attr("content") {
                    page_text.push(' ');
                    page_text.push_str(content);
                }
            }

            let meta_price = first_text(
                "meta[itemprop='price'], meta[property='product:price:amount'], meta[name='price']",
            );
            let meta_currency = first_text(
                "meta[itemprop='priceCurrency'], meta[property='product:price:currency'], meta[name='currency']",
            ).unwrap_or_default().to_uppercase();
            let price_re = regex::Regex::new(
                r"(?i)([0-9][0-9\s]*(?:[,.][0-9]{2})?)\s*(?:р\.?|руб\.?|byn|br|бел\.?\s*руб\.?|Ҕ)",
            )?;
            let visible_price = price_re
                .captures(&page_text)
                .and_then(|capture| capture.get(1))
                .map(|value| value.as_str().to_owned());
            let (raw_price, currency) = if let Some(value) = meta_price {
                if meta_currency == "BYN" {
                    (Some(value), "BYN")
                } else {
                    (visible_price, "BYN")
                }
            } else {
                (visible_price, "BYN")
            };
            if let Some(raw_price) = raw_price {
                let normalized = raw_price
                    .replace(' ', "")
                    .replace('\u{00a0}', "")
                    .replace(',', ".");
                if let Ok(price) = normalized.parse::<f64>() {
                    if price.is_finite() && price > 0.0 {
                        let stock_meta = first_text(
                            "meta[itemprop='availability'], meta[property='product:availability']",
                        )
                        .unwrap_or_default()
                        .to_lowercase();
                        let lower = page_text.to_lowercase();
                        let stock = if stock_meta.contains("outofstock")
                            || lower.contains("нет в наличии")
                            || lower.contains("нет в продаже")
                            || lower.contains("out of stock")
                        {
                            "out_of_stock"
                        } else if stock_meta.contains("instock")
                            || lower.contains("в наличии")
                            || lower.contains("есть в наличии")
                        {
                            "in_stock"
                        } else {
                            "unknown"
                        };
                        let product_url = document
                            .select(
                                &Selector::parse("link[rel='canonical']").expect("valid selector"),
                            )
                            .next()
                            .and_then(|node| node.value().attr("href"))
                            .and_then(|value| base.join(value).ok())
                            .filter(|url| {
                                url.scheme() == "https" && url.host_str() == base.host_str()
                            })
                            .unwrap_or_else(|| base.clone());
                        let external_id = product_url
                            .path_segments()
                            .and_then(|mut parts| parts.next_back())
                            .filter(|value| !value.is_empty())
                            .unwrap_or("product")
                            .to_owned();
                        result.push(ParsedMarketplaceOffer {
                            external_id,
                            variant_key: normalize_title(&title),
                            title,
                            brand: None,
                            model: None,
                            gtin: None,
                            price,
                            currency: currency.to_owned(),
                            product_url: product_url.to_string(),
                            availability: stock.to_owned(),
                            image_url: first_text(
                                "meta[property='og:image'], meta[name='twitter:image']",
                            )
                            .and_then(|value| {
                                external_image_url(Some(&Value::String(value)), &base)
                            }),
                        });
                    }
                }
            }
        }
    }

    Ok(result)
}

fn product_variant_key(
    product: &Value,
    title: &str,
    brand: Option<&str>,
    model: Option<&str>,
) -> String {
    let mut parts = Vec::new();
    if let Some(value) = brand {
        parts.push(value.to_owned());
    }
    parts.push(title.to_owned());
    if let Some(value) = model {
        parts.push(value.to_owned());
    }
    for key in ["color", "size"] {
        if let Some(value) = text(product.get(key)) {
            parts.push(value);
        }
    }
    if let Some(properties) = product.get("additionalProperty") {
        let values: Vec<&Value> = match properties {
            Value::Array(items) => items.iter().collect(),
            Value::Object(_) => vec![properties],
            _ => Vec::new(),
        };
        for property in values {
            let name = text(property.get("name").or_else(|| property.get("propertyID")))
                .unwrap_or_default();
            let normalized_name = name.to_lowercase();
            if [
                "color", "colour", "storage", "memory", "capacity", "size", "edition", "variant",
            ]
            .iter()
            .any(|needle| normalized_name.contains(needle))
            {
                if let Some(value) = text(property.get("value")) {
                    parts.push(format!("{name} {value}"));
                }
            }
        }
    }
    normalize_title(&parts.join(" "))
}

fn normalize_title(input: &str) -> String {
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

async fn read_limited_body(response: reqwest::Response, limit: usize) -> anyhow::Result<Vec<u8>> {
    if response
        .content_length()
        .is_some_and(|length| length > limit as u64)
    {
        anyhow::bail!("HTTP response exceeds {limit} byte limit");
    }

    let mut stream = response.bytes_stream();
    let mut body = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        if body.len().saturating_add(chunk.len()) > limit {
            anyhow::bail!("HTTP response exceeds {limit} byte limit");
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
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
        .user_agent("PriceBY/0.2 (+https://github.com/GhoulYev/priceby)")
        .build()?;
    let robots_rules = load_robots_rules(&client, domain).await?;
    let mut imported = 0usize;
    for page in page_urls.iter().take(500) {
        let parsed = Url::parse(page)?;
        if parsed.scheme() != "https" || parsed.host_str() != Some(domain) {
            anyhow::bail!("Product URL is outside approved HTTPS host {domain}");
        }
        if !robots_path_allowed(&robots_rules, &parsed) {
            tracing::warn!("robots.txt disallows product URL {page}; skipping");
            continue;
        }
        let response = client.get(page).send().await?.error_for_status()?;
        let html = String::from_utf8(read_limited_body(response, 5 * 1024 * 1024).await?)?;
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
            let product_id = resolve_product(
                &mut *tx,
                &item.title,
                item.brand.as_deref(),
                item.model.as_deref(),
                &normalized,
                &item.variant_key,
                item.gtin.as_deref(),
            )
            .await?;
            sqlx::query(r#"INSERT INTO offers
                (product_id,store_id,external_id,price,currency,product_url,availability,image_url,is_active,checked_at,updated_at)
                VALUES ($1,$2,$3,$4,$5,$6,$7,$8,TRUE,NOW(),NOW())
                ON CONFLICT (store_id,external_id) DO UPDATE SET product_id=EXCLUDED.product_id,
                price=EXCLUDED.price,currency=EXCLUDED.currency,product_url=EXCLUDED.product_url,
                availability=EXCLUDED.availability,image_url=COALESCE(EXCLUDED.image_url,offers.image_url),
                is_active=TRUE,checked_at=NOW(),updated_at=NOW()"#)
                .bind(product_id).bind(store_id).bind(&item.external_id).bind(item.price).bind(&item.currency)
                .bind(&item.product_url).bind(&item.availability).bind(&item.image_url).execute(&mut *tx).await?;
            tx.commit().await?;
            imported += 1;
        }
        sleep(Duration::from_millis(1200)).await;
    }
    Ok(imported)
}

fn robots_pattern_matches(pattern: &str, path: &str) -> bool {
    if pattern.is_empty() {
        return false;
    }
    let anchored = pattern.ends_with('$');
    let pattern = pattern.strip_suffix('$').unwrap_or(pattern);
    let mut remaining = path;
    for (index, part) in pattern.split('*').enumerate() {
        if part.is_empty() {
            continue;
        }
        if index == 0 && !pattern.starts_with('*') {
            if !remaining.starts_with(part) {
                return false;
            }
            remaining = &remaining[part.len()..];
        } else if let Some(position) = remaining.find(part) {
            remaining = &remaining[position + part.len()..];
        } else {
            return false;
        }
    }
    !anchored || remaining.is_empty()
}

async fn load_robots_rules(
    client: &reqwest::Client,
    domain: &str,
) -> anyhow::Result<Vec<(bool, String)>> {
    let robots_url = format!("https://{domain}/robots.txt");
    let response = client.get(&robots_url).send().await?.error_for_status()?;
    let body = String::from_utf8(read_limited_body(response, 1024 * 1024).await?)?;

    let mut in_matching_group = false;
    let mut group_has_rules = false;
    let mut rules = Vec::new();
    for raw_line in body.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim();
        if key == "user-agent" {
            if group_has_rules {
                in_matching_group = false;
                group_has_rules = false;
            }
            if value == "*" || value.eq_ignore_ascii_case("PriceBY") {
                in_matching_group = true;
            }
        } else if in_matching_group && (key == "allow" || key == "disallow") {
            group_has_rules = true;
            if !value.is_empty() {
                let normalized = value.replace("\\*", "*").replace("\\_", "_");
                rules.push((key == "allow", normalized));
            }
        }
    }
    Ok(rules)
}

fn robots_path_allowed(rules: &[(bool, String)], page: &Url) -> bool {
    let path = format!(
        "{}{}",
        page.path(),
        page.query()
            .map(|query| format!("?{query}"))
            .unwrap_or_default()
    );
    let mut matched: Option<(usize, bool)> = None;
    for (allow, pattern) in rules {
        if robots_pattern_matches(pattern, &path) {
            let specificity = pattern.chars().filter(|c| *c != '*').count();
            if matched.is_none_or(|(best, best_allow)| {
                specificity > best || (specificity == best && *allow && !best_allow)
            }) {
                matched = Some((specificity, *allow));
            }
        }
    }
    matched.map(|(_, allow)| allow).unwrap_or(true)
}

async fn import_offer(
    pool: &PgPool,
    store_id: uuid::Uuid,
    item: &ParsedMarketplaceOffer,
) -> anyhow::Result<()> {
    let normalized = normalize_title(&format!(
        "{} {} {}",
        item.brand.as_deref().unwrap_or(""),
        item.title,
        item.model.as_deref().unwrap_or("")
    ));
    if normalized.is_empty() {
        return Ok(());
    }

    let mut tx = pool.begin().await?;
    let product_id = resolve_product(
        &mut *tx,
        &item.title,
        item.brand.as_deref(),
        item.model.as_deref(),
        &normalized,
        &item.variant_key,
        item.gtin.as_deref(),
    )
    .await?;
    sqlx::query(
        r#"INSERT INTO offers
           (product_id,store_id,external_id,price,currency,product_url,availability,image_url,is_active,checked_at,updated_at)
           VALUES ($1,$2,$3,$4,$5,$6,$7,$8,TRUE,NOW(),NOW())
           ON CONFLICT (store_id,external_id) DO UPDATE SET
           product_id=EXCLUDED.product_id,
           price=EXCLUDED.price,
           currency=EXCLUDED.currency,
           product_url=EXCLUDED.product_url,
           availability=EXCLUDED.availability,
           image_url=COALESCE(EXCLUDED.image_url,offers.image_url),
           is_active=TRUE,
           checked_at=NOW(),
           updated_at=NOW()"#,
    )
    .bind(product_id)
    .bind(store_id)
    .bind(&item.external_id)
    .bind(item.price)
    .bind(&item.currency)
    .bind(&item.product_url)
    .bind(&item.availability)
    .bind(&item.image_url)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(())
}

async fn import_sitemap_pages(
    pool: &PgPool,
    store_id: uuid::Uuid,
    domain: &str,
    sitemap_urls: &[String],
    page_budget: usize,
    path_prefixes: &[String],
) -> anyhow::Result<usize> {
    if sitemap_urls.is_empty() {
        anyhow::bail!("No sitemap_urls configured");
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("PriceBY/0.2 (+https://github.com/GhoulYev/priceby)")
        .build()?;

    let robots_rules = load_robots_rules(&client, domain).await?;
    // Sitemap indexes contain links to child sitemaps, not product pages.
    // Walk a bounded number of same-host HTTPS sitemap documents before importing URLs.
    let mut pages = Vec::new();
    let mut pending_sitemaps = sitemap_urls.to_vec();
    let mut processed_sitemaps = HashSet::new();
    while let Some(sitemap) = pending_sitemaps.pop() {
        if processed_sitemaps.contains(&sitemap) {
            continue;
        }
        if processed_sitemaps.len() >= MAX_SITEMAP_DOCUMENTS {
            anyhow::bail!(
                "Sitemap index exceeded the {MAX_SITEMAP_DOCUMENTS}-document safety limit"
            );
        }
        let parsed = Url::parse(&sitemap)?;
        if parsed.scheme() != "https" || parsed.host_str() != Some(domain) {
            anyhow::bail!("Sitemap URL is outside approved HTTPS host {domain}");
        }
        if !robots_path_allowed(&robots_rules, &parsed) {
            anyhow::bail!("robots.txt disallows sitemap URL {sitemap}");
        }
        let response = client.get(&sitemap).send().await?.error_for_status()?;
        const SITEMAP_LIMIT: usize = 50 * 1024 * 1024;
        let compressed = read_limited_body(response, SITEMAP_LIMIT).await?;
        let body_bytes = if compressed.starts_with(&[0x1f, 0x8b]) {
            let decoder = GzDecoder::new(compressed.as_slice());
            let mut decoded = Vec::new();
            decoder
                .take((SITEMAP_LIMIT + 1) as u64)
                .read_to_end(&mut decoded)?;
            if decoded.len() > SITEMAP_LIMIT {
                anyhow::bail!("Sitemap exceeds 50 MiB decompressed limit");
            }
            decoded
        } else {
            compressed.to_vec()
        };
        let body = String::from_utf8(body_bytes)?;

        let mut reader = quick_xml::Reader::from_str(&body);
        reader.config_mut().trim_text(true);
        let mut inside_loc = false;
        let mut is_sitemap_index = false;
        let mut locations = Vec::new();
        loop {
            match reader.read_event() {
                Ok(quick_xml::events::Event::Start(event))
                    if event.name().as_ref() == b"sitemapindex" =>
                {
                    is_sitemap_index = true;
                }
                Ok(quick_xml::events::Event::Start(event)) if event.name().as_ref() == b"loc" => {
                    inside_loc = true;
                }
                Ok(quick_xml::events::Event::Text(event)) if inside_loc => {
                    locations.push(event.unescape()?.to_string());
                }
                Ok(quick_xml::events::Event::End(event)) if event.name().as_ref() == b"loc" => {
                    inside_loc = false;
                }
                Ok(quick_xml::events::Event::Eof) => break,
                Ok(_) => {}
                Err(error) => return Err(error.into()),
            }
        }

        processed_sitemaps.insert(sitemap);
        for raw in locations {
            let Ok(candidate) = Url::parse(&raw) else {
                continue;
            };
            if candidate.scheme() != "https"
                || candidate.host_str() != Some(domain)
                || !robots_path_allowed(&robots_rules, &candidate)
            {
                continue;
            }
            if is_sitemap_index {
                pending_sitemaps.push(candidate.to_string());
            } else {
                let path_allowed = path_prefixes.is_empty()
                    || path_prefixes
                        .iter()
                        .any(|prefix| candidate.path().starts_with(prefix));
                if path_allowed {
                    pages.push(candidate.to_string());
                }
            }
        }
    }

    let mut seen = HashSet::new();
    pages.retain(|page| seen.insert(page.clone()));
    if pages.is_empty() {
        anyhow::bail!("No robots-allowed product URLs found in configured sitemaps");
    }

    let offset: i64 = sqlx::query_scalar("SELECT sitemap_offset FROM stores WHERE id=$1")
        .bind(store_id)
        .fetch_one(pool)
        .await?;
    let start = (offset.max(0) as usize) % pages.len();
    let take = page_budget.clamp(1, 200).min(pages.len());
    let selected = (0..take)
        .map(|index| pages[(start + index) % pages.len()].clone())
        .collect::<Vec<_>>();

    let mut imported = 0usize;
    for page in &selected {
        let parsed = Url::parse(page)?;
        if !robots_path_allowed(&robots_rules, &parsed) {
            continue;
        }
        let response_result = client.get(page).send().await;
        sleep(Duration::from_millis(1200)).await;
        let response = match response_result {
            Ok(response)
                if matches!(response.status().as_u16(), 401 | 403 | 429 | 451)
                    || response.status().is_server_error() =>
            {
                anyhow::bail!(
                    "Source throttled or unavailable while fetching {page}: HTTP {}",
                    response.status()
                );
            }
            Ok(response) if response.status().is_success() => response,
            Ok(response) => {
                tracing::warn!("Skipping {page}: HTTP {}", response.status());
                continue;
            }
            Err(error) => {
                tracing::warn!("Skipping {page}: {error}");
                continue;
            }
        };
        let html = match read_limited_body(response, 5 * 1024 * 1024).await {
            Ok(bytes) => String::from_utf8(bytes)?,
            Err(error) => {
                tracing::warn!("Skipping oversized or unreadable product page {page}: {error}");
                continue;
            }
        };
        for item in parse_product_page(&html, page)? {
            import_offer(pool, store_id, &item).await?;
            imported += 1;
        }
    }

    let next_offset = ((start + take) % pages.len()) as i64;
    sqlx::query(
        "UPDATE stores SET sitemap_offset=$2, last_attempt_at=NOW(), last_success_at=CASE WHEN $3 > 0 THEN NOW() ELSE last_success_at END, last_imported_count=$3, last_error=CASE WHEN $3 > 0 THEN NULL ELSE 'No supported Product/Offer records found' END, updated_at=NOW() WHERE id=$1",
    )
    .bind(store_id)
    .bind(next_offset)
    .bind(imported as i64)
    .execute(pool)
    .await?;
    if imported == 0 {
        tracing::warn!(
            "Sitemap source {domain} processed {take} pages but found no supported Product/Offer records"
        );
    }
    Ok(imported)
}

pub async fn refresh_schema_sources(pool: &PgPool) {
    let rows = sqlx::query_as::<_, (uuid::Uuid, String, Value)>(
        "SELECT id, domain, adapter_config FROM stores WHERE is_active=TRUE AND requires_partner_access=FALSE AND source_kind='schema_product'",
    )
    .fetch_all(pool)
    .await;

    match rows {
        Ok(sources) => {
            for (id, domain, config) in sources {
                let read_urls = |key: &str| {
                    config
                        .get(key)
                        .and_then(Value::as_array)
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(Value::as_str)
                                .map(str::to_owned)
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default()
                };
                let urls = read_urls("product_urls");
                let sitemap_urls = read_urls("sitemap_urls");
                let path_prefixes = read_urls("path_prefixes");
                if urls.is_empty() && sitemap_urls.is_empty() {
                    continue;
                }

                let result: anyhow::Result<usize> = async {
                    let mut imported = 0usize;
                    if !urls.is_empty() {
                        imported += import_configured_pages(pool, id, &domain, &urls).await?;
                    }
                    if !sitemap_urls.is_empty() {
                        let page_budget = config
                            .get("page_budget")
                            .and_then(Value::as_u64)
                            .unwrap_or(50) as usize;
                        imported += import_sitemap_pages(
                            pool,
                            id,
                            &domain,
                            &sitemap_urls,
                            page_budget,
                            &path_prefixes,
                        )
                        .await?;
                    }
                    Ok(imported)
                }
                .await;

                match result {
                    Ok(count) if count > 0 => {
                        let _ = sqlx::query(
                            "UPDATE stores SET last_attempt_at=NOW(),last_success_at=NOW(),last_imported_count=$2,last_error=NULL,updated_at=NOW() WHERE id=$1",
                        )
                        .bind(id)
                        .bind(count as i64)
                        .execute(pool)
                        .await;
                        tracing::info!("Imported {count} offers from {domain}");
                    }
                    Ok(_) => {
                        let message =
                            "No supported Product/Offer records found in the allowed pages"
                                .to_owned();
                        let _ = sqlx::query(
                            "UPDATE stores SET last_attempt_at=NOW(),last_imported_count=0,last_error=$2,updated_at=NOW() WHERE id=$1",
                        )
                        .bind(id)
                        .bind(&message)
                        .execute(pool)
                        .await;
                        tracing::warn!("No supported product offers found for {domain}");
                    }
                    Err(error) => {
                        let message = format!("{error:#}");
                        let _ = sqlx::query(
                            "UPDATE stores SET last_attempt_at=NOW(),last_error=$2,updated_at=NOW() WHERE id=$1",
                        )
                        .bind(id)
                        .bind(&message)
                        .execute(pool)
                        .await;
                        tracing::warn!("Schema.org import failed for {domain}: {message}");
                    }
                }
            }
        }
        Err(error) => tracing::error!("Could not load Schema.org sources: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        parse_product_page, product_variant_key, robots_path_allowed, robots_pattern_matches,
    };
    use reqwest::Url;
    use serde_json::Value;

    #[test]
    fn normalizes_letters_and_digits_consistently() {
        assert_eq!(
            super::normalize_title("iPhone17Pro 256GB"),
            "iphone 17 pro 256 gb"
        );
    }

    #[test]
    fn parses_schema_product_offer() {
        let html = r#"<html><script type="application/ld+json">
        {"@context":"https://schema.org","@type":"Product","name":"Phone X",
         "sku":"abc-1","brand":{"@type":"Brand","name":"Brand"},"gtin13":"1234567890123",
         "image":"/images/phone-x.jpg",
         "offers":{"@type":"Offer","price":"1299.90","priceCurrency":"BYN",
         "availability":"https://schema.org/InStock","url":"https://shop.by/p/1"}}
        </script></html>"#;
        let offers = parse_product_page(html, "https://shop.by/p/1").unwrap();
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0].title, "Phone X");
        assert_eq!(offers[0].price, 1299.90);
        assert_eq!(offers[0].availability, "in_stock");
        assert_eq!(offers[0].gtin.as_deref(), Some("1234567890123"));
        assert_eq!(
            offers[0].image_url.as_deref(),
            Some("https://shop.by/images/phone-x.jpg")
        );
    }

    #[test]
    fn parses_visible_product_price_without_json_ld() {
        let html = r#"<html><body><h1>Apple iPhone 14 128GB</h1><p>4 184,60 р.руб.</p><p>В наличии</p></body></html>"#;
        let offers =
            parse_product_page(html, "https://www.cybermarket.by/mobile/apple/iphone14128y")
                .unwrap();
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0].title, "Apple iPhone 14 128GB");
        assert_eq!(offers[0].price, 4184.60);
        assert_eq!(offers[0].currency, "BYN");
        assert_eq!(offers[0].availability, "in_stock");
    }

    #[test]
    fn parses_visible_price_with_belarusian_currency_sign() {
        let html = r#"<html><body><h1>Шкаф Black Red White Индиана JSZF 2d2s</h1><p>477,87 Ҕ</p></body></html>"#;
        let offers =
            parse_product_page(html, "https://www.21vek.by/cupboards/product.html").unwrap();
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0].price, 477.87);
        assert_eq!(offers[0].currency, "BYN");
    }

    #[test]
    fn parses_price_from_seo_description() {
        let html = r#"<html><head><meta name="description" content="Купить Apple iPhone 14 по цене 1730 BYN"/></head><body><h1>Apple iPhone 14 128GB (желтый)</h1></body></html>"#;
        let offers =
            parse_product_page(html, "https://i-center.by/apple-iphone-14-128gb-zheltyj").unwrap();
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0].title, "Apple iPhone 14 128GB (желтый)");
        assert_eq!(offers[0].price, 1730.0);
    }

    #[test]
    fn parses_price_and_stock_from_product_meta_tags() {
        let html = r#"<html><head>
          <meta property="og:title" content="Phone Z 256GB Black">
          <meta property="product:price:amount" content="2499.90">
          <meta property="product:price:currency" content="BYN">
          <meta property="product:availability" content="https://schema.org/InStock">
        </head><body></body></html>"#;
        let offers = parse_product_page(html, "https://rtk.by/catalog/phone-z").unwrap();
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0].title, "Phone Z 256GB Black");
        assert_eq!(offers[0].price, 2499.90);
        assert_eq!(offers[0].currency, "BYN");
        assert_eq!(offers[0].availability, "in_stock");
    }

    #[test]
    fn product_variant_key_includes_color_and_storage_attributes() {
        let black: Value = serde_json::from_str(
            r#"{
            "@type":"Product","name":"Phone Z","model":"Z",
            "additionalProperty":[{"@type":"PropertyValue","name":"Color","value":"Black"},
                                  {"@type":"PropertyValue","name":"Storage","value":"256 GB"}]
        }"#,
        )
        .unwrap();
        let silver: Value = serde_json::from_str(
            r#"{
            "@type":"Product","name":"Phone Z","model":"Z",
            "additionalProperty":[{"@type":"PropertyValue","name":"Color","value":"Silver"},
                                  {"@type":"PropertyValue","name":"Storage","value":"256 GB"}]
        }"#,
        )
        .unwrap();
        assert_ne!(
            product_variant_key(&black, "Phone Z", Some("Brand"), Some("Z")),
            product_variant_key(&silver, "Phone Z", Some("Brand"), Some("Z"))
        );
    }

    #[test]
    fn robots_globs_match_product_paths() {
        assert!(robots_pattern_matches("/search", "/search?q=phone"));
        assert!(!robots_pattern_matches("/search", "/product/phone"));
        assert!(robots_pattern_matches("/admin/*", "/admin/login"));
        assert!(robots_pattern_matches("/exact$", "/exact"));
        assert!(!robots_pattern_matches("/exact$", "/exact/extra"));

        let rules = vec![
            (false, "/search".to_owned()),
            (true, "/search/allowed".to_owned()),
        ];
        assert!(!robots_path_allowed(
            &rules,
            &Url::parse("https://example.com/search?q=x").unwrap()
        ));
        assert!(robots_path_allowed(
            &rules,
            &Url::parse("https://example.com/search/allowed").unwrap()
        ));
    }

    #[test]
    fn rejects_http_product_page() {
        assert!(parse_product_page("", "http://shop.by/p/1").is_err());
    }
}
