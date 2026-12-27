// Discount Codes and the founding-member offer over the MSW fake billing API.
import { ADMIN_MESSAGES, type AdminLocale } from "@saas-template/i18n";
import { render, screen, waitFor, within } from "@testing-library/react";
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

describe("Discount Codes", () => {
  it("creates a code in Paddle with Plans, expiry and a usage limit, then lists it", async () => {
    const api = start("/discounts");
    render(<App />);
    const user = userEvent.setup();
    expect(await screen.findByText(en.discounts.emptyTitle)).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: en.discounts.new }));
    const drawer = await screen.findByRole("dialog", { name: en.discounts.newTitle });
    await user.type(within(drawer).getByLabelText(en.discounts.codeLabel), "launch25");
    await user.type(within(drawer).getByLabelText(en.discounts.percentLabel), "25");
    await user.click(within(drawer).getByLabelText("Pro (annual)"));
    await user.click(within(drawer).getByLabelText("Agency (annual)"));
    await user.type(within(drawer).getByLabelText(en.discounts.expiresLabel), "2027-06-01");
    await user.type(within(drawer).getByLabelText(en.discounts.usageLimitLabel), "50");
    await user.selectOptions(within(drawer).getByLabelText(en.discounts.durationLabel), "repeat");
    await user.type(within(drawer).getByLabelText(en.discounts.intervalsLabel), "3");
    await user.type(within(drawer).getByLabelText(en.discounts.regionsLabel), "India launch");
    await user.click(within(drawer).getByRole("button", { name: en.discounts.create }));

    const detail = await screen.findByRole("dialog", { name: en.discounts.detailTitle });
    expect(await within(detail).findByText("Discount Code LAUNCH25 was created in Paddle.")).toBeInTheDocument();
    expect(api.discounts[0]).toMatchObject({
      code: "LAUNCH25",
      kind: "percentage",
      percent: 25,
      plans: [
        { plan: "pro", cycle: "annual" },
        { plan: "agency", cycle: "annual" },
      ],
      expires_at: Date.UTC(2027, 5, 1) / 1000,
      usage_limit: 50,
      recur: true,
      recurring_intervals: 3,
      regions_note: "India launch",
    });
    expect(api.audit.at(-1)).toMatchObject({ action: "billing.discount.created", target: "discount.LAUNCH25" });
    expect(within(detail).getByText("3 billing periods")).toBeInTheDocument();

    await user.keyboard("{Escape}");
    const table = await screen.findByRole("table", { name: en.discounts.tableLabel });
    expect(within(table).getByText("LAUNCH25")).toBeInTheDocument();
    expect(within(table).getByText("25% off")).toBeInTheDocument();
    expect(within(table).getByText("0 of 50")).toBeInTheDocument();
    expect(within(table).getByText("Pro (annual), Agency (annual)")).toBeInTheDocument();
  });

  it("checks the form before sending and shows server errors", async () => {
    const api = start("/discounts?open=new");
    api.seedDiscount("WELCOME20");
    render(<App />);
    const user = userEvent.setup();
    const drawer = await screen.findByRole("dialog", { name: en.discounts.newTitle });

    await user.type(within(drawer).getByLabelText(en.discounts.codeLabel), "BAD CODE");
    await user.selectOptions(within(drawer).getByLabelText(en.discounts.kindLabel), "flat");
    await user.type(within(drawer).getByLabelText(en.discounts.amountLabel), "0");
    await user.type(within(drawer).getByLabelText(en.discounts.usageLimitLabel), "x");
    await user.click(within(drawer).getByRole("button", { name: en.discounts.create }));
    expect(within(drawer).getByText(en.discounts.codeInvalid)).toBeInTheDocument();
    expect(within(drawer).getByText(en.discounts.amountInvalid)).toBeInTheDocument();
    expect(within(drawer).getByText(en.discounts.usageLimitInvalid)).toBeInTheDocument();
    expect(api.discounts).toHaveLength(1);

    const code = within(drawer).getByLabelText(en.discounts.codeLabel);
    await user.clear(code);
    await user.type(code, "welcome20");
    const amount = within(drawer).getByLabelText(en.discounts.amountLabel);
    await user.clear(amount);
    await user.type(amount, "9.50");
    await user.clear(within(drawer).getByLabelText(en.discounts.usageLimitLabel));
    await user.click(within(drawer).getByRole("button", { name: en.discounts.create }));
    expect(await within(drawer).findByRole("alert")).toHaveTextContent(en.errors.code_exists);
    expect(api.discounts).toHaveLength(1);
  });

  it("edits a code and expires it after a confirmation", async () => {
    const api = start("/discounts");
    const d = api.seedDiscount("SPRING", { usage_limit: 10, times_used: 4 });
    render(<App />);
    const user = userEvent.setup();

    await user.click(await screen.findByRole("button", { name: "Open Discount Code SPRING" }));
    const drawer = await screen.findByRole("dialog", { name: en.discounts.detailTitle });
    const percent = await within(drawer).findByLabelText(en.discounts.percentLabel);
    await user.clear(percent);
    await user.type(percent, "30");
    await user.click(within(drawer).getByRole("button", { name: en.discounts.save }));
    expect(await within(drawer).findByText("Changes to SPRING were saved in Paddle.")).toBeInTheDocument();
    expect(api.discounts[0]!.percent).toBe(30);
    expect(await within(drawer).findByText("30% off")).toBeInTheDocument();

    await user.type(within(drawer).getAllByLabelText(en.discounts.reasonLabel).at(-1)!, "Campaign over");
    await user.click(within(drawer).getByRole("button", { name: en.discounts.expire }));
    expect(within(drawer).getByText("Expire SPRING now? This cannot be undone.")).toBeInTheDocument();
    await user.click(within(drawer).getByRole("button", { name: en.discounts.expireConfirmButton }));
    expect(await within(drawer).findByText("SPRING has expired. Customers can no longer use it.")).toBeInTheDocument();
    expect(within(drawer).getByText(en.discounts.notActive)).toBeInTheDocument();
    expect(api.discounts[0]!.status).toBe("expired");
    expect(api.audit.at(-1)).toMatchObject({ action: "billing.discount.expired", target: `discount.${d.code}`, reason: "Campaign over" });
  });

  it("shows the expiry audit entry with its label", async () => {
    const api = start("/discounts?open=dsc_fake001");
    api.seedDiscount("SPRING");
    render(<App />);
    const user = userEvent.setup();
    const drawer = await screen.findByRole("dialog", { name: en.discounts.detailTitle });
    await user.click(await within(drawer).findByRole("button", { name: en.discounts.expire }));
    await user.click(within(drawer).getByRole("button", { name: en.discounts.expireConfirmButton }));
    await within(drawer).findByText(en.discounts.notActive);
    await user.keyboard("{Escape}");
    await user.click(screen.getByRole("link", { name: en.nav.audit }));
    const table = await screen.findByRole("table", { name: en.audit.tableLabel });
    expect(within(table).getByText(en.audit.actions.discountExpired)).toBeInTheDocument();
  });
});

