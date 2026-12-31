import nesso, { Button, Column, Footer, Group, Item, Note, Progress, Row, Text } from "nesso";
import { type Memory, interval, next } from "./fsrs";

type Rate = { concept: string; rating: number; at?: number };
type Answer = { at: number; rating: number };
type Connection = { isSource: boolean; type: string; others: string[] };
/** Its ratings as they are listed, by id, and by time, and when to review it. */
type Dated = { listed: Answer[]; answers: Answer[]; due: number | null };
type Concept = Dated & { id: string; name: string; note: string };
type Context = { project: string; selection: string[] };

const DAY = 86_400_000;
const RECALL = 0.9;
/** The most concepts in a round, and how many of them can be new. */
const ROUND = 20;
const NEW = 10;

const ratings = [
  nesso.text({ en: "Again", it: "Da rifare" }),
  nesso.text({ en: "Hard", it: "Difficile" }),
  nesso.text({ en: "Good", it: "Bene" }),
  nesso.text({ en: "Easy", it: "Facile" }),
];
const untitled = nesso.text({ en: "Untitled", it: "Senza nome" });
const count = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;
const concepts = (n: number) =>
  count(n, nesso.text({ en: "concept", it: "concetto" }), nesso.text({ en: "concepts", it: "concetti" }));
const ref = (id: string) => ({ "@id": id });

export const commands = {
  rate: ({ concept, rating, at = nesso.now() }: Rate) => {
    if (![1, 2, 3, 4].includes(rating)) {
      throw new RangeError("rating is 1 (again), 2 (hard), 3 (good), or 4 (easy)");
    }
    const id = crypto.randomUUID();
    const fields = { concept: ref(concept), at, rating };
    nesso.apply([{ create: "review.answer", id, fields }]);
    return { id };
  },
};

/** The last round, which is over when nothing is left of it or when the person ends it. */
type Round = { project: string; concepts: string[]; start: number; ended: boolean };
let round: Round | null = null;
/** The questions with their answer shown. Undoing a rating goes back to the same question. */
let shown = new Set<string>();
const open = { due: true, new: true, later: false, without: false };

/** When to review it, from its ratings alone. */
function dueAfter(answers: Answer[]): number | null {
  let memory: Memory | null = null;
  let last = 0;
  for (const { at, rating } of answers) {
    memory = next(memory, (at - last) / DAY, rating);
    last = at;
  }
  return memory && last + interval(memory, RECALL) * DAY;
}

/** The concepts of the last drawing. */
let known = new Map<string, Dated>();

/** Calculating is slow, so only if the ratings aren't those of the last drawing. */
function dated(id: string): Dated {
  const records = nesso.list("review.answer", { concept: ref(id) }, ["at", "rating"]);
  const listed: Answer[] = records.map(({ fields }) => fields);
  const last = known.get(id);
  const isLast = ({ at, rating }: Answer, i: number) =>
    at === last.listed[i].at && rating === last.listed[i].rating;
  if (last?.listed.length === listed.length && listed.every(isLast)) return last;
  const answers = [...listed].sort((a, b) => a.at - b.at);
  return { listed, answers, due: dueAfter(answers) };
}

/** Every concept of the project, by name, and the relations between them. */
function read(project: string) {
  const all = new Map<string, Concept>();
  for (const { fields } of nesso.list("membership", { project: ref(project) }, ["concept"])) {
    const id = fields.concept["@id"];
    const { name, note = "" } = nesso.get(id, ["name", "note"]).fields;
    const { listed, answers, due } = dated(id);
    all.set(id, { id, name: name || untitled, note: note.trim(), listed, answers, due });
  }
  known = all;
  const relations = nesso
    .list("relation")
    .map(({ fields }) => ({
      source: fields.source["@id"],
      target: fields.target["@id"],
      type: fields.type?.["@id"],
    }))
    .filter(({ source, target }) => all.has(source) && all.has(target));
  const connected = new Set(relations.flatMap(({ source, target }) => [source, target]));
  // The others have nothing to compare the answer with.
  const canReview = ({ id, note }: Concept) => note !== "" || connected.has(id);
  return { all, relations, canReview };
}

type Project = ReturnType<typeof read>;

