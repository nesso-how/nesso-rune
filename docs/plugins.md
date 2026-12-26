# Writing a plugin

How a plugin is made today, for people and agents: `nesso plugin spec` prints this page. The API is at version 0.1 and can still change. The plugins that come with Nesso, such as Maps and Review, use nothing that others can't. `nesso plugin test` tries any other on made-up documents, see "Scenes", and `nesso plugin dev` loads it in the Nesso that is open, see `nesso help plugin`.

A plugin is a folder with a `package.json` and an `init.tsx`, plus any other files that it imports. It can add record types, commands, views in the center of the window, and sections in the right panel. Or it is a theme, which is only a `package.json`, see "Themes".

**What Nesso has** is in the terminal, for the version installed: `nesso help run` lists its record types with their fields, and `nesso help` its commands.

## Manifest

It is the `nesso` field of `package.json`, so it can be read without running code:

```json
{
  "name": "nesso-plugin-review",
  "nesso": {
    "id": "review",
    "api": "0.1",
    "label": "Review",
    "description": "Questions about your concepts, when you are about to forget them",
    "icon": "repeat",
    "types": {
      "answer": {
        "version": 1,
        "fields": {
          "concept": { "ref": "concept" },
          "at": "date",
          "rating": "number",
          "comment": { "type": "text", "optional": true }
        }
      }
    },
    "read": ["concept", "project"],
    "write": [],
    "commands": {
      "rate": {
        "label": "Rate a concept",
        "params": { "concept": { "ref": "concept" }, "at": "date", "rating": "number" }
      }
    },
    "views": { "review": { "label": "Review" } },
    "sections": { "schedule": { "for": "concept", "label": "Next review", "several": true } }
  }
}
```

- Only `id`, `api`, and `label`, the name people read, are required. `description` says in a sentence what the plugin does, and the settings show it. Anything unknown is refused, so a typing mistake isn't silently ignored.
- The `icon` shows in the settings and when the person is asked to load the plugin. It is a name among `arrow-right`, `book-open`, `clipboard-paste`, `copy`, `download`, `file-down`, `file-up`, `folder`, `glasses`, `globe`, `layers`, `map`, `pencil`, `play`, `plus`, `refresh`, `repeat`, `scissors`, `search`, `share`, `sparkles`, `upload`, and `zap`. Without one, Nesso shows a box. A theme can't have it.
- A field is `text`, `number`, `boolean`, `date`, or a reference, and required unless it says `"optional": true`. An optional reference is `{ "ref": "group", "optional": true }`.
- **A record type has a `key`** when there can be only one for the same records, such as one day of study for each concept: `"key": ["concept"]`, the names of the required references that tell it from the others. It then needs no `id` in `create`, which fails with `already-exists` if there is one: look for it with `list`, and update it. Those references can't be changed later.
- **When a record is deleted,** so are those that refer to it with a required reference, and an optional one is cleared, all as one undo step. So a plugin has nothing to clean up when a concept goes away.
- What the plugin declares has a short name, to which Nesso adds the plugin's id: `answer` becomes `review.answer`. So a plugin can't declare anything in another's name. Everywhere else names are full, even for its own types.
- The id can't be the first part of one of Nesso's commands, such as `project`, nor one of its record types, such as `membership`, nor `help`, `mcp`, `plugin`, `run`, or `window`, nor that of a plugin already enabled. With `nesso plugin dev` it can't be the name of an agent either.
- A section says the record type it is about in `for`, and is there when one record of it is selected, under its label. With `several` it is also there when more than one is, and with `view`, such as `"view": "review"`, only while that view of the same plugin is shown.
- A label, or the description, is a plain text, or one by language, such as `{ "en": "Review", "it": "Ripasso" }`, as in `nesso.text`. Nesso speaks English and Italian. The label of the plugin is one line of at most 60 characters, all visible.
- `read` and `write` list record types of Nesso; `write` includes reading. A plugin can always read and write its own types, and can't reach those of others.
- `"read": "all"` and `"write": "all"`, instead of a list, are every type in the document, those of other plugins too. They are about records only: declaring a type, undoing, and running the commands of other plugins stay as refused as without them.
- A record type with `"personal": true` holds something about the person who studies and not about the content, such as the ratings of Review. It blocks nothing: it tells a plugin that gives data to others, such as Export, to leave it out unless the person wants it.

