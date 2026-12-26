# PriceBY

**PriceBY** is an early-stage price-comparison platform for online stores in Belarus. It combines a Rust/Axum API, PostgreSQL, and a Next.js frontend.

> **Status: Alpha / Work in Progress.** The repository is published for development and review. A complete production deployment and end-to-end verification have not yet been completed.

## Current capabilities

- Import product offers from authorized YML/XML merchant feeds.
- Parse Schema.org JSON-LD product pages (`Product`, `Offer`, and `AggregateOffer`).
- Restrict page fetching to HTTPS and the configured merchant domain; redirects are disabled.
- Normalize product names and match offers using GTIN or normalized names.
- Store prices and availability, record import runs, and retain previous prices when a source fails.
- Refresh configured sources in the background every 30 minutes.
- Search API: `GET /api/v1/search?q=...`.
- Product offers API: `GET /api/v1/products/{id}/offers`.
- Health endpoint: `GET /health`.

## Technology

- **Backend:** Rust, Axum, Tokio, SQLx
- **Database:** PostgreSQL
- **Frontend:** Next.js, React, TypeScript
- **Deployment:** Docker Compose

## Data sources and integration status

| Platform | Intended source | Current status |
|---|---|---|
| Wildberries.by | Seller API / partner feed | Candidate only; seller API access is limited to the seller account's permissions |
| Ozon.by | Seller API / partner feed | Candidate only; requires seller credentials and does not provide an unrestricted competitor catalogue |
| Onliner.by | B2B API | Candidate only; partner access/contract may be required |
| 21vek.by | Approved product pages / partner feed | Parser support exists; authorized URLs or a feed are still required |
| Deal.by | Approved product pages / YML | Parser support exists; an authorized source is still required |
| 7745.by | Approved product pages / partner feed | Parser support exists; an authorized source is still required |
| Shop.by | Approved product pages / YML | Parser support exists; an authorized source is still required |
| E-mall.by | Partner feed / API | Candidate only; an agreed format is required |

Candidate sources are disabled by default. Public accessibility does not imply permission for automated collection. Do not bypass authentication, CAPTCHAs, anti-bot controls, or rate limits. Use official APIs, partner feeds, or sources for which collection is permitted.

## Run locally with Docker Compose

1. Install Docker Engine and the Docker Compose plugin.
2. Copy the example environment file:

   ```bash
   cp .env.example .env
   ```

3. Edit `.env` and replace `POSTGRES_PASSWORD` with a long, unique random value. Never commit `.env`. Keep the password in the URI-safe hexadecimal format if you use it in `DATABASE_URL`.
4. Start the services:

   ```bash
   docker compose up --build -d
   ```

5. Check status and logs:

   ```bash
   docker compose ps
   docker compose logs -f
   ```

6. Open:
   - Web: <http://localhost:3000>
   - API health: <http://localhost:8080/health>

The API applies SQL migrations during startup. PostgreSQL is bound to localhost and is not exposed to the public network by default. `NEXT_PUBLIC_API_URL` is embedded into the frontend at build time; set it in `.env` before building when deploying to a remote host.

## Configure an authorized Schema.org source

1. Obtain partner permission or confirm that the intended access method is permitted.
2. Verify that product pages expose Schema.org `Product` data and `offers` in `script[type="application/ld+json"]`.
3. Add explicit product page URLs to the store's `adapter_config` and enable the source. Example:

   ```sql
   UPDATE stores
   SET adapter_config = jsonb_build_object(
         'mode', 'approved_public_product_pages',
         'product_urls', jsonb_build_array(
           'https://shop.example.by/product/sku-1',
           'https://shop.example.by/product/sku-2'
         )
       ),
       requires_partner_access = FALSE,
       is_active = TRUE
   WHERE domain = 'shop.example.by' AND source_kind = 'schema_product';
   ```

The parser processes at most 500 product pages per store per cycle, limits HTML responses to 5 MiB, uses a 25-second timeout, requires HTTPS, and checks the exact merchant domain. It does not crawl catalogues or guess product URLs; URLs must be supplied by the merchant or operator.

## Configure an authorized YML feed

```sql
INSERT INTO stores (name, domain, feed_url, source_kind, is_active)
VALUES ('Example Store', 'shop.example.by', 'https://shop.example.by/catalog.yml', 'yml', TRUE)
ON CONFLICT (domain) DO UPDATE
SET feed_url = EXCLUDED.feed_url, is_active = TRUE, updated_at = NOW();
```

The importer supports offer IDs, availability, product URLs, prices, currencies, names, vendors, models, barcodes, and GTINs.

## Development checks

Backend:

```bash
cd backend
cargo fmt --all -- --check
cargo check
```

Frontend:

```bash
cd frontend
npm install
npm run build
```

GitHub Actions runs Rust formatting/checks and a frontend production build on pushes and pull requests. These checks are not a substitute for end-to-end testing against PostgreSQL and authorized merchant sources.

## Roadmap

- Complete local and CI build verification.
- Add integration tests for database migrations, search, and offer imports.
- Implement authorized partner/API connectors where credentials and agreements are available.
- Improve product matching, duplicate handling, and price history.
- Prepare a hardened production deployment with HTTPS, restricted CORS, backups, and monitoring.

## License

No open-source license has been selected yet. Unless a license is added, standard copyright applies and reuse is not automatically permitted.
