import { expect, it } from "vitest";
import { MESSAGING_SETUPS, recommendDataMode } from "./data-mode";

it("connects every setup in Polling mode first", () => {
  for (const setup of MESSAGING_SETUPS) expect(recommendDataMode(setup).mode).toBe("polling");
});

it("offers a later webhook only to direct Cloud API users", () => {
  expect(recommendDataMode("direct").webhookLater).toBe(true);
  expect(recommendDataMode("bsp").webhookLater).toBe(false);
  expect(recommendDataMode("unsure").webhookLater).toBe(false);
});