## Code

The code starts from `init.tsx`, and exports a function for each command, view, and section, with the same name:

```tsx
import nesso, { Button, Column, Text } from "nesso";

type Rate = { concept: string; at: number; rating: number };

export const commands = {
  rate: ({ concept, at, rating }: Rate) => {
    const id = crypto.randomUUID();
    const fields = { concept: { "@id": concept }, at, rating };
    nesso.apply([{ create: "review.answer", id, fields }]);
    return { id };
  },
};

export const views = {
  review: (view, { project, selection: [concept] }) => {
    const rate = () => nesso.run("review.rate", { concept, at: nesso.now(), rating: 3 });
    return (
      <Column gap={12} padding={24}>
        <Text size="title">{nesso.get(project, ["name"]).fields.name}</Text>
        <Button disabled={!concept} onPress={rate}>Good</Button>
      </Column>
    );
  },
};

export const sections = {
  schedule: (view, { selection }) => <Text>{selection.length} to review</Text>,
};
```

- **There is no build step and no React.** Nesso reads TypeScript and JSX as they are, and an error gives the line in the file as it was written. It removes the types without checking them, and refuses the TypeScript that needs a compiler, such as `enum`.
- `init.ts`, `init.jsx`, and `init.js` work too, and so does `require("nesso")`.
- A component is a function that gets what it is given and returns elements, so a plugin writes its own in the same way: `const Line = ({ children }) => <Row gap={8}>{children}</Row>`. They have no state of their own, because a view keeps it in the variables of its file.

| Function | What it does |
|---|---|
| `get(id, fields)` | gives a record as `{ id, type, fields }`, or `null` |
| `list(type, filter, fields)` | gives those of a type, by id; the filter, optional, is the fields they must have |
| `apply(operations)` | makes a batch of `{ create: type, id, fields }`, `{ update: id, fields }`, and `{ delete: id }` |
| `types()` | gives the record types of the document that the plugin can read, by name, each as in a manifest and always with its `key` and `personal`. `personal` is also `true` for a type whose plugin isn't there, or doesn't start: only its manifest could say that it isn't, and leaving out too much can be corrected, while giving away too much can't |
| `run(command, params)` | runs a command of Nesso and gives its result; undo and redo are refused, because they can't be part of another change. In an event it is different, see "Events" |
| `select(ids, options)` | in an event, selects these records and no others; `[]` goes back to the project, and `{ rename: true }` lets the person write the name, if it is only one concept: over its rectangle, if the scene of the view has a colored one with that id alone, otherwise in the panel |
| `measure(text, style)` | gives the width of a line of text in points; the style, optional, has `size` and `bold`. Italic is as wide, because our font has none and Rune slants the upright one |
| `text(texts)` | gives the text in the language of the window, from one by language, such as `{ en: "Start", it: "Inizia" }`, or from a plain one, the same for all. It works anywhere, also in a constant at the top of a file |
| `now()` | gives the time as a date. A view that calls it is drawn again every minute, so what it shows doesn't get old; `Date.now()` doesn't do that |
| `fromNow(date)` | gives how far a date is, in the language of the window, such as "in 3 days" or "2 hours ago". It counts as calling `now` |
| `date(day, options)` | writes a day in the language of the window, such as "Friday, 25 December 2026", or "Fri, 25 Dec" with `{ short: true }`. The day is a date, whose day is that of the computer's time zone, or a text such as `"2026-12-25"`, the same everywhere |

