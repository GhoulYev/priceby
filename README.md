# PriceBY

**PriceBY** is an early-stage price-comparison platform for online stores in Belarus. It combines a Rust/Axum API, PostgreSQL, and a Next.js frontend.

> **Status: Alpha / Work in Progress.** The repository is published for development and review. A complete production deployment and end-to-end verification have not yet been completed.

## Current capabilities

- Search results are offer-first: a query returns matching active merchant offers directly, sorted by relevance or price, with direct merchant product links.
- USD equivalents are calculated from the official BYN/USD rate published by the National Bank of the Republic of Belarus. The API caches the rate for one hour and exposes its date and source.

- Import product offers from authorized YML/XML merchant feeds.
- Parse Schema.org JSON-LD product pages (`Product`, `Offer`, and `AggregateOffer`).
- Restrict page fetching to HTTPS and the configured merchant domain; redirects are disabled.
- Normalize product names and match offers using GTIN or normalized names.
- Store prices and availability, record import runs, and retain previous prices when a source fails.
- Refresh configured sources in the background every 30 minutes.
- Discover product pages from configured merchant sitemaps, obey each host's `robots.txt`, and throttle page requests.
- Parse Schema.org JSON-LD first, with a conservative visible-price fallback for stores that omit JSON-LD.
- External product image URLs extracted from Schema.org `Product.image` and exposed by the API; image files are loaded directly by the visitor's browser from the merchant/CDN and are not downloaded or stored by PriceBY.
- Source diagnostics API: `GET /api/v1/sources`.
- Product search API: `GET /api/v1/search?q=...`.
- Offer-first search API: `GET /api/v1/search/offers?q=...` returns each matching active store offer with product name, store, BYN price, availability, image URL and purchase link.
- Official USD exchange rate: `GET /api/v1/rates/usd` reads the National Bank of Belarus API and caches the result for one hour.
- Product offers API: `GET /api/v1/products/{id}/offers`.
- Health endpoint: `GET /health`.

## Project model

PriceBY is a free, independent, non-commercial search and comparison project. It does not sell goods, accept orders or payments, arrange delivery, charge merchants for placement, or earn commissions. Purchases take place on the merchant's own website. Displayed prices, availability and images are informational and should be verified with the seller.

Product image URLs are external references. The backend stores the URL only; it does not fetch or proxy image files. The browser requests images directly from merchant websites or their CDNs. Images are shown only when a source exposes an HTTPS image URL. A missing or unavailable image is replaced with a placeholder. External image availability, rights and terms remain the responsibility of the respective source/rightsholder; public accessibility alone does not grant a reuse licence.

The frontend includes draft information pages at `/about`, `/terms`, `/privacy` and `/copyright`. The legal pages contain operator/contact placeholders and are not a substitute for review against the operator's actual jurisdiction and hosting configuration. Fill every placeholder before public launch.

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
| 7745.by | Approved product pages / partner feed | Candidate only; product pages appear in its sitemap, but terms/permission need confirmation |
| Shop.by | Approved product pages / YML | Seller onboarding and commercial terms required |
| Cyber Market | Public product sitemap + product pages | Pilot connector enabled; 150 pages per 30-minute cycle, robots.txt enforced. Confirm terms with the merchant before commercial use. |
| iCenter | Public product sitemap + individual Apple product pages | Pilot connector enabled; direct iPhone 14 product URLs plus filtered sitemap import. robots.txt allows these product paths; terms still need confirmation. |
| E-mall.by | Partner feed / API | Candidate only; an agreed format is required |

Partner-only candidate sources are disabled by default. Cyber Market and iCenter are the first low-rate pilots because they publish product URLs in public sitemaps and their current robots.txt files do not disallow the product-page paths used by the connectors. This technical crawl check is not a legal license or a substitute for reviewing each merchant's current terms. Review the merchant's terms and applicable rights before enabling a source, even for this free project, and disable the source immediately if requested. The crawler reads only same-host HTTPS product URLs listed in the configured sitemap, checks robots.txt, waits at least 1.2 seconds between product requests, and stops on HTTP 401/403/429/451 and server errors. It does not use search endpoints, login, CAPTCHA, proxy rotation, anti-bot bypass, or internal APIs.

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
   - Source status: <http://localhost:8080/api/v1/sources>

The API applies SQL migrations during startup. PostgreSQL is bound to localhost and is not exposed to the public network by default. `NEXT_PUBLIC_API_URL` is embedded into the frontend at build time; set it in `.env` before building when deploying to a remote host.

Only the explicitly configured pilot connectors are active by default. At the time of this revision, these are Cyber Market and iCenter; candidate sources requiring partner access remain disabled. Therefore search coverage is limited to products actually imported from enabled sources and is not a complete catalogue of every Belarusian shop. Do not enable a merchant source without confirming that its feed/API or page access is permitted.

The first source sweep starts about 10 seconds after API startup. The Cyber Market pilot processes up to 150 product pages per cycle with a 1.2-second minimum delay, so initial catalogue population is gradual. Check `/api/v1/sources` and `docker compose logs -f api` to see import progress and errors.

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

The explicit-URL parser processes at most 500 product pages per store per cycle, limits HTML responses to 5 MiB, uses a 25-second timeout, requires HTTPS, checks the exact merchant domain, and obeys robots.txt. The sitemap importer processes at most 200 pages per cycle (150 for the Cyber Market pilot), rotates through sitemap URLs between cycles, limits HTML responses to 5 MiB, and uses the same host and robots checks. It does not guess product URLs.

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

GitHub Actions runs Rust formatting, compilation checks, unit tests, and a frontend production build on pushes and pull requests. These checks are not a substitute for end-to-end testing against PostgreSQL and authorized merchant sources.

## Roadmap

- Complete local and CI build verification.
- Add integration tests for database migrations, search, and offer imports.
- Implement authorized partner/API connectors where credentials and agreements are available.
- Improve product matching, duplicate handling, and price history.
- Prepare a hardened production deployment with HTTPS, restricted CORS, backups, and monitoring.

## License

The PriceBY source code is licensed under the MIT License; see [`LICENSE`](LICENSE). The license applies to the project's code and documentation authored for this repository. It does not grant rights to third-party merchant product data, trademarks, photographs, logos, or other external content.
