// The Maps plugin: the concepts of a project, each where its `maps.node` record says, and the
// relations between them, bent as their `maps.curve` says.
const ui = require("@rune/ui");
const nesso = require("nesso");
const { arrowhead, bendAt, route } = require("./curves.js");

const HEIGHT = 44;
const FONT = { size: 14 };
const LABEL = { size: 11 };
const LABEL_WIDTH = 160;
// What isn't a record but reacts to the pointer: the dot that bends the selected relation, and a
// segment that several relations share.
const BEND = "bend";
const SHARED = "shared";

// Where the concepts without a record are, by membership.
const places = new Map();
// The last of them, to have it in view.
let placed;
// The last event of the drag in progress.
let drag;

const ref = (id) => ({ "@id": id });
const widths = new Map();
function width(name) {
  if (!widths.has(name)) widths.set(name, Math.max(100, Math.ceil(nesso.measure(name, FONT)) + 26));
  return widths.get(name);
}

function read(project, selection = []) {
  const nodes = nesso.list("membership", { project: ref(project) }, ["concept"]).map((membership) => {
    const [node] = nesso.list("maps.node", { membership: ref(membership.id) }, ["x", "y"]);
    const id = membership.fields.concept["@id"];
    const { name } = nesso.get(id, ["name"]).fields;
    const [x, y] = node ? [node.fields.x, node.fields.y] : (places.get(membership.id) ?? []);
    const w = width(name || "Untitled");
    return { id, name, membership: membership.id, node: node?.id, x, y, w, h: HEIGHT };
  });
  const relations = connect(project, nodes);
  place(nodes, relations, selection);
  return { nodes, relations };
}

// The relations between these concepts.
function connect(project, nodes) {
  const byConcept = new Map(nodes.map((n) => [n.id, n]));
  const bent = ["relation", "source", "target", "bend"];
  const curves = nesso.list("maps.curve", { project: ref(project) }, bent);
  const byRelation = new Map(curves.map(({ fields }) => [fields.relation["@id"], fields]));
  const labels = new Map();
  const label = (type) => {
    if (!labels.has(type)) {
      const text = nesso.get(type, ["name"]).fields.name;
      labels.set(type, { text, w: Math.min(LABEL_WIDTH, nesso.measure(text, LABEL)) });
    }
    return labels.get(type);
  };
  return nodes.flatMap((a) =>
    nesso.list("relation", { source: ref(a.id) }, ["target", "type"]).flatMap(({ id, fields }) => {
      const b = byConcept.get(fields.target["@id"]);
      if (!b) return [];
      const type = fields.type?.["@id"];
      return [{ id, a, b, type, label: type && label(type), bend: bendOf(byRelation.get(id), a, b) }];
    }),
  );
}

// A curve is measured from its own source to its own target. So it still holds for a relation that
// was inverted, but not for one that now goes to another concept.
function bendOf(curve, a, b) {
  const [source, target] = [curve?.source["@id"], curve?.target["@id"]];
  if (source === a.membership && target === b.membership) return curve.bend;
  return source === b.membership && target === a.membership ? -curve.bend : 0;
}

// Puts those without a place in the first spot that is free: around a concept they are related to,
// or on a grid under the others. If the selected relation is one of theirs, it decides: they joined
// by being connected.
function place(nodes, relations, selection) {
  const there = nodes.filter((n) => n.x !== undefined);
  if (there.length === nodes.length) return;
  // The spots of those that left are free again.
  for (const id of places.keys()) if (!nesso.get(id, [])) places.delete(id);
  const saved = there.filter((n) => n.node);
  const left = saved.length ? Math.min(...saved.map((n) => n.x)) : 0;
  const top = saved.length ? Math.max(...saved.map((n) => n.y)) + 2 * HEIGHT : 0;
  const columns = Math.max(4, Math.ceil(Math.sqrt(nodes.length)));
  let spot = 0;
  const grid = () => {
    const at = [left + (spot % columns) * 200, top + Math.floor(spot / columns) * 2 * HEIGHT];
    spot++;
    return at;
  };
  const near = new Map();
  const decides = ({ id }) => Number(selection.includes(id));
  for (const { a, b } of [...relations].sort((r, s) => decides(r) - decides(s))) {
    if (a.x === undefined && b.x !== undefined) near.set(a, around(b, a));
    if (b.x === undefined && a.x !== undefined) near.set(b, around(a, b));
  }
  for (const n of nodes.filter((n) => n.x === undefined)) {
    const next = near.get(n) ?? grid;
    do [n.x, n.y] = next();
    while (there.some((o) => overlap(n, o)));
    there.push(n);
    places.set(n.membership, [n.x, n.y]);
    placed = [n.x, n.y, n.w, HEIGHT];
  }
}

