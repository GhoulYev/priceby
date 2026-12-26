INSERT INTO stores (name, domain, feed_url, is_active)
VALUES (
    'IPmatika — каталог Беларусь',
    'ipmatika.ru',
    'https://www.ipmatika.ru/bitrix/catalog_export/price_xml_by_new.php',
    TRUE
)
ON CONFLICT (domain) DO UPDATE SET
    feed_url = EXCLUDED.feed_url,
    is_active = TRUE,
    updated_at = NOW();
