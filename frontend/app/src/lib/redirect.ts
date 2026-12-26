// Full-page navigation to another site (Paddle customer portal). A module of its own so
// tests can replace it (jsdom has no navigation).
export function redirectTo(url: string): void {
  window.location.assign(url);
}