const AROUND = [[1, 0], [-1, 0], [0, 1], [0, -1], [1, 1], [-1, 1], [1, -1], [-1, -1]];

// Leaves space for a relation and its type, and goes farther after each turn.
function around(o, n) {
  let spot = 0;
  return () => {
    const [right, down] = AROUND[spot % AROUND.length];
    const turn = 1 + Math.floor(spot / AROUND.length);
    spot++;
    const x = o.x + (o.w - n.w) / 2 + right * turn * ((o.w + n.w) / 2 + 100);
    return [x, o.y + down * turn * 3 * HEIGHT];
  };
}

const overlap = (a, b) =>
  a.x < b.x + b.w && b.x < a.x + a.w && Math.abs(a.y - b.y) < HEIGHT;

function draw({ id, name, x, y, w }, selected) {
  return [
    {
      type: "rects",
      points: [x, y, w, HEIGHT],
      radius: 8,
      color: "background",
      border: selected ? { width: 2, color: "primary" } : { width: 1, color: "border" },
      ids: [id],
    },
    {
      ...FONT,
      type: "texts",
      points: [x + w / 2, y + HEIGHT / 2],
      texts: [name || "Untitled"],
      width: w,
      color: name ? "text" : "muted",
    },
  ];
}

function drawLines(lines, selected) {
  const color = selected ? "primary" : "line";
  const targets = (lines) => ({ ids: lines.map((line) => line.id ?? SHARED), drag: false });
  const labeled = lines.filter((line) => line.label);
  // Over the dot that bends it.
  const up = selected ? 18 : 0;
  return [
    {
      type: "curves",
      points: lines.flatMap((line) => line.points),
      width: selected ? 1.5 : 1.2,
      color,
      ...targets(lines),
    },
    {
      type: "triangles",
      points: lines.filter((line) => line.tip).flatMap((line) => arrowhead(line.points)),
      color,
    },
    {
      type: "rects",
      points: labeled.flatMap(({ label, middle: [x, y] }) => [
        x - label.w / 2 - 4,
        y - up - 8,
        label.w + 8,
        16,
      ]),
      color: "background",
      ...targets(labeled),
    },
    {
      ...LABEL,
      type: "texts",
      points: labeled.flatMap(({ middle: [x, y] }) => [x, y - up]),
      texts: labeled.map((line) => line.label.text),
      width: LABEL_WIDTH,
      color: selected ? "text" : "muted",
    },
  ];
}

// It is easier to grab than it looks.
function drawDot([x, y]) {
  const circle = (r) => ({ type: "rects", points: [x - r, y - r, 2 * r, 2 * r], radius: r });
  return [
    { ...circle(12), ids: [BEND] },
    { ...circle(4.5), color: "background", border: { width: 1.5, color: "primary" } },
  ];
}

const hint = (text, x, y) => ({
  ...FONT,
  type: "texts",
  points: [x, y],
  texts: [text],
  width: 340,
  color: "muted",
});

// Under the concepts, until two are connected.
function connectHint(nodes, relations) {
  if (nodes.length < 2 || relations.length) return [];
  const left = Math.min(...nodes.map((n) => n.x));
  const right = Math.max(...nodes.map((n) => n.x + n.w));
  const bottom = Math.max(...nodes.map((n) => n.y)) + HEIGHT;
  return [hint("Select a concept, then “Connect to…” in its menu", (left + right) / 2, bottom + 24)];
}