- **English is required** in a text by language, and shows where a translation is missing. Each text is next to where it is used, so there are no files of messages, nor keys to keep aligned. The language stays the same as long as the plugin runs.
- A date is a number, in milliseconds since 1970 UTC: an instant, which can be another day where the clock is different. For a day of the calendar use a text, such as `2026-12-25`. `Date` has the time zone of the computer, but no names of days and months: use `nesso.date`. A reference is `{ "@id": id }`. In an update, `null` clears a field. In the parameters of a command a reference is a plain id, as in Nesso's commands. `NaN` and infinity are refused.
- **The `fields` of `get` and `list`** are the names of those to give, such as `nesso.get(id, ["name"])`; without them, all. One that the record type doesn't have is an error, and an optional one that is empty is missing from the answer. In a view, ask only for what it uses: it is drawn again when any of them changes.
- **A relation type needs no `id` in `create`:** Nesso makes it from the name, so the same one made on two computers is one. Look for one with that name first, or it can fail with `already-exists`.
- An `update` needs a record that was there before its `apply`: one created in the same batch gets all its fields in `create`.
- The functions, except `text`, work only while one of the plugin's commands runs or one of its views or sections is drawn or used, and only a command can `apply`, so every change belongs to a command. A command can't be async, and fails if code it left for later calls them after it returned.
- A command is one undo step, and sees its own changes. **If one of its `apply` or `run` fails, the whole command fails and changes nothing, even if the code catches the error**: otherwise it could go on believing that something was done. `get` and `list` change nothing, so catching their errors is fine.
- An error thrown by these functions, except `text`, has a `code` and a `message`. A command that throws an error of its own fails with `plugin-failed`. `run` fails with `name-too-long` if it gives a concept a name of more than 60 characters, a project one of more than 70, or a relation a type of more than 30.
- **Agents can run a command too,** if the person lets them edit, as in `nesso review rate`, but not while Nesso is closed. Only the plugin's permissions count, whoever starts it. The author of the changes is the plugin for a person, and the agent for an agent. A parameter can't be called `as`, which in the terminal says who runs the command.

### Files and questions

A plugin never touches the disk nor opens a dialog. It declares in the parameters of a command what it needs, and Nesso gets it, so the same command works in the window and in a terminal. This one changes a text file:

```json
"shout": {
  "label": "Shout",
  "params": {
    "file": { "type": "file", "extensions": ["txt", "md"] },
    "twice": { "type": "boolean", "optional": true, "label": "Say it twice" }
  },
  "returns": "file"
}
```

```tsx
export const commands = {
  shout: ({ file, twice }) => ({ name: "loud.txt", contents: file.toUpperCase().repeat(twice ? 2 : 1) }),
};
```

| | In the window | In a terminal |
|---|---|---|
| A parameter of type `file` | the system's dialog, for a file with one of the extensions | the path of the file |
| A parameter with a `label` | a box to tick, off at first, in a dialog before the command runs | an option like any other |
| `"returns": "file"` | the system's dialog, to choose where to save it | prints the contents |
| `"returns": "picture"` | the same, for a PNG image of the view on screen | refused before it runs, because only the window can draw it |

