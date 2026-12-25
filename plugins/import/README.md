# Import

Adds to the document what is in a JSON file made by [Export](../export/README.md), in one undo step or not at all. It uses only what every plugin can. In a terminal: `nesso import json --file all.json`.

- **Always a copy,** with new ids: importing twice gives everything twice, and never changes what was there.
- **Relation types are the exception:** one with the name of a type that is already here becomes that one, as when a person writes it. Two of the file with the same name stay two, or two of its relations could become identical.
- **Groups and projects go after those already here,** in the order they had. One here without an order stays last, as it was.
- **If the file has records of a plugin that isn't here,** or that has another version of them, nothing is added and the error says which one. There is nothing yet to convert them with, and leaving them out would lose data without anyone noticing.
- **The file isn't trusted:** someone can have written it by hand. What the core can't know is checked here, such as that every reference points to a record of the file, and the rest by the core, as for any change.
- **A large file is refused,** with nothing added, because a plugin has 64 MB of memory: from about 7 MB if it has many small records, such as 40,000 ratings, and from about 10 MB if they are long notes.
