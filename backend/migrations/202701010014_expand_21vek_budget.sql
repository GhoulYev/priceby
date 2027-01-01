-- Expand 21vek coverage while keeping the per-page delay and bounded crawl rules.
UPDATE stores
SET adapter_config = jsonb_set(adapter_config, '{page_budget}', '50'::jsonb, TRUE),
    updated_at = NOW()
WHERE domain = 'www.21vek.by'
  AND source_kind = 'schema_product'
  AND is_active = TRUE
  AND requires_partner_access = FALSE;
