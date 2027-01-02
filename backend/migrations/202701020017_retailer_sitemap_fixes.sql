-- Restrict e2.by sitemap imports to actual product detail pages.
-- Its public sitemap also lists category, article and landing pages before product URLs.
UPDATE stores
SET adapter_config = jsonb_set(
        COALESCE(adapter_config, '{}'::jsonb),
        '{path_prefixes}',
        '["/product/"]'::jsonb,
        TRUE
    ),
    updated_at = NOW()
WHERE domain = 'e2.by'
  AND adapter_config ? 'sitemap_urls';
