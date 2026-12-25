import nesso from "nesso";

let sleep: string;

export function prepare() {
  const project = nesso.run("project.create", { name: "Memory" }).id;
  sleep = nesso.run("concept.create", { name: "Sleep", project }).id;
  nesso.run("concept.create", { name: "Attention", project });
  return { project, steps: [{ click: "Sleep" }, { click: "Check" }] };
}

export function check() {
  const checked = nesso.list("my-plugin.check").map(({ fields }) => fields.concept["@id"]);
  if (checked.length !== 1 || checked[0] !== sleep) {
    throw new Error(`Only Sleep should be checked, not ${JSON.stringify(checked)}`);
  }
}
