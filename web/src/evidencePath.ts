import config from "./config/evidence-path.json";

export type EvidenceDestination = "companies" | "evidence" | "collection" | "fusion" | "audit" | "models";

interface EvidenceStep {
  id: string;
  node: string;
  title: string;
  description: string;
  detail: string;
  action: string;
  destination: EvidenceDestination;
}

// Presentation links, not RDF edges or assertions about individual entities.
export const evidenceSteps = config.steps as EvidenceStep[];

export const evidenceDestinations: Record<EvidenceDestination, { path: string; level?: "evidence" | "fusion" | "audit" }> = {
  companies: { path: "explore/companies/open" },
  evidence: { path: "explore/saved/trace", level: "evidence" },
  collection: { path: "explore/collection/open" },
  fusion: { path: "explore/saved/trace", level: "fusion" },
  audit: { path: "explore/saved/trace", level: "audit" },
  models: { path: "explore/models/open" }
};
