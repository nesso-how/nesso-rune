# Import

Adds to the document what is in a JSON file made by [Export](../export/README.md), in one undo step or not at all. It uses only what every plugin can. In a terminal: `nesso import json --file all.json`.

- **It never changes what was there.** What the file adds gets new ids, and projects are always new.
- **A concept that is already here is used again,** if it has the same name and the same note, or both have none. One without a name is always new. If several are the same, the one with the id of the file comes first, so a project goes back to its own concepts. Each is used only once, or two relations of the file could become identical.
- **What is about something already here** follows its record type, so Import knows none of them by name. It is "about" what its required references point to:
  - what is identical to a record that is here isn't added again, such as a relation. Two of the file need two here, and one that is in a circle of references, or points to one, can count as different;
  - of personal data, such as reviews, what is here stays and that of the file is left out: two histories can share a part, which would count twice. With none here, that of the file is added;
  - of a type with a `key` there can be only one, so the one here stays;
  - anything else is added.
- **It says when something here stayed in place of that of the file,** so nothing is lost without anyone noticing.
- **A relation type with the name of one that is already here** becomes that one, as when a person writes it. Two of the file with the same name stay two, or two of its relations could become identical.
- **Groups and projects go after those already here,** in the order they had. One here without an order stays last, as it was.
- **If the file has records of a plugin that isn't here,** or that has another version of them, nothing is added and the error says which one. There is nothing yet to convert them with, and leaving them out would lose data without anyone noticing.
- **The file isn't trusted:** someone can have written it by hand. What the core can't know is checked here, such as that every reference points to a record of the file, and the rest by the core, as for any change.
- **A file can be up to about 16 MB,** more than Export can make, because the sandbox can't make a longer text: a larger one is refused, with nothing added.
