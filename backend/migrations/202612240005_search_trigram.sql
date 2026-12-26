CREATE EXTENSION IF NOT EXISTS pg_trgm;
CREATE INDEX products_normalized_trgm_idx
    ON products USING GIN (normalized_title gin_trgm_ops);
