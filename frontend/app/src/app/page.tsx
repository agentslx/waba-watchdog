"use client";

import { APP_LOCALES, LOCALE_INFO, matchLocale } from "@waba/i18n";
import { useEffect } from "react";
import "./globals.css";

// "/" has no locale. Send the visitor to the best launch locale for their browser.
// The locale list is the fallback when JavaScript is off.
export default function RootRedirect() {
  useEffect(() => {
    window.location.replace(`/${matchLocale(navigator.languages)}/`);
  }, []);

  return (
    <html lang="en" dir="ltr">
      <body>
        <main className="mx-auto max-w-md p-8">
          <ul className="space-y-2">
            {APP_LOCALES.map((locale) => (
              <li key={locale}>
                <a className="text-primary underline" href={`/${locale}/`} hrefLang={locale} lang={locale}>
                  {LOCALE_INFO[locale].autonym}
                </a>
              </li>
            ))}
          </ul>
        </main>
      </body>
    </html>
  );
}
