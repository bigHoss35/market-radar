import presentation from "./config/presentation.json";
import {
  defaultFusionPolicyText,
  fictionalBundleAt,
  initialRuntimeConfig
} from "./data/fictionalDemo";
import type {
  ConfigAuditEntry,
  ConfigValidationResponse,
  DemoBundle,
  DisclosureLevel,
  ExplanationResponse,
  FusionResponse,
  ManifestResponse,
  RuntimeConfigResponse
} from "./types";

const apiBase = import.meta.env.VITE_API_BASE ?? "";
const forceDemo = import.meta.env.VITE_FORCE_DEMO === "true";

let previewConfig = structuredClone(initialRuntimeConfig);
let previewFusionPolicy = defaultFusionPolicyText;

export async function loadInitialBundle(): Promise<DemoBundle> {
  if (forceDemo) {
    return fictionalBundleAt(
      presentation.demo.finalTime,
      previewFusionPolicy,
      previewConfig
    );
  }
  try {
    const query = temporalQuery(
      presentation.demo.entityId,
      presentation.demo.finalTime
    );
    const [explanation, fusion, manifest] = await Promise.all([
      fetchJson<ExplanationResponse>(`/v1/explanation?${query}`),
      fetchJson<FusionResponse>(`/v1/fusion?${query}`),
      fetchJson<ManifestResponse>("/v1/manifest")
    ]);
    const runtimeConfig = await fetchJson<RuntimeConfigResponse>("/v1/config").catch(
      () => ({
        ...structuredClone(initialRuntimeConfig),
        editable: false,
        scope: "server-runtime" as const
      })
    );
    return { mode: "live", explanation, fusion, manifest, runtimeConfig };
  } catch {
    return fictionalBundleAt(
      presentation.demo.finalTime,
      previewFusionPolicy,
      previewConfig
    );
  }
}

export async function loadMoment(
  at: string,
  currentMode: DemoBundle["mode"]
): Promise<Pick<DemoBundle, "explanation" | "fusion">> {
  if (forceDemo || currentMode === "snapshot") {
    const bundle = fictionalBundleAt(at, previewFusionPolicy, previewConfig);
    return { explanation: bundle.explanation, fusion: bundle.fusion };
  }
  const query = temporalQuery(presentation.demo.entityId, at);
  const [explanation, fusion] = await Promise.all([
    fetchJson<ExplanationResponse>(`/v1/explanation?${query}`),
    fetchJson<FusionResponse>(`/v1/fusion?${query}`)
  ]);
  return { explanation, fusion };
}

export async function validateConfig(
  kind: ConfigValidationResponse["kind"],
  text: string,
  mode: DemoBundle["mode"]
): Promise<ConfigValidationResponse> {
  if (forceDemo || mode === "snapshot") {
    return validatePreview(kind, text);
  }
  return fetchJson<ConfigValidationResponse>(`/v1/config/${kind}/validate`, {
    method: "POST",
    headers: { "Content-Type": "text/plain; charset=utf-8" },
    body: text
  });
}

