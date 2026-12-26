-- Product identity is based on normalized title for the first importer iteration.
-- A later matching engine will replace this simple key with brand/model/GTIN matching.
CREATE UNIQUE INDEX products_normalized_title_unique ON products(normalized_title);