/** What is left of the round follows from the ratings, so undoing one brings its concept back. */
function progress({ all, canReview }: Project, { concepts, start }: Round) {
  const inRound = concepts.filter((id) => all.has(id)).map((id) => all.get(id)).filter(canReview);
  const given = (it: Concept) => it.answers.filter(({ at }) => at >= start);
  const last = (it: Concept) => it.answers.at(-1);
  const rated = inRound.filter((it) => given(it).length > 0);
  const again = rated.filter((it) => last(it).rating === 1).sort((a, b) => last(a).at - last(b).at);
  return {
    total: inRound.length,
    left: [...inRound.filter((it) => !rated.includes(it)), ...again],
    rated,
    forgotten: rated.filter((it) => given(it).some(({ rating }) => rating === 1)),
  };
}

/** One with another `id` has nothing of the last, such as the button that Space presses. */
const Page = ({ id, children, footer }) => (
  <Column key={id} align="stretch">
    <Column maxWidth={620} gap={24} padding={24} align="stretch">{children}</Column>
    {footer && <Footer><Column maxWidth={620} padding={24}>{footer}</Column></Footer>}
  </Column>
);

const List = ({ name, title, concepts, selection }) =>
  concepts.length > 0 && (
    <Group title={title} detail={concepts.length} open={open[name]} onToggle={() => { open[name] = !open[name]; }}>
      {concepts.map(({ id, name, due }: Concept) => (
        <Item
          key={id}
          detail={due === null ? undefined : nesso.fromNow(due)}
          selected={selection.includes(id)}
          onPress={() => nesso.select([id])}
        >
          {name}
        </Item>
      ))}
    </Group>
  );

const Summary = ({ rated, total, forgotten }: ReturnType<typeof progress>) => (
  <Column gap={4}>
    <Text>
      {rated.length < total
        ? nesso.text({
            en: `${rated.length} of ${concepts(total)} reviewed`,
            it: `Ripassati ${rated.length} di ${concepts(total)}`,
          })
        : nesso.text({ en: `${concepts(total)} reviewed`, it: `Ripasso finito: ${concepts(total)}` })}
    </Text>
    <Text color="muted">
      {forgotten.length > 0
        ? nesso.text({ en: "Forgotten at first: ", it: "All'inizio dimenticati: " }) +
          forgotten.map(({ name }) => name).join(", ")
        : nesso.text({ en: "You remembered them all", it: "Li hai ricordati tutti" })}
    </Text>
  </Column>
);

function Overview({ project, selection, read }: Context & { read: Project }) {
  const now = nesso.now();
  const { canReview } = read;
  const byName = [...read.all.values()].sort((a, b) => a.name.localeCompare(b.name));
  const byDate = [...byName].sort((a, b) => a.due - b.due);
  const due = byDate.filter((it) => canReview(it) && it.due !== null && it.due <= now);
  const fresh = byName.filter((it) => canReview(it) && it.due === null);
  const later = byDate.filter((it) => canReview(it) && it.due > now);
  const without = byName.filter((it) => !canReview(it));

  const first = due.slice(0, ROUND);
  const inRound = [...first, ...fresh.slice(0, Math.min(NEW, ROUND - first.length))];
  const start = () => {
    round = { project, concepts: inRound.map(({ id }) => id), start: nesso.now(), ended: false };
    shown = new Set();
    nesso.select([]);
  };

  const all = due.length + fresh.length;
  const last = round?.project === project ? progress(read, round) : null;
  const parts = [
    due.length > 0 && count(due.length, nesso.text({ en: "due", it: "scaduto" }), nesso.text({ en: "due", it: "scaduti" })),
    fresh.length > 0 && count(fresh.length, nesso.text({ en: "new", it: "nuovo" }), nesso.text({ en: "new", it: "nuovi" })),
  ];
  const size = nesso.text({
    en: `. A round has ${inRound.length} of them`,
    it: `. Un giro ne ha ${inRound.length}`,
  });
  return (
    <Page id="overview">
      {last?.rated.length > 0 && <Summary {...last} />}
      <Column gap={6}>
        <Text size="title">
          {all > 0
            ? nesso.text({ en: `${all} to review`, it: `${all} da ripassare` })
            : nesso.text({ en: "Nothing to review now", it: "Niente da ripassare ora" })}
        </Text>
        {all > 0 && <Text color="muted">{parts.filter(Boolean).join(", ") + (inRound.length < all ? size : "")}</Text>}
        {all === 0 && later.length > 0 && (
          <Text color="muted">
            {nesso.text({ en: "Next: ", it: "Il prossimo: " })}{later[0].name}, {nesso.fromNow(later[0].due)}
          </Text>
        )}
      </Column>
      {all > 0 && (
        <Row>
          <Button variant="primary" shortcut="Space" onPress={start}>
            {last ? nesso.text({ en: "Start another round", it: "Inizia un altro giro" }) : nesso.text({ en: "Start", it: "Inizia" })}
          </Button>
        </Row>
      )}
      <Column gap={8} align="stretch">
        <List name="due" title={nesso.text({ en: "Due", it: "Scaduti" })} concepts={due} selection={selection} />
        <List name="new" title={nesso.text({ en: "New", it: "Nuovi" })} concepts={fresh} selection={selection} />
        <List name="later" title={nesso.text({ en: "Later", it: "Più avanti" })} concepts={later} selection={selection} />
        <List
          name="without"
          title={nesso.text({ en: "Not reviewed, without a note or connections", it: "Esclusi, senza nota né collegamenti" })}
          concepts={without}
          selection={selection}
        />
      </Column>
    </Page>
  );
}

