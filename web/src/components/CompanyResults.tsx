import { useState } from "react";
import { TopicExplorer } from "./TopicExplorer";
import design from "../config/workspace-design.json";
import type { SecurityMasterEntry } from "../types";

/** A bounded visual window over the returned claims, not a complete catalog. */
export function CompanyResults({ entries }: { entries: SecurityMasterEntry[] }) {
  const batch = Math.max(1, Math.min(20, Math.floor(design.companyRevealCount)));
  const [visible, setVisible] = useState(batch);
  if (!entries.length) return <p className="plain-note">No provider claim matched that search.</p>;

  return <TopicExplorer
    menuLabel="Saved company claims"
    backLabel="All companies"
    topics={entries.slice(0, visible).map((entry) => ({
      id: entry.claim_id,
      label: entry.company_name,
      hint: `${entry.symbol} · ${entry.exchange}`,
      content: <div className="company-record">
        <p className="plain-note">{entry.source_claim_count > 1 ? `${entry.source_claim_count} source claims` : "Source claim"} · {entry.exchange}</p>
        <dl className="detail-list">
          <div><dt>Company claim</dt><dd><code>{entry.issuer_id}</code></dd></div>
          <div><dt>Projected security</dt><dd><code>{entry.security_id}</code></dd></div>
          <div><dt>Projected listing</dt><dd><code>{entry.listing_id}</code></dd></div>
          <div><dt>Time-bounded symbol</dt><dd><code>{entry.symbol_assignment_id}</code></dd></div>
          {entry.asset_id && <div><dt>Alpaca asset</dt><dd><code>{entry.asset_id}</code></dd></div>}
        </dl>
        <p className="plain-note">
          {entry.cik ? `SEC CIK ${entry.cik}. ` : ""}
          {entry.asset_status ? `Asset status ${entry.asset_status}. ` : ""}
          {entry.tradable !== null ? `Tradable at Alpaca: ${entry.tradable ? "yes" : "no"}. ` : ""}
          This projection has not been promoted to canonical truth.
        </p>
      </div>
    }))}
    menuFooter={entries.length > batch && <div className="quiet-list-footer">
      <p>{Math.min(visible, entries.length)} of {entries.length} loaded claims. Search to narrow.</p>
      {visible < entries.length && <button className="text-action" type="button" onClick={() => setVisible((count) => count + batch)}>Show more companies</button>}
    </div>}
  />;
}
