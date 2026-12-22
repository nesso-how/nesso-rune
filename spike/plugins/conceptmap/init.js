// Concept map renderer plugin: one of the document's maps, each concept where the map placed it.
// Dragging a concept moves it; letting go writes the position to the document.
const ui = require("@rune/ui");
const document = require("@nesso/document");

const LIGHT = { bg: "#fafafb", fg: "#2f3237", muted: "#62666d", edge: "#8d929a", border: "#c9ccd1", surface: "#ffffff", primary: "#1a202b" };
const DARK = { bg: "#17181b", fg: "#e3e5e8", muted: "#9a9fa7", edge: "#6d7179", border: "#4a4d53", surface: "#1c1d20", primary: "#e6e8ec" };
// Nesso's colour presets, in their light variant.
const PRESETS = { neutral: "#ffffff", sand: "#f3ead5", peach: "#f5e3d5", rose: "#f5dfe2", sage: "#e1ecde", mint: "#dceee8", sky: "#dfeaf5", lavender: "#e9e2f3" };
const SIZE = 14;
const HEIGHT = 44; // as Nesso's concept nodes, which also estimate their width from the label

let graph = null; // { concepts, relations, maps: [{ id, name, members, bends }] }
let active = null; // the shown map's id
let nodes = []; // its members, { concept, x, y, w, color, bold, italic }, topmost last
let press = null; // { node, dx, dy, from, moved } while a concept is dragged

const f32 = (values) => new Uint8Array(new Float32Array(values).buffer);
const width = (label) => Math.max(100, label.length * 8 + 26);

function show(id) {
  const map = graph.maps.find((m) => m.id === id) ?? graph.maps[0];
  active = map?.id ?? null;
  nodes = (map?.members ?? []).map((m) => ({ ...m, w: width(graph.concepts[m.concept].label) }));
}

// Text that stays legible on a fill, as Nesso's `contrastColor`.
function ink(fill) {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(fill.slice(i, i + 2), 16) / 255);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.5 ? "#1f2328" : "#ffffff";
}

// Relation curves as Nesso draws them, without its handle routing: each end leaves the side
// facing the other concept, and a bend shifts the curve sideways.
const centre = (n) => [n.x + n.w / 2, n.y + HEIGHT / 2];
function facing(from, to) {
  const [fx, fy] = centre(from);
  const [tx, ty] = centre(to);
  const [dx, dy] = [tx - fx, ty - fy];
  if (Math.abs(dx) / from.w >= Math.abs(dy) / HEIGHT) return dx >= 0 ? [1, 0] : [-1, 0];
  return dy >= 0 ? [0, 1] : [0, -1];
}
function port(n, [sx, sy]) {
  const [cx, cy] = centre(n);
  return [cx + (sx * n.w) / 2, cy + (sy * HEIGHT) / 2];
}
const offset = (distance) => (distance >= 0 ? distance / 2 : 6.25 * Math.sqrt(-distance));
function control([x, y], [ox, oy], [sx, sy]) {
  return sx ? [x + sx * offset(sx * (ox - x)), y] : [x, y + sy * offset(sy * (oy - y))];
}
// Adds a cubic from `s` to `t` to `lines` as segments.
function cubic(lines, s, c1, c2, t) {
  let last = s;
  for (let i = 1; i <= 24; i++) {
    const u = i / 24;
    const v = 1 - u;
    const w = [v * v * v, 3 * v * v * u, 3 * v * u * u, u * u * u];
    const next = [0, 1].map((k) => w[0] * s[k] + w[1] * c1[k] + w[2] * c2[k] + w[3] * t[k]);
    lines.push(...last, ...next);
    last = next;
  }
}
// An arrowhead with its tip at `[x, y]`, pointing along `[ux, uy]`.
const arrow = (arrows, [x, y], [ux, uy]) => arrows.push(x, y, x - ux * 8 - uy * 4, y - uy * 8 + ux * 4, x - ux * 8 + uy * 4, y - uy * 8 - ux * 4);

