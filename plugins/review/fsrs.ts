// FSRS-7, which says when to review: from its published formulas, with its default weights.

const w = [
  0.1104, 2.2395, 3.9221, 11.7841, 6.1686, 0.6457, 3.6807, 1.9795, 0, 1.3826, 0.7024, 0.5999,
  0.8146, 0.6398, 1, 1.3207, 0.6707, 3.8668, 0.4416, 0.0934, 1.8631, 0.6162, 1.0869, 0.1567,
  0.0801, 0.2421, 0.9464, 0.1433, 0.7145, 0, 0.5667, 0.3734, 0.5333, 0.3048,
];

// All that follows runs for every rating of a project, and the script has little time: so what never
// changes is calculated once, and with `**` and comparisons, faster there than `Math`.
const { exp, log } = Math;
const [fastPower, slowPower, fastBase, slowBase, fastScale, slowScale] = w.slice(23);
const [fastShort, slowLong, hardWeight, hardFactor, hardDecay] = w.slice(29);
const slowRate = slowBase ** (-1 / slowPower) - 1;
const firstDifficulty = (rating: number) => w[4] - exp(w[5] * (rating - 1)) + 1;
const easiest = firstDifficulty(4);

/** How long it lasts, in days, in the long and in the short term, how difficult it is, and what
 * follows from these: the curve that says how likely it is to be recalled. */
export type Memory = ReturnType<typeof remember>;

function remember(long: number, short: number, difficulty: number) {
  long = long < 1e-4 ? 1e-4 : long > 36500 ? 36500 : long;
  short = short < 1e-4 ? 1e-4 : short > 36500 ? 36500 : short;
  difficulty = difficulty < 1 ? 1 : difficulty > 10 ? 10 : difficulty;
  const fastDecay = fastPower * short ** (hardDecay - 0.3);
  return {
    long,
    short,
    difficulty,
    fastDecay,
    fastFactor: (fastBase ** (-1 / fastDecay) - 1) / short,
    slowFactor: (slowRate / long) * exp((hardFactor - 0.3) * (difficulty - 5)),
    fastWeight: fastScale * short ** -fastShort,
    slowWeight: slowScale * long ** slowLong * exp((hardWeight - 0.5) * (difficulty - 5)),
  };
}

/** Gives how long it lasts in a term after a rating. `from` is the first of the weights of the term. */
function term(from: number) {
  const [growing, slowing, recalling, scale, power, forgetting, hard, easy] = w.slice(from);
  const start = exp(growing - 1.5);
  return (was: number, difficulty: number, recall: number, rating: number) => {
    const less = scale * ((was + 1) ** power - 1) * exp((1 - recall) * forgetting);
    const forgotten = less < was ? less : was;
    if (rating === 1) return forgotten;
    const growth =
      start * (11 - difficulty) * was ** -slowing * (exp((1 - recall) * recalling) - 1);
    const bonus = rating === 2 ? hard : rating === 4 ? easy : 1;
    const more = was * (1 + growth * bonus);
    return more > forgotten ? more : forgotten;
  };
}
const nextLong = term(7);
const nextShort = term(15);

/** The memory after a rating from 1 to 4, that many days after the last one, if there was one. */
export function next(memory: Memory | null, after: number, rating: number): Memory {
  if (!memory) return remember(w[rating - 1], w[rating - 1] * 0.8, firstDifficulty(rating));
  const { difficulty, fastDecay, fastFactor, slowFactor, fastWeight, slowWeight } = memory;
  const fast = (1 + fastFactor * after) ** -fastDecay;
  const slow = (1 + slowFactor * after) ** -slowPower;
  const recall = (fastWeight * fast + slowWeight * slow) / (fastWeight + slowWeight);
  const long = nextLong(memory.long, difficulty, recall, rating);
  const short = nextShort(memory.short, difficulty, fast, rating);
  const change =
    -w[6] * (rating - 3) * ((10 - difficulty) / 9) * (rating === 1 ? recall + 0.1 : 1);
  return remember(
    long,
    rating === 1 && short > long * 0.8 ? long * 0.8 : short,
    0.01 * easiest + 0.99 * (difficulty + change),
  );
}

/** The days after which it is only this likely to be recalled. The curve has no inverse. */
export function interval(memory: Memory, likely: number): number {
  const { fastDecay, fastFactor, slowFactor, fastWeight, slowWeight } = memory;
  let [low, high] = [log(1 / 86400), log(36500)];
  for (let i = 0; i < 30; i++) {
    const middle = (low + high) / 2;
    const after = exp(middle);
    const fast = (1 + fastFactor * after) ** -fastDecay;
    const slow = (1 + slowFactor * after) ** -slowPower;
    if ((fastWeight * fast + slowWeight * slow) / (fastWeight + slowWeight) > likely) low = middle;
    else high = middle;
  }
  return exp(low);
}
