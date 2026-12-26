-- Source registry: credentials and partner access are configured out-of-band.
ALTER TABLE stores
    ADD COLUMN source_kind TEXT NOT NULL DEFAULT 'yml',
    ADD COLUMN adapter_config JSONB NOT NULL DEFAULT '{}'::jsonb,
    ADD COLUMN requires_partner_access BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN crawl_interval_seconds INTEGER NOT NULL DEFAULT 1800
        CHECK (crawl_interval_seconds BETWEEN 300 AND 86400);

-- Candidate sources are registered but intentionally disabled until PriceBY has
-- documented permission, an approved feed, or partner credentials.
INSERT INTO stores (name, domain, source_kind, is_active, requires_partner_access, adapter_config)
VALUES
 ('Onliner.by', 'onliner.by', 'onliner_b2b', FALSE, TRUE, '{"scope":"partner_store_offers","mode":"official_api"}'),
 ('Wildberries Беларусь', 'wildberries.by', 'wildberries_seller', FALSE, TRUE, '{"scope":"seller_catalog_only","mode":"official_api"}'),
 ('Ozon Беларусь', 'ozon.by', 'ozon_seller', FALSE, TRUE, '{"scope":"seller_catalog_only","mode":"official_api"}'),
 ('21vek.by', '21vek.by', 'schema_product', FALSE, TRUE, '{"mode":"approved_public_product_pages"}'),
 ('Deal.by', 'deal.by', 'schema_product', FALSE, TRUE, '{"mode":"approved_public_product_pages"}'),
 ('7745.by', '7745.by', 'schema_product', FALSE, TRUE, '{"mode":"approved_public_product_pages"}'),
 ('Shop.by', 'shop.by', 'schema_product', FALSE, TRUE, '{"mode":"approved_public_product_pages"}'),
 ('E-mall.by', 'e-mall.by', 'schema_product', FALSE, TRUE, '{"mode":"approved_public_product_pages"}')
ON CONFLICT (domain) DO UPDATE SET
    source_kind = EXCLUDED.source_kind,
    adapter_config = EXCLUDED.adapter_config,
    requires_partner_access = EXCLUDED.requires_partner_access,
    is_active = FALSE,
    updated_at = NOW();
