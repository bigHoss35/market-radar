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
    expect(sessionPreparationAction(status, "live").label).toBe("Open market data setup");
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
      title: "Security identity needs attention",
      label: "Review what needs attention"
    });
  });

  it("offers only the fictional connection rehearsal when stream proof is pending", () => {
    const action = sessionPreparationAction(
      makeStatus({ state: "ready-with-pending-stream-proof" }),
      "live"
    );

    expect(action.kind).toBe("rehearsal");
    expect(action.label).toBe("Test connection safely");
    expect(action.note).toContain("does not prove IEX entitlement");
  });

  it("routes an active observer to its existing session", () => {
    const status = makeStatus({
      live_market: { running: true } as SessionOperationsStatus["live_market"]
    });

    expect(sessionPreparationAction(status, "live").kind).toBe("active-session");
    expect(sessionPreparationAction(status, "live").label).toBe("View current session");
  });

  it("saves a new readiness record only after all boundaries pass", () => {
    const action = sessionPreparationAction(makeStatus(), "live");

    expect(action).toMatchObject({ kind: "save", label: "Save readiness" });
    expect(action.note).toContain("microsecond-timestamped");
  });
});
