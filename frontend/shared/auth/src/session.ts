// Session state of the email-code login, framework free. The access token lives
// in memory only (never in storage); a page load restores it through the refresh
// cookie. `getToken()` refreshes shortly before expiry, one request at a time.
import { AuthError, type AuthClient, isMfaRequired, type Session, type SessionUser, type SignInResult } from "./client.ts";

export interface SessionState {
  status: "loading" | "signedOut" | "signedIn";
  user: SessionUser | null;
  /**
   * Signed out, but the first factor passed and the server waits for the
   * second (TOTP or recovery code): show the step-2 form ({@link SessionStore.verifyMfa}).
   */
  mfaPending?: boolean;
}

/** Refresh when the access token has less than this left (ms). */
export const REFRESH_MARGIN_MS = 30_000;

const SIGNED_OUT: SessionState = { status: "signedOut", user: null };

export class SessionStore {
  private state: SessionState = { status: "loading", user: null };
  private token: string | null = null;
  private expiresAt = 0;
  private inflight: Promise<string | null> | null = null;
  /** Bumped on sign-out, so a refresh that was in flight cannot sign the user back in. */
  private generation = 0;
  private restoring: Promise<void> | null = null;
  private readonly listeners = new Set<() => void>();

  constructor(
    readonly client: AuthClient,
    private readonly now: () => number = () => Date.now(),
  ) {
    // Another tab signed out: drop the token here too (a tab waiting for its
    // second factor or already signed out has nothing to drop).
    client.onSignOutElsewhere(() => {
      if (this.state.status !== "signedOut") this.clear();
    });
  }

  getSnapshot = (): SessionState => this.state;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  private set(state: SessionState) {
    this.state = state;
    for (const l of this.listeners) l();
  }

  private accept(session: Session) {
    this.token = session.access_token;
    this.expiresAt = this.now() + session.expires_in * 1000;
    // A refresh for the same user keeps the state object, so subscribers do not re-render.
    const same =
      this.state.status === "signedIn" && JSON.stringify(this.state.user) === JSON.stringify(session.user);
    if (!same) this.set({ status: "signedIn", user: session.user });
  }

  private clear() {
    this.generation += 1;
    this.token = null;
    this.expiresAt = 0;
    this.set(SIGNED_OUT);
  }

  /** Restores a session from the refresh cookie (once per store; later calls share it). */
  restore(): Promise<void> {
    this.restoring ??= this.refreshOnce()
      .then(() => undefined)
      .catch(() => {
        // Unreachable API on load: treat as signed out; signing in again works once it is back.
        if (this.state.status === "loading") this.clear();
      });
    return this.restoring;
  }

  requestCode(email: string, locale: string): Promise<void> {
    return this.client.requestCode(email, locale);
  }

  /**
   * Verifies the emailed code; on success the user is signed in, or (TOTP on)
   * the state becomes `mfaPending` and {@link verifyMfa} finishes the sign-in.
   */
  async verifyCode(email: string, code: string): Promise<SignInResult> {
    const result = await this.client.verifyCode(email, code);
    if (isMfaRequired(result)) this.markMfaPending();
    else this.accept(result);
    return result;
  }

  /** The server holds a step-2 challenge (e.g. back from Google with `?auth_mfa=required`). */
  markMfaPending(): void {
    if (this.state.status === "signedIn") return;
    this.set({ status: "signedOut", user: null, mfaPending: true });
  }

  /** Back to the first step (the challenge expired or the user starts over). */
  cancelMfa(): void {
    if (this.state.mfaPending) this.set(SIGNED_OUT);
  }

  /** Step 2: a TOTP or recovery code. Signs in; an expired challenge goes back to step 1. */
  async verifyMfa(code: string): Promise<Session> {
    try {
      const session = await this.client.verifyMfa(code);
      this.accept(session);
      return session;
    } catch (e) {
      if (e instanceof AuthError && (e.code === "mfa_expired" || e.code === "too_many_attempts")) this.cancelMfa();
      throw e;
    }
  }

  /**
   * Fresh access token right now (e.g. after enabling TOTP, so the token carries
   * the second factor). Null when signed out.
   */
  async reload(): Promise<string | null> {
    return this.getToken({ forceRefresh: true });
  }

  /**
   * Access token for `Authorization: Bearer`, refreshed when it expires within
   * {@link REFRESH_MARGIN_MS} or when `forceRefresh` (after a 401). Null when signed
   * out. Throws {@link AuthError} `network` when the refresh could not be tried.
   */
  async getToken(options: { forceRefresh?: boolean } = {}): Promise<string | null> {
    if (this.state.status === "signedOut") return null;
    if (this.state.status === "loading") await this.restore();
    if (!options.forceRefresh && this.token && this.expiresAt - this.now() > REFRESH_MARGIN_MS) return this.token;
    if (this.state.status !== "signedIn") return null;
    return this.refreshOnce();
  }

  private refreshOnce(): Promise<string | null> {
    const generation = this.generation;
    this.inflight ??= this.client
      .refresh()
      .then((session) => {
        if (generation !== this.generation) return null;
        this.accept(session);
        return session.access_token;
      })
      .catch((e: unknown) => {
        if (e instanceof AuthError && (e.status === 401 || e.status === 403)) {
          this.clear();
          return null;
        }
        throw e;
      })
      .finally(() => {
        this.inflight = null;
      });
    return this.inflight;
  }

  /** Ends this session (best effort on the server; always signed out locally). */
  async signOut(): Promise<void> {
    try {
      await this.client.logout();
    } catch {
      // The cookie stays only until it expires; nothing else to do offline.
    }
    this.clear();
    this.client.shareSignOut();
  }

  /** Ends every session of the user, on all devices. Throws when the server could not be reached. */
  async signOutEverywhere(): Promise<void> {
    try {
      await this.client.logoutAll();
    } catch (e) {
      if (!(e instanceof AuthError && e.status === 401)) throw e;
    }
    this.clear();
    this.client.shareSignOut();
  }
}

/**
 * Calls `call` with a fresh token; on a 401 (`isUnauthorized`) refreshes once and
 * retries once. A second 401 or a failed refresh is the caller's to handle.
 */
export async function withToken<T>(
  getToken: (options?: { forceRefresh?: boolean }) => Promise<string | null>,
  call: (token: string) => Promise<T>,
  isUnauthorized: (error: unknown) => boolean,
  unauthorized: () => Error,
): Promise<T> {
  const token = await getToken();
  if (!token) throw unauthorized();
  try {
    return await call(token);
  } catch (e) {
    if (!isUnauthorized(e)) throw e;
    const fresh = await getToken({ forceRefresh: true });
    if (!fresh) throw e;
    return call(fresh);
  }
}
