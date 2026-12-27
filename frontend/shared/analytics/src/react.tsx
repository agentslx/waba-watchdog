// Consent banner + preferences dialog. Text comes in as props (translated by the caller).
// Banner: shown while undecided, non-modal region at the bottom; "Accept all" and
// "Reject all" have equal weight. Dialog: native <dialog> (focus trap, Esc), per-category
// switches. Elements with `data-consent-settings` (footer "Cookie settings") or
// openConsentPreferences() open the dialog at any time.
import { Button } from "@saas-template/ui";
import { useCallback, useEffect, useId, useRef, useState, useSyncExternalStore } from "react";
import {
  CONSENT_OPEN_EVENT,
  CONSENT_SETTINGS_ATTRIBUTE,
  type ConsentChoice,
  type ConsentState,
  type ConsentStore,
  getConsentStore,
  UNDECIDED,
} from "./consent.ts";

export interface ConsentLabels {
  bannerTitle: string;
  bannerBody: string;
  cookiePolicy: string;
  acceptAll: string;
  rejectAll: string;
  customize: string;
  dialogTitle: string;
  dialogBody: string;
  necessaryTitle: string;
  necessaryBody: string;
  alwaysOn: string;
  functionalTitle: string;
  functionalBody: string;
  analyticsTitle: string;
  analyticsBody: string;
  save: string;
  close: string;
}

export interface ConsentBannerProps {
  labels: ConsentLabels;
  cookiePolicyHref: string;
  store?: ConsentStore;
}

const getServerState = () => UNDECIDED;

function useConsentState(store: ConsentStore): ConsentState {
  return useSyncExternalStore(store.subscribe, store.get, getServerState);
}

function useMounted(): boolean {
  const [mounted, setMounted] = useState(false);
  useEffect(() => setMounted(true), []);
  return mounted;
}

export function ConsentBanner({ labels, cookiePolicyHref, store: givenStore }: ConsentBannerProps) {
  const store = givenStore ?? getConsentStore();
  const state = useConsentState(store);
  const mounted = useMounted();
  const [dialogOpen, setDialogOpen] = useState(false);
  const titleId = useId();

  useEffect(() => {
    const open = () => setDialogOpen(true);
    const onClick = (event: MouseEvent) => {
      const target = event.target instanceof Element ? event.target.closest(`[${CONSENT_SETTINGS_ATTRIBUTE}]`) : null;
      if (!target) return;
      event.preventDefault();
      setDialogOpen(true);
    };
    window.addEventListener(CONSENT_OPEN_EVENT, open);
    document.addEventListener("click", onClick);
    return () => {
      window.removeEventListener(CONSENT_OPEN_EVENT, open);
      document.removeEventListener("click", onClick);
    };
  }, []);

  // Decided on the server is unknowable: render nothing until mounted.
  if (!mounted) return null;

  return (
    <>
      {state.status === "undecided" && !dialogOpen ? (
        <section
          aria-labelledby={titleId}
          data-consent-banner=""
          className="fixed inset-x-0 bottom-0 z-50 border-t border-border bg-surface shadow-card"
        >
          <div className="mx-auto flex max-w-content flex-col gap-4 px-4 py-4 sm:px-6 lg:flex-row lg:items-center lg:gap-8">
            <div className="min-w-0 flex-1 text-sm">
              <h2 id={titleId} className="font-semibold text-foreground">
                {labels.bannerTitle}
              </h2>
              <p className="mt-1 text-muted-foreground">
                {labels.bannerBody}{" "}
                <a href={cookiePolicyHref} className="font-medium text-primary underline underline-offset-2">
                  {labels.cookiePolicy}
                </a>
              </p>
            </div>
            <div className="flex flex-wrap gap-2">
              <Button variant="ghost" onClick={() => setDialogOpen(true)}>
                {labels.customize}
              </Button>
              <Button variant="secondary" onClick={store.rejectAll}>
                {labels.rejectAll}
              </Button>
              <Button variant="secondary" onClick={store.acceptAll}>
                {labels.acceptAll}
              </Button>
            </div>
          </div>
        </section>
      ) : null}
      {dialogOpen ? (
        <PreferencesDialog
          labels={labels}
          cookiePolicyHref={cookiePolicyHref}
          state={state}
          store={store}
          onClose={() => setDialogOpen(false)}
        />
      ) : null}
    </>
  );
}

