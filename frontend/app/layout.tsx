import type { Metadata } from "next";
import "./globals.css";

export const metadata: Metadata = {
  title: "PriceBY — сравнение цен в Беларуси",
  description: "Поиск товаров и сравнение цен в белорусских интернет-магазинах."
};

export default function RootLayout({ children }: Readonly<{ children: React.ReactNode }>) {
  return (
    <html lang="ru">
      <body>{children}</body>
    </html>
  );
}
