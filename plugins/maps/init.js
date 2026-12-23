// The Maps plugin: the concepts of a project, each where its `maps.node` record says.
const ui = require("@rune/ui");
const nesso = require("nesso");

const HEIGHT = 44;
const FONT = { size: 14 };

// Where the concepts without a record are, by membership.
const places = new Map();
// The last of them, to have it in view.
let placed;
// The concept being moved, and how far it is from its place: { id, dx, dy }.
let drag;

const ref = (id) => ({ "@id": id });
const width = (name) => Math.max(100, Math.ceil(nesso.measure(name, FONT)) + 26);

function read(project) {
  const nodes = nesso.list("membership", { project: ref(project) }).map((membership) => {
    const [node] = nesso.list("maps.node", { membership: ref(membership.id) });
    const id = membership.fields.concept["@id"];
    const { name } = nesso.get(id).fields;
    const [x, y] = node ? [node.fields.x, node.fields.y] : (places.get(membership.id) ?? []);
    const w = width(name || "Untitled");
    return { id, name, membership: membership.id, node: node?.id, x, y, w };
  });
  place(nodes);
  return nodes;
}

// Puts those without a place on a grid under the others, in the first spots that are free.
function place(nodes) {
  const there = nodes.filter((n) => n.x !== undefined);
  if (there.length === nodes.length) return;
  // The spots of those that left are free again.
  for (const id of places.keys()) if (!nesso.get(id)) places.delete(id);
  const saved = there.filter((n) => n.node);
  const left = saved.length ? Math.min(...saved.map((n) => n.x)) : 0;
  const top = saved.length ? Math.max(...saved.map((n) => n.y)) + 2 * HEIGHT : 0;
  const columns = Math.max(4, Math.ceil(Math.sqrt(nodes.length)));
  let spot = 0;
  for (const n of nodes.filter((n) => n.x === undefined)) {
    do {
      n.x = left + (spot % columns) * 200;
      n.y = top + Math.floor(spot / columns) * 2 * HEIGHT;
      spot++;
    } while (there.some((o) => overlap(n, o)));
    there.push(n);
    places.set(n.membership, [n.x, n.y]);
    placed = [n.x, n.y, n.w, HEIGHT];
  }
}

const overlap = (a, b) =>
  a.x < b.x + b.w && b.x < a.x + a.w && Math.abs(a.y - b.y) < HEIGHT;

function draw({ id, name, x, y, w }, selected) {
  const edge = selected ? 2 : 1;
  const rects = { type: "rects", radius: 8 };
  return [
    {
      ...rects,
      points: [x - edge, y - edge, w + 2 * edge, HEIGHT + 2 * edge],
      radius: 8 + edge,
      color: selected ? "primary" : "border",
    },
    { ...rects, points: [x, y, w, HEIGHT], color: "background", ids: [id] },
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

const hint = {
  ...FONT,
  type: "texts",
  points: [0, 0],
  texts: ["Double-click to add the first concept"],
  width: 300,
  color: "muted",
};

const views = {
  map(view, { project, selection }) {
    const nodes = read(project);
    const moved = nodes.find((n) => n.id === drag?.id);
    if (moved) {
      moved.x += drag.dx;
      moved.y += drag.dy;
    }
    // Over the others.
    const over = (n) => (n === moved ? 2 : selection.includes(n.id) ? 1 : 0);
    nodes.sort((a, b) => over(a) - over(b));
    return ui.scene({
      layers: nodes.length ? nodes.flatMap((n) => draw(n, selection.includes(n.id))) : [hint],
      fit: project,
      reveal: nodes.length ? placed : [-150, -10, 300, 20],
      onClick({ id, x, y, double }) {
        if (id || !double) return nesso.select(id ? [id] : []);
        const created = crypto.randomUUID();
        const at = { x: x - width("Untitled") / 2, y: y - HEIGHT / 2 };
        nesso.run("maps.create-concept", { project, id: created, ...at });
        nesso.select([created], { rename: true });
      },
      onDrag({ phase, id, dx, dy }) {
        drag = phase === "move" ? { id, dx, dy } : undefined;
        if (phase !== "end") return;
        const moved = read(project).find((n) => n.id === id);
        // It can leave the project while it is dragged.
        if (!moved) return;
        nesso.run("maps.move", { membership: moved.membership, x: moved.x + dx, y: moved.y + dy });
      },
    });
  },
};

const commands = {
  // Saves also the places of the concepts that have no record yet, so that they stay there.
  move({ membership, x, y }) {
    const project = nesso.get(membership).fields.project["@id"];
    const nodes = read(project).filter((n) => !n.node || n.membership === membership);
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
};

module.exports = { views, commands };
