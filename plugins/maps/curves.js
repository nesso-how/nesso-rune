// The lines between the boxes of a map, `{ id, x, y, w, h }`: its concepts, and what encloses several,
// which has `members`. This runs at every frame of a drag, for hundreds of relations: what looks
// written the long way is what was slow otherwise.

// The sides of a box: where they face, and whether they are vertical.
const RIGHT = { key: ">", x: 1, y: 0, vertical: true };
const LEFT = { key: "<", x: -1, y: 0, vertical: true };
const BELOW = { key: "v", x: 0, y: 1, vertical: false };
const ABOVE = { key: "^", x: 0, y: -1, vertical: false };
const OPPOSITE = new Map([[RIGHT, LEFT], [LEFT, RIGHT], [BELOW, ABOVE], [ABOVE, BELOW]]);

// Between the ends of two lines on one side, and between them and its corners.
const GAP = 14;
const INSET = 12;

// The side of a box that looks at another.
function facing(box, other) {
  const dx = other.x + other.w / 2 - box.x - box.w / 2;
  const dy = other.y + other.h / 2 - box.y - box.h / 2;
  if (Math.abs(dx) * box.h >= Math.abs(dy) * box.w) return dx >= 0 ? RIGHT : LEFT;
  return dy >= 0 ? BELOW : ABOVE;
}

// Where a box is along a side: its middle.
const along = (side, box) => (side.vertical ? box.y + box.h / 2 : box.x + box.w / 2);

// Where a line touches a side, `shift` away from its middle.
function port(box, side, shift) {
  const x = box.x + ((side.x + 1) * box.w) / 2;
  const y = box.y + ((side.y + 1) * box.h) / 2;
  return side.vertical ? [x, y + shift] : [x + shift, y];
}

// A line leaves a side straight, and turns around if the other end is behind it.
function curve([x1, y1], side1, [x2, y2], side2) {
  const reach = (side, dx, dy) => {
    const ahead = dx * side.x + dy * side.y;
    return ahead >= 0 ? ahead / 2 : 6.25 * Math.sqrt(-ahead);
  };
  const by1 = reach(side1, x2 - x1, y2 - y1);
  const by2 = reach(side2, x1 - x2, y1 - y2);
  const control1 = [x1 + side1.x * by1, y1 + side1.y * by1];
  return [x1, y1, ...control1, x2 + side2.x * by2, y2 + side2.y * by2, x2, y2];
}

const middle = (p) => [
  (p[0] + 3 * p[2] + 3 * p[4] + p[6]) / 8,
  (p[1] + 3 * p[3] + 3 * p[5] + p[7]) / 8,
];

// What a bend is measured from: the middle of the line as it would be without it, and where it
// moves, as far as the line is long. It depends only on the two boxes.
function rest({ a, b }) {
  const [side1, side2] = [facing(a, b), facing(b, a)];
  const [from, to] = [port(a, side1, 0), port(b, side2, 0)];
  const [x, y] = middle(curve(from, side1, to, side2));
  return { x, y, dx: from[1] - to[1], dy: to[0] - from[0] };
}

// The bend that takes the middle of a relation as close as possible to a point.
function bendAt(relation, x, y) {
  const { x: fromX, y: fromY, dx, dy } = rest(relation);
  const length = dx * dx + dy * dy;
  const bend = length < 1 ? 0 : ((x - fromX) * dx + (y - fromY) * dy) / length;
  return Math.abs(bend) < 0.005 ? 0 : bend;
}

// The relations of one type that leave or reach one side of a box, when the others are far enough
// to share a segment that branches. The largest groups come first, and a relation is in one only.
function share(relations) {
  const groups = new Map();
  const add = (relation, box, side, other, reaches) => {
    const { type, label } = relation;
    const key = `${box.id}${side.key}${reaches}${type}`;
    let group = groups.get(key);
    if (!group) groups.set(key, (group = { key, box, side, label, reaches, members: [] }));
    group.members.push({ relation, other });
  };
  for (const relation of relations) {
    if (relation.bend) continue;
    const { a, b } = relation;
    add(relation, a, relation.sideA, b, false);
    add(relation, b, relation.sideB, a, true);
  }
  const several = [...groups.values()].filter((group) => group.members.length > 1);
  several.sort((a, b) => b.members.length - a.members.length || (a.key < b.key ? -1 : 1));
  const taken = new Set();
  const labeled = new Set();
  const shared = [];
  for (const group of several) {
    const { box, side, label } = group;
    const members = group.members.filter((member) => !taken.has(member.relation));
    const length = label ? Math.max(36, (side.vertical ? label.w + 12 : 20) + 24) : 36;
    const room = ({ other }) =>
      side.vertical
        ? side.x * (other.x - box.x) - (side.x > 0 ? box.w : other.w)
        : side.y * (other.y - box.y) - (side.y > 0 ? box.h : other.h);
    if (members.length < 2 || members.some((member) => room(member) < length + 24)) continue;
    // Two labels would be one over the other.
    const place = box.id + side.key;
    if (label && labeled.has(place)) continue;
    if (label) labeled.add(place);
    for (const member of members) taken.add(member.relation);
    members.sort((a, b) => along(side, a.other) - along(side, b.other));
    shared.push({ ...group, length, members });
  }
  return { shared, alone: relations.filter((relation) => !taken.has(relation)) };
}

