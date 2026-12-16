import presentation from "./config/presentation.json";

export function formatFriendlyTime(value: string): string {
  return new Intl.DateTimeFormat("en-US", {
    timeZone: presentation.demo.timeZone,
    hour: "numeric",
    minute: "2-digit"
  }).format(new Date(value));
}

export function formatUtcTime(value: string): string {
  return `${value.slice(11, 16)} UTC`;
}

export function compactFingerprint(value: string | undefined): string {
  if (!value) return "Available from live replay";
  const digest = value.replace("sha256:", "");
  return `${digest.slice(0, 10)}…${digest.slice(-8)}`;
}

export function stateTokens(value: string): string[] {
  return value.split("+").filter(Boolean);
}

export function hostLabel(sourceUrl: string): string {
  try {
    return new URL(sourceUrl).hostname.replace(".example.invalid", "");
  } catch {
    return "source";
  }
}
