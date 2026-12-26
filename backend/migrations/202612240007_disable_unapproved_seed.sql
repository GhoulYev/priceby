-- Do not crawl a third-party feed until PriceBY has explicit permission to use it.
UPDATE stores SET is_active = FALSE, updated_at = NOW()
WHERE domain = 'ipmatika.ru';
