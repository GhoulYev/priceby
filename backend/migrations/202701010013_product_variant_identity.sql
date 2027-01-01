ALTER TABLE products
    ADD COLUMN variant_key TEXT NOT NULL DEFAULT '';

-- Older imports treated a GTIN as a globally unique product identity. In practice,
-- bad feeds can reuse a barcode across variants, so retain it as a strong signal,
-- not as a hard uniqueness constraint.
DROP INDEX IF EXISTS products_gtin_unique;

UPDATE products
SET variant_key = normalized_title
WHERE variant_key = '';

CREATE INDEX products_gtin_variant_idx
    ON products (gtin, variant_key)
    WHERE gtin IS NOT NULL AND gtin <> '';

CREATE INDEX products_variant_identity_idx
    ON products (normalized_title, variant_key);
