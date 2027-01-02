-- Build a lightweight, searchable product taxonomy without requiring a separate
-- category service or expensive external classification calls.
ALTER TABLE products
    ADD COLUMN IF NOT EXISTS category TEXT NOT NULL DEFAULT 'other';

CREATE OR REPLACE FUNCTION priceby_classify_product(
    product_title TEXT,
    product_brand TEXT DEFAULT NULL,
    product_model TEXT DEFAULT NULL
) RETURNS TEXT
LANGUAGE SQL IMMUTABLE PARALLEL SAFE AS $$
    SELECT CASE
      -- Device-level categories take precedence over components mentioned in
      -- their specifications (e.g. a laptop with a GeForce GPU or DDR5 RAM).
      WHEN lower(concat_ws(' ', product_title, product_brand, product_model))
        ~ '(ноутбук|laptop|notebook|macbook)'
        THEN 'laptops'
      WHEN lower(concat_ws(' ', product_title, product_brand, product_model))
        ~ '(смартфон|телефон|iphone|xiaomi|redmi|samsung[[:space:]]+galaxy|pixel[[:space:]]+[0-9])'
        THEN 'smartphones'
      WHEN lower(concat_ws(' ', product_title, product_brand, product_model))
        ~ '(планшет|tablet|ipad|galaxy[[:space:]]+tab)'
        THEN 'tablets'
      WHEN lower(concat_ws(' ', product_title, product_brand, product_model))
        ~ '(монитор|monitor|display)'
        THEN 'monitors'
      WHEN lower(concat_ws(' ', product_title, product_brand, product_model))
        ~ '(материнск[а-я]*[[:space:]]+плат|motherboard|mainboard)'
        THEN 'motherboards'
      WHEN lower(concat_ws(' ', product_title, product_brand, product_model))
        ~ '(видеокарт|графическ[[:space:]]+карт|graphics?[[:space:]]+card|gpu|geforce|radeon[[:space:]]+(rx|pro)|intel[[:space:]]+arc)'
        THEN 'graphics_cards'
      WHEN lower(concat_ws(' ', product_title, product_brand, product_model))
        ~ '(оперативн[а-я]*[[:space:]]+памят|оперативк|(^|[^a-z])ram([^a-z]|$)|ddr[345]|sodimm|udimm|dimm)'
        THEN 'memory'
      WHEN lower(concat_ws(' ', product_title, product_brand, product_model))
        ~ '(процессор|(^|[^a-z])cpu([^a-z]|$)|ryzen|core[[:space:]]+i[3579]|core[[:space:]]+ultra|pentium|celeron)'
        THEN 'processors'
      WHEN lower(concat_ws(' ', product_title, product_brand, product_model))
        ~ '(материнск[а-я]*[[:space:]]+плат|motherboard|mainboard)'
        THEN 'motherboards'
      WHEN lower(concat_ws(' ', product_title, product_brand, product_model))
        ~ '(^|[^a-z])(ssd|hdd|nvme)([^a-z]|$)|жестк[а-я]*[[:space:]]+диск|накопител[а-я]*'
        THEN 'storage'
      WHEN lower(concat_ws(' ', product_title, product_brand, product_model))
        ~ '(блок[[:space:]]+питан|power[[:space:]]+supply|(^|[^a-z])psu([^a-z]|$))'
        THEN 'power_supplies'
      WHEN lower(concat_ws(' ', product_title, product_brand, product_model))
        ~ '(корпус[[:space:]]+(для[[:space:]]+)?пк|pc[[:space:]]+case|computer[[:space:]]+case)'
        THEN 'cases'
      WHEN lower(concat_ws(' ', product_title, product_brand, product_model))
        ~ '(кулер|систем[а-я]*[[:space:]]+охлажден|охлажден[а-я]*[[:space:]]+процессор|cpu[[:space:]]+cooler|water[[:space:]]+cooling)'
        THEN 'cooling'
      WHEN lower(concat_ws(' ', product_title, product_brand, product_model))
        ~ '(монитор|monitor|display)'
        THEN 'monitors'
      WHEN lower(concat_ws(' ', product_title, product_brand, product_model))
        ~ '(ноутбук|laptop|notebook|macbook)'
        THEN 'laptops'
      WHEN lower(concat_ws(' ', product_title, product_brand, product_model))
        ~ '(смартфон|телефон|iphone|xiaomi|redmi|samsung[[:space:]]+galaxy|pixel[[:space:]]+[0-9])'
        THEN 'smartphones'
      WHEN lower(concat_ws(' ', product_title, product_brand, product_model))
        ~ '(планшет|tablet|ipad|galaxy[[:space:]]+tab)'
        THEN 'tablets'
      WHEN lower(concat_ws(' ', product_title, product_brand, product_model))
        ~ '(клавиатур|мыш[а-я]*[[:space:]]+компьютер|computer[[:space:]]+mouse|keyboard|геймпад|gamepad)'
        THEN 'peripherals'
      WHEN lower(concat_ws(' ', product_title, product_brand, product_model))
        ~ '(наушник|гарнитур|headphone|earbud|колонк|акустик|speaker)'
        THEN 'audio'
      WHEN lower(concat_ws(' ', product_title, product_brand, product_model))
        ~ '(телевизор|телевиз|(^|[^a-z])tv([^a-z]|$))'
        THEN 'tv'
      WHEN lower(concat_ws(' ', product_title, product_brand, product_model))
        ~ '(роутер|маршрутизатор|router|wi[ -]?fi|сетев[а-я]*[[:space:]]+адаптер)'
        THEN 'networking'
      WHEN lower(concat_ws(' ', product_title, product_brand, product_model))
        ~ '(фотоаппарат|камера|camera|объектив|lens|видеокамер)'
        THEN 'photo_video'
      WHEN lower(concat_ws(' ', product_title, product_brand, product_model))
        ~ '(холодильник|стиральн[а-я]*[[:space:]]+машин|пылесос|микроволнов|кофемашин|посудомоечн)'
        THEN 'appliances'
      ELSE 'other'
    END
