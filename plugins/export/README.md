# Export

Saves the open project, or the whole graph, as a JSON file that [Import](../import/README.md) reads, or the view on screen as a PNG image. It uses only what every plugin can.

In a terminal, `nesso export json > all.json` exports everything, and `--project` one project. Nesso has to be open, and an agent needs the permission to edit, as for any command of a plugin. Only the window can save an image.

## The JSON file

```json
{
  "@context": { "@version": 1.1, "@base": "nesso:/", "@vocab": "nesso:/vocabulary/", "nesso": null, "fields": "@nest" },
  "nesso": {
    "version": 1,
    "types": { "concept": { "version": 1, "key": [], "fields": { "name": "text", "note": { "type": "text", "optional": true } }, "personal": false } }
  },
  "@graph": [
    { "@id": "a0000000-0000-4000-8000-000000000000", "@type": "concept", "fields": { "name": "Light" } }
  ]
}
```

- **The records are written as in the document,** those of plugins too, with the declarations of their types. So nothing is lost, and there is no second format to keep up to date.
- **The `@context` makes it JSON-LD,** where a record is a node with its fields right in it, so other programs can read it. They skip `nesso`, which is for Import alone.
- **`"@id"` and `"@type"`** keep the JSON-LD names apart from record fields: a relation has a `type`, and a plugin can declare an `id` field.
- **Names start with `nesso:/`**, so they don't promise a web address that would have to stay online as long as the files do.
- **Every reference points to something in the file.** What would point outside is treated as if the rest had been deleted: an optional reference is left out, such as the group of a project exported alone, and a record that needs one is too.

## What goes in it

- **Of a project:** itself, its concepts, the relations between them with their types, and the records of plugins that have to do with any of these, also through other records of plugins.
- **Personal data stays out** unless the person asks for it, or whoever receives a project would also get the review schedule of who made it. In a terminal the option is `--include-personal true`.
- **A document whose file would pass about 14 MB can't be exported,** because the sandbox can't make a longer text. 10,000 concepts with notes of 1,000 characters fit.
