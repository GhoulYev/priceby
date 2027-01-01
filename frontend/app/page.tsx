"use client";

import { FormEvent, useEffect, useState } from "react";

type Offer = {
  id: string;
  product_id: string;
  title: string;
  brand?: string | null;
  model?: string | null;
  store_name: string;
  store_domain: string;
  price: number;
  currency: string;
  product_url: string;
  availability: "in_stock" | "out_of_stock" | "unknown";
  image_url?: string | null;
  checked_at: string;
};

type UsdRate = {
  usd_to_byn: number;
  date: string;
  source: string;
};

function money(value: number, currency: string) {
  return new Intl.NumberFormat("ru-BY", {
    style: "currency",
    currency,
    maximumFractionDigits: 2,
  }).format(value);
}

function ProductImage({ src, alt }: { src?: string | null; alt: string }) {
  const [failed, setFailed] = useState(false);
  if (!src || failed) return <div className="image-placeholder" aria-hidden="true" />;
  return (
    <img
      className="product-image"
      src={src}
      alt={alt}
      loading="lazy"
      decoding="async"
      referrerPolicy="no-referrer"
      onError={() => setFailed(true)}
    />
  );
}

function availabilityLabel(value: Offer["availability"]) {
  if (value === "in_stock") return "В наличии";
  if (value === "out_of_stock") return "Нет в наличии";
  return "Наличие уточняется";
}

export default function Home() {
  const [query, setQuery] = useState("");
  const [sort, setSort] = useState("relevance");
  const [offers, setOffers] = useState<Offer[]>([]);
  const [total, setTotal] = useState(0);
  const [rate, setRate] = useState<UsdRate | null>(null);
  const [loading, setLoading] = useState(false);
  const [loadingMore, setLoadingMore] = useState(false);
  const [error, setError] = useState("");
  const [searched, setSearched] = useState(false);

  async function search(event?: FormEvent) {
    event?.preventDefault();
    const q = query.trim();
    if (!q || loading) return;
    setLoading(true);
    setError("");
    setSearched(true);
    try {
      const response = await fetch(
        `/api/v1/search/offers?q=${encodeURIComponent(q)}&sort=${sort}&limit=200`
      );
      if (!response.ok) {
        const body = await response.json().catch(() => null);
        throw new Error(body?.error || "Не удалось выполнить поиск");
      }
      const data = await response.json();
      setOffers(Array.isArray(data.items) ? data.items : []);
      setTotal(Number(data.total) || 0);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Ошибка соединения");
      setOffers([]);
      setTotal(0);
    } finally {
      setLoading(false);
    }
  }

  async function loadMore() {
    if (loadingMore || loading || offers.length >= total) return;
    setLoadingMore(true);
    setError("");
    try {
      const response = await fetch(
        `/api/v1/search/offers?q=${encodeURIComponent(query.trim())}&sort=${sort}&limit=200&offset=${offers.length}`
      );
      if (!response.ok) throw new Error("Не удалось загрузить предложения");
      const data = await response.json();
      setOffers(current => [...current, ...(Array.isArray(data.items) ? data.items : [])]);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Ошибка загрузки");
    } finally {
      setLoadingMore(false);
    }
  }

  useEffect(() => {
    fetch("/api/v1/rates/usd")
      .then(response => response.ok ? response.json() : null)
      .then(data => data && setRate(data))
      .catch(() => undefined);
  }, []);

  useEffect(() => {
    if (searched) void search();
    // Search again after changing the sort order.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sort]);

  return (
    <main className="app-shell">
      <header className="topbar">
        <a className="brand" href="/" aria-label="PriceBY — главная">
          price<span>by</span>
        </a>
        {rate && (
          <div className="exchange-rate" title={`Курс Нацбанка на ${new Date(rate.date).toLocaleDateString("ru-BY")}`}>
            USD <strong>{money(rate.usd_to_byn, "BYN")}</strong>
          </div>
        )}
      </header>

      <section className={`search-area ${searched ? "search-area-compact" : ""}`}>
        {!searched && <h1>Найди лучшую цену</h1>}
        <form className="search-form" onSubmit={search}>
          <input
            value={query}
            onChange={event => setQuery(event.target.value)}
            placeholder="Название, бренд или модель"
            aria-label="Поиск товаров"
            autoComplete="off"
            enterKeyHint="search"
          />
          <button type="submit" disabled={loading || !query.trim()} aria-label="Найти">
            {loading ? <span className="spinner" /> : "Найти"}
          </button>
        </form>
      </section>

      {error && <div className="error-message" role="alert">{error}</div>}

      {searched && (
        <section className="results">
          <div className="results-toolbar">
            <div className="results-count">
              {loading ? "Ищем…" : <><strong>{total.toLocaleString("ru-BY")}</strong> предложений</>}
            </div>
            <select value={sort} onChange={event => setSort(event.target.value)} aria-label="Сортировка">
              <option value="relevance">Сначала подходящие</option>
              <option value="price_asc">Сначала дешевле</option>
              <option value="price_desc">Сначала дороже</option>
            </select>
          </div>

          {loading && offers.length === 0 ? (
            <div className="loading-state"><span className="spinner" /> Поиск товаров</div>
          ) : offers.length === 0 ? (
            <div className="empty-state">Ничего не найдено</div>
          ) : (
            <div className="offer-list">
              {offers.map(offer => (
                <article className="offer-card" key={offer.id}>
                  <div className="offer-image">
                    <ProductImage src={offer.image_url} alt={offer.title} />
                  </div>
                  <div className="offer-info">
                    <h2>{offer.title}</h2>
                    {(offer.brand || offer.model) && (
                      <div className="offer-variant">{[offer.brand, offer.model].filter(Boolean).join(" · ")}</div>
                    )}
                    <div className="offer-store">{offer.store_name}</div>
                    <div className={`offer-stock ${offer.availability === "in_stock" ? "is-available" : ""}`}>
                      {availabilityLabel(offer.availability)}
                    </div>
                  </div>
                  <div className="offer-buy">
                    <div className="price-byn">{money(offer.price, "BYN")}</div>
                    {rate && <div className="price-usd">{money(offer.price / rate.usd_to_byn, "USD")}</div>}
                    <a href={offer.product_url} target="_blank" rel="noopener noreferrer">
                      В магазин <span aria-hidden="true">↗</span>
                    </a>
                  </div>
                </article>
              ))}
            </div>
          )}

          {total > offers.length && (
            <button className="load-more" onClick={loadMore} disabled={loadingMore || loading}>
              {loadingMore ? "Загрузка…" : "Показать ещё"}
            </button>
          )}
        </section>
      )}

      <footer className="footer">
        <a href="/about">О проекте</a>
        <a href="/privacy">Конфиденциальность</a>
      </footer>
    </main>
  );
}