// Draws a relation from `a` to `b`, returning where its label goes.
function relation(lines, arrows, a, b, bend) {
  const [ss, ts] = [facing(a, b), facing(b, a)];
  const [s, t] = [port(a, ss), port(b, ts)];
  const [c1, c2] = [control(s, t, ss), control(t, s, ts)];
  const mid = [0, 1].map((k) => (s[k] + t[k]) / 8 + ((c1[k] + c2[k]) * 3) / 8);
  const normal = [s[1] - t[1], t[0] - s[0]];
  // Shifting both control points moves the midpoint by 3/4 of the shift.
  const shift = normal.map((n) => (n * bend * 4) / 3);
  cubic(lines, s, [c1[0] + shift[0], c1[1] + shift[1]], [c2[0] + shift[0], c2[1] + shift[1]], t);
  arrow(arrows, t, ts.map((n) => -n));
  return [mid[0] + normal[0] * bend, mid[1] + normal[1] * bend];
}

// Space between two concepts on `anchor`'s side.
function gap(anchor, other, [sx, sy]) {
  if (sx) return sx > 0 ? other.x - anchor.x - anchor.w : anchor.x - other.x - other.w;
  return sy > 0 ? other.y - anchor.y - HEIGHT : anchor.y - other.y - HEIGHT;
}

// As Nesso, relations of one type that leave or enter one side of a concept share a labelled
// stem when every other end is far enough away. Returns the bundles and the relations in them.
function bundle(byConcept, bends) {
  const candidates = new Map();
  graph.relations.forEach((r, index) => {
    const [a, b] = [byConcept.get(r.source), byConcept.get(r.target)];
    if (!a || !b || a === b || bends.get(index)) return;
    for (const [into, anchor, other] of [[false, a, b], [true, b, a]]) {
      const side = facing(anchor, other);
      const key = [into, anchor.concept, r.label, side].join();
      const candidate = candidates.get(key) ?? { into, anchor, side, label: r.label, members: [] };
      candidate.members.push({ index, other, gap: gap(anchor, other, side) });
      candidates.set(key, candidate);
    }
  });
  const bundled = new Set();
  const labelled = new Set();
  const bundles = [];
  for (const c of [...candidates.values()].sort((x, y) => y.members.length - x.members.length)) {
    const members = c.members.filter((m) => !bundled.has(m.index));
    const length = Math.max(36, (c.side[0] ? c.label.length * 6.5 + 12 : 20) + 24);
    const side = [c.anchor.concept, c.side].join();
    if (members.length < 2 || labelled.has(side) || members.some((m) => m.gap < length + 24)) continue;
    labelled.add(side);
    members.forEach((m) => bundled.add(m.index));
    bundles.push({ ...c, length, members });
  }
  return { bundles, bundled };
}

// Draws a bundle's stem and branches, returning where its label goes.
function stem(lines, arrows, { into, anchor, side, length, members }) {
  const start = port(anchor, side);
  const fork = [start[0] + side[0] * length, start[1] + side[1] * length];
  lines.push(...start, ...fork);
  if (into) arrow(arrows, start, side.map((n) => -n));
  for (const { other } of members) {
    const otherSide = facing(other, anchor);
    const end = port(other, otherSide);
    const ahead = (end[0] - fork[0]) * side[0] + (end[1] - fork[1]) * side[1] >= 0;
    cubic(lines, fork, control(fork, end, ahead ? side : side.map((n) => -n)), control(end, fork, otherSide), end);
    if (!into) arrow(arrows, end, otherSide.map((n) => -n));
  }
  return [start[0] + (side[0] * length) / 2, start[1] + (side[1] * length) / 2];
}

