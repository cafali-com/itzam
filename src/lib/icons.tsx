import { createUniqueId } from "solid-js";

export function ItzamGlyph(props: { size?: number }) {
  const s = () => props.size ?? 16;
  return (
    <svg width={s()} height={s()} viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M6.2 4.2H15.8C17.4 4.2 18.6 5.4 18.6 7V16.4H7.4C5.8 16.4 4.6 15.2 4.6 13.6V11.8C4.6 10.2 5.8 9 7.4 9H13.8V12.4"
        stroke="currentColor"
        stroke-width="2.4"
        stroke-linecap="square"
        stroke-linejoin="miter"
      />
      <rect x="4.6" y="19.4" width="10.4" height="2.3" rx="1.15" fill="currentColor" />
      <circle cx="18.2" cy="20.55" r="1.35" fill="currentColor" />
    </svg>
  );
}

export function ItzamWordmark(props: { height?: number }) {
  const h = () => props.height ?? 24;
  const w = () => Math.round((h() * 84) / 24);
  return (
    <svg
      width={w()}
      height={h()}
      viewBox="0 0 84 24"
      fill="none"
      aria-label="Itzam"
      class="itzam-wordmark-svg"
    >
      <circle cx="5.2" cy="2.0" r="1.4" fill="var(--accent)" />
      <path d="M5.2 5.6V17.4" stroke="currentColor" stroke-width="2.4" stroke-linecap="square" />
      <path
        d="M14.2 1.8V14.8C14.2 16.3 15.3 17.4 16.8 17.4H19.4"
        stroke="currentColor"
        stroke-width="2.4"
        stroke-linecap="square"
        stroke-linejoin="miter"
      />
      <path d="M10.8 5.8H19.0" stroke="currentColor" stroke-width="2.4" stroke-linecap="square" />
      <path
        d="M24.2 5.6H35.4L24.2 17.4H35.6"
        stroke="currentColor"
        stroke-width="2.4"
        stroke-linecap="square"
        stroke-linejoin="round"
      />
      <g transform="translate(36.6, 1.4)">
        <path
          d="M6.2 4.2H15.8C17.4 4.2 18.6 5.4 18.6 7V16.0H7.4C5.8 16.0 4.6 14.8 4.6 13.2V11.8C4.6 10.2 5.8 9.0 7.4 9.0H13.8V12.2"
          stroke="var(--accent)"
          stroke-width="2.4"
          stroke-linecap="square"
          stroke-linejoin="miter"
        />
        <rect x="4.6" y="19.1" width="10.4" height="2.3" rx="1.15" fill="var(--accent)" />
        <circle cx="18.2" cy="20.25" r="1.35" fill="var(--accent)" />
      </g>
      <path
        d="M61.0 17.4V5.6H67.2C68.8 5.6 70.0 6.8 70.0 8.4V17.4M70.0 8.4C70.0 6.8 71.2 5.6 72.8 5.6H76.2C77.8 5.6 79.0 6.8 79.0 8.4V17.4"
        stroke="currentColor"
        stroke-width="2.4"
        stroke-linecap="square"
        stroke-linejoin="miter"
      />
    </svg>
  );
}