// Gives the ends on one side of a box some space, in the order of what they go to.
function spread(ends) {
  const sides = Map.groupBy(ends, (end) => end.box.id + end.side.key);
  for (const ends of sides.values()) {
    const { box, side } = ends[0];
    const last = ends.length - 1;
    const room = (side.vertical ? box.h : box.w) - 2 * INSET;
    const step = last && Math.min(GAP, room / last);
    if (last) ends.sort((a, b) => a.at - b.at || (a.id < b.id ? -1 : 1));
    for (let i = 0; i <= last; i++) ends[i].point = port(box, side, (i - last / 2) * step);
  }
}

const idsOf = ({ id, ids }) => ids ?? [id];

// An end that encloses several concepts stays there.
const movable = (end, box) => (box.members ? [] : [end]);

// The lines of `{ id, ids, a, b, type, label, bend }`, where a and b are boxes, a label is
// `{ text, w }`, and only one that stands for several relations has `ids`. A line is `{ ids, merged,
// points, tip, label, middle, ends }`: with a tip it ends with an arrowhead, a label is in the
// middle, `merged` is one that stands for several, and `ends` are those that can be moved, both only
// if it can also be bent. A segment that several relations share has the ids of them all, and those
// in it can't be bent.
function route(relations) {
  const ends = [];
  const end = (id, box, side, to) => {
    const end = { id, box, side, at: along(side, to), point: undefined };
    ends.push(end);
    return end;
  };
  for (const relation of relations) {
    const { a, b, bend } = relation;
    let [toA, toB] = [a, b];
    if (bend) {
      relation.rest = rest(relation);
      const { dx, dy } = relation.rest;
      const x = (a.x + a.w / 2 + b.x + b.w / 2) / 2 + dx * bend;
      const y = (a.y + a.h / 2 + b.y + b.h / 2) / 2 + dy * bend;
      toA = toB = { x, y, w: 0, h: 0 };
    }
    relation.sideA = facing(a, toB);
    relation.sideB = facing(b, toA);
  }
  const { shared, alone } = share(relations);
  for (const relation of alone) {
    const { id, a, b, sideA, sideB } = relation;
    relation.from = end(id, a, sideA, b);
    relation.to = end(id, b, sideB, a);
  }
  for (const group of shared) {
    const { key, box, side, members } = group;
    group.root = end(key, box, side, members[Math.floor(members.length / 2)].other);
    const back = OPPOSITE.get(side);
    group.leaves = members.map(({ relation, other }) => end(relation.id, other, back, box));
  }
  spread(ends);

  const lines = alone.map((relation) => {
    const { a, b, label, bend, rest, from, to } = relation;
    const points = curve(from.point, from.side, to.point, to.side);
    let at = middle(points);
    if (bend) {
      const wanted = [rest.x + rest.dx * bend, rest.y + rest.dy * bend];
      // Moving both control points moves the middle by three quarters as much.
      for (const i of [2, 3, 4, 5]) points[i] += ((wanted[i % 2] - at[i % 2]) * 4) / 3;
      at = wanted;
    }
    const ends = [...movable("source", a), ...movable("target", b)];
    const merged = Boolean(relation.ids);
    return { ids: idsOf(relation), merged, points, tip: true, label, middle: at, ends };
  });
  for (const { box, side, length, label, reaches, members, root, leaves } of shared) {
    const ids = members.flatMap(({ relation }) => idsOf(relation));
    const [near, far] = reaches ? ["target", "source"] : ["source", "target"];
    const [x, y] = root.point;
    const fork = [x + side.x * length, y + side.y * length];
    const line = (from, side1, to, side2) =>
      reaches ? curve(to, side2, from, side1) : curve(from, side1, to, side2);
    const points = line(root.point, side, fork, OPPOSITE.get(side));
    const ends = movable(near, box);
    lines.push({ ids, points, tip: reaches, label, middle: middle(points), ends });
    // Otherwise the branches would leave as one line.
    const fan = Math.min(40, 120 / (leaves.length - 1));
    leaves.forEach(({ side: leafSide, point }, i) => {
      const { relation, other } = members[i];
      const points = line(fork, side, point, leafSide);
      points[(reaches ? 4 : 2) + (side.vertical ? 1 : 0)] += (i - (leaves.length - 1) / 2) * fan;
      const merged = Boolean(relation.ids);
      const ends = movable(far, other);
      lines.push({ ids: idsOf(relation), merged, points, tip: !reaches, ends });
    });
  }
  return lines;
}

// The corners of the arrowhead at the end of a curve.
function arrowhead([, , , , cx, cy, x, y]) {
  const length = Math.hypot(x - cx, y - cy) || 1;
  const [dx, dy] = [(x - cx) / length, (y - cy) / length];
  const [left, top] = [x - 8 * dx, y - 8 * dy];
  return [x, y, left - 4 * dy, top + 4 * dx, left + 4 * dy, top - 4 * dx];
}

module.exports = { arrowhead, bendAt, route };
