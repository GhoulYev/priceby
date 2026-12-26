ALTER TABLE stores
    ADD COLUMN sitemap_offset BIGINT NOT NULL DEFAULT 0 CHECK (sitemap_offset >= 0);

-- First real catalog connector: Cyber Market's published product sitemap.
-- The importer only visits product URLs listed by the merchant, obeys robots.txt,
-- limits itself to 150 pages per 30-minute cycle, and stops on HTTP 429/5xx.
INSERT INTO stores (name, domain, source_kind, is_active, requires_partner_access, adapter_config, crawl_interval_seconds)
VALUES (
    'Cyber Market',
    'www.cybermarket.by',
    'schema_product',
    TRUE,
    FALSE,
    '{
      "mode": "public_product_sitemap",
      "sitemap_urls": [
        "https://www.cybermarket.by/sitemap/products/0/locations.xml",
        "https://www.cybermarket.by/sitemap/products/1/locations.xml"
      ],
      "page_budget": 150,
      "permission_review": "public product URLs and robots.txt checked; review site terms and stop if requested"
    }'::jsonb,
    1800
)
ON CONFLICT (domain) DO UPDATE SET
    source_kind = EXCLUDED.source_kind,
    adapter_config = EXCLUDED.adapter_config,
    requires_partner_access = FALSE,
    is_active = TRUE,
    crawl_interval_seconds = EXCLUDED.crawl_interval_seconds,
    updated_at = NOW();