export function ActionIcon(props: { name: string }) {
  switch (props.name) {
    case "proofread":
      // Editorial text lines with crisp emerald grammar check
      return (
        <svg width="17" height="17" viewBox="0 0 24 24" fill="none" aria-hidden="true">
          <path
            d="M4 6.5h14M4 11.5h10M4 16.5h6.5"
            stroke="currentColor"
            stroke-width="1.9"
            stroke-linecap="round"
          />
          <path
            d="M13.5 16.2l2.3 2.3 4.7-5"
            stroke="var(--accent-green)"
            stroke-width="2.2"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
        </svg>
      );
    case "rephrase":
      // Editorial pen stroke + flowing line (Refine)
      return (
        <svg width="17" height="17" viewBox="0 0 24 24" fill="none" aria-hidden="true">
          <path
            d="M15.8 4.2a2.1 2.1 0 0 1 3 3L9.5 16.5 5 17.8l1.3-4.5 9.5-9.1Z"
            stroke="var(--accent)"
            stroke-width="1.85"
            stroke-linejoin="round"
          />
          <path
            d="M13.5 20h6.5"
            stroke="currentColor"
            stroke-width="1.9"
            stroke-linecap="round"
          />
        </svg>
      );
    case "shorten":
      // Inward-compressing chevrons around concise lines (Concise)
      return (
        <svg width="17" height="17" viewBox="0 0 24 24" fill="none" aria-hidden="true">
          <path
            d="M3.5 8.5L7 12l-3.5 3.5M20.5 8.5L17 12l3.5 3.5"
            stroke="var(--accent)"
            stroke-width="1.9"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
          <path
            d="M10 8h4M9.5 12h5M10 16h4"
            stroke="currentColor"
            stroke-width="1.9"
            stroke-linecap="round"
          />
        </svg>
      );
    case "translate":
      // Minimal dual speech-bubbles language exchange (Translate)
      return (
        <svg width="17" height="17" viewBox="0 0 24 24" fill="none" aria-hidden="true">
          <path
            d="M4.5 5.5h9a2 2 0 0 1 2 2v5a2 2 0 0 1-2 2H8.5L5 17v-2.5h-.5a2 2 0 0 1-2-2v-5a2 2 0 0 1 2-2Z"
            stroke="currentColor"
            stroke-width="1.75"
            stroke-linejoin="round"
          />
          <path
            d="M15.5 9.5h4a2 2 0 0 1 2 2v4.5a2 2 0 0 1-2 2H19V20.5l-3.2-2.5H11a2 2 0 0 1-2-2v-1.5"
            stroke="var(--accent)"
            stroke-width="1.75"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
        </svg>
      );
    default:
      return <ItzamGlyph size={15} />;
  }
}

export function DotsIcon() {
  return (
    <svg width="15" height="15" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
      <circle cx="5" cy="12" r="2" />
      <circle cx="12" cy="12" r="2" />
      <circle cx="19" cy="12" r="2" />
    </svg>
  );
}

export function ChevronRightIcon() {
  return (
    <svg width="13" height="13" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M9 6l6 6-6 6"
        stroke="currentColor"
        stroke-width="2"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
    </svg>
  );
}

export function CheckIcon() {
  return (
    <svg width="16" height="16" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M5 13l4.5 4.5L19 7.5"
        stroke="currentColor"
        stroke-width="2"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
    </svg>
  );
}

export function CloseIcon() {
  return (
    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M6 6l12 12M18 6L6 18"
        stroke="currentColor"
        stroke-width="2"
        stroke-linecap="round"
      />
    </svg>
  );
}

export function ClockIcon() {
  return (
    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <rect x="3.5" y="3.5" width="17" height="17" rx="4" stroke="currentColor" stroke-width="1.8" />
      <path d="M12 7.5V12l3 2" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" />
    </svg>
  );
}

export function PauseBoxIcon() {
  return (
    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <rect x="3.5" y="3.5" width="17" height="17" rx="4" stroke="currentColor" stroke-width="1.8" />
      <path d="M10 9v6M14 9v6" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" />
    </svg>
  );
}

export function BanIcon() {
  return (
    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <circle cx="12" cy="12" r="8.5" stroke="currentColor" stroke-width="1.8" />
      <path d="M6.5 6.5l11 11" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" />
    </svg>
  );
}

export function ChevronDownIcon() {
  return (
    <svg width="11" height="11" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M6 9l6 6 6-6"
        stroke="currentColor"
        stroke-width="2.2"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
    </svg>
  );
}

export function CopyIcon() {
  return (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <rect x="9" y="9" width="11" height="11" rx="2.5" stroke="currentColor" stroke-width="1.9" />
      <path
        d="M6 15H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2v1"
        stroke="currentColor"
        stroke-width="1.9"
        stroke-linecap="round"
      />
    </svg>
  );
}

export function ArrowLeftIcon() {
  return (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M15 6l-6 6 6 6"
        stroke="currentColor"
        stroke-width="2"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
    </svg>
  );
}

