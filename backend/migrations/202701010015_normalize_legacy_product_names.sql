-- Align legacy normalized product identities with the importer tokenizer.
UPDATE products
SET normalized_title = trim(
    regexp_replace(
        regexp_replace(lower(normalized_title), '([[:alpha:]])([[:digit:]])', E'\\1 \\2', 'g'),
        '([[:digit:]])([[:alpha:]])', E'\\1 \\2', 'g'
    )
);

UPDATE products
SET variant_key = normalized_title
WHERE variant_key = '' OR variant_key = lower(trim(normalized_title));
