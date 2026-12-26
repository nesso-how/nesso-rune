import nesso from "nesso";

type Fields = Record<string, unknown>;
type Item = { id: string; type: string; fields: Fields };
type Type = {
  version: number;
  key: string[];
  personal: boolean;
  fields: Record<string, { ref?: string; optional?: boolean }>;
};
type Types = Record<string, Type>;

const isObject = (it: unknown): it is Record<string, any> =>
  typeof it === "object" && it !== null && !Array.isArray(it);

/** The records of the file, with only what can be checked without the document. */
function read(text: string): { types: Types; records: Item[] } {
  let file: unknown;
  try {
    file = JSON.parse(text);
  } catch (error) {
    throw new Error(
      nesso.text({ en: "The file isn't valid JSON; export it again", it: "Il file non è un JSON valido; esportalo di nuovo" }) +
        ` (${error.message})`,
    );
  }
  if (!isObject(file) || !isObject(file.nesso)) {
    throw new Error(
      nesso.text({
        en: "This file wasn't exported by Nesso; choose another",
        it: "Questo file non è stato esportato da Nesso; scegline un altro",
      }),
    );
  }
  if (file.nesso.version !== 1) {
    throw new Error(
      nesso.text({
        en: "This file was exported by another version of Nesso; update this one, or export it again",
        it: "Questo file è stato esportato da un'altra versione di Nesso; aggiorna questa, o esportalo di nuovo",
      }),
    );
  }
  const { types } = file.nesso;
  const graph = file["@graph"];
  if (!isObject(types)) throw new Error("nesso.types must be an object, with the declaration of each record type");
  if (!Array.isArray(graph)) throw new Error("@graph must be the list of the records");
  const records = graph.map((it, i) => {
    const valid =
      isObject(it) && typeof it["@id"] === "string" && typeof it["@type"] === "string" && isObject(it.fields);
    if (!valid) throw new Error(`@graph[${i}] must have an "@id", a "@type", and its "fields"`);
    return { id: it["@id"], type: it["@type"], fields: it.fields };
  });
  return { types, records };
}

/** Whatever the order of what they hold. */
function isSame(a: unknown, b: unknown): boolean {
  if (typeof a !== "object" || typeof b !== "object" || a === null || b === null) return a === b;
  const names = Object.keys(a);
  return names.length === Object.keys(b).length && names.every((name) => Object.hasOwn(b, name) && isSame(a[name], b[name]));
}

/**
 * There is nothing yet to convert records with. The core says what else is wrong, but only of what is added: here is what
 * would be lost with a record that isn't.
 */
function check(records: Item[], theirs: Types, ours: Types) {
  const used = [...new Set(records.map(({ type }) => type))];
  const missing = used.filter((type) => !Object.hasOwn(ours, type)).map((type) => type.split(".")[0]);
  if (missing.length > 0) {
    const names = [...new Set(missing)].join(", ");
    throw new Error(
      nesso.text({
        en: `The file has records of plugins that aren't here: ${names}. Add them, then import it again`,
        it: `Il file ha dati di plugin che qui non ci sono: ${names}. Aggiungili, poi importalo di nuovo`,
      }),
    );
  }
  for (const type of used) {
    const their = Object.hasOwn(theirs, type) ? theirs[type] : null;
    const { version, key, fields } = ours[type];
    if (isObject(their) && isSame([their.version, their.key, their.fields], [version, key, fields])) continue;
    const [plugin, own] = type.split(".");
    const [en, it] = own ? [`the ${plugin} plugin`, `il plugin ${plugin}`] : ["Nesso", "Nesso"];
    // With the same version nobody can say which side is older.
    const [older, newer] = [their?.version < version, their?.version > version];
    const where = older
      ? { en: "where the file was made, then export it again", it: "dove è stato creato il file, poi esportalo di nuovo" }
      : newer
        ? { en: "here, then import the file again", it: "qui, poi importa di nuovo il file" }
        : { en: "both here and where the file was made, then export it again", it: "sia qui sia dove è stato creato il file, poi esportalo di nuovo" };
    throw new Error(
      nesso.text({
        en: `In the file ${type} records have another form: version ${their?.version}, and here ${version}. Update ${en} ${where.en}`,
        it: `Nel file i dati ${type} hanno un'altra forma: versione ${their?.version}, e qui ${version}. Aggiorna ${it} ${where.it}`,
      }),
    );
  }
  for (const { id, type, fields } of records) {
    const unknown = Object.keys(fields).find((name) => !Object.hasOwn(ours[type].fields, name));
    if (unknown !== undefined) throw new Error(`${type} ${id} has no field ${unknown}; remove it`);
  }
}