function layers(c) {
  const byConcept = new Map(nodes.map((n) => [n.concept, n]));
  const bends = new Map(graph.maps.find((m) => m.id === active).bends);
  const lines = [];
  const arrows = [];
  const tags = [];
  const tagTexts = [];
  const tag = ([x, y], text) => {
    tags.push(x, y - 8);
    tagTexts.push(text);
  };
  const { bundles, bundled } = bundle(byConcept, bends);
  for (const b of bundles) tag(stem(lines, arrows, b), b.label);
  graph.relations.forEach((r, index) => {
    const [a, b] = [byConcept.get(r.source), byConcept.get(r.target)];
    if (!a || !b || a === b || bundled.has(index)) return;
    tag(relation(lines, arrows, a, b, bends.get(index) ?? 0), r.label);
  });
  const result = [
    { type: "lines", points: f32(lines), width: 1.25, color: c.edge },
    { type: "triangles", points: f32(arrows), color: c.edge },
    { type: "texts", points: f32(tags), texts: tagTexts.join("\n"), size: 11, width: 160, color: c.muted, halo: c.bg },
  ];
  // A layer per concept, so each draws over the ones before it.
  for (const n of nodes) {
    const fill = n.color ? (PRESETS[n.color] ?? n.color) : c.surface;
    const pressed = press?.node === n;
    result.push(
      { type: "rects", points: f32([n.x - 1, n.y - 1, n.w + 2, HEIGHT + 2]), radius: 9, color: pressed ? c.primary : c.border },
      { type: "rects", points: f32([n.x, n.y, n.w, HEIGHT]), radius: 8, color: fill },
      {
        type: "texts",
        key: graph.concepts[n.concept].id,
        points: f32([n.x + n.w / 2, n.y + HEIGHT / 2 - SIZE * 0.65]),
        texts: graph.concepts[n.concept].label.replaceAll("\n", " "),
        size: SIZE,
        weight: n.bold ? 600 : 400,
        italic: n.italic,
        width: n.w - 16,
        color: n.color ? ink(fill) : c.fg,
      },
    );
  }
  result.push({ type: "hits", shape: "rect", points: f32(nodes.flatMap((n) => [n.x, n.y, n.w, HEIGHT])) });
  return result;
}

function onDrag(e) {
  if (e.phase === "down") {
    const node = nodes[e.index];
    if (!node) return;
    nodes.splice(e.index, 1);
    nodes.push(node);
    press = { node, dx: e.x - node.x, dy: e.y - node.y, from: [node.x, node.y], moved: false };
    return;
  }
  if (!press) return;
  const { node } = press;
  if (e.phase === "move") {
    node.x = e.x - press.dx;
    node.y = e.y - press.dy;
    press.moved = true;
    return;
  }
  const { from, moved } = press;
  press = null;
  const { id } = graph.concepts[node.concept];
  if (e.cancelled || e.click) [node.x, node.y] = from;
  if (e.click) document.select(id);
  else if (moved && !e.cancelled) {
    document.apply({ kind: "concept.position", map: active, id, value: { x: node.x, y: node.y } });
  }
}

module.exports = {
  // Also called with the updated document after each edit.
  load(next) {
    graph = next;
    show(active);
  },
  render(view) {
    if (!graph || !nodes.length) return ui.box({});
    return ui.scene({ layers: layers(view.dark ? DARK : LIGHT), onDrag, fit: active });
  },
  // Picks the shown map.
  toolbar() {
    if (!graph || graph.maps.length < 2) return null;
    const tabs = graph.maps.map((m) =>
      ui.row(
        { key: m.id, px: 10, py: 5, radius: 6, ...(m.id === active && { fill: "control-off" }), hover: "hover", onPress: () => show(m.id) },
        [ui.text(m.name, { size: 13, color: m.id === active ? "text" : "text-secondary" })],
      ),
    );
    return ui.row({ gap: 2, pad: 2, radius: 8, fill: "card", border: "card-border", borderWidth: 1 }, tabs);
  },
  saveHotState: () => graph && { graph, active },
  loadHotState(state) {
    if (!state) return;
    graph = state.graph;
    show(state.active);
  },
};
