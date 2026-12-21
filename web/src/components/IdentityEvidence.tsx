import { useEffect, useRef, useState } from "react";
import fields from "../config/identity-fields.json";
import type { IdentityFieldDecision, IdentityFieldEvidence, IdentityResolution } from "../types";
import "../identity-evidence.css";

const agreements = { agreed: "Sources agree", "single-source": "One source", conflict: "Sources disagree", unknown: "Not supplied" };
type View = "fields" | "field" | "claims" | "receipt" | "policy";

/** Read-only inspection of the resolver response. Never re-arbitrate in the UI. */
export function IdentityEvidence({ resolution }: { resolution: IdentityResolution }) {
  const [view, setView] = useState<View>("fields");
  const [field, setField] = useState<IdentityFieldDecision | null>(null);
  const [claim, setClaim] = useState<IdentityFieldEvidence | null>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const previous = useRef(view);
  useEffect(() => {
    if (view !== previous.current) heading.current?.focus();
    previous.current = view;
  }, [view]);
  const projection = resolution.field_projection;
  if (!projection || !resolution.selected || resolution.status !== "resolved-provisional") return null;
  const metadata = field ? fields[field.field] : null;
  const priority = metadata ? resolution.policy[metadata.policy as keyof IdentityResolution["policy"]] as string[] : [];
  // Join provenance only by the actual claim, receipt and snapshot identifiers.
  const record = claim ? resolution.candidates.find((item) => item.claim_id === claim.claim_id && item.snapshot_id === claim.snapshot_id && item.receipt_id === claim.receipt_id) : null;
  const title = view === "fields" ? "Our current view" : view === "policy" ? "The rule behind this field" : view === "receipt" ? "Where this claim came from" : metadata!.label;

  return <section className="identity-evidence" aria-label="Projected fields and evidence">
    {view !== "fields" && <button className="text-action" type="button" onClick={() => setView(view === "receipt" ? "claims" : view === "field" ? "fields" : "field")}>← {view === "receipt" ? "Source claims" : view === "field" ? "All fields" : metadata!.label}</button>}
    <h4 ref={heading} tabIndex={-1}>{title}</h4>
    {view === "fields" ? <>
      <p>Choose one field to follow its evidence.</p>
      <nav className="identity-field-menu" aria-label="Projected fields">
        {projection.fields.map((item) => <button key={item.field} type="button" onClick={() => { setField(item); setClaim(null); setView("field"); }}>
          <span>{fields[item.field].label}<small>{agreements[item.agreement]}</small></span><strong>{displayValue(item.selected_value)}</strong><span aria-hidden="true">↗</span>
        </button>)}
      </nav>
      {projection.fields.length === 0 && <p>No projected fields were returned.</p>}
    </> : view === "field" ? <>
      <p className="identity-projected-value">{displayValue(field!.selected_value)}</p>
      <p>{field!.selected_value === null ? "No value selected." : "Selected by policy, not proven true."} {agreements[field!.agreement]}.</p>
      <button className="thread-action" type="button" onClick={() => setView("claims")}>Compare source claims<span aria-hidden="true">↗</span></button>
      <button className="text-action" type="button" onClick={() => setView("policy")}>See the selection rule</button>
    </> : view === "claims" ? <>
      <p>All returned claims stay here, including those not selected.</p>
      <nav className="identity-field-menu" aria-label="Source claims">
        {field!.evidence.map((item, index) => <button key={`${item.claim_id}:${item.snapshot_id}:${index}`} type="button" onClick={() => { setClaim(item); setView("receipt"); }}>
          <span>{providerName(item.provider_id)}<small>{field!.selected_value !== null && item.provider_id === field!.selected_provider && item.value === field!.selected_value ? "Supports selected value" : "Retained claim"}</small></span>
          <strong>{displayValue(item.value)}</strong><span aria-hidden="true">↗</span>
        </button>)}
      </nav>
      {field!.evidence.length === 0 && <p>No source evidence was returned for this field.</p>}
    </> : view === "receipt" ? <>
      <dl>
        <dt>Source</dt><dd>{providerName(claim!.provider_id)}</dd>
        <dt>Claimed value</dt><dd>{displayValue(claim!.value)}</dd>
        <dt>Known from (UTC)</dt><dd><time dateTime={claim!.known_from_utc}>{claim!.known_from_utc}</time></dd>
        <dt>Source publication time</dt><dd>Not supplied</dd>
        <dt>Source URL</dt><dd>{record?.source_url ?? "Not included in this response"}</dd>
        <dt>Claim ID</dt><dd><code>{claim!.claim_id}</code></dd>
        <dt>Receipt ID</dt><dd><code>{claim!.receipt_id}</code></dd>
        <dt>Snapshot ID</dt><dd><code>{claim!.snapshot_id}</code></dd>
      </dl>
      <p>Known from means received here—not when the claim became true.</p>
    </> : <>
      <p>The server applies this field’s source order. The browser only displays its result.</p>
      <ol className="identity-priority">{priority.map((provider) => <li key={provider}>{providerName(provider)}</li>)}</ol>
      <dl>
        <dt>Selected source</dt><dd>{field!.selected_provider ? providerName(field!.selected_provider) : "None"}</dd>
        <dt>Knowledge cutoff (UTC)</dt><dd><time dateTime={resolution.knowledge_at_utc}>{resolution.knowledge_at_utc}</time></dd>
        <dt>Policy version</dt><dd>{resolution.policy.version}</dd>
        <dt>Policy fingerprint</dt><dd><code>{resolution.policy.fingerprint}</code></dd>
        <dt>Resolution fingerprint</dt><dd><code>{resolution.resolution_id}</code></dd>
        <dt>Snapshot eligibility</dt><dd>{resolution.policy.knowledge_time_rule}</dd>
        <dt>Disagreement rule</dt><dd>{resolution.policy.conflict_action}</dd>
      </dl>
    </>}
  </section>;
}

function displayValue(value: string | null): string {
  if (value === null || value === "") return "Unknown";
  if (value === "true") return "Yes";
  if (value === "false") return "No";
  return value;
}

function providerName(provider: string): string {
  return ({ "sec-edgar-company-tickers-exchange": "SEC", "alpaca-paper-assets": "Alpaca", "fictional-market-session": "Fictional demo" } as Record<string, string>)[provider] ?? provider;
}