/** A concept of the document for each one of the file with its same name and note. */
function sameConcepts(records: Item[]) {
  const here = new Map<unknown, string[]>();
  for (const { id, fields } of nesso.list("concept", null, ["name"]) as Item[]) {
    here.set(fields.name, [...(here.get(fields.name) ?? []), id]);
  }
  const same = new Map<string, string>();
  const take = (id: string, name: unknown, found: string) => {
    same.set(id, found);
    // Each only once, or two relations of the file could become the same.
    here.set(name, here.get(name).filter((it) => it !== found));
  };
  // Two that nobody named yet aren't the same one.
  const concepts = records.filter(({ type, fields }) => type === "concept" && String(fields.name).trim());
  const alike = ({ fields }: Item) =>
    (here.get(fields.name) ?? []).filter((it) => (nesso.get(it, ["note"]).fields.note ?? "") === (fields.note ?? ""));
  // First those that the file comes from, or another one alike could take them.
  for (const it of concepts) if (alike(it).includes(it.id)) take(it.id, it.fields.name, it.id);
  for (const it of concepts) {
    const [found] = same.has(it.id) ? [] : alike(it);
    if (found) take(it.id, it.fields.name, found);
  }
  return same;
}

/** A relation type of the document for each one of the file with its name, made if there is none. */
function sameRelationTypes(records: Item[]) {
  const plain = (name: unknown) => String(name).trim().toLowerCase();
  const here: Item[] = nesso.list("relation-type");
  const taken = new Set<string>();
  const same = new Map<string, string>();
  const added: Item[] = [];
  for (const it of records) {
    const { id, type, fields } = it;
    // Another of the file with that name stays apart: together, two relations could become the same.
    if (type !== "relation-type" || taken.has(plain(fields.name))) continue;
    taken.add(plain(fields.name));
    const others = here.filter((it) => plain(it.fields.name) === plain(fields.name));
    const found = others.find((it) => it.fields.name === fields.name) ?? others[0];
    if (found) same.set(id, found.id);
    else added.push(it);
  }
  // Now, and without an id: Nesso gives the one that a type with this name has on every computer.
  nesso.apply(added.map(({ fields }) => ({ create: "relation-type", fields })));
  const now: Item[] = added.length > 0 ? nesso.list("relation-type") : [];
  for (const { id, fields } of added) same.set(id, now.find((it) => it.fields.name === fields.name).id);
  return same;
}

/** What each record of the file becomes. */
function match(records: Item[], theirs: Types, types: Types) {
  const byId = new Map(records.map((it) => [it.id, it]));
  if (byId.size < records.length) {
    const seen = new Set<string>();
    const twice = records.find(({ id }) => seen.size === seen.add(id).size);
    throw new Error(`${twice.id} is there twice; keep one, or change its "@id"`);
  }
  const refs: Record<string, string[]> = {};
  const required: Record<string, string[]> = {};
  for (const [name, { fields }] of Object.entries(types)) {
    refs[name] = Object.keys(fields).filter((field) => fields[field].ref);
    required[name] = refs[name].filter((field) => !fields[field].optional);
  }

  /** The id that a record gets, or null if it is left out. */
  const ids = new Map<string, string | null>([...sameConcepts(records), ...sameRelationTypes(records)]);
  /** Those that are one that was already here. */
  const existing = new Set(ids.keys());
  /** What was here, and has data that stayed in place of that of the file. */
  const kept = new Set<string>();

  /** The record that this field points to. */
  const target = ({ id, type, fields }: Item, name: string) => {
    const wanted = types[type].fields[name].ref;
    const to = fields[name]?.["@id"];
    const found = byId.get(to);
    if (found?.type !== wanted) throw new Error(`${type} ${id}: ${name} must point to a ${wanted} of the file, not ${to}`);
    return found;
  };
  /** With the new ids, and without the optional references to what is left out. */
  const fieldsOf = (it: Item): Fields => {
    const fields = { ...it.fields };
    for (const name of refs[it.type]) {
      if (!fields[name]) continue;
      const id = ids.get(target(it, name).id);
      if (id === null) delete fields[name];
      else fields[name] = { "@id": id };
    }
    return fields;
  };

  const near = new Map<string, { some: boolean; left: Item[] }>();
  /** The records of the document that need the same ones, without those already taken. */
  const others = (type: string, fields: Fields) => {
    const needed = required[type].map((name) => [name, fields[name]]);
    const place = JSON.stringify([type, needed]);
    if (!near.has(place)) {
      const left = nesso.list(type, Object.fromEntries(needed));
      near.set(place, { some: left.length > 0, left });
    }
    return near.get(place);
  };

  /** In a circle, it follows only the required references: an optional one can still have no id. */
  const decide = (it: Item) => {
    if (ids.has(it.id)) return;
    const { key, personal } = types[it.type];
    const needed = required[it.type].map((name) => target(it, name));
    // First, in case they need each other.
    ids.set(it.id, crypto.randomUUID());
    needed.forEach(decide);
    if (needed.some(({ id }) => ids.get(id) === null)) {
      ids.set(it.id, null);
      return;
    }
    const about = needed.filter(({ id }) => existing.has(id));
    const fields = fieldsOf(it);
    let found: Item | undefined;
    let isKept = false;
    if (key.length > 0) {
      // As Nesso makes them.
      ids.set(it.id, [it.type, ...key.map((name) => fields[name]["@id"])].join(":"));
      found = nesso.get(ids.get(it.id)) ?? undefined;
      isKept = found !== undefined && !isSame(found.fields, fields);
    } else if (needed.length > 0 && about.length === needed.length) {
      const { some, left } = others(it.type, fields);
      const at = left.findIndex((other) => isSame(other.fields, fields));
      // Each only once, or what is about two of the file could become the same.
      if (at >= 0) [found] = left.splice(at, 1);
      // Here a type is also personal if its plugin isn't there, or doesn't start.
      else isKept = some && personal && theirs[it.type].personal !== false;
    }
    if (found) existing.add(it.id);
    if (found || isKept) ids.set(it.id, found?.id ?? null);
    if (isKept) about.forEach(({ id }) => kept.add(id));
  };
  const waiting = new Map<string, Item[]>();
  /** Decides a record once all those it points to are decided, and then those that waited for it. */
  const settle = (start: Item) => {
    const queue = [start];
    for (const it of queue) {
      const targets = refs[it.type].filter((name) => it.fields[name]).map((name) => target(it, name));
      const missing = targets.find(({ id }) => !ids.has(id));
      if (missing) {
        if (!waiting.has(missing.id)) waiting.set(missing.id, []);
        waiting.get(missing.id).push(it);
      } else {
        decide(it);
        waiting.get(it.id)?.forEach((next) => queue.push(next));
      }
    }
  };
  records.forEach(settle);
  // What is left is in a circle, or points to one.
  records.forEach(decide);
  return { ids, existing, kept, fieldsOf };
}

