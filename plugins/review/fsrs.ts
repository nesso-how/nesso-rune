// FSRS-7, which says when to review: from its published formulas, with its default weights.

const w = [
  0.1104, 2.2395, 3.9221, 11.7841, 6.1686, 0.6457, 3.6807, 1.9795, 0, 1.3826, 0.7024, 0.5999,
  0.8146, 0.6398, 1, 1.3207, 0.6707, 3.8668, 0.4416, 0.0934, 1.8631, 0.6162, 1.0869, 0.1567,
  0.0801, 0.2421, 0.9464, 0.1433, 0.7145, 0, 0.5667, 0.3734, 0.5333, 0.3048,
];

/** How long it lasts, in days, in the long and in the short term, and how difficult it is. */
export type Memory = { long: number; short: number; difficulty: number };

const { exp, log, max, min, pow } = Math;
const clamp = (x: number, low: number, high: number) => min(max(x, low), high);
const days = (x: number) => clamp(x, 1e-4, 36500);
const level = (x: number) => clamp(x, 1, 10);
const firstDifficulty = (rating: number) => w[4] - exp(w[5] * (rating - 1)) + 1;

/** How likely it is to be recalled, some days after the last review. */
function curve({ long, short, difficulty }: Memory) {
  const fastDecay = w[23] * pow(short, w[33] - 0.3);
  const fastFactor = (pow(w[25], -1 / fastDecay) - 1) / short;
  const slowDecay = w[24];
  const slowFactor =
    ((pow(w[26], -1 / slowDecay) - 1) / long) * exp((w[32] - 0.3) * (difficulty - 5));
  const fastWeight = w[27] * pow(short, -w[29]);
  const slowWeight = w[28] * pow(long, w[30]) * exp((w[31] - 0.5) * (difficulty - 5));
  const fast = (t: number) => pow(1 + fastFactor * t, -fastDecay);
  const slow = (t: number) => pow(1 + slowFactor * t, -slowDecay);
  const both = (t: number) =>
    (fastWeight * fast(t) + slowWeight * slow(t)) / (fastWeight + slowWeight);
  return { fast, both };
}

/** `from` is the first of the weights of this term. */
function lasts(was: number, difficulty: number, recall: number, rating: number, from: number) {
  const forgotten = min(
    was,
    w[from + 3] * (pow(was + 1, w[from + 4]) - 1) * exp((1 - recall) * w[from + 5]),
  );
  if (rating === 1) return forgotten;
  const bonus = rating === 2 ? w[from + 6] : rating === 4 ? w[from + 7] : 1;
  const growth =
    exp(w[from] - 1.5) *
    (11 - difficulty) *
    pow(was, -w[from + 1]) *
    (exp((1 - recall) * w[from + 2]) - 1);
  return max(forgotten, was * (1 + growth * bonus));
}

/** The memory after a rating from 1 to 4, that many days after the last one, if there was one. */
export function next(memory: Memory | null, after: number, rating: number): Memory {
  if (!memory) {
    const long = w[rating - 1];
    return { long: days(long), short: days(long * 0.8), difficulty: level(firstDifficulty(rating)) };
  }
  const { difficulty } = memory;
  const { fast, both } = curve(memory);
  const recall = both(after);
  const long = lasts(memory.long, difficulty, recall, rating, 7);
  const short = lasts(memory.short, difficulty, fast(after), rating, 15);
  const change =
    -w[6] * (rating - 3) * ((10 - difficulty) / 9) * (rating === 1 ? recall + 0.1 : 1);
  return {
    long: days(long),
    short: days(rating === 1 ? min(short, long * 0.8) : short),
    difficulty: level(0.01 * firstDifficulty(4) + 0.99 * (difficulty + change)),
  };
}

/** The days after which it is only this likely to be recalled. The curve has no inverse. */
export function interval(memory: Memory, likely: number): number {
  const { both } = curve(memory);
  let [low, high] = [log(1 / 86400), log(36500)];
  for (let i = 0; i < 30; i++) {
    const middle = (low + high) / 2;
    if (both(exp(middle)) > likely) low = middle;
    else high = middle;
  }
  return exp(low);
}