/** Those of a concept, together when they have the same type and direction. */
function connections({ all, relations }: Project, { id }: Concept): Connection[] {
  const groups = new Map<string, Connection>();
  for (const { source, target, type } of relations) {
    if (source !== id && target !== id) continue;
    const isSource = source === id;
    const key = `${isSource} ${type}`;
    if (!groups.has(key)) {
      const label = type ? nesso.get(type, ["name"]).fields.name : "";
      groups.set(key, { isSource, type: label, others: [] });
    }
    groups.get(key).others.push(all.get(isSource ? target : source).name);
  }
  return [...groups.values()];
}

function Card({ read, state }: { read: Project; state: ReturnType<typeof progress> }) {
  const [concept] = state.left;
  const { id, name, note, answers } = concept;
  const now = nesso.now();
  const question = `${id} ${answers.length}`;
  const isShown = shown.has(question);
  const groups = connections(read, concept);
  const rate = (rating: number) => {
    nesso.run("review.rate", { concept: id, rating });
    nesso.select([]);
  };
  const end = (
    <Button variant="ghost" shortcut="Escape" onPress={() => { round.ended = true; }}>
      {nesso.text({ en: "End the round", it: "Termina il giro" })}
    </Button>
  );
  const footer = isShown ? (
    <Row gap={8} wrap>
      {ratings.map((label, i) => {
        const due = dueAfter([...answers, { at: now, rating: i + 1 }]);
        const when = i === 0 ? nesso.text({ en: "this round", it: "in questo giro" }) : nesso.fromNow(due);
        return <Button key={label} shortcut={`${i + 1}`} detail={when} onPress={() => rate(i + 1)}>{label}</Button>;
      })}
    </Row>
  ) : (
    <Row gap={8} wrap>
      <Button variant="primary" shortcut="Space" onPress={() => { shown.add(question); }}>
        {nesso.text({ en: "Show answer", it: "Mostra risposta" })}
      </Button>
      {end}
    </Row>
  );
  return (
    <Page id={question} footer={footer}>
      <Progress
        label={nesso.text({ en: `${state.left.length} left`, it: `Ne restano ${state.left.length}` })}
        value={1 - state.left.length / state.total}
      />
      <Column gap={8}>
        <Row gap={8}>
          <Text size="title">{name}</Text>
          {isShown && (
            <Button variant="ghost" onPress={() => nesso.select([id])}>
              {nesso.text({ en: "Edit", it: "Modifica" })}
            </Button>
          )}
        </Row>
        <Text color="muted">
          {groups.length === 0
            ? nesso.text({ en: "What is it?", it: "Che cos'è?" })
            : note === ""
              ? nesso.text({ en: "What is it connected to?", it: "A che cosa è collegato?" })
              : nesso.text({ en: "What is it, and what is it connected to?", it: "Che cos'è, e a che cosa è collegato?" })}
        </Text>
      </Column>
      {groups.length > 0 && (
        <Column gap={10}>
          {groups.map(({ isSource, type, others }) => {
            const known = <Text>{name}</Text>;
            const recalled = isShown
              ? <Text>{others.join(", ")}</Text>
              : <Text color="muted">{others.map(() => "?").join(" ")}</Text>;
            return (
              <Row key={`${isSource} ${type}`} gap={8} wrap>
                {isSource ? known : recalled}
                <Text color="muted">{`${type} →`.trim()}</Text>
                {isSource ? recalled : known}
              </Row>
            );
          })}
        </Column>
      )}
      {isShown && note !== "" && <Note>{note}</Note>}
    </Page>
  );
}

export const views = {
  review: (_: unknown, { project, selection }: Context) => {
    const all = read(project);
    const state = round?.project === project && !round.ended ? progress(all, round) : null;
    return state?.left.length > 0
      ? <Card read={all} state={state} />
      : <Overview project={project} selection={selection} read={all} />;
  },
};