function PreferencesDialog({
  labels,
  cookiePolicyHref,
  state,
  store,
  onClose,
}: {
  labels: ConsentLabels;
  cookiePolicyHref: string;
  state: ConsentState;
  store: ConsentStore;
  onClose(): void;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const bodyId = useId();
  const [choice, setChoice] = useState<ConsentChoice>(() =>
    state.status === "decided" ? state.choice : { analytics: false, functional: false },
  );

  useEffect(() => {
    const dialog = ref.current;
    if (dialog && !dialog.open && typeof dialog.showModal === "function") dialog.showModal();
  }, []);

  const finish = useCallback(
    (action: () => void) => {
      action();
      ref.current?.close();
      onClose();
    },
    [onClose],
  );

  return (
    <dialog
      ref={ref}
      aria-labelledby={titleId}
      aria-describedby={bodyId}
      data-consent-dialog=""
      onClose={onClose}
      onCancel={onClose}
      className="m-auto w-[calc(100%-2rem)] max-w-xl rounded-lg border border-border bg-surface p-0 text-foreground shadow-card backdrop:bg-foreground/40"
    >
      <div className="max-h-[85dvh] overflow-y-auto p-6">
        <h2 id={titleId} className="text-lg font-semibold">
          {labels.dialogTitle}
        </h2>
        <p id={bodyId} className="mt-2 text-sm text-muted-foreground">
          {labels.dialogBody}{" "}
          <a href={cookiePolicyHref} className="font-medium text-primary underline underline-offset-2">
            {labels.cookiePolicy}
          </a>
        </p>
        <ul className="mt-5 divide-y divide-border border-y border-border">
          <CategoryRow title={labels.necessaryTitle} body={labels.necessaryBody} alwaysOn={labels.alwaysOn} />
          <CategoryRow
            title={labels.functionalTitle}
            body={labels.functionalBody}
            checked={choice.functional}
            onChange={(functional) => setChoice((c) => ({ ...c, functional }))}
          />
          <CategoryRow
            title={labels.analyticsTitle}
            body={labels.analyticsBody}
            checked={choice.analytics}
            onChange={(analytics) => setChoice((c) => ({ ...c, analytics }))}
          />
        </ul>
        <div className="mt-6 flex flex-wrap justify-end gap-2">
          <Button variant="ghost" onClick={() => finish(() => {})}>
            {labels.close}
          </Button>
          <Button variant="secondary" onClick={() => finish(store.rejectAll)}>
            {labels.rejectAll}
          </Button>
          <Button variant="secondary" onClick={() => finish(store.acceptAll)}>
            {labels.acceptAll}
          </Button>
          <Button onClick={() => finish(() => store.save(choice))}>{labels.save}</Button>
        </div>
      </div>
    </dialog>
  );
}

function CategoryRow({
  title,
  body,
  checked,
  onChange,
  alwaysOn,
}: {
  title: string;
  body: string;
  checked?: boolean;
  onChange?(value: boolean): void;
  alwaysOn?: string;
}) {
  const id = useId();
  return (
    <li className="flex items-start gap-4 py-4">
      <div className="min-w-0 flex-1">
        {alwaysOn ? (
          <span className="text-sm font-medium text-foreground">{title}</span>
        ) : (
          <label htmlFor={id} className="text-sm font-medium text-foreground">
            {title}
          </label>
        )}
        <p id={`${id}-body`} className="mt-1 text-sm text-muted-foreground">
          {body}
        </p>
      </div>
      {alwaysOn ? (
        <span className="shrink-0 text-sm font-medium text-muted-foreground">{alwaysOn}</span>
      ) : (
        <input
          id={id}
          type="checkbox"
          role="switch"
          aria-describedby={`${id}-body`}
          checked={checked}
          onChange={(e) => onChange?.(e.target.checked)}
          className="mt-0.5 size-5 shrink-0 cursor-pointer accent-primary"
        />
      )}
    </li>
  );
}
