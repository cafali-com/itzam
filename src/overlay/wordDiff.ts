export type DiffKind = "equal" | "delete" | "insert";

export interface DiffSegment {
  kind: DiffKind;
  text: string;
}

/**
 * Tokenize preserving exact whitespace so inline diffs render seamlessly.
 */
function tokenize(input: string): string[] {
  return input.match(/(\s+|[^\s]+)/g) ?? [];
}

/**
 * Fast client-side word-level LCS diff (<1ms for typical paragraphs).
 * Keeps LLM output contract simple (plain text only) while rendering
 * crisp strikethrough deletions + purple insertions.
 */
export function computeWordDiff(original: string, revised: string): DiffSegment[] {
  const a = tokenize(original);
  const b = tokenize(revised);
  const m = a.length;
  const n = b.length;

  // Build DP table (flat Uint16Array for speed & minimal GC pressure)
  const stride = n + 1;
  const dp = new Uint16Array((m + 1) * stride);

  for (let i = m - 1; i >= 0; i--) {
    const rowOffset = i * stride;
    const nextRowOffset = (i + 1) * stride;
    for (let j = n - 1; j >= 0; j--) {
      if (a[i] === b[j]) {
        dp[rowOffset + j] = dp[nextRowOffset + j + 1] + 1;
      } else {
        const down = dp[nextRowOffset + j];
        const right = dp[rowOffset + j + 1];
        dp[rowOffset + j] = down >= right ? down : right;
      }
    }
  }

  const raw: DiffSegment[] = [];
  let i = 0;
  let j = 0;
  while (i < m && j < n) {
    if (a[i] === b[j]) {
      raw.push({ kind: "equal", text: a[i] });
      i++;
      j++;
    } else if (dp[(i + 1) * stride + j] >= dp[i * stride + (j + 1)]) {
      raw.push({ kind: "delete", text: a[i] });
      i++;
    } else {
      raw.push({ kind: "insert", text: b[j] });
      j++;
    }
  }
  while (i < m) raw.push({ kind: "delete", text: a[i++] });
  while (j < n) raw.push({ kind: "insert", text: b[j++] });

  // Merge adjacent segments of the same kind
  const merged: DiffSegment[] = [];
  for (const seg of raw) {
    const prev = merged[merged.length - 1];
    if (prev && prev.kind === seg.kind) {
      prev.text += seg.text;
    } else {
      merged.push({ ...seg });
    }
  }
  return merged;
}