const views = {
  map(view, { project, selection }) {
    const { nodes, relations } = read(project, selection);
    const isSelected = ({ id }) => selection.includes(id);
    const bent = drag?.id === BEND && relations.find(isSelected);
    if (bent) bent.bend = bendAt(bent, drag.x, drag.y);
    const moved = nodes.find((n) => n.id === drag?.id);
    if (moved) {
      moved.x += drag.dx;
      moved.y += drag.dy;
    }
    // Over the others.
    const over = (n) => (n === moved ? 2 : isSelected(n) ? 1 : 0);
    nodes.sort((a, b) => over(a) - over(b));
    const lines = route(relations);
    const selected = lines.filter(isSelected);
    const layers = [
      ...drawLines(lines.filter((line) => !isSelected(line)), false),
      ...drawLines(selected, true),
      ...nodes.flatMap((n) => draw(n, isSelected(n))),
      ...selected.filter((line) => line.bends).flatMap((line) => drawDot(line.middle)),
      ...connectHint(nodes, relations),
    ];
    return ui.scene({
      layers: nodes.length ? layers : [hint("Double-click to add the first concept", 0, 0)],
      fit: project,
      reveal: nodes.length ? placed : [-150, -10, 300, 20],
      onClick({ id, x, y, double }) {
        if (id === BEND) {
          if (double) nesso.run("maps.bend", { project, relation: selection[0], bend: 0 });
          return;
        }
        if (id === SHARED) return;
        if (id || !double) return nesso.select(id ? [id] : []);
        const created = crypto.randomUUID();
        const at = { x: x - width("Untitled") / 2, y: y - HEIGHT / 2 };
        nesso.run("maps.create-concept", { project, id: created, ...at });
        nesso.select([created], { rename: true });
      },
      onDrag({ phase, ...event }) {
        drag = phase === "move" ? event : undefined;
        if (phase !== "end") return;
        const { id, x, y, dx, dy } = event;
        const { nodes, relations } = read(project);
        // What is dragged can leave the project in the meantime.
        const bent = id === BEND && relations.find(isSelected);
        if (bent) {
          const bend = bendAt(bent, x, y);
          nesso.run("maps.bend", { project, relation: bent.id, bend });
        }
        const moved = nodes.find((n) => n.id === id);
        if (moved) {
          const { membership } = moved;
          nesso.run("maps.move", { membership, x: moved.x + dx, y: moved.y + dy });
        }
      },
    });
  },
};

const commands = {
  // Saves also the places of the concepts that have no record yet, so that they stay there.
  move({ membership, x, y }) {
    const project = nesso.get(membership).fields.project["@id"];
    const nodes = read(project).nodes.filter((n) => !n.node || n.membership === membership);
    nesso.apply(
      nodes.map((n) => {
        const at = n.membership === membership ? { x, y } : { x: n.x, y: n.y };
        if (n.node) return { update: n.node, fields: at };
        return { create: "maps.node", fields: { membership: ref(n.membership), ...at } };
      }),
    );
  },
  "create-concept"({ project, id, x, y }) {
    const created = nesso.run("concept.create", { name: "", project, id });
    const ends = { project: ref(project), concept: ref(created.id) };
    const [membership] = nesso.list("membership", ends);
    nesso.apply([{ create: "maps.node", fields: { membership: ref(membership.id), x, y } }]);
    return created;
  },
  bend({ project, relation, bend }) {
    const key = { project: ref(project), relation: ref(relation) };
    const [curve] = nesso.list("maps.curve", key);
    if (!bend) return nesso.apply(curve ? [{ delete: curve.id }] : []);
    const [source, target] = ["source", "target"].map((end) => {
      const concept = nesso.get(relation).fields[end];
      const [membership] = nesso.list("membership", { project: ref(project), concept });
      if (!membership) throw new Error(`The ${end} of the relation is not in the project; add it first`);
      return ref(membership.id);
    });
    const fields = { source, target, bend };
    nesso.apply([
      curve
        ? { update: curve.id, fields }
        : { create: "maps.curve", fields: { ...key, ...fields } },
    ]);
  },
};

module.exports = { views, commands };
