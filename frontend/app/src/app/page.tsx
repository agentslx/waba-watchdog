import { DEFAULT_LOCALE } from "@saas-template/i18n";
import { rootRedirectScript } from "@/lib/root-redirect";
import "./globals.css";

// "/" has no locale and no content: the inline script replaces the URL with the
// best locale before the first paint; without JavaScript, the meta refresh goes to en.
// The body stays empty (app background), so nothing flashes.
export default function RootRedirect() {
  return (
    <html lang={DEFAULT_LOCALE} dir="ltr">
      <head>
        <script dangerouslySetInnerHTML={{ __html: rootRedirectScript() }} />
        <noscript>
          <meta httpEquiv="refresh" content={`0;url=/${DEFAULT_LOCALE}/`} />
        </noscript>
      </head>
      <body />
    </html>
  );
}
