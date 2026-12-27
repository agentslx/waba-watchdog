// "/" has no locale. An inline script in <head> sends the visitor to the best
// launch locale before the first paint (static hosting: no Accept-Language).
// Same choice as `matchLocale(navigator.languages)`; kept in sync by its test.
// The app stores no language client-side: after sign-in, the Profile language wins.
import { APP_LOCALES, DEFAULT_LOCALE } from "@saas-template/i18n";

export function rootRedirectScript(): string {
  return `(function(){var s=${JSON.stringify(APP_LOCALES)},d=${JSON.stringify(DEFAULT_LOCALE)},n=window.navigator,p=n.languages&&n.languages.length?n.languages:[n.language||""],r=d;var l=function(t){return String(t).split("-")[0].toLowerCase()};outer:for(var i=0;i<p.length;i++){var t=String(p[i]||"");for(var j=0;j<s.length;j++)if(s[j].toLowerCase()===t.toLowerCase()){r=s[j];break outer}for(var k=0;k<s.length;k++)if(l(s[k])===l(t)){r=s[k];break outer}}window.location.replace("/"+r+"/"+window.location.search+window.location.hash)})();`;
}