$$;

CREATE OR REPLACE FUNCTION priceby_category_from_query(search_query TEXT)
RETURNS TEXT
LANGUAGE SQL IMMUTABLE PARALLEL SAFE AS $$
    SELECT CASE
      WHEN lower(search_query) ~ '(видеокарт|gpu|graphics[[:space:]]+card|графическ[а-я]*[[:space:]]+карт)' THEN 'graphics_cards'
      WHEN lower(search_query) ~ '(оперативн|оперативка|оперативной памяти|ram)' THEN 'memory'
      WHEN lower(search_query) ~ '(процессор|cpu)' THEN 'processors'
      WHEN lower(search_query) ~ '(материнск|motherboard|mainboard)' THEN 'motherboards'
      WHEN lower(search_query) ~ '(накопител|жесткий диск|storage)' THEN 'storage'
      WHEN lower(search_query) ~ '(блок питания|power supply|psu)' THEN 'power_supplies'
      WHEN lower(search_query) ~ '(корпус пк|корпус компьютера|pc case)' THEN 'cases'
      WHEN lower(search_query) ~ '(кулер|охлаждение|cpu cooler)' THEN 'cooling'
      WHEN lower(search_query) ~ '(монитор|monitor)' THEN 'monitors'
      WHEN lower(search_query) ~ '(ноутбук|laptop|notebook)' THEN 'laptops'
      WHEN lower(search_query) ~ '(смартфон|телефон|smartphone|mobile phone)' THEN 'smartphones'
      WHEN lower(search_query) ~ '(планшет|tablet|ipad)' THEN 'tablets'
      WHEN lower(search_query) ~ '(клавиатур|мыш[а-я]*|keyboard|геймпад|gamepad)' THEN 'peripherals'
      WHEN lower(search_query) ~ '(наушник|гарнитур|headphone|earbud|колонк|акустик|speaker)' THEN 'audio'
      WHEN lower(search_query) ~ '(телевизор|телевиз|(^|[^a-z])tv([^a-z]|$))' THEN 'tv'
      WHEN lower(search_query) ~ '(роутер|маршрутизатор|router|wi[ -]?fi)' THEN 'networking'
      WHEN lower(search_query) ~ '(фотоаппарат|камера|camera|объектив)' THEN 'photo_video'
      WHEN lower(search_query) ~ '(холодильник|стиральн|пылесос|микроволнов|кофемашин|посудомоечн)' THEN 'appliances'
      ELSE NULL
    END
