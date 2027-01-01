// Action Webhook guide (ticket 26): advisory notice, headers, payload fields, the
// verification example and the n8n / Make recipes, in every locale.
import crypto from "node:crypto";
import { APP_LOCALES, APP_MESSAGES } from "@waba/i18n";
import { cleanup, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { renderIn } from "../../test/render";
import {
  ActionWebhookGuide,
  EXAMPLE_FREQUENCY_CAP,
  EXAMPLE_PAYLOAD,
  EXAMPLE_QUALITY,
  HEADERS,
  NODE_EXAMPLE,
} from "./action-webhook-guide";

afterEach(cleanup);

type Verify = (body: string, headers: Record<string, string>, secret: string) => boolean;

describe("ActionWebhookGuide", () => {
  for (const locale of APP_LOCALES) {
    it(`explains the webhook in ${locale}`, () => {
      const g = APP_MESSAGES[locale].actionWebhookGuide;
      renderIn(locale, <ActionWebhookGuide />);
      expect(screen.getByText(g.advisoryBody)).toBeInTheDocument();
      for (const title of [g.how.title, g.request.title, g.payload.title, g.verify.title, g.n8n.title, g.make.title])
        expect(screen.getByRole("heading", { name: title })).toBeInTheDocument();
      for (const h of HEADERS) expect(screen.getByText(h)).toBeInTheDocument();
      expect(screen.getByText("suggested_action")).toBeInTheDocument();
      expect(screen.getByText(g.payload.actions.pause)).toBeInTheDocument();
      expect(screen.getByLabelText(g.verify.example)).toHaveTextContent("timingSafeEqual");
      expect(screen.getByText(g.n8n.step2)).toBeInTheDocument();
      expect(screen.getByText(g.make.step1)).toBeInTheDocument();
      expect(screen.getByLabelText(g.payload.exampleQuality)).toHaveTextContent("quality_dropped_to_red");
      expect(screen.getByLabelText(g.payload.exampleFrequencyCap)).toHaveTextContent("frequency_cap_spike");
    });
  }

  it("the example payloads are valid JSON with the same scope fields", () => {
    const full = JSON.parse(EXAMPLE_PAYLOAD);
    const quality = JSON.parse(EXAMPLE_QUALITY);
    const frequencyCap = JSON.parse(EXAMPLE_FREQUENCY_CAP);
    expect(Object.keys(quality.scope)).toEqual(Object.keys(full.scope));
    expect(Object.keys(frequencyCap.scope)).toEqual(Object.keys(full.scope));
    expect(quality.suggested_action.target).toBe("phone_number");
    // A Frequency-Cap spike suggests pausing the whole WABA.
    expect(frequencyCap.suggested_action).toEqual({
      action: "pause",
      target: "waba",
      reason: "frequency_cap_spike",
    });
    expect(frequencyCap.alert.type).toBe("frequency_cap");
  });

  it("the Node.js example verifies a real signature and refuses changes and old timestamps", () => {
    const body = '{"a":1}';
    const secret = "whsec_test";
    const ts = String(Math.floor(Date.now() / 1000));
    const sig = "v1=" + crypto.createHmac("sha256", secret).update(`${ts}.${body}`).digest("hex");
    const src = NODE_EXAMPLE.replace('import crypto from "node:crypto";', "").replace("export function verifyWatchdog", "return function");
    const verify = new Function("crypto", "Buffer", src)(crypto, Buffer) as Verify;
    expect(verify(body, { "x-watchdog-timestamp": ts, "x-watchdog-signature": sig }, secret)).toBe(true);
    expect(verify('{"a":2}', { "x-watchdog-timestamp": ts, "x-watchdog-signature": sig }, secret)).toBe(false);
    expect(verify(body, { "x-watchdog-timestamp": ts, "x-watchdog-signature": sig }, "whsec_other")).toBe(false);
    const old = String(Number(ts) - 301);
    const oldSig = "v1=" + crypto.createHmac("sha256", secret).update(`${old}.${body}`).digest("hex");
    expect(verify(body, { "x-watchdog-timestamp": old, "x-watchdog-signature": oldSig }, secret)).toBe(false);
  });
});
