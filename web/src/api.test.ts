import { describe, expect, it } from "vitest";
import { levelFromQuestion } from "./api";
import { fictionalBundleAt } from "./data/fictionalDemo";

describe("presentation contract", () => {
  it("routes ordinary questions to a bounded explanation layer", () => {
    expect(levelFromQuestion("Why did this happen?")).toBe("evidence");
    expect(levelFromQuestion("Did the sources agree?")).toBe("fusion");
    expect(levelFromQuestion("Can I verify the fingerprint?")).toBe("audit");
    expect(levelFromQuestion("What is this?")).toBe("overview");
  });

  it("releases fictional evidence only by knowledge time", () => {
    const early = fictionalBundleAt("2026-12-16T14:30:01.000Z");
    const final = fictionalBundleAt("2026-12-16T14:34:01.000Z");
    expect(early.explanation.evidence).toHaveLength(1);
    expect(early.explanation.semantic_state).toBe("market-observed");
    expect(final.explanation.evidence).toHaveLength(3);
    expect(final.fusion.projections.find((item) => item.field === "issuer_status"))
      .toMatchObject({ conflicting_values: true, selected_value: "operating" });
  });
});
