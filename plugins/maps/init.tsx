// The Maps plugin: the concepts of a project, each where its `maps.node` record says, and the
// relations between them, bent as their `maps.curve` says.
import nesso, { Button, ColorPicker, Row, Scene } from "nesso";
import { bounds, enclose } from "./boxes.js";
import { arrowhead, bendAt, route } from "./curves.js";

const HEIGHT = 44;
const FONT = { size: 14 };
const LABEL = { size: 11 };
const LABEL_WIDTH = 160;
// The names of the colors that follow the theme; any other is `#rrggbb`.
const PRESETS = ["neutral", "sand", "peach", "rose", "sage", "mint", "sky", "lavender"];
// What a concept has on the map.
const STYLES = {
  bold: nesso.text({ en: "Bold", it: "Grassetto" }),
  italic: nesso.text({ en: "Italic", it: "Corsivo" }),
  strikethrough: nesso.text({ en: "Strikethrough", it: "Barrato" }),
};
const PLACE = ["x", "y", "color", ...Object.keys(STYLES)];
// What isn't a record but reacts to the pointer: the dots of what is selected, which bend a relation,
// move its ends, or connect a concept or those of a box.
const BEND = "bend";
const SOURCE = "source";
const TARGET = "target";
const CONNECT = "connect";
const FIRST = nesso.text({
  en: "Double-click to add the first concept",
  it: "Fai doppio clic per aggiungere il primo concetto",
});
const UNTITLED = nesso.text({ en: "Untitled", it: "Senza nome" });
// How far from its center a dot can be grabbed.
const REACH = 12;

// Where the concepts without a record are, by membership.
const places = new Map();
// Where the last of them is, or those pasted since, to have them in view: the project, one of the
// concepts, and the rectangle.
let placed;
// The last event of the drag in progress.
let drag;
// The styles of the selected concepts, as last read.
let styled;
// The color being tried in the picker, and the memberships of its concepts.
let tried;
// Whether the boxes around concepts are shown.
let boxed = true;

const ref = (id) => ({ "@id": id });
const widths = new Map();
function width(name, bold = false) {
  const key = `${bold} ${name}`;
  if (!widths.has(key)) {
    widths.set(key, Math.max(100, Math.ceil(nesso.measure(name, { ...FONT, bold })) + 26));
  }
  return widths.get(key);
}

// A file edited by hand can hold any text, which would stop the scene.
const isColor = (color) => PRESETS.includes(color) || /^#[0-9a-f]{6}$/i.test(color);

// What a drag of this concept, or of the box around these, moves: also the others, if they are all
// selected.
function dragged(nodes, selected, id) {
  const ids = [id].flat();
  const moved = ids.every((id) => selected.has(id)) ? selected : new Set(ids);
  return nodes.filter((n) => moved.has(n.id));
}

