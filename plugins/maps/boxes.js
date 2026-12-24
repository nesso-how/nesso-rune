// The boxes around concepts that are near each other and related to the same one, by the same type
// and in the same direction. Nothing is saved: this runs at every frame of a drag.

// How far apart two neighbors can be, and how far around them the box goes.
const NEAR = 28;
const PAD = 12;

const touch = (a, b) =>
  a.x <= b.x + b.w && b.x <= a.x + a.w && a.y <= b.y + b.h && b.y <= a.y + a.h;

// Between the edges of two concepts; 0 if they touch.
function distance(a, b) {
  const x = Math.max(0, a.x - b.x - b.w, b.x - a.x - a.w);
  const y = Math.max(0, a.y - b.y - b.h, b.y - a.y - a.h);
  return Math.hypot(x, y);
}

// The rectangle around these concepts, with some space between.
function bounds(nodes, space = 0) {
  const x = Math.min(...nodes.map((n) => n.x)) - space;
  const y = Math.min(...nodes.map((n) => n.y)) - space;
  const w = Math.max(...nodes.map((n) => n.x + n.w)) + space - x;
  const h = Math.max(...nodes.map((n) => n.y + n.h)) + space - y;
  return { x, y, w, h };
}

// Splits relations by the concepts at this end of theirs, each near another of its group.
function chains(relations, end) {
  const left = [...relations];
  const chains = [];
  while (left.length > 1) {
    const chain = [left.pop()];
    // It grows while it is read.
    for (const { [end]: member } of chain) {
      for (let i = left.length - 1; i >= 0; i--) {
        if (distance(member, left[i][end]) <= NEAR) chain.push(...left.splice(i, 1));
      }
    }
    if (chain.length > 1) chains.push(chain);
  }
  return chains;
}

// Takes the concepts, and the relations as `route` does. Returns the boxes, `{ id, x, y, w, h,
// members }`, and the relations to draw: one with several `ids`, from or to a box, replaces those
// of its members.
function enclose(nodes, relations) {
  const groups = new Map();
  const add = (relation, end, other) => {
    const key = `${other.id} ${end} ${relation.type}`;
    const group = groups.get(key);
    if (group) group.relations.push(relation);
    else groups.set(key, { key, end, relations: [relation] });
  };
  for (const relation of relations) {
    if (relation.bend) continue;
    add(relation, "a", relation.b);
    add(relation, "b", relation.a);
  }
  const found = [];
  for (const { key, end, relations } of groups.values()) {
    if (relations.length < 2) continue;
    for (const chain of chains(relations, end)) {
      const inside = chain.map((relation) => relation[end]);
      const frame = bounds(inside, PAD);
      if (nodes.some((n) => touch(n, frame) && !inside.includes(n))) continue;
      const members = inside.map((n) => n.id).sort();
      const box = { ...frame, id: members.join(), members };
      found.push({ id: `${key} ${box.id}`, end, box, relations: chain });
    }
  }
  // The largest first.
  found.sort((f, g) => g.relations.length - f.relations.length || (f.id < g.id ? -1 : 1));
  const boxes = new Map();
  const taken = new Set();
  const arrows = [];
  for (const { id, end, box, relations } of found) {
    if (relations.some((relation) => taken.has(relation))) continue;
    // Several arrows can go to the same box, but two boxes never touch.
    const others = [...boxes.values()].filter((other) => other.id !== box.id);
    if (others.some((other) => touch(other, box))) continue;
    boxes.set(box.id, box);
    for (const relation of relations) taken.add(relation);
    arrows.push({ ...relations[0], id, ids: relations.map(({ id }) => id), [end]: box });
  }
  const alone = relations.filter((relation) => !taken.has(relation));
  return { boxes: [...boxes.values()], relations: [...alone, ...arrows] };
}

module.exports = { bounds, enclose };
