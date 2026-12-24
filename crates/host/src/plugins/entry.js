// The module the host starts, around the first file of the plugin. It completes `require("nesso")`,
// where the host has put only `call`, which takes JSON to the host and brings the answer back, and
// the `language` of the interface.
const nesso = require("nesso");
const { call, language } = nesso;
delete nesso.call;
delete nesso.language;

// Code that a command leaves for later still runs before the host has the answer.
let running = false;

// JSON would turn these numbers into `null`, which clears a field. This way they are refused.
const finite = (_, value) =>
  typeof value === "number" && !Number.isFinite(value) ? { notFinite: String(value) } : value;

for (const name of ["get", "list", "apply", "run", "select", "measure", "now", "fromNow"]) {
  nesso[name] = (a, b, c) => {
    let args = "";
    let problem = "";
    try {
      args = JSON.stringify([a, b, c], finite);
    } catch {
      problem = `The arguments of ${name} can't be written as JSON`;
    }
    return JSON.parse(call(name, args, problem, running));
  };
}

// As the host reads a label in the manifest.
nesso.text = (text) => {
  const texts = typeof text === "string" ? { en: text } : (text ?? {});
  const valid = Object.values(texts).every((text) => typeof text === "string");
  if (texts.en === undefined || !valid) {
    throw new TypeError('text needs a text, or one by language with English, like { en: "Start" }');
  }
  return texts[language] ?? texts.en;
};

// Rune passes only so many values to a scene, and stops at the last one without saying so. As bytes
// the points of a layer count as one, and `whole` is missing if something was cut.
const ui = require("@rune/ui");
const { scene } = ui;
const bytes = (points) =>
  Array.isArray(points) && points.every(Number.isFinite)
    ? new Uint8Array(new Float32Array(points).buffer)
    : undefined;

// A section is drawn along with a view, and the window has one camera for the scenes of both.
let inView = false;
ui.scene = ({ layers = [], whole, ...props }, children) => {
  if (!inView) throw new Error("ui.scene: only a view can have one, not a section or a list");
  const packed = layers.map((layer) => ({ ...layer, points: bytes(layer?.points) }));
  return scene({ ...props, layers: packed, whole: [] }, children);
};

// The components, with what each can be given. The app draws them, as nodes of `@rune/ui`. Refused
// here is what Rune would accept by itself: other values it knows, such as a background, and texts
// without a `Text`.
const COMPONENTS = {
  Column: ["gap", "padding", "align", "maxWidth"],
  Row: ["gap", "padding", "align", "wrap"],
  Text: ["size", "color"],
  Button: ["variant", "disabled", "detail", "shortcut", "onPress"],
  Item: ["color", "detail", "selected", "onPress"],
  Group: ["title", "detail", "open", "onToggle"],
  Note: [],
  Progress: ["label", "value"],
  Footer: [],
};
for (const [name, known] of Object.entries(COMPONENTS)) {
  nesso[name] = ({ children, key, ...props }) => {
    const wrong = Object.keys(props).find((prop) => !known.includes(prop));
    if (wrong) throw new TypeError(`${name} has no ${wrong}; it can have ${[...known, "key"].join(", ")}`);
    if (["Column", "Row", "Group", "Footer"].includes(name)) {
      const loose = [children].flat(Infinity).find((it) => ["string", "number"].includes(typeof it));
      if (loose !== undefined) throw new TypeError(`${name}: put ${JSON.stringify(loose)} in a Text`);
    }
    const drawn = ui.h(name, { ...props, key }, children);
    // It is at the bottom also when what comes before is short.
    return name === "Footer" ? [ui.col({ grow: 1 }), drawn] : drawn;
  };
}

// Also `init.ts`, `init.tsx`, and `init.jsx`.
const plugin = require("../init.js");

module.exports = {
  exported: () =>
    ["commands", "views", "sections"].flatMap((kind) => {
      const all = plugin[kind] ?? {};
      const names = Object.keys(all).filter((name) => typeof all[name] === "function");
      return names.map((name) => `${kind}.${name}`);
    }),
  run: (name, params) => {
    running = true;
    try {
      const result = plugin.commands[name](JSON.parse(params));
      if (result instanceof Promise) throw new TypeError("a command can't be async");
      return JSON.stringify(result ?? null);
    } finally {
      running = false;
    }
  },
  // `id` is like `views.map`.
  draw: (view, id, context) => {
    const [kind, name] = id.split(".");
    inView = kind === "views";
    try {
      return plugin[kind][name](view, JSON.parse(context));
    } finally {
      inView = false;
    }
  },
};
