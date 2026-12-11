import { Show, createSignal, onCleanup, onMount } from "solid-js";
import { CloseIcon, RefreshIcon } from "../lib/icons";

interface ItzamLoreModalProps {
  onClose: () => void;
}

export function ItzamLoreModal(props: ItzamLoreModalProps) {
  const [animKey, setAnimKey] = createSignal(0);

  onMount(() => {
    const onKey = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") {
        ev.preventDefault();
        props.onClose();
      }
    };
    window.addEventListener("keydown", onKey);
    onCleanup(() => window.removeEventListener("keydown", onKey));
  });

  function replay() {
    setAnimKey((k) => k + 1);
  }

  return (
    <div
      class="modal-backdrop"
      onClick={(e) => {
        if (e.target === e.currentTarget) props.onClose();
      }}
    >
      <div class="modal-card lore-modal" role="dialog" aria-modal="true" aria-label="The Story of Itzamná">
        <div class="lore-close-row">
          <span class="lore-kicker">CODEX · MAYA FOLKLORE</span>
          <button
            type="button"
            class="icon-btn-sm"
            title="Close (Esc)"
            onClick={() => props.onClose()}
          >
            <CloseIcon />
          </button>
        </div>

        {/* Pure CSS/SVG animated Maya Codex Scroll & Constellation */}
        <Show when={animKey() + 1} keyed>
          {(_k) => (
            <div class="lore-stage">
              <svg
                class="lore-svg"
                viewBox="0 0 260 132"
                fill="none"
                aria-hidden="true"
              >
                <defs>
                  <radialGradient id="lore-jade-glow" cx="50%" cy="50%" r="50%">
                    <stop offset="0%" stop-color="#52b770" stop-opacity="0.34" />
                    <stop offset="65%" stop-color="#2e6f40" stop-opacity="0.1" />
                    <stop offset="100%" stop-color="#2e6f40" stop-opacity="0" />
                  </radialGradient>
                </defs>

                {/* Soft Jade Halo */}
                <circle cx="130" cy="66" r="58" fill="url(#lore-jade-glow)" class="lore-halo" />

                {/* Subtle Maya stepped corner frets */}
                <path
                  class="lore-fret"
                  d="M22 30V18H34M22 24H28M238 30V18H226M238 24H232M22 102V114H34M22 108H28M238 102V114H226M238 108H232"
                  stroke="var(--accent)"
                  stroke-opacity="0.35"
                  stroke-width="1.4"
                  stroke-linecap="square"
                />

                {/* Starlight dots */}
                <circle cx="58" cy="40" r="1.4" fill="var(--accent)" class="lore-star s1" />
                <circle cx="204" cy="36" r="1.6" fill="var(--accent)" class="lore-star s2" />
                <circle cx="48" cy="88" r="1.2" fill="var(--text-secondary)" class="lore-star s3" />
                <circle cx="212" cy="92" r="1.4" fill="var(--accent)" class="lore-star s4" />

                {/* Guiding outer codex ring */}
                <circle
                  cx="130"
                  cy="66"
                  r="46"
                  stroke="var(--accent)"
                  stroke-opacity="0.24"
                  stroke-width="1"
                  stroke-dasharray="3 5"
                  class="lore-ring"
                />

                {/* Animated Maya Codex Scroll 'a' glyph (scaled 3x from 24x24) */}
                <g transform="translate(94, 30) scale(3)">
                  <path
                    class="lore-scroll-path"
                    d="M6.2 4.2H15.8C17.4 4.2 18.6 5.4 18.6 7V16.4H7.4C5.8 16.4 4.6 15.2 4.6 13.6V11.8C4.6 10.2 5.8 9 7.4 9H13.8V12.4"
                    stroke="var(--text-primary)"
                    stroke-width="2.1"
                    stroke-linecap="square"
                    stroke-linejoin="miter"
                    pathLength="100"
                  />
                  <rect
                    class="lore-maya-bar"
                    x="4.6"
                    y="19.4"
                    width="10.4"
                    height="2.2"
                    rx="1.1"
                    fill="var(--accent)"
                  />
                  <circle
                    class="lore-maya-dot"
                    cx="18.2"
                    cy="20.5"
                    r="1.35"
                    fill="var(--accent)"
                  />
                </g>
              </svg>
            </div>
          )}
        </Show>

        <div class="lore-copy">
          <h2 class="lore-title">Itzamná</h2>
          <p class="lore-subtitle">Lord of the Sky, Wisdom &amp; Writing</p>

          <p class="lore-text">
            In Maya tradition, <strong>Itzamná</strong> was the great sage who gifted humanity
            writing, the calendar, and the first codices, turning fleeting breath into enduring
            thought.
          </p>
          <p class="lore-text">
            The spiral inside the <strong>a</strong> echoes an unfolding bark-paper codex, while
            the bar and dot beneath trace the Maya numeral <em>wak</em> (6), the rhythm of language
            and craft. Painted in forest jade (<em>ya’ax</em>), the sacred color of life and
            knowledge: local, private, and open forever.
          </p>
        </div>

        <div class="modal-footer">
          <button type="button" class="btn btn-sm" onClick={replay}>
            <RefreshIcon />
            <span>Replay</span>
          </button>
          <button type="button" class="btn btn-sm btn-primary" onClick={() => props.onClose()}>
            Back to writing
          </button>
        </div>
      </div>
    </div>
  );
}
