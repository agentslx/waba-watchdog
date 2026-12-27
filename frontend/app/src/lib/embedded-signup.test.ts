import { describe, expect, it } from "vitest";
import { parseSessionInfo } from "./embedded-signup";

const META = "https://www.facebook.com";
const finish = { type: "WA_EMBEDDED_SIGNUP", event: "FINISH", data: { waba_id: "1001", phone_number_id: "2001" }, version: 3 };

describe("parseSessionInfo", () => {
  it("reads the WABA and Phone Number ids of a finished signup, as object or JSON string", () => {
    const expected = { event: "finish", wabaId: "1001", phoneNumberId: "2001" };
    expect(parseSessionInfo({ origin: META, data: finish })).toEqual(expected);
    expect(parseSessionInfo({ origin: "https://web.facebook.com", data: JSON.stringify(finish) })).toEqual(expected);
    expect(
      parseSessionInfo({ origin: META, data: { ...finish, event: "FINISH_ONLY_WABA", data: { waba_id: "1001" } } }),
    ).toEqual({ event: "finish", wabaId: "1001" });
  });

  it("ignores messages from other origins or of other types", () => {
    expect(parseSessionInfo({ origin: "https://evil.example", data: finish })).toBeNull();
    expect(parseSessionInfo({ origin: META, data: { type: "OTHER" } })).toBeNull();
    expect(parseSessionInfo({ origin: META, data: "not json" })).toBeNull();
    expect(parseSessionInfo({ origin: META, data: null })).toBeNull();
  });

  it("reports cancel and error, and treats a finish without a valid WABA id as an error", () => {
    expect(
      parseSessionInfo({ origin: META, data: { type: "WA_EMBEDDED_SIGNUP", event: "CANCEL", data: { current_step: "PHONE_NUMBER_SETUP" } } }),
    ).toEqual({ event: "cancel", step: "PHONE_NUMBER_SETUP" });
    expect(parseSessionInfo({ origin: META, data: { type: "WA_EMBEDDED_SIGNUP", event: "ERROR", data: {} } })).toEqual({
      event: "error",
    });
    expect(parseSessionInfo({ origin: META, data: { ...finish, data: { waba_id: "../x" } } })).toEqual({ event: "error" });
  });
});