/**
 * The new order for each one of these: whole numbers after the last one here, because adding to a fraction could make
 * two of them equal. With none here, they stay as they are.
 */
function after(type: string, records: Item[]) {
  const orders = (all: Item[]) => all.map(({ fields }) => fields.order).filter(Number.isFinite) as number[];
  const here = orders(nesso.list(type, null, ["order"]));
  if (here.length === 0) return new Map<unknown, number>();
  const next = Math.floor(here.reduce((a, b) => Math.max(a, b))) + 1;
  const theirs = new Set(orders(records.filter((it) => it.type === type)));
  return new Map<unknown, number>([...theirs].sort((a, b) => a - b).map((order, i) => [order, next + i]));
}

/** What the person reads once it is done. */
function message(projects: number, concepts: number, here: number, kept: number): string {
  const [project, concept] = [projects === 1, concepts === 1];
  const lines = [
    nesso.text({
      en: `Imported ${projects} ${project ? "project" : "projects"} and ${concepts} ${concept ? "concept" : "concepts"}`,
      it: `Importazione completata: ${projects} ${project ? "progetto" : "progetti"} e ${concepts} ${concept ? "concetto" : "concetti"}`,
    }),
  ];
  const more = [];
  if (here > 0) {
    more.push(
      nesso.text({
        en: here === 1 ? "1 concept was already here." : `${here} concepts were already here.`,
        it: here === 1 ? "1 concetto c'era già." : `${here} concetti c'erano già.`,
      }),
    );
  }
  if (kept > 0) {
    more.push(
      nesso.text({
        en: `In ${kept} ${kept === 1 ? "case" : "cases"} your data stayed, instead of that of the file.`,
        it: `In ${kept} ${kept === 1 ? "caso" : "casi"} sono rimasti i tuoi dati, al posto di quelli del file.`,
      }),
    );
  }
  if (more.length > 0) lines.push(more.join(" "));
  return lines.join("\n");
}

export const commands = {
  json: ({ file }: { file: string }) => {
    const { types, records } = read(file);
    const ours: Types = nesso.types();
    check(records, types, ours);
    const { ids, existing, kept, fieldsOf } = match(records, types, ours);
    const orders = { group: after("group", records), project: after("project", records) };
    const added = records.filter(({ id }) => !existing.has(id) && ids.get(id) !== null);
    const operations = added.map((it) => {
      const fields = fieldsOf(it);
      const order = orders[it.type]?.get(fields.order);
      if (order !== undefined) fields.order = order;
      return { create: it.type, id: ids.get(it.id), fields };
    });
    nesso.apply(operations);
    const projects = operations.filter((it) => it.create === "project").map(({ id }) => id);
    const concepts = records.filter(({ type }) => type === "concept");
    const here = concepts.filter(({ id }) => existing.has(id)).length;
    return { projects, message: message(projects.length, concepts.length, here, kept.size) };
  },
};