- **The command gets the text of the file,** not its path nor its name. One that isn't UTF-8 text is refused. A command can take one file.
- Only a `boolean` can have a label for now.
- **An event can't `run` a command with a file,** and fails with an error that says so: each could hold the window for seconds, and what it returns would be lost. The same goes for one that returns a picture. Nor can a command, whose `run` reaches only Nesso's.
- **A command can say what it did,** with a `message` in what it returns: `{ message: "Added 3 cards" }`. When it is chosen from the "…" menu, the window shows it once it is done, in place of "Shout: done", with its first line as the title. In a terminal it is part of the answer. One that returns a file or a picture has none, because the window says which file it saved.
- **A command that returns a file** gives `{ name, contents }`, both texts. The name is only a proposal, and Nesso takes out what a file can't have in it, such as `/`.
- **A command that returns a picture** gives only `{ name }`, and Nesso draws the view of the open project that is on screen, or the graph. It adds the label of the view and the extension to the name: `{ name: "Memory" }` becomes "Memory - Map.png". The view is drawn as it was before the command, which doesn't run if there can be no picture. The plugin never gets what is drawn, the pixels, or the path. Only a view that is a `Scene` can be a picture; for any other, for one too stretched for an image, and when there is nothing to draw, Nesso says why to the person.
- **Where a command shows in the window:** in the "…" menu at the top of the window, which acts on the open project or on the graph, whatever is selected, and only if Nesso can fill all its required parameters. It can fill three kinds: a reference to a `project`, with the open one, a file, and what has a label. So:
  - a command that requires a project isn't in the menu of the graph, and one where it is optional is in both, and runs without it from the graph;
  - a command that requires anything else, such as a concept, isn't in the menu, and is for views, sections, and the terminal;
  - an optional parameter of any other kind doesn't hide the command, which runs without it.
- An error that the command throws is shown to the person as it is, so write it for them, with `nesso.text`.

## Views and sections

A view shows the open project in the center, a section what is selected in the right panel. They work in the same way, so what follows about a view holds for a section too. Each is a function that says what to show, and Nesso draws it. It receives:

- `view`, Rune's own argument, which also says whether the theme is dark;
- `ctx`, with the id of the open `project`, the `selection`, always a list, which for a section has only the records of its type, and `cut`, the ids of the concepts of the project that are cut. `picture` is `true` when the view is drawn for an image and not for the screen: the selection and `cut` are then empty, and it leaves out what is only for who is using it, such as a hint.

It is called again when something it read changes, when `ctx` or the theme does, or after its plugin's code has run. There is nothing to declare, so nothing to forget.

- **What it read** is counted by record type and field, not by record. So it is also called again when another record of the same type changes in a field it read, or is created or deleted. A filter counts as reading its fields, and a `get` that found nothing waits for that record.
- The right panel can be 200 points wide, and a section has to fit. A view taller than the window scrolls.

### Events

While it is drawn a view can only read. An event, such as a click, can also `run` the commands of its own plugin, except those with a file or a picture, and `select`.

- **They start once the event is over,** so `run` gives no answer there. What needs the id of a new record chooses it beforehand.
- **All the commands of an event are one undo step,** named after the first. If one is refused none changes anything, and the selection stays as it was. So a command needs no list in its parameters: to move five concepts, an event runs the same command five times.
- An event ends when its function returns: what follows an `await` isn't part of it.
- An event fails also if one of its `run` or `select` is refused and the code catches the error, or if it calls `console.error`, which Nesso can't tell from an error of the event. Use `console.warn` for anything else.

## Components

They come from `nesso`, and take their look from the theme:

| Component | What it can be given |
|---|---|
| `Column`, `Row` | `gap` and `padding` in points, none if missing; `align`: `start`, `center`, `end`, or `stretch`, across its direction. A column starts from `start`, a row from `center`. In a row, `wrap` moves what doesn't fit to a new line. A column with `maxWidth`, in points, grows no wider and stays in the middle |
| `Footer` | nothing: it holds other components, and stays at the bottom while the rest of the view scrolls. It goes last in the outermost `Column` |
| `Text` | `size`: `body`, `small`, or `title`; `color`, one of those below, or `text` if missing |
| `Button` | `onPress`, required; `variant`: `secondary`, `primary` for the main action, or `ghost` for a minor one; `disabled`; `detail`, a second line; `shortcut`, a key that also presses it. With an `icon`, `bold`, `italic`, `strikethrough`, or `group`, it shows only that, and its text is the tooltip and the name for screen readers. Then it has no `variant` or `detail`, and `pressed` is required: `true`, `false`, or `"mixed"`, for what only some of the selected records have |
| `Item` | a row of a list: `onPress`, required; `color`, for a small square before its name; `detail`, at its end; `selected` |
| `Group` | a list that opens and closes: `title` and `onToggle`, required; `open`; `detail`, at the end of the title. The view keeps whether it is open, and changes it in `onToggle` |
| `Note` | nothing: it shows the Markdown it holds, as the right panel does |
| `Progress` | a bar: `label`, the text above it, and `value`, from 0 to 1, both required |
| `ColorPicker` | a button that opens a color picker: `label` and `onChange`, required; `color`, a preset, `"#rrggbb"`, `"mixed"`, or nothing. See below |
| `Scene` | a plane without edges, which the person moves and zooms. See "Scene" |