function read(project, selection = []) {
  const nodes = nesso.list("membership", { project: ref(project) }, ["concept"]).map((membership) => {
    const [node] = nesso.list("maps.node", { membership: ref(membership.id) }, PLACE);
    const id = membership.fields.concept["@id"];
    const { name } = nesso.get(id, ["name"]).fields;
    const [left, top] = places.get(membership.id) ?? [];
    const { x, y, color, ...style } = node?.fields ?? { x: left, y: top };
    const w = width(name || UNTITLED, style.bold);
    const look = { color: isColor(color) ? color : undefined, style };
    return { id, name, membership: membership.id, node: node?.id, x, y, w, h: HEIGHT, ...look };
  });
  const relations = connect(project, nodes);
  place(project, nodes, relations, selection);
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
function place(project, nodes, relations, selection) {
  const there = nodes.filter((n) => n.x !== undefined);
  if (there.length === nodes.length) return;
  // The spots of those that left are free again.
  for (const id of places.keys()) if (!nesso.get(id, [])) places.delete(id);
  const saved = there.filter((n) => n.node);
  const left = saved.length ? Math.min(...saved.map((n) => n.x)) : 0;
  const top = saved.length ? Math.max(...saved.map((n) => n.y)) + 2 * HEIGHT : 0;
  const columns = Math.max(4, Math.ceil(Math.sqrt(nodes.length)));
  const free = grid(left, top, columns);
  const near = new Map();
  const decides = ({ id }) => Number(selection.includes(id));
  for (const { a, b } of [...relations].sort((r, s) => decides(r) - decides(s))) {
    if (a.x === undefined && b.x !== undefined) near.set(a, around(b, a));
    if (b.x === undefined && a.x !== undefined) near.set(b, around(a, b));
  }
  for (const n of nodes.filter((n) => n.x === undefined)) {
    const spots = near.get(n) ?? free;
    do [n.x, n.y] = spots.next().value;
    while (there.some((o) => overlap(n, o)));
    there.push(n);
    places.set(n.membership, [n.x, n.y]);
    placed = { project, id: n.id, rect: [n.x, n.y, n.w, HEIGHT] };
  }
}

function* grid(left, top, columns) {
  for (let row = 0; ; row++) {
    for (let i = 0; i < columns; i++) yield [left + i * 200, top + row * 2 * HEIGHT];
  }
}

const AROUND = [[1, 0], [-1, 0], [0, 1], [0, -1], [1, 1], [-1, 1], [1, -1], [-1, -1]];

// Leaves space for a relation and its type, and goes farther after each turn.
function* around(o, n) {
  for (let turn = 1; ; turn++) {
    for (const [right, down] of AROUND) {
      const x = o.x + (o.w - n.w) / 2 + right * turn * ((o.w + n.w) / 2 + 100);
      yield [x, o.y + down * turn * 3 * HEIGHT];
    }
  }
}

const overlap = (a, b) =>
  a.x < b.x + b.w && b.x < a.x + a.w && Math.abs(a.y - b.y) < HEIGHT;

// A selected one has a halo, which shows whatever its color is.
function draw({ id, name, x, y, w, color, style }, selected, faded) {
  const whole = { type: "rects", points: [x, y, w, HEIGHT], radius: 8 };
  const halo = { points: [x - 2, y - 2, w + 4, HEIGHT + 4], radius: 10, opacity: 0.16 };
  return [
    ...(selected ? [{ type: "rects", ...halo, color: "primary" }] : []),
    {
      ...whole,
      color: color || "background",
      border: { width: 1, color: selected ? "primary" : "border" },
      ids: [id],
    },
    {
      ...FONT,
      ...style,
      type: "texts",
      points: [x + w / 2, y + HEIGHT / 2],
      texts: [name || UNTITLED],
      width: w,
      color: color ? { on: color } : name ? "text" : "muted",
    },
    // Over it, so that the name stays readable on its color, and what is behind doesn't show.
    ...(faded ? [{ ...whole, color: "background", opacity: 0.6 }] : []),
  ];
}

// Behind everything else, and see-through, also its border.
function drawBox({ x, y, w, h, members }, selected) {
  return {
    type: "rects",
    points: [x, y, w, h],
    radius: 12,
    color: "surface",
    border: { width: 1, color: selected ? "primary" : "line", dashed: true },
    opacity: 0.5,
    ids: [members],
  };
}

// Behind the labels of lines, which go `up` to leave space for the dot that bends one.
function underLabels(lines, up) {
  const labeled = lines.filter((line) => line.label);
  return {
    type: "rects",
    points: labeled.flatMap(({ label, middle: [x, y] }) => [
      x - label.w / 2 - 4,
      y - up - 8,
      label.w + 8,
      16,
    ]),
    ids: labeled.map((line) => line.ids),
    drag: false,
  };
}

function drawLines(lines, selected, up) {
  const color = selected ? "primary" : "line";
  const labeled = lines.filter((line) => line.label);
  return [
    {
      type: "curves",
      points: lines.flatMap((line) => line.points),
      width: selected ? 1.5 : 1.2,
      color,
      ids: lines.map((line) => line.ids),
      drag: false,
    },
    {
      type: "triangles",
      points: lines.filter((line) => line.tip).flatMap((line) => arrowhead(line.points)),
      color,
    },
    { ...underLabels(lines, up), color: "background" },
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

// Dots on the ends that can be moved, and in the middle if they leave space for it.
function drawDots({ points, middle, ends }) {
  const at = { [SOURCE]: points.slice(0, 2), [TARGET]: points.slice(6), [BEND]: middle };
  const apart = (end) => Math.hypot(at[end][0] - middle[0], at[end][1] - middle[1]) > 2 * REACH;
  const dots = ends.length === 2 && ends.every(apart) ? [BEND, ...ends] : ends;
  return dots.flatMap((id) => drawDot(id, at[id]));
}

// It is easier to grab than it looks.
function drawDot(id, [x, y]) {
  const circle = (r) => ({ type: "rects", points: [x - r, y - r, 2 * r, 2 * r], radius: r });
  return [
    { ...circle(REACH), ids: [id] },
    { ...circle(4.5), color: "background", border: { width: 1.5, color: "primary" } },
  ];
}

const hint = (text, x, y) => ({
  ...FONT,
  type: "texts",
  points: [x, y],
  texts: [text],
  width: 440,
  color: "muted",
});

// Under the concepts, until two are connected.
function connectHint(nodes, relations) {
  if (nodes.length < 2 || relations.length) return [];
  const { x, y, w, h } = bounds(nodes);
  const text = nesso.text({
    en: "Select a concept and drag its dot to another",
    it: "Seleziona un concetto e trascina il suo puntino su un altro",
  });
  return [hint(text, x + w / 2, y + h + 24)];
}

const enclosed = (nodes, relations) =>
  boxed ? enclose(nodes, relations) : { boxes: [], relations };

const isOver = ({ x, y }, n, by = 0) =>
  x > n.x - by && x < n.x + n.w + by && y > n.y - by && y < n.y + n.h + by;

// What the drag of a dot at an end does to the selected relations: the end it moves, and the concept
// they can all go to.
function pull({ nodes, relations }, selected, { id, ...at }) {
  if (id !== SOURCE && id !== TARGET) return;
  const held = relations.filter(({ id }) => selected.has(id));
  // The selection can change in the meantime.
  if (!held.length || held.length !== selected.size) return;
  const [end, other] = id === SOURCE ? ["a", "b"] : ["b", "a"];
  const fixed = held.map((r) => r[other]);
  const over = nodes.findLast((n) => isOver(at, n));
  const same = (r) => held.some((h) => r[other] === h[other] && r.type === h.type);
  const there = relations.some((r) => r[end] === over && same(r));
  const stays = there || fixed.some((n) => isOver(at, n));
  return { held, end, to: stays ? undefined : over };
}

const conceptsOf = ({ id, members }) => members ?? [id];

// What has the dot that connects: the only concept selected, or the box of exactly those selected.
const origin = (nodes, boxes, selected) =>
  [...nodes, ...boxes].find((n) => {
    const ids = conceptsOf(n);
    return ids.length === selected.size && ids.every((id) => selected.has(id));
  });

// What the drag of that dot connects: where it is from, what it is over, and the concept or the box
// it can go to. Two boxes aren't connected, nor a concept with the box it is in.
function link(nodes, boxes, selected, { id, ...at }) {
  const from = id === CONNECT && origin(nodes, boxes, selected);
  if (!from) return;
  const over = isOver(at, from)
    ? from
    : (nodes.findLast((n) => isOver(at, n)) ??
      // A drag that barely leaves the dot does nothing.
      (isOver(at, from, REACH) ? from : boxes.find((box) => isOver(at, box))));
  const stays = over === from || (over?.members && (from.members || over.members.includes(from.id)));
  return { from, over, to: stays ? undefined : over };
}

// With a relation from each of these concepts.
function create(project, x, y, sources = []) {
  const id = crypto.randomUUID();
  const at = { x: x - width(UNTITLED) / 2, y: y - HEIGHT / 2 };
  nesso.run("maps.create-concept", { project, id, ...at });
  for (const source of sources) nesso.run("maps.connect", { source, target: id });
  nesso.select([id], { rename: true });
}

// Adds these concepts to the project as they are on the map of `from`, together: where they are
// there, or under the others if one would be on another. Those already in the project stay as they
// are, unless they were copied here: then new ones like them go next to them.
function paste(project, { concepts, from, cut }) {
  const last = placed;
  const pasted = new Set(concepts);
  const isPasted = ({ id }) => pasted.has(id);
  const source = from ? read(from) : { nodes: [], relations: [] };
  const there = read(project).nodes;
  placed = last;
  const here = new Set(there.map((n) => n.id));
  const copied = from === project && !cut ? concepts.filter((id) => here.has(id)) : [];
  const copies = new Map(copied.map((id) => [id, crypto.randomUUID()]));
  const isNew = ({ id }) => copies.has(id) || !here.has(id);
  const nodes = source.nodes.filter(isPasted);
  const added = nodes.filter(isNew);
  const isOver = () => added.some((n) => there.some((o) => overlap(n, o)));
  const shift = (right, down) => {
    for (const n of added) [n.x, n.y] = [n.x + right, n.y + down];
  };
  if (copies.size) {
    while (isOver()) shift(40, 40);
  } else if (isOver()) {
    const bottom = Math.max(...there.map((n) => n.y));
    shift(0, bottom + 2 * HEIGHT - Math.min(...added.map((n) => n.y)));
  }
  const byId = new Map(nodes.map((n) => [n.id, n]));
  for (const concept of concepts) {
    const n = byId.get(concept);
    const copy = copies.get(concept);
    const leaves = cut && n && from !== project ? from : undefined;
    if (here.has(concept) && !copy && !leaves) continue;
    const look = n && { x: n.x, y: n.y, color: n.color, ...n.style };
    nesso.run("maps.paste-concept", { project, concept, copy, from: leaves, ...look });
  }
  for (const { id, a, b, label, bend } of source.relations) {
    if (!isPasted(a) || !isPasted(b)) continue;
    let relation = id;
    if (copies.size) {
      relation = crypto.randomUUID();
      const [source, target] = [copies.get(a.id), copies.get(b.id)];
      nesso.run("maps.connect", { id: relation, source, target, type: label?.text });
    }
    if (bend && (isNew(a) || isNew(b))) nesso.run("maps.bend", { project, relation, bend });
  }
  if (added.length) {
    // Those without a record would go elsewhere, now that others have one.
    const loose = there.find((n) => !n.node);
    if (loose) nesso.run("maps.move", { membership: loose.membership, x: loose.x, y: loose.y });
    const { x, y, w, h } = bounds(added);
    placed = { project, id: copies.get(added[0].id) ?? added[0].id, rect: [x, y, w, h] };
  }
  nesso.select(concepts.map((id) => copies.get(id) ?? id));
}

export const views = {
  map(view, { project, selection, cut, picture }) {
    const { nodes, relations } = read(project, selection);
    for (const n of nodes) if (tried?.memberships.has(n.membership)) n.color = tried.color;
    const ids = new Set(selection);
    const only = ids.size === 1 ? selection[0] : undefined;
    const isSelected = ({ id }) => id === CONNECT || ids.has(id);
    const bent = drag?.id === BEND && relations.find(isSelected);
    if (bent) bent.bend = bendAt(bent, drag.x, drag.y);
    const moved = new Set(dragged(nodes, ids, drag?.id));
    for (const n of moved) {
      n.x += drag.dx;
      n.y += drag.dy;
    }
    const pointer = { x: drag?.x, y: drag?.y, w: 1, h: 1 };
    const pulled = drag && pull({ nodes, relations }, ids, drag);
    if (pulled) {
      const { held, end, to } = pulled;
      // With a type of their own, they share no segment with the others.
      const moves = { [end]: to ?? pointer, bend: 0, type: drag.id };
      for (const relation of held) Object.assign(relation, moves);
    }
    // Over the others.
    const over = (n) => (moved.has(n) ? 2 : isSelected(n) ? 1 : 0);
    nodes.sort((a, b) => over(a) - over(b));
    const near = enclosed(nodes, relations);
    const linked = drag && link(nodes, near.boxes, ids, drag);
    if (linked) {
      const { from: a, to: b = pointer } = linked;
      near.relations.push({ id: CONNECT, a, b, type: CONNECT });
    }
    const to = (pulled ?? linked)?.to;
    const source = origin(nodes, near.boxes, ids);
    const lines = route(near.relations);
    const has = (id) => isSelected({ id });
    const shines = ({ ids, merged }) => (merged ? ids.some(has) : ids.every(has));
    const [selected, others] = [lines.filter(shines), lines.filter((line) => !shines(line))];
    const up = only && !selected[0]?.merged ? 18 : 0;
    // Those of the only relation selected, or of the segment that all those selected share.
    const isHeld = (line) => line.ids.length === ids.size && line.ids.every((id) => ids.has(id));
    const dots = lines.filter(isHeld).flatMap(drawDots);
    const layers = [
      ...near.boxes.map((box) => drawBox(box, box === to || box.members.every(has))),
      ...drawLines(others, false, 0),
      ...drawLines(selected, true, up),
      // Again over all the lines, so that a selected one doesn't take their clicks.
      underLabels(others, 0),
      underLabels(selected, up),
      // While one is dragged it passes under the concepts, as its line.
      ...(pulled ? dots : []),
      ...nodes.flatMap((n) => draw(n, isSelected(n) || n === to, cut.includes(n.id))),
      ...(pulled ? [] : dots),
      ...(source ? drawDot(CONNECT, [source.x + source.w, source.y]) : []),
      ...(picture ? [] : connectHint(nodes, near.relations)),
    ];
    // Not on another map, nor once undone: the same place again would then not move the map.
    const isThere = placed?.project === project && nodes.some(({ id }) => id === placed.id);
    const onClick = ({ id, x, y, double }) => {
      if (id === BEND) {
        if (double) nesso.run("maps.bend", { project, relation: only, bend: 0 });
        return;
      }
      if ([SOURCE, TARGET, CONNECT].includes(id)) return;
      if (id || !double) return nesso.select(id ? [id].flat() : [], { rename: double });
      create(project, x, y);
    };
    const onDrag = ({ phase, ...event }) => {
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
      for (const { membership, x, y } of dragged(nodes, ids, id)) {
        nesso.run("maps.move", { membership, x: x + dx, y: y + dy });
      }
      const pulled = pull({ nodes, relations }, ids, event);
      if (pulled?.to) {
        const to = { [id]: pulled.to.id };
        for (const { id: relation } of pulled.held) nesso.run("maps.move-end", { relation, ...to });
      }
      const linked = link(nodes, enclosed(nodes, relations).boxes, ids, event);
      if (!linked) return;
      const { from, over, to } = linked;
      if (!over) return create(project, x, y, conceptsOf(from));
      if (!to) return;
      // Those already there are only selected.
      const connect = (source, target) => {
        const there = relations.find((r) => r.a.id === source && r.b.id === target && !r.type);
        if (there) return there.id;
        const created = crypto.randomUUID();
        nesso.run("maps.connect", { id: created, source, target });
        return created;
      };
      const targets = conceptsOf(to);
      nesso.select(conceptsOf(from).flatMap((a) => targets.map((b) => connect(a, b))));
    };
    const toggle = () => {
      boxed = !boxed;
    };
    return (
      <Scene
        layers={nodes.length || picture ? layers : [hint(FIRST, 0, 0)]}
        fit={project}
        reveal={nodes.length ? (isThere ? placed.rect : undefined) : [-150, -10, 300, 20]}
        onClick={onClick}
        onDrag={onDrag}
        onPaste={(pasted) => paste(project, pasted)}
      >
        <Button icon="group" pressed={boxed} shortcut="G" onPress={toggle}>
          {nesso.text({ en: "Boxes around nearby concepts", it: "Riquadri attorno ai concetti vicini" })}
        </Button>
      </Scene>
    );
  },
};

export const sections = {
  // How the selected concepts look on this map.
  style(view, { project, selection }) {
    // A drag, also in the picker, draws this again at every movement, and changes nothing here.
    const of = String([project, ...selection]);
    if (!(drag || tried) || styled?.of !== of) {
      const concepts = selection.map((id) => {
        const membership = membershipOf(project, id);
        const its = { membership: ref(membership) };
        const [node] = nesso.list("maps.node", its, ["color", ...Object.keys(STYLES)]);
        return { membership, look: node?.fields ?? {} };
      });
      styled = { of, concepts };
    }
    const { concepts } = styled;
    const buttons = Object.entries(STYLES).map(([name, label]) => {
      const count = concepts.filter(({ look }) => look[name]).length;
      const pressed = count === concepts.length || (count > 0 && "mixed");
      const toggle = () => {
        const style = { [name]: pressed === true ? null : true };
        for (const { membership } of concepts) nesso.run("maps.style", { membership, ...style });
      };
      return (
        <Button key={name} icon={name} pressed={pressed} onPress={toggle}>{label}</Button>
      );
    });
    const colors = new Set(concepts.map(({ look }) => (isColor(look.color) ? look.color : undefined)));
    const choose = ({ phase, color }) => {
      const memberships = new Set(concepts.map(({ membership }) => membership));
      tried = phase === "move" ? { memberships, color } : undefined;
      if (phase !== "end") return;
      for (const membership of memberships) {
        nesso.run("maps.style", { membership, color: color ?? null });
      }
    };
    return (
      <Row gap={8} wrap>
        <ColorPicker
          label={nesso.text({ en: "Color", it: "Colore" })}
          color={tried ? tried.color : colors.size > 1 ? "mixed" : [...colors][0]}
          onChange={choose}
        />
        <Row gap={4}>{buttons}</Row>
      </Row>
    );
  },
};

// Changes the record of a concept on the map. Saves also the places of the concepts that have no
// record yet, so that they stay there.
function save(membership, fields) {
  const { project } = nesso.get(membership).fields;
  const nodeOf = (id) => nesso.list("maps.node", { membership: ref(id) }, [])[0];
  const node = nodeOf(membership);
  // Reading the whole map for each of many concepts would take seconds.
  if (node && nesso.list("membership", { project }, []).every(({ id }) => nodeOf(id))) {
    nesso.apply([{ update: node.id, fields }]);
    return;
  }
  const nodes = read(project["@id"]).nodes.filter((n) => !n.node || n.membership === membership);
  // There is nothing to clear in a new record.
  const given = Object.fromEntries(Object.entries(fields).filter(([, value]) => value !== null));
  nesso.apply(
    nodes.map((n) => {
      if (n.node) return { update: n.node, fields };
      const place = { membership: ref(n.membership), x: n.x, y: n.y };
      const own = n.membership === membership ? given : {};
      return { create: "maps.node", fields: { ...place, ...own } };
    }),
  );
}

const membershipOf = (project, concept) =>
  nesso.list("membership", { project: ref(project), concept: ref(concept) }, [])[0]?.id;

function checkColor(color) {
  if (color != null && !isColor(color)) {
    throw new Error(`color must be ${PRESETS.join(", ")}, or #rrggbb`);
  }
}

export const commands = {
  move: ({ membership, x, y }) => save(membership, { x, y }),
  // What isn't given stays as it is, and `null` clears it.
  style({ membership, ...look }) {
    checkColor(look.color);
    save(membership, look);
  },
  // Without a place it gets one, and one already in the project stays as it is. With `copy` it adds
  // a new one with this id instead, with the same name and note.
  "paste-concept"({ project, concept, copy, from, ...look }) {
    checkColor(look.color);
    if (copy) {
      const { name, note } = nesso.get(concept, ["name", "note"]).fields;
      nesso.run("concept.create", { id: copy, name, note });
    }
    const added = copy ?? concept;
    if (!membershipOf(project, added)) {
      const { id } = nesso.run("project.add-concept", { project, concept: added });
      const fields = { membership: ref(id), ...look };
      if (Object.keys(look).length) nesso.apply([{ create: "maps.node", fields }]);
    }
    if (from) nesso.run("project.remove-concept", { project: from, concept });
  },
  "create-concept"({ project, id, x, y }) {
    const created = nesso.run("concept.create", { name: "", project, id });
    const membership = ref(membershipOf(project, created.id));
    nesso.apply([{ create: "maps.node", fields: { membership, x, y } }]);
    return created;
  },
  connect: (params) => nesso.run("relation.create", params),
  "move-end": ({ relation, ...ends }) => nesso.run("relation.update", { id: relation, ...ends }),
  bend({ project, relation, bend }) {
    const key = { project: ref(project), relation: ref(relation) };
    const [curve] = nesso.list("maps.curve", key);
    if (!bend) return nesso.apply(curve ? [{ delete: curve.id }] : []);
    const [source, target] = ["source", "target"].map((end) => {
      const concept = nesso.get(relation).fields[end];
      const membership = membershipOf(project, concept["@id"]);
      if (!membership) throw new Error(`The ${end} of the relation is not in the project; add it first`);
      return ref(membership);
    });
    const fields = { source, target, bend };
    nesso.apply([
      curve
        ? { update: curve.id, fields }
        : { create: "maps.curve", fields: { ...key, ...fields } },
    ]);
  },
};