$$;

CREATE OR REPLACE FUNCTION priceby_set_product_category()
RETURNS TRIGGER
LANGUAGE plpgsql AS $$
BEGIN
    NEW.category := priceby_classify_product(NEW.title, NEW.brand, NEW.model);
    RETURN NEW;
END
$$;

DROP TRIGGER IF EXISTS products_set_category ON products;
CREATE TRIGGER products_set_category
BEFORE INSERT OR UPDATE OF title, brand, model ON products
FOR EACH ROW EXECUTE FUNCTION priceby_set_product_category();

UPDATE products
SET category = priceby_classify_product(title, brand, model);

CREATE INDEX IF NOT EXISTS products_category_idx ON products(category);

-- Crawl every enabled public catalogue shard, not just a tiny first sample.
-- The parser enforces a hard maximum of 200 pages per source and keeps its
-- existing same-host HTTPS, robots.txt and per-page delay safeguards.
UPDATE stores
SET adapter_config = jsonb_set(adapter_config, '{page_budget}', '200'::jsonb, TRUE),
    updated_at = NOW()
WHERE is_active = TRUE
  AND requires_partner_access = FALSE
  AND source_kind = 'schema_product'
  AND adapter_config ? 'sitemap_urls';


-- 5element.by publishes a public sitemap index. Product pages are still imported
-- only when robots.txt permits them and Schema.org exposes a supported offer.
INSERT INTO stores (
    name, domain, source_kind, is_active, requires_partner_access,
    crawl_interval_seconds, adapter_config
)
VALUES (
    '5 элемент', '5element.by', 'schema_product', TRUE, FALSE, 1800,
    '{"mode":"public_product_sitemap","sitemap_urls":["https://5element.by/sitemap/sitemap_index.xml"],"page_budget":200}'::jsonb
)
ON CONFLICT (domain) DO UPDATE SET
    name = EXCLUDED.name,
    source_kind = EXCLUDED.source_kind,
    is_active = TRUE,
    requires_partner_access = FALSE,
    crawl_interval_seconds = EXCLUDED.crawl_interval_seconds,
    adapter_config = EXCLUDED.adapter_config,
    updated_at = NOW();


-- TECNO.BY publishes two large public product sitemap shards. Its robots.txt
-- allows ordinary product-card paths; search and checkout paths remain excluded.
INSERT INTO stores (
    name, domain, source_kind, is_active, requires_partner_access,
    crawl_interval_seconds, adapter_config
)
VALUES (
    'TECNO.BY', 'www.tecno.by', 'schema_product', TRUE, FALSE, 1800,
    '{"mode":"public_product_sitemap","sitemap_urls":["https://www.tecno.by/sitemap.xml"],"page_budget":200,"path_prefixes":["/videocard","/dram","/cpu","/motherboard","/storage","/chassis","/powersupply","/periphery"]}'::jsonb
)
ON CONFLICT (domain) DO UPDATE SET
    name = EXCLUDED.name,
    source_kind = EXCLUDED.source_kind,
    is_active = TRUE,
    requires_partner_access = FALSE,
    crawl_interval_seconds = EXCLUDED.crawl_interval_seconds,
    adapter_config = EXCLUDED.adapter_config,
    updated_at = NOW();