- A `Text` goes on in the next line when it doesn't fit. In a row without `wrap`, texts narrow down to their longest word to leave room for the rest.
- `Text`, `Button`, `Item`, and `Note` hold only text, and in the others that hold something a text goes in a `Text`. Two components on the same line with a space between them have a text there too.
- **A `shortcut`** is `Space`, `Escape`, a digit in quotes, or a letter other than F, which is the app's. It works while the button is on screen and enabled, and no field, dialog, menu, or list, such as the Explorer after a click there, has the keys. After a click on a button or an `Item`, Space presses that one again as long as it is on screen. Holding a key presses once. Escape first closes or deselects what the app has open. Of two buttons with the same key, the last one drawn has it.
- Leaving something out and giving it as `undefined` are the same.
- Any of them takes a `key`. Give each item of a list that changes its own, and one to what is there only sometimes, if something comes after it. A `key` on a function of yours does nothing: pass it on to the component it returns.
- **The `onChange({ phase, color })` of a `ColorPicker`** gets `move` for a color to show without saving it, then `end` with the choice, or `cancel`. "No color" is an `end` without `color`. The picker closes with a `cancel` if the project, the selection, the view, or the closed sections change, because its `onChange` is about the records it was opened with.
- Anything else, or a value of the wrong kind, stops the view with an error that says what is accepted. So do the elements of Rune, both from `require("@rune/ui")` and as tags such as `<row>`: they change with Rune, and a plugin has to keep working.

**Colors** have names, so that they follow the theme: `background`, `surface`, `text`, `muted`, `border`, `line`, and `primary`. `line` is for lines, on which `border` would be too faint. For what a person colors there are also eight presets, `neutral`, `sand`, `peach`, `rose`, `sage`, `mint`, `sky`, and `lavender`, and any `"#rrggbb"`, the same in both themes.

### Scene

It is always a whole view: a view returns it by itself, not inside another component, and a section can't have one, because the window has one camera. The buttons it holds go next to the one that shows everything.

```tsx
<Scene
  layers={[
    { type: "rects", points: [x, y, width, height, …], color, radius, border: { width, color, dashed }, ids, drag },
    // The start, its control point, that of the end, and the end.
    { type: "curves", points: [x1, y1, cx1, cy1, cx2, cy2, x2, y2, …], width, color, ids, drag },
    { type: "triangles", points: [x1, y1, x2, y2, x3, y3, …], color },
    // The middle of each text, which stays on one line and is cut at `width`.
    { type: "texts", points: [x, y, …], texts, width, color, size, bold, italic, strikethrough },
  ]}
  fit={text} // when it changes, every rectangle with an id is brought into view
  reveal={[x, y, width, height]} // brought into view when it changes, zooming out if it doesn't fit
  onClick={({ id, x, y, double }) => {}}
  onDrag={({ phase, id, x, y, dx, dy }) => {}} // phase is "move", "end", or "cancel"
  onPaste={({ concepts, from, cut }) => {}} // see "Copying and pasting"
>
  <Button icon="group" pressed={boxed} onPress={toggle}>Boxes</Button>
</Scene>
```

