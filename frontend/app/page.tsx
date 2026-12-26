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

type Source = {
  name: string;
  domain: string;
  is_active: boolean;
  requires_partner_access: boolean;
  last_attempt_at: string | null;
  last_success_at: string | null;
  last_imported_count: number;
  last_error: string | null;
};

type UsdRate = {
  usd_to_byn: number;
  date: string;
  source: string;
};

const API = process.env.NEXT_PUBLIC_API_URL || "http://localhost:8080";

function money(value: number, currency: string) {
  return new Intl.NumberFormat("ru-BY", {
    style: "currency",
    currency,
    maximumFractionDigits: currency === "USD" ? 2 : 2
  }).format(value);
}

function ProductImage({ src, alt }: { src?: string | null; alt: string }) {
  const [failed, setFailed] = useState(false);
  if (!src || failed) {
    return <span className="image-placeholder" aria-label="Изображение недоступно">Нет фото</span>;
  }
  return <img className="product-image" src={src} alt={alt} loading="lazy" decoding="async" referrerPolicy="no-referrer" onError={() => setFailed(true)} />;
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
  const [sources, setSources] = useState<Source[]>([]);
  const [rate, setRate] = useState<UsdRate | null>(null);
  const [rateError, setRateError] = useState("");
  const [loading, setLoading] = useState(false);
  const [loadingMore, setLoadingMore] = useState(false);
  const [error, setError] = useState("");
  const [searched, setSearched] = useState(false);

  async function search(event?: FormEvent) {
    event?.preventDefault();
    const q = query.trim();
    if (!q) return;
    setLoading(true);
    setError("");
    setSearched(true);
    try {
      const response = await fetch(
        `${API}/api/v1/search/offers?q=${encodeURIComponent(q)}&sort=${sort}&limit=200`
      );
      if (!response.ok) {
        const body = await response.json().catch(() => null);
        throw new Error(body?.error || "Не удалось выполнить поиск");
      }
      const data = await response.json();
      setOffers(data.items ?? []);
      setTotal(data.total ?? 0);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Ошибка соединения с сервером");
      setOffers([]);
      setTotal(0);
    } finally {
      setLoading(false);
    }
  }

  async function loadMore() {
    if (loadingMore || offers.length >= total) return;
    setLoadingMore(true);
    try {
      const response = await fetch(
        `${API}/api/v1/search/offers?q=${encodeURIComponent(query.trim())}&sort=${sort}&limit=200&offset=${offers.length}`
      );
      if (!response.ok) throw new Error("Не удалось загрузить следующие предложения");
      const data = await response.json();
      setOffers(current => [...current, ...(data.items ?? [])]);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Ошибка загрузки предложений");
    } finally {
      setLoadingMore(false);
    }
  }

  useEffect(() => {
    fetch(`${API}/api/v1/sources`)
      .then(response => response.ok ? response.json() : [])
      .then(data => setSources(Array.isArray(data) ? data : []))
      .catch(() => setSources([]));

    fetch(`${API}/api/v1/rates/usd`)
      .then(response => {
        if (!response.ok) throw new Error("Курс Нацбанка временно недоступен");
        return response.json();
      })
      .then(data => setRate(data))
      .catch(e => setRateError(e instanceof Error ? e.message : "Курс USD недоступен"));
  }, []);

  useEffect(() => {
    if (searched) search();
    // Re-run the current query only when the sort changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sort]);

  return (
    <main className="shell">
      <header className="header">
        <a className="brand" href="/">Price<span>BY</span></a>
        <div className="tagline">Сравни цены в белорусских магазинах</div>
      </header>

      <section className="hero">
        <h1>Найди дешевле.</h1>
        <p>Один поиск — все найденные предложения магазинов Беларуси.</p>
        <form className="search" onSubmit={search}>
          <input
            value={query}
            onChange={e => setQuery(e.target.value)}
            placeholder="Например, RTX 3070 или Apple iPhone 17 Pro"
            aria-label="Поиск товаров"
          />
          <button disabled={loading || !query.trim()}>{loading ? "Ищем…" : "Найти"}</button>
        </form>
        <div className="hint">Поиск по названию, бренду и модели · предложения сгруппированы по магазинам</div>
        <div className="rate-status">
          {rate ? <>1 USD = {money(rate.usd_to_byn, "BYN")} · курс Нацбанка на {new Date(rate.date).toLocaleDateString("ru-BY")}</> : rateError || "Загружаем официальный курс USD…"}
        </div>
        {sources.length > 0 && (
          <div className="source-status" aria-live="polite">
            Источники данных: {sources.filter(source => source.is_active && !source.requires_partner_access).length} активных из {sources.length} — {sources.filter(source => source.is_active && !source.requires_partner_access).map(source => source.name).join(", ")}
            {sources.some(source => source.last_error) && <span> · Есть ошибки импорта</span>}
          </div>
        )}
      </section>

      {error && <div className="error">{error}</div>}

      {searched && (
        <section className="results">
          <div className="section-head">
            <div>
              <h2>Предложения магазинов</h2>
              <span>{total} вариантов покупки</span>
            </div>
            <select value={sort} onChange={e => setSort(e.target.value)} aria-label="Сортировка">
              <option value="relevance">По релевантности</option>
              <option value="price_asc">Сначала дешевле</option>
              <option value="price_desc">Сначала дороже</option>
            </select>
          </div>

          {offers.length === 0 && !loading ? (
            <div className="empty">
              <strong>Предложений пока не найдено.</strong>
              <p>Попробуйте другое название или модель. Результаты зависят от подключённых источников и доступности товарных данных.</p>
            </div>
          ) : (
            <div className="offer-list">
              {offers.map(offer => (
                <article className="offer" key={offer.id}>
                  <div className="offer-image-wrap">
                    <ProductImage src={offer.image_url} alt={offer.title} />
                  </div>
                  <div className="offer-details">
                    <strong className="offer-title">{offer.title}</strong>
                    {(offer.brand || offer.model) && <small>{[offer.brand, offer.model].filter(Boolean).join(" · ")}</small>}
                    <small className="store-name">{offer.store_name} · {offer.store_domain}</small>
                    <small className={offer.availability === "in_stock" ? "availability in-stock" : "availability"}>{availabilityLabel(offer.availability)}</small>
                    <small className="updated-at">Обновлено: {new Date(offer.checked_at).toLocaleString("ru-BY")}</small>
                  </div>
                  <div className="offer-prices">
                    <strong>{money(offer.price, "BYN")}</strong>
                    {rate && <span>{money(offer.price / rate.usd_to_byn, "USD")}</span>}
                  </div>
                  <a className="store-button" href={offer.product_url} target="_blank" rel="noopener noreferrer">Перейти в магазин</a>
                </article>
              ))}
            </div>
          )}
          {total > offers.length && <div className="load-more-wrap"><button className="load-more" onClick={loadMore} disabled={loadingMore}>{loadingMore ? "Загружаем…" : `Показать ещё (${total - offers.length})`}</button></div>}
        </section>
      )}

      <footer>
        <p>PriceBY — независимый бесплатный поисковый проект. Мы не продаём товары и не принимаем оплату.</p>
        <nav className="footer-links" aria-label="Информация о проекте">
          <a href="/about">О проекте</a><a href="/terms">Условия использования</a><a href="/privacy">Конфиденциальность</a><a href="/copyright">Авторские права</a>
        </nav>
        <small>Цены, наличие и изображения предоставляются для ознакомления. Проверяйте информацию на сайте продавца.</small>
      </footer>
    </main>
  );
}