export function ArrowUpIcon() {
  return (
    <svg width="13" height="13" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M12 19V5M6 11l6-6 6 6"
        stroke="currentColor"
        stroke-width="2"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
    </svg>
  );
}

export function ArrowDownIcon() {
  return (
    <svg width="13" height="13" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M12 5v14M6 13l6 6 6-6"
        stroke="currentColor"
        stroke-width="2"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
    </svg>
  );
}

export function TrashIcon() {
  return (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M4 7h16M10 11v6M14 11v6M6 7l1 12a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-12M9 7V5a1.5 1.5 0 0 1 1.5-1.5h3A1.5 1.5 0 0 1 15 5v2"
        stroke="currentColor"
        stroke-width="1.8"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
    </svg>
  );
}

export function DownloadIcon() {
  return (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M12 4v11m0 0l-4-4m4 4l4-4M5 19h14"
        stroke="currentColor"
        stroke-width="1.9"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
    </svg>
  );
}

export function PlusIcon() {
  return (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M12 5v14M5 12h14"
        stroke="currentColor"
        stroke-width="2"
        stroke-linecap="round"
      />
    </svg>
  );
}

export function RefreshIcon() {
  return (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M4 12a8 8 0 0 1 13.7-5.6L20 8.5M20 4v4.5h-4.5M20 12a8 8 0 0 1-13.7 5.6L4 15.5"
        stroke="currentColor"
        stroke-width="1.9"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
    </svg>
  );
}

export function FolderIcon() {
  return (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M3 7a2 2 0 0 1 2-2h4.6a2 2 0 0 1 1.4.6l1.4 1.4H19a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7Z"
        stroke="currentColor"
        stroke-width="1.8"
        stroke-linejoin="round"
      />
    </svg>
  );
}

export function ExternalLinkIcon() {
  return (
    <svg width="12" height="12" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M14 5h5v5M19 5l-8.5 8.5M10 6H7a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h9a2 2 0 0 0 2-2v-3"
        stroke="currentColor"
        stroke-width="1.8"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
    </svg>
  );
}

/* Sidebar Navigation Icons */
export function HomeNavIcon() {
  return (
    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M4 10.5L12 4l8 6.5V19a1.5 1.5 0 0 1-1.5 1.5H14.5v-5.5h-5v5.5H5.5A1.5 1.5 0 0 1 4 19v-8.5Z"
        stroke="currentColor"
        stroke-width="1.8"
        stroke-linejoin="round"
      />
    </svg>
  );
}

export function CpuNavIcon() {
  return (
    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <rect x="6.5" y="6.5" width="11" height="11" rx="2" stroke="currentColor" stroke-width="1.8" />
      <rect x="10" y="10" width="4" height="4" rx="0.6" fill="currentColor" />
      <path
        d="M9.5 3.5v3M14.5 3.5v3M9.5 17.5v3M14.5 17.5v3M3.5 9.5h3M3.5 14.5h3M17.5 9.5h3M17.5 14.5h3"
        stroke="currentColor"
        stroke-width="1.7"
        stroke-linecap="round"
      />
    </svg>
  );
}

export function ProfilesNavIcon() {
  return (
    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M12 4L3.5 8.5L12 13L20.5 8.5L12 4Z"
        stroke="currentColor"
        stroke-width="1.8"
        stroke-linejoin="round"
      />
      <path
        d="M3.5 13L12 17.5L20.5 13M3.5 17L12 21.5L20.5 17"
        stroke="currentColor"
        stroke-width="1.7"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
    </svg>
  );
}

export function LanguagesNavIcon() {
  return (
    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <circle cx="12" cy="12" r="8.5" stroke="currentColor" stroke-width="1.8" />
      <path
        d="M3.8 12h16.4M12 3.5c2.4 2.4 3.5 5.3 3.5 8.5s-1.1 6.1-3.5 8.5c-2.4-2.4-3.5-5.3-3.5-8.5s1.1-6.1 3.5-8.5Z"
        stroke="currentColor"
        stroke-width="1.6"
      />
    </svg>
  );
}