export async function activateConfig(
  kind: ConfigValidationResponse["kind"],
  text: string,
  baseFingerprint: string,
  mode: DemoBundle["mode"]
): Promise<RuntimeConfigResponse> {
  if (forceDemo || mode === "snapshot") {
    const validation = await validatePreview(kind, text);
    if (!validation.valid) {
      throw new Error(validation.messages.join(" "));
    }
    const prior =
      kind === "fusion-policy"
        ? previewConfig.fusion_policy.fingerprint
        : kind === "state-machine"
          ? previewConfig.state_machine.fingerprint
          : `runtime-workers:${previewConfig.max_workers}`;
    previewConfig.revision += 1;
    if (kind === "fusion-policy") {
      previewFusionPolicy = text;
      previewConfig.fusion_policy = {
        fingerprint: validation.candidate_fingerprint,
        version: configValue(text, "policy_version") ?? "1.0.0",
        text
      };
    } else if (kind === "state-machine") {
      previewConfig.state_machine = {
        fingerprint: validation.candidate_fingerprint,
        version: configValue(text, "state_machine_version") ?? "1.0.0",
        text
      };
    } else {
      previewConfig.max_workers = Number(configValue(text, "max_workers"));
    }
    const entry: ConfigAuditEntry = {
      revision: previewConfig.revision,
      kind,
      prior_fingerprint: prior,
      active_fingerprint: validation.candidate_fingerprint,
      activated_at_utc: new Date().toISOString(),
      actor: "browser-preview"
    };
    previewConfig.audit = [...previewConfig.audit, entry];
    return structuredClone(previewConfig);
  }
  const params = new URLSearchParams({
    base: baseFingerprint,
    at: new Date().toISOString()
  });
  return fetchJson<RuntimeConfigResponse>(`/v1/config/${kind}?${params}`, {
    method: "PUT",
    headers: { "Content-Type": "text/plain; charset=utf-8" },
    body: text
  });
}

export function levelFromQuestion(question: string): DisclosureLevel {
  const normalized = question.toLowerCase();
  if (/audit|verify|fingerprint|reproduce/.test(normalized)) return "audit";
  if (/source|agree|conflict|combine|truth/.test(normalized)) return "fusion";
  if (/why|evidence|change|happen/.test(normalized)) return "evidence";
  return "overview";
}

async function validatePreview(
  kind: ConfigValidationResponse["kind"],
  text: string
): Promise<ConfigValidationResponse> {
  const messages: string[] = [];
  if (text.length === 0 || text.length > 16_384) {
    messages.push("The configuration must be between 1 and 16,384 characters.");
  }
  if (kind === "fusion-policy") {
    const rule = configValue(text, "field.issuer_status");
    if (
      rule !== "FilingObservation>BroadcastObservation" &&
      rule !== "BroadcastObservation>FilingObservation"
    ) {
      messages.push("Choose either the filing or broadcast as the first source.");
    }
  }
  if (kind === "runtime") {
    const workers = Number(configValue(text, "max_workers"));
    if (!Number.isInteger(workers) || workers < 1 || workers > 32) {
      messages.push("Background work must stay between 1 and 32 workers.");
    }
  }
  if (kind === "state-machine") {
    const required = [
      "TradeObservation=market-observed",
      "FilingObservation=filing-evidence-available",
      "BroadcastObservation=attention-observed"
    ];
    if (!required.every((line) => text.includes(line))) {
      messages.push("A state mapping conflicts with the current ontology contract.");
    }
  }
  const fingerprint = await sha256Identifier(text);
  return {
    valid: messages.length === 0,
    kind,
    candidate_fingerprint: fingerprint,
    affected_projection_count: kind === "fusion-policy" ? 1 : 0,
    affected_state_count: kind === "state-machine" ? 1 : 0,
    messages: messages.length === 0 ? ["All semantic and safety checks passed."] : messages
  };
}

async function sha256Identifier(value: string): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(value));
  return `sha256:${Array.from(new Uint8Array(digest), (byte) =>
    byte.toString(16).padStart(2, "0")
  ).join("")}`;
}

function configValue(text: string, key: string): string | undefined {
  return text
    .split("\n")
    .map((line) => line.trim())
    .find((line) => line.startsWith(`${key}=`))
    ?.slice(key.length + 1);
}

function temporalQuery(entity: string, at: string): string {
  return new URLSearchParams({ entity, at }).toString();
}

async function fetchJson<T>(path: string, init?: RequestInit): Promise<T> {
  const response = await fetch(`${apiBase}${path}`, {
    ...init,
    headers: { Accept: "application/json", ...init?.headers }
  });
  if (!response.ok) {
    const detail = await response.text();
    throw new Error(detail || `Request failed with status ${response.status}`);
  }
  return (await response.json()) as T;
}
