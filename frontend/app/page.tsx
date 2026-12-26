"use client";

import { FormEvent, useEffect, useState } from "react";

type Product = {
  id: string;
  title: string;
  brand?: string | null;
  model?: string | null;
  lowest_price?: number | null;
  currency: string;
  offers_count: number;
  image_url?: string | null;
  image_source?: string | null;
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

type Offer = {
  id: string;
  store_name: string;
  store_domain: string;
  price: number;
  currency: string;
  product_url: string;
  availability: "in_stock" | "out_of_stock" | "unknown";
  image_url?: string | null;
  checked_at: string;
};

const API = process.env.NEXT_PUBLIC_API_URL || "http://localhost:8080";

function money(value: number, currency: string) {
  return new Intl.NumberFormat("ru-BY", {
    style: "currency",
    currency,
    maximumFractionDigits: 2
  }).format(value);
}

function ProductImage({ src, alt }: { src?: string | null; alt: string }) {
  const [failed, setFailed] = useState(false);
  if (!src || failed) {
    return <span className="image-placeholder" aria-label="Изображение недоступно">Нет фото</span>;
  }
  return <img className="product-image" src={src} alt={alt} loading="lazy" decoding="async" referrerPolicy="no-referrer" onError={() => setFailed(true)} />;
}

export default function Home() {
  const [query, setQuery] = useState("");
  const [sort, setSort] = useState("relevance");
  const [products, setProducts] = useState<Product[]>([]);
  const [total, setTotal] = useState(0);
  const [selected, setSelected] = useState<Product | null>(null);
  const [offers, setOffers] = useState<Offer[]>([]);
  const [sources, setSources] = useState<Source[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [searched, setSearched] = useState(false);

  async function search(event?: FormEvent) {
    event?.preventDefault();
    const q = query.trim();
    if (!q) return;
    setLoading(true);
    setError("");
    setSelected(null);
    setOffers([]);
    setSearched(true);
    try {
      const response = await fetch(
        `${API}/api/v1/search?q=${encodeURIComponent(q)}&sort=${sort}&limit=50`
      );
      if (!response.ok) throw new Error("Не удалось выполнить поиск");
      const data = await response.json();
      setProducts(data.items ?? []);
      setTotal(data.total ?? 0);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Ошибка соединения с сервером");
      setProducts([]);
      setTotal(0);
    } finally {
      setLoading(false);
    }
  }

  async function showOffers(product: Product) {
    setSelected(product);
    setOffers([]);
    setError("");
    try {
      const response = await fetch(`${API}/api/v1/products/${product.id}/offers`);
      if (!response.ok) throw new Error("Не удалось загрузить предложения");
      setOffers(await response.json());
    } catch (e) {
      setError(e instanceof Error ? e.message : "Ошибка загрузки предложений");
    }
  }

  useEffect(() => {
    fetch(`${API}/api/v1/sources`)
      .then(response => response.ok ? response.json() : [])
      .then(data => setSources(Array.isArray(data) ? data : []))
      .catch(() => setSources([]));
  }, []);

  useEffect(() => {
    if (searched) search();
    // Re-run search only when the sort changes.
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
        <p>Один поиск — предложения магазинов Беларуси.</p>
        <form className="search" onSubmit={search}>
          <input
            value={query}
            onChange={e => setQuery(e.target.value)}
            placeholder="Например, Apple iPhone 17 Pro 256GB"
            aria-label="Поиск товаров"
          />
          <button disabled={loading || !query.trim()}>{loading ? "Ищем…" : "Найти"}</button>
        </form>
        <div className="hint">Поиск по названию, бренду и модели</div>
        {sources.length > 0 && (
          <div className="source-status" aria-live="polite">
            Источники данных: {sources.filter(source => source.is_active && !source.requires_partner_access).length} активных из {sources.length}
            {sources.some(source => source.last_error) && <span> · Есть ошибки импорта</span>}
          </div>
        )}
      </section>

      {error && <div className="error">{error}</div>}

      {searched && (
        <section className="results">
          <div className="section-head">
            <div>
              <h2>Результаты поиска</h2>
              <span>{total} товаров</span>
            </div>
            <select value={sort} onChange={e => setSort(e.target.value)} aria-label="Сортировка">
              <option value="relevance">По релевантности</option>
              <option value="price_asc">Сначала дешевле</option>
              <option value="price_desc">Сначала дороже</option>
            </select>
          </div>

          {products.length === 0 && !loading ? (
            <div className="empty">Ничего не найдено. Попробуйте изменить запрос.</div>
          ) : (
            <div className="product-list">
              {products.map(product => (
                <button
                  className={`product ${selected?.id === product.id ? "active" : ""}`}
                  key={product.id}
                  onClick={() => showOffers(product)}
                >
                  <span className="product-visual">
                    <ProductImage src={product.image_url} alt={product.title} />
                    {product.image_source && <small className="image-source">Фото: {product.image_source}</small>}
                  </span>
                  <span className="product-info">
                    <strong>{product.title}</strong>
                    <small>{[product.brand, product.model].filter(Boolean).join(" · ") || `${product.offers_count} предложений`}</small>
                  </span>
                  <span className="product-price">
                    <strong>{product.lowest_price == null ? "Нет цены" : money(product.lowest_price, product.currency)}</strong>
                    <small>{product.offers_count} предложений</small>
                  </span>
                </button>
              ))}
            </div>
          )}
        </section>
      )}

      {selected && (
        <section className="offers">
          <div className="section-head">
            <div>
              <h2>{selected.title}</h2>
              <span>Цены в магазинах</span>
            </div>
            <button className="text-button" onClick={() => setSelected(null)}>Закрыть</button>
          </div>
          {offers.length === 0 ? (
            <div className="empty">Для этого товара пока нет активных предложений.</div>
          ) : (
            <div className="offer-list">
              {offers.map(offer => (
                <div className="offer" key={offer.id}>
                  <div className="offer-image-wrap"><ProductImage src={offer.image_url} alt={selected.title} /></div>
                  <div>
                    <strong>{offer.store_name}</strong>
                    <small>{offer.store_domain} · {offer.availability === "in_stock" ? "В наличии" : offer.availability === "out_of_stock" ? "Нет в наличии" : "Наличие уточняется"}</small>
                    <small>Обновлено: {new Date(offer.checked_at).toLocaleString("ru-RU")}</small>
                  </div>
                  <strong className="offer-price">{money(offer.price, offer.currency)}</strong>
                  <a href={offer.product_url} target="_blank" rel="noreferrer">В магазин</a>
                </div>
              ))}
            </div>
          )}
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