Only `layers` is required. Each layer is over those before it. Lengths are in points, at a zoom of 100%. `id` is `null` on the empty space, where dragging moves the plane. The view hears of neither a click with Cmd, Ctrl, or Shift nor a drag with Shift from there: with those the app selects several.

- **`fit`** is usually the id of the project, so that opening one brings every rectangle with an id into view; those without one don't count. Without it, or with no rectangle that has an id, the view starts with 0, 0 in its top left corner, and what is above or to the left of that isn't seen.
- **`ids`** go with the shapes in order, and only a shape with one reacts to the pointer. A click takes the nearest curve within 9 points of the screen, so a thin line is as easy to take at any zoom, unless there is a rectangle under the pointer in the same layer or in one over it: then it takes the topmost rectangle.
- **A shape that stands for several records,** such as a line they share, has a list of ids in `ids` instead of a text: `ids: ["a", ["b", "c"]]`. `onClick` and `onDrag` get as `id` what was in `ids`, that text or that list. With Cmd, Ctrl, or Shift a click adds them all to the selection, or takes them away if all are already selected.
- **`drag: false`** is for what can only be clicked: a drag that starts there moves the plane.
- **`opacity`**, from 0 to 1, is for any layer. It fades each shape on its own, so where two overlap both show.
- **Rectangles without a `color`** aren't drawn but still react, to make something small easier to grab.
- **`color: { on: color }`**, only for texts, is light or dark, whichever is easier to read on that color, so a plugin doesn't compute contrast. With a preset it is `text`, unless the theme makes that hard to read there.
- **`border`** is optional, and drawn inside the rectangle. It is never thinner than a pixel, so it shows on all sides at any zoom, while a larger rectangle under another can lose some. With `dashed: true` it is dashed; a plugin can't choose the lengths.
- **What is left over** is ignored: points after the last whole shape, and ids without a shape.
- **Size.** Rune passes at most 65,536 values to a scene, counting every number, text, list, and object. All the points of a layer count as one, because the host's `entry.js` turns them into bytes, which a plugin doesn't see. A scene that is too large stops the view with an error that says so, instead of losing what is over.

### Copying and pasting

Without `onPaste` the app adds the concepts to the open project, or copies them if they come from it. A view gives `onPaste` to decide by itself, because only it knows what it keeps about a concept. It gets:

- `concepts`, their ids;
- `from`, the project they come from, missing if they were copied from the graph or if it was deleted;
- `cut`, whether they were cut. Then the view also takes them out of there, unless that is the open project.

If `from` is the open project and they weren't cut, it makes copies. What it does is one undo step or nothing, as in any event.

## Scenes

A scene is a situation to try the plugin in, without a window and without touching the person's data: `nesso plugin test FOLDER` runs them all. Each is a file in `scenes/`, here `scenes/rate.ts`:

```ts
import nesso from "nesso";

let sleep;

export function prepare() {
  const project = nesso.run("project.create", { name: "Memory" }).id;
  sleep = nesso.run("concept.create", { name: "Sleep", project }).id;
  return { project, view: "review", select: [sleep], steps: [{ click: "Good" }] };
}

export function check() {
  const [answer] = nesso.list("review.answer");
  if (answer?.fields.concept["@id"] !== sleep) throw new Error("Sleep should have an answer");
}
```

- **`prepare`** fills an empty document, a new one for each scene, and says where to start: `project`, required, the view of this plugin to show, its first one if missing, and the concepts or relations to `select`.
- **`steps`** happen one after the other, as if a person did them:
  - `{ click: "Good" }` clicks a `Button`, an `Item`, or a `Group` with this text, or this name if it shows an icon, also of Nesso's own;
  - `{ click: id }` clicks the shape of a `Scene` with this id, or list of ids, where no other covers it;
  - `{ key: "Space" }` presses the button on screen with that `shortcut`, and `Escape` also does what it does in Nesso;
  - `{ run: "review.rate", params: { … } }` runs a command, of the plugin too, also one that no button runs. A file parameter is the text of the file.
