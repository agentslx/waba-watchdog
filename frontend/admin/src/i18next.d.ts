// Translation keys are type-checked against the en admin catalog.
import type { AdminMessages } from "@waba/i18n";
import "i18next";

declare module "i18next" {
  interface CustomTypeOptions {
    defaultNS: "translation";
    resources: { translation: AdminMessages };
  }
}
