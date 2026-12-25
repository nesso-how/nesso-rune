import nesso from "nesso";

type Fields = Record<string, unknown>;
type Item = { id: string; type: string; fields: Fields };
type Types = Record<string, { fields: Record<string, { ref?: string; optional?: boolean }>; personal: boolean }>;
/** By type, the fields that point to other records. */
type Refs = Record<string, string[]>;
type Params = { project?: string; "include-personal"?: boolean };

/** Makes the file JSON-LD: a record is a node, with its fields right in it. */
const CONTEXT = {
  "@version": 1.1,
  "@base": "nesso:/",
  "@vocab": "nesso:/vocabulary/",
  nesso: null,
  fields: "@nest",
};

const isOwn = (type: string) => !type.includes(".");
const target = ({ fields }: Item, name: string): string | undefined => fields[name]?.["@id"];
const ids = (records: Item[]) => new Set(records.map(({ id }) => id));

/** Nesso's records that make up a project, and those of plugins, whatever they are about. */
function partOf(project: string, all: Item[]) {
  const ofType = (type: string) => all.filter((it) => it.type === type);
  const memberships = ofType("membership").filter((it) => target(it, "project") === project);
  const concepts = new Set(memberships.map((it) => target(it, "concept")));
  const relations = ofType("relation").filter(
    (it) => concepts.has(target(it, "source")) && concepts.has(target(it, "target")),
  );
  const types = relations.map((it) => target(it, "type"));
  const inside = new Set([project, ...concepts, ...types, ...ids(memberships), ...ids(relations)]);
  return all.filter(({ id, type }) => inside.has(id) || !isOwn(type));
}

/** Without what points outside, as if the rest had been deleted. */
function closed(records: Item[], types: Types, refs: Refs): Item[] {
  const inside = ids(records);
  const outside = (it: Item) =>
    refs[it.type].filter((name) => it.fields[name] && !inside.has(target(it, name)));
  const left = records.filter((it) => outside(it).every((name) => types[it.type].fields[name].optional));
  if (left.length < records.length) return closed(left, types, refs);
  for (const it of records) for (const name of outside(it)) delete it.fields[name];
  return records;
}

/** Without the records of plugins that have nothing to do with Nesso's, not even through others. */
function linked(records: Item[], refs: Refs) {
  const inside = ids(records.filter(({ type }) => isOwn(type)));
  for (let size = 0; size < inside.size; ) {
    size = inside.size;
    for (const it of records) {
      const near = [it.id, ...refs[it.type].flatMap((name) => target(it, name) ?? [])];
      if (near.some((id) => inside.has(id))) for (const id of near) inside.add(id);
    }
  }
  return records.filter(({ id }) => inside.has(id));
}

/** Of the project, or of the program for the graph, without what a file can't have in its name. */
function fileName(project?: string): string {
  const title: string = project ? nesso.get(project, ["name"]).fields.name : "";
  return title.replace(/[\\/:*?"<>|\s\p{Cc}]+/gu, " ").trim() || "Nesso";
}

export const commands = {
  json: ({ project, "include-personal": personal }: Params) => {
    const types: Types = nesso.types();
    const refs: Refs = {};
    for (const [name, { fields }] of Object.entries(types)) {
      refs[name] = Object.keys(fields).filter((field) => fields[field].ref);
    }
    const names = Object.keys(types).filter((name) => personal || !types[name].personal);
    const all: Item[] = names.flatMap((name) => nesso.list(name));
    const records = project
      ? linked(closed(partOf(project, all), types, refs), refs)
      : closed(all, types, refs);

    const used = new Set(records.map(({ type }) => type));
    const file = {
      "@context": CONTEXT,
      nesso: { version: 1, types: Object.fromEntries(Object.entries(types).filter(([name]) => used.has(name))) },
      "@graph": records.map(({ id, type, fields }) => ({ "@id": id, "@type": type, fields })),
    };
    return { name: `${fileName(project)}.json`, contents: JSON.stringify(file) };
  },
  image: ({ project }: Params) => ({ name: fileName(project) }),
};
