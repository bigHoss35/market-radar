import { describe, expect, it } from "vitest";
import type { SessionOperationsCheck, SessionOperationsStatus } from "../types";
import { sessionPreparationAction } from "./SessionOperationsPanel";

const credentialsReady: SessionOperationsCheck = {
  control_id: "MR-OPS-KEYCHAIN-001",
  label: "Credentials",
  status: "pass",
  critical: true,
  observation: "An atomic Keychain pair is configured."
};

function makeStatus(
  overrides: Partial<SessionOperationsStatus> = {}
): SessionOperationsStatus {
  return {
    state: "ready",
    checks: [credentialsReady],
    live_market: { running: false },
    recorder: { owned_session_date: null },
    last_preflight: null,
    ...overrides
  } as unknown as SessionOperationsStatus;
}

describe("session preparation action", () => {
  it("opens setup when the credential boundary has not passed", () => {
    const status = makeStatus({
      state: "blocked",
      checks: [{ ...credentialsReady, status: "fail" }]
    });

    expect(sessionPreparationAction(status, "live").kind).toBe("setup");
    expect(sessionPreparationAction(status, "live").label).toBe("Connect Alpaca");
  });

  it("reveals the first critical blocker after credentials", () => {
    const status = makeStatus({
      state: "blocked",
      checks: [
        credentialsReady,
        {
          control_id: "MR-OPS-IDENTITY-001",
          label: "Security identity",
          status: "fail",
          critical: true,
          observation: "The reviewed identity snapshot is stale."
        }
      ]
    });

    expect(sessionPreparationAction(status, "live")).toMatchObject({
      kind: "review",
      label: "See what to fix",
      note: "Stock list needs attention."
    });
  });

  it("offers only the fictional connection rehearsal when stream proof is pending", () => {
    const action = sessionPreparationAction(
      makeStatus({ state: "ready-with-pending-stream-proof" }),
      "live"
    );

    expect(action.kind).toBe("rehearsal");
    expect(action.label).toBe("Run safe test");
    expect(action.note).toBe("Alpaca test data only. No trades.");
  });

  it("routes an active observer to its existing session", () => {
    const status = makeStatus({
      live_market: { running: true } as SessionOperationsStatus["live_market"]
    });

    expect(sessionPreparationAction(status, "live").kind).toBe("active-session");
    expect(sessionPreparationAction(status, "live").label).toBe("Open");
  });

  it("saves a new readiness record only after all boundaries pass", () => {
    const action = sessionPreparationAction(makeStatus(), "live");

    expect(action).toMatchObject({ kind: "save", label: "Save check" });
    expect(action.note).toBe("Keeps a dated record.");
  });
});