export function ActionsNavIcon() {
  return (
    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M13 3L5.5 13.5H12L11 21L18.5 10.5H12L13 3Z"
        stroke="currentColor"
        stroke-width="1.8"
        stroke-linejoin="round"
      />
    </svg>
  );
}

export function AppearanceNavIcon() {
  return (
    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <circle cx="12" cy="12" r="8.5" stroke="currentColor" stroke-width="1.8" />
      <path d="M12 3.5A8.5 8.5 0 0 1 12 20.5V3.5Z" fill="currentColor" />
    </svg>
  );
}

export function GeneralNavIcon() {
  return (
    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path
        d="M4 7h10M18 7h2M4 12h4M12 12h8M4 17h12M20 17h0"
        stroke="currentColor"
        stroke-width="1.8"
        stroke-linecap="round"
      />
      <circle cx="16" cy="7" r="2" stroke="currentColor" stroke-width="1.7" />
      <circle cx="10" cy="12" r="2" stroke="currentColor" stroke-width="1.7" />
      <circle cx="18" cy="17" r="2" stroke="currentColor" stroke-width="1.7" />
    </svg>
  );
}

export function ModelFamilyBadge(props: { family: string }) {
  const isQwen = () => props.family.toLowerCase().includes("qwen");
  const gradId = createUniqueId();

  return (
    <span
      class={`model-family-icon ${isQwen() ? "qwen" : "gemma"}`}
      aria-hidden="true"
    >
      {isQwen() ? (
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none">
          <defs>
            <linearGradient id={`qwen-${gradId}`} x1="0%" y1="0%" x2="100%" y2="100%">
              <stop offset="0%" stop-color="#8B7BFF" />
              <stop offset="100%" stop-color="#5B54F5" />
            </linearGradient>
          </defs>
          <path
            d="M19.713 2.825h-5.907c0-.251-.066-.503-.196-.728L12.819.728A1.46 1.46 0 0 0 11.559 0h-1.58c-.52 0-1 .275-1.26.728l-2.42 4.19a1.45 1.45 0 0 0 0 1.453l.791 1.37c.26.448.74.727 1.26.727h11.36c.52 0 1-.275 1.26-.728l.79-1.37a1.45 1.45 0 0 0 0-1.451l-.79-1.37a1.46 1.46 0 0 0-1.26-.728zM.195 9.905l2.951 5.115a1.46 1.46 0 0 0-.531.531l-.791 1.37a1.45 1.45 0 0 0 0 1.452l.79 1.37c.26.448.74.727 1.26.727h4.84c.52 0 1-.275 1.26-.728l.79-1.37a1.45 1.45 0 0 0 0-1.451L5.086 7.083a1.46 1.46 0 0 0-1.26-.728h-1.58c-.52 0-1 .276-1.26.728l-.79 1.37a1.45 1.45 0 0 0 0 1.452m15.888 13.367 2.951-5.115c.217.125.469.196.728.196h1.582c.52 0 1-.275 1.26-.728l.79-1.37a1.45 1.45 0 0 0 0-1.451l-2.42-4.191a1.46 1.46 0 0 0-1.259-.728h-1.582c-.52 0-1 .276-1.259.728l-5.678 9.838a1.45 1.45 0 0 0 0 1.452l.79 1.37c.26.448.74.727 1.26.727h1.582c.52 0 1-.275 1.26-.728z"
            fill={`url(#qwen-${gradId})`}
          />
        </svg>
      ) : (
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none">
          <defs>
            <linearGradient
              id={`gemma-${gradId}`}
              x1="15%"
              y1="85%"
              x2="85%"
              y2="15%"
            >
              <stop offset="0%" stop-color="#446EFF" />
              <stop offset="45%" stop-color="#2E96FF" />
              <stop offset="100%" stop-color="#B1C5FF" />
            </linearGradient>
          </defs>
          <path
            d="M20.616 10.835a14.147 14.147 0 01-4.45-3.001 14.111 14.111 0 01-3.678-6.452.503.503 0 00-.975 0 14.134 14.134 0 01-3.679 6.452 14.155 14.155 0 01-4.45 3.001c-.65.28-1.318.505-2.002.678a.502.502 0 000 .975c.684.172 1.35.397 2.002.677a14.147 14.147 0 014.45 3.001 14.112 14.112 0 013.679 6.453.502.502 0 00.975 0c.172-.685.397-1.351.677-2.003a14.145 14.145 0 013.001-4.45 14.113 14.113 0 016.453-3.678.503.503 0 000-.975 13.245 13.245 0 01-2.003-.678z"
            fill={`url(#gemma-${gradId})`}
          />
        </svg>
      )}
    </span>
  );
}

