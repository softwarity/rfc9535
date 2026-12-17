/** Within this fraction of the fastest, a time is on par with it. */
const PAR = 0.05;

/** A duration such as "141 ns", "2.6 µs" or "1.86 ms", in nanoseconds. */
function nanos(text: string): number {
  const m = /([\d.]+)\s*(ns|µs|ms|s)\b/.exec(text);
  if (!m) {
    return Number.POSITIVE_INFINITY;
  }
  const scale: Record<string, number> = { ns: 1, 'µs': 1e3, ms: 1e6, s: 1e9 };
  return parseFloat(m[1]) * scale[m[2]];
}

/**
 * Which of `times` are the fastest: the fastest, and those within 5 % of
 * it, on par within the spread of the runs.
 */
export function fastest(times: readonly string[]): boolean[] {
  const ns = times.map(nanos);
  const best = Math.min(...ns);
  return ns.map((t) => t <= best * (1 + PAR));
}
