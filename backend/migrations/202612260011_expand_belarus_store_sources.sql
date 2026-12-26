-- Enable public, sitemap-backed catalogue imports for additional Belarusian retailers.
-- The crawler remains low-rate, same-host HTTPS only, and checks robots.txt on every cycle.

-- 21vek publishes a large product-card sitemap index. Start with several card shards;
-- the importer rotates through the configured URLs and a bounded page budget.
UPDATE stores
SET domain = 'www.21vek.by',
    source_kind = 'schema_product',
    is_active = TRUE,
    requires_partner_access = FALSE,
    crawl_interval_seconds = 1800,
    adapter_config = jsonb_build_object(
        'mode', 'public_product_sitemap',
        'sitemap_urls', jsonb_build_array(
            'https://www.21vek.by/sitemap-cards.xml',
            'https://www.21vek.by/sitemap-cards-1.xml',
            'https://www.21vek.by/sitemap-cards-2.xml',
            'https://www.21vek.by/sitemap-cards-3.xml',
            'https://www.21vek.by/sitemap-cards-4.xml'
        ),
        'page_budget', 25
    ),
    updated_at = NOW()
WHERE domain = '21vek.by';

-- 7745 exposes a product sitemap index with three product shards.
UPDATE stores
SET is_active = TRUE,
    requires_partner_access = FALSE,
    source_kind = 'schema_product',
    crawl_interval_seconds = 1800,
    adapter_config = jsonb_build_object(
        'mode', 'public_product_sitemap',
        'sitemap_urls', jsonb_build_array(
            'https://7745.by/sitemaps/products_0.xml',
            'https://7745.by/sitemaps/products_1.xml',
            'https://7745.by/sitemaps/products_2.xml'
        ),
        'page_budget', 25
    ),
    updated_at = NOW()
WHERE domain = '7745.by';

-- 224.by publishes a sitemap index pointing to its product sitemap.
INSERT INTO stores (name, domain, source_kind, is_active, requires_partner_access, crawl_interval_seconds, adapter_config)
VALUES ('224.by', '224.by', 'schema_product', TRUE, FALSE, 1800,
        '{"mode":"public_product_sitemap","sitemap_urls":["https://224.by/sitemap-224-1.xml"],"page_budget":25}'::jsonb)
ON CONFLICT (domain) DO UPDATE SET
    name = EXCLUDED.name,
    source_kind = EXCLUDED.source_kind,
    is_active = TRUE,
    requires_partner_access = FALSE,
    crawl_interval_seconds = EXCLUDED.crawl_interval_seconds,
    adapter_config = EXCLUDED.adapter_config,
    updated_at = NOW();

-- TUF.by exposes a dedicated product sitemap.
INSERT INTO stores (name, domain, source_kind, is_active, requires_partner_access, crawl_interval_seconds, adapter_config)
VALUES ('TUF.by', 'tuf.by', 'schema_product', TRUE, FALSE, 1800,
        '{"mode":"public_product_sitemap","sitemap_urls":["https://tuf.by/sitemap-products-1.xml"],"page_budget":25}'::jsonb)
ON CONFLICT (domain) DO UPDATE SET
    name = EXCLUDED.name,
    source_kind = EXCLUDED.source_kind,
    is_active = TRUE,
    requires_partner_access = FALSE,
    crawl_interval_seconds = EXCLUDED.crawl_interval_seconds,
    adapter_config = EXCLUDED.adapter_config,
    updated_at = NOW();

-- RTK.by uses www as its canonical host and publishes product catalogue sitemaps.
INSERT INTO stores (name, domain, source_kind, is_active, requires_partner_access, crawl_interval_seconds, adapter_config)
VALUES ('RTK.by', 'www.rtk.by', 'schema_product', TRUE, FALSE, 1800,
        '{"mode":"public_product_sitemap","sitemap_urls":["https://www.rtk.by/sitemap-iblock-3.xml","https://www.rtk.by/sitemap-iblock-3.part1.xml"],"page_budget":25}'::jsonb)
ON CONFLICT (domain) DO UPDATE SET
    name = EXCLUDED.name,
    source_kind = EXCLUDED.source_kind,
    is_active = TRUE,
    requires_partner_access = FALSE,
    crawl_interval_seconds = EXCLUDED.crawl_interval_seconds,
    adapter_config = EXCLUDED.adapter_config,
    updated_at = NOW();
