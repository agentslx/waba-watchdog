// Rate Card versions over the MSW fake `spend` API: history with status,
// one version's rates, upload with effective date, refused CSV with its line.
import { ADMIN_MESSAGES, type AdminLocale } from "@waba/i18n";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setupServer } from "msw/node";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { MockApi } from "../test/mock-api";
import { App } from "./app";
import { LOCALE_STORAGE_KEY } from "./i18n";
import { DEV_AUTH_STORAGE_KEY, devIdentity } from "./lib/auth/dev-token";

let api = new MockApi();
const server = setupServer();
beforeAll(() => server.listen({ onUnhandledFrame: "error" }));
afterEach(() => server.resetHandlers());
afterAll(() => server.close());

function start(path: string, locale: AdminLocale = "en") {
  api = new MockApi();
  server.use(...api.handlers());
  window.localStorage.setItem(LOCALE_STORAGE_KEY, locale);
  window.localStorage.setItem(DEV_AUTH_STORAGE_KEY, JSON.stringify(devIdentity("op@watchdog.example", true)));
  window.history.replaceState(null, "", path);
  return api;
}

const en = ADMIN_MESSAGES.en;
const vi = ADMIN_MESSAGES.vi;

const HEADER = "market,countries,currency,marketing,utility,authentication,authentication_international";
const csvFile = (rows: string[]) => new File([[HEADER, ...rows].join("\n")], "rates.csv", { type: "text/csv" });

describe("Rate Card", () => {
  it("lists versions newest first with their status and opens one with its rates", async () => {
    const api = start("/rate-cards");
    api.seedRateCard("2026-10-01");
    api.seedRateCard("2027-03-01", { id: "2027-03-01.1", source: "upload", uploaded_by: { id: "u", email: "op@watchdog.example" } });
    render(<App />);
    const user = userEvent.setup();

    const table = await screen.findByRole("table", { name: en.rateCards.tableLabel });
    const rows = within(table).getAllByRole("row").slice(1);
    expect(rows).toHaveLength(2);
    expect(within(rows[0]!).getByText(en.rateCards.status.scheduled)).toBeInTheDocument();
    expect(within(rows[0]!).getByText("op@watchdog.example")).toBeInTheDocument();
    expect(within(rows[1]!).getByText(en.rateCards.status.active)).toBeInTheDocument();
    expect(within(rows[1]!).getByText(en.rateCards.source.repo)).toBeInTheDocument();
    expect(within(rows[1]!).getByText("3 Markets, 3 countries")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Open the Rate Card version effective from Oct 1, 2026" }));
    const drawer = await screen.findByRole("dialog", { name: en.rateCards.detailTitle });
    const rates = await within(drawer).findByRole("table", { name: en.rateCards.ratesLabel });
    const brazil = within(rates).getByRole("row", { name: /Brazil/ });
    expect(within(brazil).getByText("BR")).toBeInTheDocument();
    expect(within(brazil).getByText("$0.0625")).toBeInTheDocument();
    expect(within(brazil).getAllByText("$0.0068")).toHaveLength(2);
    const other = within(rates).getByRole("row", { name: /Other/ });
    expect(within(other).getByText(en.rateCards.everyOtherCountry)).toBeInTheDocument();
    expect(within(other).getAllByText(en.rateCards.noRate)).toHaveLength(4);
    expect(within(drawer).getByText(en.rateCards.fields.system)).toBeInTheDocument();
  });

  it("uploads a version with an effective date and shows it in the history", async () => {
    const api = start("/rate-cards");
    api.seedRateCard("2026-10-01");
    render(<App />);
    const user = userEvent.setup();
    await screen.findByRole("table", { name: en.rateCards.tableLabel });

    await user.click(screen.getByRole("button", { name: en.rateCards.upload }));
    const form = await screen.findByRole("dialog", { name: en.rateCards.uploadTitle });
    await user.type(within(form).getByLabelText(en.rateCards.dateLabel), "2027-04-01");
    await user.upload(within(form).getByLabelText(en.rateCards.fileLabel), csvFile(["Brazil,BR,USD,0.07,0.008,0.008,", "Other,*,USD,0.06,,,"]));
    await user.type(within(form).getByLabelText(en.rateCards.reasonLabel), "Meta April card");
    await user.click(within(form).getByRole("button", { name: en.rateCards.submit }));

    const detail = await screen.findByRole("dialog", { name: en.rateCards.detailTitle });
    expect(await within(detail).findByText("Version effective from Apr 1, 2027 uploaded.")).toBeInTheDocument();
    expect(within(detail).getByText("Meta April card")).toBeInTheDocument();
    expect(within(detail).getByText("$0.07")).toBeInTheDocument();
    expect(api.audit.at(-1)).toMatchObject({ action: "spend.rate_card.uploaded", target: "rate_card.2027-04-01", reason: "Meta April card" });

    await user.keyboard("{Escape}");
    const table = await screen.findByRole("table", { name: en.rateCards.tableLabel });
    const rows = within(table).getAllByRole("row").slice(1);
    expect(rows).toHaveLength(2);
    expect(within(rows[0]!).getByText(en.rateCards.status.scheduled)).toBeInTheDocument();
    expect(within(rows[0]!).getByText(en.rateCards.source.upload)).toBeInTheDocument();
  });

  it("checks the form first, then shows the refused CSV line from the server", async () => {
    start("/rate-cards?open=new");
    render(<App />);
    const user = userEvent.setup();
    const form = await screen.findByRole("dialog", { name: en.rateCards.uploadTitle });

    await user.click(within(form).getByRole("button", { name: en.rateCards.submit }));
    expect(within(form).getByText(en.rateCards.dateRequired)).toBeInTheDocument();
    expect(within(form).getByText(en.rateCards.fileRequired)).toBeInTheDocument();

    await user.type(within(form).getByLabelText(en.rateCards.dateLabel), "2027-04-01");
    await user.upload(within(form).getByLabelText(en.rateCards.fileLabel), csvFile(["Brazil,BR,USD,0.07,,,", "Chile,CL,USD,cheap,,,"]));
    await user.click(within(form).getByRole("button", { name: en.rateCards.submit }));
    expect(await within(form).findByRole("alert")).toHaveTextContent(`Line 3: ${en.rateCards.problems.rate}`);
  });

  it("speaks Vietnamese", async () => {
    const api = start("/rate-cards", "vi");
    api.seedRateCard("2026-10-01");
    render(<App />);
    expect(await screen.findByRole("heading", { name: vi.rateCards.title, level: 1 })).toBeInTheDocument();
    const table = await screen.findByRole("table", { name: vi.rateCards.tableLabel });
    expect(within(table).getByText(vi.rateCards.status.active)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: vi.nav["rate-cards"] })).toHaveAttribute("aria-current", "page");
  });
});
