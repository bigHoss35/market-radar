import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { resolveSecurityMaster } from "../api";
import type { IdentityResolution } from "../types";
import fields from "../config/identity-fields.json";
import { IdentityEvidence } from "./IdentityEvidence";

async function fixture() {
  const result = structuredClone(await resolveSecurityMaster("snapshot", "XYZF"));
  const field = result.field_projection!.fields[0]!;
  field.agreement = "conflict";
  result.field_projection!.conflict_count = 1;
  field.evidence.push({ ...field.evidence[0]!, provider_id: "test-source", value: "A different fictional name", claim_id: "test-claim", receipt_id: "test-receipt", snapshot_id: "test-snapshot", known_from_utc: "2026-12-16T14:30:00.123456Z" });
  return result;
}

describe("one field, then its evidence", () => {
  it("keeps every configured field tied to a distinct arbitration rule", async () => {
    const resolution = await fixture();
    for (const item of Object.values(fields)) expect(Array.isArray(resolution.policy[item.policy as keyof IdentityResolution["policy"]])).toBe(true);
    expect(new Set(Object.values(fields).map((item) => item.policy)).size).toBe(6);
  });

  it("preserves disagreements, exact timestamps and identifiers without fabricating source joins", async () => {
    const resolution = await fixture();
    const before = JSON.stringify(resolution);
    render(<IdentityEvidence resolution={resolution} />);
    expect(screen.queryByText("A different fictional name")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Company name Sources disagree/ }));
    expect(screen.getByRole("heading", { name: "Company name" })).toHaveFocus();
    expect(screen.queryByText("test-claim")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Compare source claims" }));
    const claims = within(screen.getByRole("navigation", { name: "Source claims" }));
    expect(claims.getAllByRole("button")).toHaveLength(2);
    expect(claims.getByText("Supports selected value")).toBeInTheDocument();
    fireEvent.click(claims.getByRole("button", { name: /test-source/ }));
    expect(screen.getByText("2026-12-16T14:30:00.123456Z")).toBeInTheDocument();
    expect(screen.getByText("test-claim")).toBeInTheDocument();
    expect(screen.getByText("test-receipt")).toBeInTheDocument();
    expect(screen.getByText("test-snapshot")).toBeInTheDocument();
    expect(screen.getByText("Not included in this response")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "← Source claims" }));
    fireEvent.click(screen.getByRole("button", { name: "← Company name" }));
    fireEvent.click(screen.getByRole("button", { name: "See the selection rule" }));
    expect(screen.getByText(resolution.policy.fingerprint)).toBeInTheDocument();
    expect(screen.getByText(resolution.resolution_id)).toBeInTheDocument();
    expect(screen.getByText(resolution.knowledge_at_utc)).toBeInTheDocument();
    expect(JSON.stringify(resolution)).toBe(before);
  });

  it("shows the actual claim source only with matching provenance identifiers", async () => {
    const result = await fixture();
    render(<IdentityEvidence resolution={result} />);
    fireEvent.click(screen.getByRole("button", { name: /Company name Sources disagree/ }));
    fireEvent.click(screen.getByRole("button", { name: "Compare source claims" }));
    fireEvent.click(screen.getByRole("button", { name: /Fictional demo Supports selected/ }));
    expect(screen.getByText(result.selected!.source_url)).toBeInTheDocument();
  });

  it.each(["ambiguous", "unresolved", "not-known-at-cutoff"] as const)("does not invent a truth surface for %s", async (status) => {
    const resolution = await fixture();
    resolution.status = status;
    resolution.selected = null;
    render(<IdentityEvidence resolution={resolution} />);
    expect(screen.queryByRole("region")).not.toBeInTheDocument();
  });

  it("leaves unknown values and missing evidence visibly unknown", async () => {
    const resolution = await fixture();
    resolution.field_projection!.fields[0] = { field: "company_name", selected_value: null, selected_provider: null, agreement: "unknown", evidence: [] };
    render(<IdentityEvidence resolution={resolution} />);
    fireEvent.click(screen.getByRole("button", { name: /Company name Not supplied Unknown/ }));
    expect(screen.getByText("No value selected. Not supplied.")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Compare source claims" }));
    expect(screen.getByText("No source evidence was returned for this field.")).toBeInTheDocument();
  });
});
