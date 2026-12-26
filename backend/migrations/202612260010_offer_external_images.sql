-- Product images are references to merchant/CDN-hosted assets. PriceBY never downloads or stores image files.
ALTER TABLE offers ADD COLUMN image_url TEXT;
