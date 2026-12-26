ALTER TABLE products ADD COLUMN gtin TEXT;
CREATE UNIQUE INDEX products_gtin_unique ON products(gtin) WHERE gtin IS NOT NULL AND gtin <> '';

ALTER TABLE offers ADD COLUMN last_seen_run UUID;
ALTER TABLE stores
    ADD COLUMN last_success_at TIMESTAMPTZ,
    ADD COLUMN last_attempt_at TIMESTAMPTZ,
    ADD COLUMN last_error TEXT,
    ADD COLUMN last_imported_count BIGINT NOT NULL DEFAULT 0;

CREATE INDEX offers_last_seen_run_idx ON offers(store_id, last_seen_run);
