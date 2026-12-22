// Graph overview renderer plugin: lays the document out with the host's force simulation,
// draws it as `ui.scene` layers, and drags concepts through the live simulation.
const ui = require("@rune/ui");
const force = require("@nesso/force");
const document = require("@nesso/document");

// Nesso's Kernel theme, as in src/graph.rs.
const LIGHT = { bg: "#fafafb", fg: "#2f3237", muted: "#62666d", edge: "#a9aeb6", border: "#b4b8bf", surface: "#ffffff", primary: "#1a202b" };
const DARK = { bg: "#17181b", fg: "#e3e5e8", muted: "#9a9fa7", edge: "#5d6169", border: "#54575d", surface: "#1c1d20", primary: "#e6e8ec" };

let graph = null; // { concepts: [{ id, label }], relations: [{ source, target, label }] }
let sim = null;
let nodes = []; // [{ x, y, r }] per concept, from the simulation
let grab = null; // { index, dx, dy } while a concept is dragged
let timer = null; // ticks the simulation once a frame while it moves

function start(document) {
  graph = document;
  const links = graph.relations.flatMap(({ source, target }) => [source, target]);
  sim = force.simulation(graph.concepts.map(({ id }) => id), links);
  sim.settle();
  sync();
}

function sync() {
  const p = sim.positions();
  nodes = graph.concepts.map((_, i) => ({ x: p[3 * i], y: p[3 * i + 1], r: p[3 * i + 2] }));
}

function run() {
  timer ??= setInterval(() => {
    const moving = sim.tick();
    sync();
    if (!moving) {
      clearInterval(timer);
      timer = null;
    }
  }, 16);
}

// The host reads geometry as raw little-endian f32 bytes.
const f32 = (values) => new Uint8Array(new Float32Array(values).buffer);

function layers(c) {
  const lines = [];
  const arrows = [];
  for (const { source, target } of graph.relations) {
    if (source === target) continue;
    const from = nodes[source];
    const to = nodes[target];
    const angle = Math.atan2(to.y - from.y, to.x - from.x);
    const ex = to.x - Math.cos(angle) * (to.r + 1.5);
    const ey = to.y - Math.sin(angle) * (to.r + 1.5);
    lines.push(from.x, from.y, ex, ey);
    arrows.push(ex, ey);
    for (const side of [-1, 1]) {
      arrows.push(ex - Math.cos(angle + side * 0.45) * 6, ey - Math.sin(angle + side * 0.45) * 6);
    }
  }
  const outer = [];
  const border = [];
  const inner = [];
  const hits = [];
  const anchors = [];
  const labels = [];
  graph.concepts.forEach(({ label }, i) => {
    const { x, y, r } = nodes[i];
    outer.push(x, y, r + 0.75);
    border.push(x, y, r + 0.5);
    inner.push(x, y, r - 0.5);
    hits.push(x, y, r);
    anchors.push(x, y + r + 4);
    const line = label.replaceAll("\n", " ");
    labels.push(line.length > 32 ? line.slice(0, 31) + "…" : line);
  });
  const result = [
    { type: "lines", points: f32(lines), width: 0.75, color: c.edge },
    { type: "triangles", points: f32(arrows), color: c.muted },
    { type: "circles", points: f32(outer), color: c.bg },
    { type: "circles", points: f32(border), color: c.border },
  ];
  if (grab) {
    // A ring: the primary circle under the dragged concept's fill.
    const { x, y, r } = nodes[grab.index];
    result.push({ type: "circles", points: f32([x, y, r + 1]), color: c.primary });
  }
  result.push(
    { type: "circles", points: f32(inner), color: c.surface },
    { type: "texts", points: f32(anchors), texts: labels.join("\n"), size: 12, color: c.fg, halo: c.bg },
    { type: "hits", points: f32(hits) },
  );
  return result;
}

function onDrag(e) {
  if (e.phase === "down") {
    const { x, y } = nodes[e.index];
    grab = { index: e.index, dx: x - e.x, dy: y - e.y };
  }
  if (!grab) return;
  if (e.phase === "up") {
    // Esc puts every concept back; a plain release lets the layout settle around it.
    if (e.cancelled) sim.cancel();
    else sim.release();
    if (e.click) document.select(graph.concepts[grab.index].id);
    grab = null;
    sync();
    return;
  }
  sim.pin(grab.index, e.x + grab.dx, e.y + grab.dy);
  sync();
  run();
}

module.exports = {
  load: start,
  // No controls of its own; the host renders every plugin's toolbar.
  toolbar: () => null,
  render(view) {
    if (!graph) return ui.box({});
    return ui.scene({ layers: layers(view.dark ? DARK : LIGHT), onDrag });
  },
  // Keep the document across hot reloads of this file; the layout restarts from rest.
  saveHotState: () => graph,
  loadHotState(state) {
    if (state) start(state);
  },
};
