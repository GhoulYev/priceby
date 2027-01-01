use sqlx::PgConnection;
use uuid::Uuid;

pub fn valid_gtin(value: &str) -> bool {
    if !value.chars().all(|c| c.is_ascii_digit()) || !matches!(value.len(), 8 | 12 | 13 | 14) {
        return false;
    }
    let digits: Vec<u32> = value.bytes().map(|b| (b - b'0') as u32).collect();
    let check = *digits.last().unwrap_or(&u32::MAX);
    let sum: u32 = digits[..digits.len() - 1]
        .iter()
        .rev()
        .enumerate()
        .map(|(index, digit)| digit * if index % 2 == 0 { 3 } else { 1 })
        .sum();
    (10 - sum % 10) % 10 == check
}

/// Resolve identity conservatively: a barcode is only a match when variant attributes agree.
pub async fn resolve_product(
    conn: &mut PgConnection,
    title: &str,
    brand: Option<&str>,
    model: Option<&str>,
    normalized_title: &str,
    variant_key: &str,
    gtin: Option<&str>,
) -> anyhow::Result<Uuid> {
    let gtin = gtin.filter(|value| valid_gtin(value));
    let existing: Option<Uuid> = sqlx::query_scalar(
        r#"SELECT id FROM products
           WHERE normalized_title = $1
             AND variant_key = $2
             AND (gtin IS NULL OR $3::text IS NULL OR gtin = $3)
           ORDER BY created_at ASC
           LIMIT 1"#,
    )
    .bind(normalized_title)
    .bind(variant_key)
    .bind(gtin)
    .fetch_optional(&mut *conn)
    .await?;

    if let Some(id) = existing {
        sqlx::query(
            r#"UPDATE products SET
                 title = CASE WHEN length($2) > length(title) THEN $2 ELSE title END,
                 brand = COALESCE(brand, $3),
                 model = COALESCE(model, $4),
                 gtin = COALESCE(gtin, $5),
                 updated_at = NOW()
               WHERE id = $1"#,
        )
        .bind(id)
        .bind(title)
        .bind(brand)
        .bind(model)
        .bind(gtin)
        .execute(&mut *conn)
        .await?;
        return Ok(id);
    }

    let id = sqlx::query_scalar(
        r#"INSERT INTO products
             (title, brand, model, normalized_title, gtin, variant_key)
           VALUES ($1, $2, $3, $4, $5, $6)
           RETURNING id"#,
    )
    .bind(title)
    .bind(brand)
    .bind(model)
    .bind(normalized_title)
    .bind(gtin)
    .bind(variant_key)
    .fetch_one(&mut *conn)
    .await?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::valid_gtin;

    #[test]
    fn validates_gtin_check_digits() {
        assert!(valid_gtin("4006381333931"));
        assert!(valid_gtin("96385074"));
        assert!(!valid_gtin("4006381333932"));
        assert!(!valid_gtin("1234567890123"));
        assert!(!valid_gtin("12345"));
    }
}