- **`check`**, optional, looks at the document after the last step, and fails if it throws or returns `false`. A scene also fails if the plugin does: a view that stops, a command that is refused, a step that finds nothing to click.
- Both are like commands, with what `nesso` has for them, and can read and change every record type. They can't run the plugin's own commands: a step can, or `apply` can create its records directly. Each can take 5 seconds.
- `--images DIR` saves what the scene shows after the last step, or where it failed, as `NAME.light.png` and `NAME.dark.png`: 1100 × 720, one pixel per point. **Look at them:** no check says whether a view is clear.
- **New ids are random, and `list` goes by id,** so an order that depends on them changes at every run. Where it matters, give the ids: `nesso.run("concept.create", { id: "00000000-0000-4000-8000-000000000001", … })`.
- What scenes share goes in a file outside `scenes/`, which they import, such as `import { sample } from "../sample"`.
- The language is always English. Dragging, a double click, typing in a field, and the color picker can't be tried yet: try the command that they run.
- `console.log` prints in the terminal, also from the plugin's code.
- A scene can't import `init`, which isn't running yet: put what both need in a file of its own.

## Limits

- A plugin reaches no files, network, or processes. It can use 64 MB, and 250 ms at a time. Only the time of its own code counts, not that of the functions of `nesso`.
- **A command that takes or returns a file has 256 MB and 5 seconds.** It runs in a copy of the plugin, started for that command alone, so it doesn't see the variables that the plugin keeps, nor leave any. Everything else in the plugin still has 64 MB and 250 ms, also a command that returns a picture, unless it takes a file.
- **A text that the code makes can't pass 16 MB,** whatever the memory. This also counts for what a command returns and what it gives to `apply`, which are written as JSON. If the file that a command returns is too long, it fails with `file-too-long`, and the person is told to choose less. A file that a command takes can be larger, but not 64 MB or more.
- It starts once and keeps its variables. **After a failure of a view or an event, or past a limit, it starts again,** and all its views lose what they kept there.
- **If a view fails while it is drawn,** the reason takes its place, with "Try again". It is never tried again by itself, or a slow view would block the window at every change. The rest of the plugin still works. A view that fails only for a picture stays on screen, and the person is told why there is none.
- **If an event fails,** nothing of what it asked for is done, and a notice says why.
- **The person can turn a plugin off** in the settings. Then none of its code runs, its commands, views, and sections aren't there, and its records stay.
- **If the plugin can't be enabled,** the error says what to fix, and its records stay as they were. This also happens when a declaration changes and there are records of the old one: converting them isn't built yet.

## Themes

A theme is a plugin that is only data: the colors of the interface, light and dark. Its manifest has `id`, `api`, `label`, and `theme`, and a `description` if it helps, but nothing else, as in Mist, which comes with Nesso:

```json
{
  "id": "mist",
  "api": "0.1",
  "label": "Mist",
  "theme": {
    "light": {
      "background": "#fbfdff",
      "surface": "#eaf0f6",
      "text": "#22303f",
      "muted": "#52677c",
      "border": "#d2dde8",
      "line": "#7f96ac",
      "primary": "#2f5d8a"
    },
    "dark": { "background": "#141b22", … }
  }
}
```

- All seven are required, in both, as `#rrggbb`. They are the names that views use, see "Colors" in "Views and sections". `surface` is behind the Explorer, `muted` is for less important text, and `primary` is for the main button and what is selected. Nesso works out the others from these, the dark presets too.
- `text` and `muted` must be darker than `background` and `surface` in `light`, and lighter in `dark`, with a contrast of at least 4.5:1, as WCAG asks. Otherwise the theme is refused, and the error says which one to make lighter or darker.
- There are no fonts, sizes, or shadows. `nesso plugin test` checks a theme, but can't show it yet.
- The person chooses one in the settings, which keep its id. Without a choice it is Kernel.
