import { APP_MESSAGES, type AppLocale } from "@saas-template/i18n";
import { render } from "@testing-library/react";
import { NextIntlClientProvider } from "next-intl";
import type { ReactElement } from "react";

/** Renders inside next-intl with the real catalog of `locale`. */
export function renderIn(locale: AppLocale, ui: ReactElement) {
  return render(
    <NextIntlClientProvider locale={locale} messages={APP_MESSAGES[locale]} timeZone="UTC">
      {ui}
    </NextIntlClientProvider>,
  );
}
