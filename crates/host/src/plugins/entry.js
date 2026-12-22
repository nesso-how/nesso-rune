// The module the host starts, around the plugin's `init.js`. It completes `require("nesso")`, where
// the host has put only `call`, which takes JSON to the host and brings the answer back.
const nesso = require("nesso");
const { call } = nesso;
delete nesso.call;

// Code that a command leaves for later still runs before the host has the answer.
let running = false;

// JSON would turn these numbers into `null`, which clears a field. This way they are refused.
const finite = (_, value) =>
  typeof value === "number" && !Number.isFinite(value) ? { notFinite: String(value) } : value;

for (const name of ["get", "list", "apply", "run"]) {
  nesso[name] = (a, b) => {
    let args = "";
    let problem = running ? "" : "The functions of nesso work only while a command runs, not after it returns";
    try {
      args = JSON.stringify([a, b], finite);
    } catch {
      problem ||= `The arguments of ${name} can't be written as JSON`;
    }
    // Even reading, when late, fails the command: what follows it would be lost in silence.
    return JSON.parse(call(running ? name : "late", args, problem));
  };
}

const { commands = {} } = require("../init.js");

module.exports = {
  commands: () => Object.keys(commands).filter((name) => typeof commands[name] === "function"),
  run: (name, params) => {
    running = true;
    try {
      const result = commands[name](JSON.parse(params));
      if (result instanceof Promise) throw new TypeError("a command can't be async");
      return JSON.stringify(result ?? null);
    } finally {
      running = false;
    }
  },
};
