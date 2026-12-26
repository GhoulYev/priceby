INSERT INTO stores (name, domain, source_kind, is_active, requires_partner_access, adapter_config, crawl_interval_seconds)
VALUES (
    'iCenter',
    'i-center.by',
    'schema_product',
    TRUE,
    FALSE,
    '{
      "mode": "public_product_sitemap",
      "product_urls": [
        "https://i-center.by/apple-iphone-14-128gb-zheltyj",
        "https://i-center.by/apple-iphone-14-128gb-fioletovyj",
        "https://i-center.by/apple-iphone-14-128gb-sinij",
        "https://i-center.by/apple-iphone-14-128gb-polunochnyj",
        "https://i-center.by/apple-iphone-14-128gb-zvezdnyj",
        "https://i-center.by/apple-iphone-14-128gb-product-red"
      ],
      "sitemap_urls": [
        "https://i-center.by/sitemap.xml"
      ],
      "path_prefixes": [
        "/apple-iphone-",
        "/apple-ipad-",
        "/apple-macbook-",
        "/apple-watch-",
        "/apple-airpods-",
        "/chehol-"
      ],
      "page_budget": 100,
      "permission_review": "public product pages and robots.txt checked; review site terms and stop if requested"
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
