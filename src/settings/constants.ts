export const IDLE_PRESETS: Array<{ label: string; value: number | null }> = [
  { label: "10 seconds", value: 10 },
  { label: "30 seconds", value: 30 },
  { label: "1 minute (Recommended)", value: 60 },
  { label: "5 minutes", value: 300 },
  { label: "Unload immediately", value: 0 },
  { label: "Always loaded", value: null },
];

export const HISTORY_RETENTION_OPTIONS: Array<{
  label: string;
  value: "off" | "days1" | "days5" | "days30" | "forever";
}> = [
  { label: "Off (Don't save history)", value: "off" },
  { label: "Keep for 24 hours", value: "days1" },
  { label: "Keep for 5 days", value: "days5" },
  { label: "Keep for 30 days (Default)", value: "days30" },
  { label: "Keep forever", value: "forever" },
];

export const SUPPORTED_LANGUAGES = [
  "English",
  "Spanish",
  "French",
  "German",
  "Portuguese",
  "Italian",
  "Chinese",
  "Japanese",
  "Korean",
  "Dutch",
  "Russian",
  "Polish",
  "Arabic",
  "Hindi",
];

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB"];
  let idx = 0;
  let value = bytes;
  while (value >= 1024 && idx < units.length - 1) {
    value /= 1024;
    idx++;
  }
  return `${value >= 100 || idx === 0 ? value.toFixed(0) : value.toFixed(1)} ${units[idx]}`;
}
