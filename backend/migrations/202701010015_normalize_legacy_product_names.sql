-- Align legacy normalized product identities with the importer tokenizer.
UPDATE products
SET normalized_title = trim(
        regexp_replace(
            regexp_replace(lower(normalized_title), '([[:alpha:]])([[:digit:]])', E'\\1 \\2', 'g'),
            '([[:digit:]])([[:alpha:]])', E'\\1 \\2', 'g'
        )
    ),
    variant_key = trim(
        regexp_replace(
            regexp_replace(lower(variant_key), '([[:alpha:]])([[:digit:]])', E'\\1 \\2', 'g'),
            '([[:digit:]])([[:alpha:]])', E'\\1 \\2', 'g'
        )
    );
