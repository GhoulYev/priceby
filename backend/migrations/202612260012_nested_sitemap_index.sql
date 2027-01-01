-- 21vek publishes a sitemap index. The importer now follows bounded, same-host
-- child sitemap references and then imports product URLs from the child URL sets.
UPDATE stores
SET adapter_config = jsonb_build_object(
        'mode', 'public_product_sitemap',
        'sitemap_urls', jsonb_build_array(
            'https://www.21vek.by/sitemap-index.xml'
        ),
        'page_budget', 25
    ),
    is_active = TRUE,
    requires_partner_access = FALSE,
    updated_at = NOW()
WHERE domain = 'www.21vek.by';