export function SearchIcon() {
  return (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <circle cx="11" cy="11" r="7" stroke="currentColor" stroke-width="1.9" />
      <path d="M20 20l-3.8-3.8" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" />
    </svg>
  );
}

export function AppsGridIcon() {
  return (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <rect x="4" y="4" width="6.5" height="6.5" rx="1.6" stroke="currentColor" stroke-width="1.8" />
      <rect x="13.5" y="4" width="6.5" height="6.5" rx="1.6" stroke="currentColor" stroke-width="1.8" />
      <rect x="4" y="13.5" width="6.5" height="6.5" rx="1.6" stroke="currentColor" stroke-width="1.8" />
      <rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1.6" stroke="currentColor" stroke-width="1.8" />
    </svg>
  );
}

export function CategoryIcon(props: { id: string }) {
  switch (props.id) {
    case "mail":
      return (
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" aria-hidden="true">
          <rect x="3.5" y="5.5" width="17" height="13" rx="2.5" stroke="currentColor" stroke-width="1.8" />
          <path d="M4.5 7l7.5 5.5L19.5 7" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
      );
    case "messaging":
      return (
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" aria-hidden="true">
          <path
            d="M5 18.5V15a7 7 0 1 1 3.3 3.2L5 18.5Z"
            stroke="currentColor"
            stroke-width="1.8"
            stroke-linejoin="round"
          />
        </svg>
      );
    case "ai":
      return (
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" aria-hidden="true">
          <path
            d="M12 3.5l2 5.5 5.5 2-5.5 2-2 5.5-2-5.5-5.5-2 5.5-2 2-5.5Z"
            stroke="currentColor"
            stroke-width="1.7"
            stroke-linejoin="round"
          />
        </svg>
      );
    case "docs":
      return (
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" aria-hidden="true">
          <path d="M6.5 4h8l3.5 3.5V20h-11.5V4Z" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" />
          <path d="M9.5 11.5h5M9.5 15h3.5" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" />
        </svg>
      );
    case "coding":
      return (
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" aria-hidden="true">
          <path d="M8.5 8L4.5 12l4 4M15.5 8l4 4-4 4M13.2 6.5l-2.4 11" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
      );
    case "terminal":
      return (
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" aria-hidden="true">
          <rect x="3.5" y="5" width="17" height="14" rx="2.5" stroke="currentColor" stroke-width="1.8" />
          <path d="M7.5 10l2.8 2.2-2.8 2.2M12.5 14.5h4" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
      );
    case "browsers":
      return <LanguagesNavIcon />;
    case "social":
      return (
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" aria-hidden="true">
          <circle cx="9" cy="9" r="3" stroke="currentColor" stroke-width="1.7" />
          <circle cx="16.5" cy="10.5" r="2.3" stroke="currentColor" stroke-width="1.7" />
          <path d="M4 18.5c.8-2.6 2.8-4 5-4s4.2 1.4 5 4M14.5 18.5c.5-1.6 1.7-2.6 3.2-2.6 1 0 1.8.4 2.3 1.1" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" />
        </svg>
      );
    case "design":
      return (
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" aria-hidden="true">
          <circle cx="12" cy="12" r="8.5" stroke="currentColor" stroke-width="1.7" />
          <circle cx="9.2" cy="9.8" r="1.2" fill="currentColor" />
          <circle cx="14.5" cy="9.2" r="1.2" fill="currentColor" />
          <circle cx="15.5" cy="13.8" r="1.2" fill="currentColor" />
        </svg>
      );
    default:
      return <AppsGridIcon />;
  }
}
