// @ts-ignore — `@types/bun` is not bundled in package.json; Bun provides `bun:test` at test runtime.
import { describe, expect, test } from "bun:test";
import { computeWordDiff, type DiffSegment } from "./wordDiff";

function reconstructOriginal(segments: DiffSegment[]): string {
  return segments
    .filter((s) => s.kind === "equal" || s.kind === "delete")
    .map((s) => s.text)
    .join("");
}

function reconstructRevised(segments: DiffSegment[]): string {
  return segments
    .filter((s) => s.kind === "equal" || s.kind === "insert")
    .map((s) => s.text)
    .join("");
}

function assertDiffInvariants(original: string, revised: string, segments: DiffSegment[]): void {
  expect(reconstructOriginal(segments)).toBe(original);
  expect(reconstructRevised(segments)).toBe(revised);

  for (let i = 0; i < segments.length; i++) {
    expect(segments[i].text.length).toBeGreaterThan(0);
    if (i > 0) {
      expect(segments[i].kind).not.toBe(segments[i - 1].kind);
    }
  }
}

describe("computeWordDiff", () => {
  test("handles empty strings and pure insertion/deletion from empty", () => {
    const bothEmpty = computeWordDiff("", "");
    expect(bothEmpty).toEqual([]);
    assertDiffInvariants("", "", bothEmpty);

    const fromEmpty = computeWordDiff("", "Hello world");
    expect(fromEmpty).toEqual([{ kind: "insert", text: "Hello world" }]);
    assertDiffInvariants("", "Hello world", fromEmpty);

    const toEmpty = computeWordDiff("Hello world", "");
    expect(toEmpty).toEqual([{ kind: "delete", text: "Hello world" }]);
    assertDiffInvariants("Hello world", "", toEmpty);
  });

  test("returns a single equal segment for identical text", () => {
    const text = "Keep the writing clear, natural, and faithful to the user's voice.";
    const segments = computeWordDiff(text, text);
    expect(segments).toEqual([{ kind: "equal", text }]);
    assertDiffInvariants(text, text, segments);
  });

  test("detects insertions, deletions, and replacements cleanly", () => {
    const original = "I really want to build something very similar soon.";
    const revised = "I want to build something remarkably similar today.";
    const segments = computeWordDiff(original, revised);
    assertDiffInvariants(original, revised, segments);

    expect(segments.some((s) => s.kind === "delete" && s.text.includes("really"))).toBe(true);
    expect(segments.some((s) => s.kind === "delete" && s.text.includes("very"))).toBe(true);
    expect(segments.some((s) => s.kind === "insert" && s.text.includes("remarkably"))).toBe(true);
    expect(segments.some((s) => s.kind === "insert" && s.text.includes("today."))).toBe(true);
    expect(segments.some((s) => s.kind === "equal" && s.text.includes("want to build something"))).toBe(true);
  });

  test("handles leading and trailing insertions and deletions", () => {
    const leadInsert = computeWordDiff("ship it", "Please ship it");
    assertDiffInvariants("ship it", "Please ship it", leadInsert);
    expect(leadInsert[0]).toEqual({ kind: "insert", text: "Please " });
    expect(leadInsert[1]).toEqual({ kind: "equal", text: "ship it" });

    const trailDelete = computeWordDiff("ship it now", "ship it");
    assertDiffInvariants("ship it now", "ship it", trailDelete);
    expect(trailDelete[0]).toEqual({ kind: "equal", text: "ship it" });
    expect(trailDelete[1]).toEqual({ kind: "delete", text: " now" });
  });

  test("handles punctuation changes accurately", () => {
    const original = "Hello world how are you doing today";
    const revised = "Hello, world! How are you doing today?";
    const segments = computeWordDiff(original, revised);
    assertDiffInvariants(original, revised, segments);

    expect(segments.some((s) => s.kind === "insert" && s.text.includes("Hello,"))).toBe(true);
    expect(segments.some((s) => s.kind === "insert" && s.text.includes("today?"))).toBe(true);
    expect(segments.some((s) => s.kind === "equal" && s.text.includes("are you doing"))).toBe(true);
  });

  test("preserves multi-line breaks, paragraphs, and indentation", () => {
    const original = "Line one.\n\n  Indented line two.\nLine three.";
    const revised = "Line one!\n\n  Indented line two.\nLine four.\nLine five.";
    const segments = computeWordDiff(original, revised);
    assertDiffInvariants(original, revised, segments);

    expect(
      segments.some((s) => s.kind === "equal" && s.text.includes("\n\n  Indented line two.\nLine ")),
    ).toBe(true);
    expect(segments.some((s) => s.kind === "delete" && s.text.includes("three."))).toBe(true);
    expect(segments.some((s) => s.kind === "insert" && s.text.includes("four.\nLine five."))).toBe(
      true,
    );
  });

  test("handles Spanish diacritics, inverted punctuation, and Unicode symbols", () => {
    const original = "Hola como estas? El pinguino tomo cafe manana.";
    const revised = "Hola, ¿cómo estás? El pingüino tomó café mañana ☕.";
    const segments = computeWordDiff(original, revised);
    assertDiffInvariants(original, revised, segments);

    expect(segments.some((s) => s.kind === "equal" && s.text.includes("El"))).toBe(true);
    expect(segments.some((s) => s.kind === "insert" && s.text.includes("¿cómo"))).toBe(true);
    expect(segments.some((s) => s.kind === "insert" && s.text.includes("pingüino"))).toBe(true);
    expect(segments.some((s) => s.kind === "insert" && s.text.includes("☕."))).toBe(true);
  });

  test("maintains streaming prefix stability as revised tokens arrive incrementally", () => {
    const original = "We need to finish this report before Friday afternoon please.";
    const fullRevised = "We need to finalize this report before Friday afternoon.";
    const tokens = fullRevised.match(/(\s+|[^\s]+)/g) ?? [];

    let streamed = "";
    let previousEqualPrefixLen = 0;

    for (const token of tokens) {
      streamed += token;
      const segments = computeWordDiff(original, streamed);
      assertDiffInvariants(original, streamed, segments);

      // The leading unchanged prefix ("We need to ") should stay monotonically stable once matched.
      const firstSeg = segments[0];
      if (firstSeg && firstSeg.kind === "equal") {
        expect(firstSeg.text.length).toBeGreaterThanOrEqual(previousEqualPrefixLen);
        previousEqualPrefixLen = firstSeg.text.length;
      }
    }

    const finalFromStream = computeWordDiff(original, streamed);
    const finalDirect = computeWordDiff(original, fullRevised);
    expect(finalFromStream).toEqual(finalDirect);
    expect(previousEqualPrefixLen).toBeGreaterThan(0);
  });
});