describe("Founding-member offer", () => {
  it("sets up the Paddle discount once, then shows the counter", async () => {
    const api = start("/discounts");
    render(<App />);
    const user = userEvent.setup();
    const card = await screen.findByRole("region", { name: en.founding.title });
    expect(await within(card).findByText(en.founding.notSetUp)).toBeInTheDocument();
    await user.click(within(card).getByRole("button", { name: en.founding.setUp }));
    expect(await within(card).findByText(en.founding.setUpDone)).toBeInTheDocument();
    expect(await within(card).findByTestId("founding-claimed")).toHaveTextContent("0 of 100 seats claimed");
    expect(within(card).getByTestId("founding-remaining")).toHaveTextContent(/^100 seats/);
    expect(api.audit.at(-1)).toMatchObject({ action: "billing.founding.set_up" });
  });

  it("shows claimed and remaining seats, and seats over the limit", async () => {
    const api = start("/discounts");
    api.founding = { discount_id: "dsc_fakefounding000", claimed: 101 };
    render(<App />);
    const card = await screen.findByRole("region", { name: en.founding.title });
    expect(await within(card).findByTestId("founding-claimed")).toHaveTextContent("101 of 100 seats claimed");
    expect(within(card).getByTestId("founding-remaining")).toHaveTextContent(/^No seats/);
    expect(within(card).getByText(/^1 Workspace over the limit/)).toBeInTheDocument();
    expect(within(card).getByRole("meter", { name: en.founding.meterLabel })).toHaveAttribute("aria-valuenow", "100");
  });

  it("works in Vietnamese", async () => {
    const api = start("/discounts", "vi");
    api.founding = { discount_id: "dsc_fakefounding000", claimed: 42 };
    api.seedDiscount("TET2027", { kind: "flat", percent: null, amount_cents: 500, currency: "USD", status: "used_up" });
    render(<App />);
    expect(await screen.findByRole("heading", { level: 1, name: vi.discounts.title })).toBeInTheDocument();
    const card = screen.getByRole("region", { name: vi.founding.title });
    expect(await within(card).findByTestId("founding-claimed")).toHaveTextContent("Đã dùng 42 / 100 suất");
    expect(within(card).getByTestId("founding-remaining")).toHaveTextContent("Còn 58 suất");
    const table = await screen.findByRole("table", { name: vi.discounts.tableLabel });
    expect(within(table).getByText(vi.discounts.status.used_up)).toBeInTheDocument();
    await waitFor(() => expect(within(table).getByText(/^Giảm 5,00/)).toBeInTheDocument());
  });
});
