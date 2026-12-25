import nesso from "nesso";

type Fields = Record<string, unknown>;
type Item = { id: string; type: string; fields: Fields };
type Type = { version: number; key: string[]; fields: Record<string, { ref?: string }> };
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

/** There is nothing yet to convert records with. */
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
}

/** The id that each record gets. A relation type with the name of one that is here becomes that one. */
function newIds(records: Item[], types: Types) {
  const byId = new Map(records.map((it) => [it.id, it]));
  if (byId.size < records.length) {
    const seen = new Set<string>();
    const twice = records.find(({ id }) => seen.size === seen.add(id).size);
    throw new Error(`${twice.id} is there twice; keep one, or change its "@id"`);
  }
  const ids = new Map<string, string>();
  const plain = (name: unknown) => String(name).trim().toLowerCase();
  const here: Item[] = nesso.list("relation-type");
  const taken = new Set<string>();
  for (const { id, type, fields } of records) {
    // Another of the file with that name stays apart: together, two relations could become the same.
    if (type !== "relation-type" || taken.has(plain(fields.name))) continue;
    taken.add(plain(fields.name));
    const same = here.filter((it) => plain(it.fields.name) === plain(fields.name));
    const found = same.find((it) => it.fields.name === fields.name) ?? same[0];
    if (found) ids.set(id, found.id);
  }
  const existing = new Set(ids.keys());

  /** Of the record that this field points to. */
  const target = ({ id, type, fields }: Item, name: string) => {
    const wanted = types[type].fields[name].ref;
    const to = fields[name]?.["@id"];
    const found = byId.get(to);
    if (found?.type !== wanted) throw new Error(`${type} ${id}: ${name} must point to a ${wanted} of the file, not ${to}`);
    return newId(found);
  };
  const newId = (it: Item): string => {
    if (!ids.has(it.id)) {
      const { key } = types[it.type];
      // As Nesso makes them.
      const id = key.length > 0 ? [it.type, ...key.map((name) => target(it, name))].join(":") : crypto.randomUUID();
      ids.set(it.id, id);
    }
    return ids.get(it.id);
  };
  return { ids, existing, target };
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

export const commands = {
  json: ({ file }: { file: string }) => {
    const { types, records } = read(file);
    const ours: Types = nesso.types();
    check(records, types, ours);
    const { ids, existing, target } = newIds(records, ours);
    const refs: Record<string, string[]> = {};
    for (const [name, { fields }] of Object.entries(ours)) {
      refs[name] = Object.keys(fields).filter((field) => fields[field].ref);
    }
    const orders = { group: after("group", records), project: after("project", records) };
    const added = records.filter(({ id }) => !existing.has(id));
    // All of them before the first one changes, since the id of a record can come from them.
    const targets = added.map((it) => refs[it.type].map((name) => it.fields[name] && target(it, name)));
    const operations = added.map(({ id, type, fields }, i) => {
      refs[type].forEach((name, j) => {
        if (fields[name]) fields[name] = { "@id": targets[i][j] };
      });
      const order = orders[type]?.get(fields.order);
      if (order !== undefined) fields.order = order;
      // Without one, the core makes it from the key.
      const made = ids.get(id) ?? (ours[type].key.length > 0 ? undefined : crypto.randomUUID());
      return { create: type, id: made, fields };
    });
    nesso.apply(operations);
    return { projects: operations.filter((it) => it.create === "project").map(({ id }) => id) };
  },
};
