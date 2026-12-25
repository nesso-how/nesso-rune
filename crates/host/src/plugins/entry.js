// The module the host starts, around the first file of the plugin. It completes `require("nesso")`,
// where the host has put only `call`, which takes JSON to the host and brings the answer back, the
// `language` of the interface, and `ui`, the real `@rune/ui`.
const nesso = require("nesso");
const { call, language, ui } = nesso;
for (const name of Object.keys(nesso)) delete nesso[name];

// For Rune an error in the console is one of the script, which fails.
console.error = console.warn;

// Code that a command leaves for later still runs before the host has the answer.
let running = false;

// JSON would turn these numbers into `null`, which clears a field. This way they are refused.
const finite = (_, value) =>
  typeof value === "number" && !Number.isFinite(value) ? { notFinite: String(value) } : value;

for (const name of ["get", "list", "apply", "run", "select", "measure", "now", "fromNow", "date", "types"]) {
  nesso[name] = (a, b, c) => {
    let args = "";
    let problem = "";
    try {
      args = JSON.stringify([a, b, c]);
      // Looking at each value is slow, so only if there is one to find.
      if (args.includes(":null")) args = JSON.stringify([a, b, c], finite);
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

// The components, with what each can be given. The app draws them, as nodes of `@rune/ui`. Refused
// here is what Rune would accept by itself: other values it knows, such as a background, and texts
// without a `Text`.
const COMPONENTS = {
  Column: ["gap", "padding", "align", "maxWidth"],
  Row: ["gap", "padding", "align", "wrap"],
  Text: ["size", "color"],
  Button: ["variant", "disabled", "detail", "shortcut", "icon", "pressed", "onPress"],
  Item: ["color", "detail", "selected", "onPress"],
  Group: ["title", "detail", "open", "onToggle"],
  Note: [],
  Progress: ["label", "value"],
  Footer: [],
  ColorPicker: ["label", "color", "onChange"],
  Scene: ["layers", "fit", "reveal", "onClick", "onDrag", "onPaste"],
};
// The one made since a view or a section started to be drawn. The window has one camera, so a view
// has only one, and is only that.
let scene;
const misplaced = () =>
  new TypeError("Scene is a whole view: return it from a view by itself, not inside something else");
for (const [name, known] of Object.entries(COMPONENTS)) {
  nesso[name] = ({ children, key, ...props }) => {
    const wrong = Object.keys(props).find((prop) => !known.includes(prop));
    if (wrong) throw new TypeError(`${name} has no ${wrong}; it can have ${[...known, "key"].join(", ")}`);
    const content = [children].flat(Infinity).filter((it) => it != null && typeof it !== "boolean");
    const isText = (it) => ["string", "number"].includes(typeof it);
    if (["Column", "Row", "Group", "Footer", "Scene"].includes(name)) {
      const loose = content.find(isText);
      if (loose !== undefined) throw new TypeError(`${name}: put ${JSON.stringify(loose)} in a Text`);
    }
    if (["ColorPicker", "Progress"].includes(name) && content.length) {
      throw new TypeError(`${name} can't hold anything`);
    }
    const given = { ...props, key };
    if (name === "Scene") {
      if (scene) throw misplaced();
      // Rune passes only so many values, and stops at the last one without saying so. As bytes the
      // points of a layer count as one, and `whole` is no longer a list if something was cut.
      const pack = (layer) => ({ ...layer, points: bytes(layer?.points) });
      if (Array.isArray(props.layers)) given.layers = props.layers.map(pack);
      given.whole = [];
    }
    const drawn = content.every(isText) ? ui[name](content.join(""), given) : ui[name](given, content);
    if (name === "Scene") scene = drawn;
    // It is at the bottom also when what comes before is short.
    return name === "Footer" ? [ui.col({ grow: 1 }), drawn] : drawn;
  };
}

const bytes = (points) =>
  Array.isArray(points) && points.every(Number.isFinite)
    ? new Uint8Array(new Float32Array(points).buffer)
    : undefined;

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
    scene = undefined;
    const drawn = plugin[kind][name](view, JSON.parse(context));
    if (scene && (kind !== "views" || drawn !== scene)) throw misplaced();
    return drawn;
  },
};
