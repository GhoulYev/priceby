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
| 21vek.by | Public product-card sitemap index + nested sitemap shards | Enabled; follows the published sitemap index with bounded same-host traversal; 200 pages/cycle |
| Deal.by | Approved product pages / YML | Candidate only; its currently published sitemap exposes landing pages rather than product-card URLs; an approved feed or product source is required |
| 7745.by | Public product sitemap + Schema.org pages | Enabled; three product sitemap shards configured |
| Shop.by | Approved product pages / YML | Candidate only; sitemap accessibility, robots.txt permissions and product-page data must be verified before activation |
| e2.by | Public catalogue sitemap + Schema.org pages | Enabled; sitemap contains product detail URLs and is crawled incrementally |
| TUF.by | Dedicated product sitemap + Schema.org pages | Enabled; published product sitemap configured |
| RTK.by | Bitrix product sitemaps + Schema.org pages | Enabled; product sitemap shards configured; last runtime test found no supported Product/Offer records in the sampled pages |
| 5element.by | Public gzip sitemap index + Schema.org product pages | Enabled; nested compressed sitemap shards are decoded with a 50 MiB decompressed-size limit; robots.txt enforced |
| TECNO.BY | Public product sitemap index + Schema.org product pages | Enabled; two large product shards discovered through its sitemap index; GPU, RAM, CPU, motherboard, storage, PSU, case and peripheral paths prioritized; robots.txt enforced |
| Cyber Market | Public product sitemap + product pages | Pilot connector enabled; 150 pages per 30-minute cycle, robots.txt enforced. |
| iCenter | Public product sitemap + individual Apple product pages | Pilot connector enabled; direct iPhone 14 product URLs plus filtered sitemap import. robots.txt allows these product paths; terms still need confirmation. |
| E-mall.by | Partner feed / API | Candidate only; an agreed format is required |

PriceBY enables sitemap-based imports for Cyber Market, iCenter, 21vek.by, 7745.by, e2.by, TUF.by, RTK.by, 5element.by and TECNO.BY. The 21vek connector follows its published sitemap index and bounded child sitemaps. All sitemap connectors enforce same-host HTTPS, robots.txt rules, a 1.2-second minimum delay between product-page requests, and stop on HTTP 401/403/429/451 and server errors. Catalogue coverage is incremental: the worker processes a bounded number of pages per cycle, and only pages exposing supported Product/Offer data become searchable offers. The per-source sitemap budget is up to 200 pages per cycle; each page request remains separated by a 1.2-second delay. The worker rotates through sitemap URLs across cycles. Gzip sitemap documents are decompressed with a 50 MiB output limit. A source being enabled does not guarantee every product page contains machine-readable prices or images. Onliner, Wildberries, Ozon and E-mall remain partner/API integrations; Deal.by and Shop.by remain candidates until their product URLs, robots.txt rules and permitted data access are verified. The crawler does not use login, CAPTCHA, proxy rotation, anti-bot bypass, or private APIs.

## Run locally with Docker Compose

1. Install Docker Engine and the Docker Compose plugin.
2. Copy the example environment file:

   ```bash
   cp .env.example .env
   ```

3. Edit `.env` and replace `POSTGRES_PASSWORD` with a long, unique random value. Never commit `.env`. Keep the password in the URI-safe hexadecimal format if you use it in `DATABASE_URL`.
4. By default, the web interface is published on `127.0.0.1:3000` only. For temporary access from other devices on your test LAN, set `WEB_BIND_ADDRESS=0.0.0.0` in your local `.env`; do not commit a machine-specific LAN address. For a public deployment, keep the app bound to localhost and put an HTTPS reverse proxy (for example Caddy or Nginx) in front of it.
5. Start the services:

   ```bash
   docker compose up --build -d
   ```

6. Check status and logs:

   ```bash
   docker compose ps
   docker compose logs -f
   ```

7. Open:
   - Web: <http://localhost:3000>
   - API health: <http://localhost:8080/health>
   - Source status: <http://localhost:8080/api/v1/sources>

The API applies SQL migrations during startup. PostgreSQL and the API are bound to localhost and are not exposed to the public network by default. The web container waits for the API readiness check, which verifies PostgreSQL connectivity. Containers restart automatically unless stopped. Configure exact browser origins with `CORS_ALLOWED_ORIGINS` only when cross-origin access is genuinely required; the bundled frontend uses same-origin API rewrites.

**Rate-limit deployment note:** the API limiter uses the direct TCP peer address and deliberately does not trust arbitrary `X-Forwarded-For` values. Because the bundled Next.js frontend proxies `/api/*` requests to the API, the API sees the frontend container as the peer; its 120-requests-per-minute bucket is therefore shared by visitors using that frontend. This is an additional single-instance safeguard, not per-visitor edge protection. Before a public multi-user launch, configure per-client rate limiting at the trusted public edge (or implement an explicitly configured trusted-proxy chain); do not simply trust client-supplied forwarding headers. `NEXT_PUBLIC_API_URL` is embedded into the frontend at build time; set it in `.env` before building when deploying to a remote host.

The initial enabled source set includes Cyber Market, iCenter, 21vek.by, 7745.by, e2.by, TUF.by, RTK.by, 5element.by and TECNO.BY. Search coverage grows as the background worker traverses their product sitemaps; it is not a complete catalogue of every Belarusian shop.

The first source sweep starts about 10 seconds after API startup. The sitemap connectors process up to their configured per-cycle budgets (up to 200 per enabled sitemap source) with a 1.2-second minimum delay, so the first catalogue population is gradual. Check `/api/v1/sources` and `docker compose logs -f api` to see import progress and errors.

## Configure a public Schema.org sitemap source

1. Verify that the store publishes a sitemap and that product-page paths are allowed by its `robots.txt`.
2. Verify that product pages expose Schema.org `Product` data and `offers` in JSON-LD.
3. Configure the sitemap URL and a conservative per-cycle page budget. Example:

   ```sql
   UPDATE stores
   SET adapter_config = jsonb_build_object(
         'mode', 'public_product_sitemap',
         'sitemap_urls', jsonb_build_array(
           'https://shop.example.by/sitemap-products.xml'
         ),
         'page_budget', 25
       ),
       requires_partner_access = FALSE,
       is_active = TRUE
   WHERE domain = 'shop.example.by' AND source_kind = 'schema_product';
   ```

The explicit-URL parser processes at most 500 product pages per store per cycle. The sitemap importer processes at most 200 pages per cycle (50 for 21vek and 25 for the other newly enabled connectors), rotates through discovered URLs, limits HTML responses to 5 MiB, requires same-host HTTPS and obeys robots.txt. It does not guess product URLs.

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

GitHub Actions runs Rust formatting, compilation checks, unit tests, a frontend production build, and Docker Compose configuration validation on pushes and pull requests. These checks are not a substitute for end-to-end testing against PostgreSQL and authorized merchant sources.

## Roadmap

- Complete local and CI build verification.
- Add integration tests for database migrations, search, and offer imports.
- Implement authorized partner/API connectors where credentials and agreements are available.
- Improve product matching, duplicate handling, and price history.
- Prepare a hardened production deployment with HTTPS, restricted CORS, backups, and monitoring.

## License

The PriceBY source code is licensed under the MIT License; see [`LICENSE`](LICENSE). The license applies to the project's code and documentation authored for this repository. It does not grant rights to third-party merchant product data, trademarks, photographs, logos, or other external content.
