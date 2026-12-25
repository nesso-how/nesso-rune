//! What a plugin draws, in a window that shows only that.

use super::*;
use rune::{App, AppHandle, AppSpec, Cx, Env, Runtime};

const CONCEPT: &str = "a0000000-0000-4000-8000-000000000000";
const VIEW: &str = "tally.views.test";

/// Another file of the plugin.
const OTHER: &str = r#"export const tag = () => <row />;"#;

fn draw(nesso: &Nesso, _: &mut Cx<Nesso>) -> El {
    let context = Context {
        project: Some(CONCEPT),
        ..Context::default()
    };
    let view = nesso
        .plugins
        .draw::<Nesso>(VIEW, &context, false, &nesso.storage);
    view.unwrap_or_else(rune::text)
}

struct Window(Runtime<Nesso>, AppHandle<Nesso>);

impl Window {
    /// With a view that runs the first code when it is drawn, and the second when it is pressed.
    fn new(draw_code: &str, press: &str) -> Self {
        let mut nesso = Nesso::new();
        let mut manifest = manifest();
        let file = json!({ "type": "file", "extensions": ["txt"] });
        manifest["commands"] = json!({
            "test": { "label": "Test" },
            "open": { "label": "Open", "params": { "file": file } },
            "save": { "label": "Save", "returns": "file" },
            "draw": { "label": "Draw", "returns": "picture" },
        });
        manifest["views"] = json!({ "test": { "label": "Test" } });
        let code = format!(
            r#"{COUNT} const {{ Button }} = nesso;
            const test = (view, ctx) => {{
              {draw_code};
              return <Button onPress={{() => {{ {press} }}}}>Press</Button>;
            }};
            const command = () => state.command?.();
            module.exports = {{ views: {{ test }}, commands: {{ test: command, open: command, save: command, draw: command }} }};"#
        );
        let files = Sources::new()
            .with("package.json", package(&manifest))
            .with("other.tsx", OTHER)
            .with("init.tsx", code);
        nesso.plugins.enable(files, &mut nesso.storage).unwrap();
        let app = App::new(AppSpec::without_init("Test", (100.0, 100.0), draw));
        let handle = app.handle();
        let app = app.init(move || nesso);
        let ui = app.headless_runtime((100.0, 100.0), Env::new(false, 1.0));
        let mut window = Self(ui, handle);
        window.0.frame(0.1);
        window
    }

    /// How many times it has been drawn, now that this has happened.
    fn drawn(&mut self, command: &str, params: Json) -> u64 {
        self.0.state.run(command, params).unwrap();
        self.frame()
    }

    fn frame(&mut self) -> u64 {
        // Changing the state directly wouldn't draw it.
        self.1.update(|_, _| {});
        self.0.frame(0.1);
        self.0.state.plugins.enabled["tally"]
            .script
            .metrics()
            .renders
    }

    fn press(&mut self) -> Result<Asked, String> {
        self.0.pointer_move(50.0, 50.0);
        self.0.pointer_down(50.0, 50.0);
        self.0.pointer_up(50.0, 50.0);
        self.frame();
        std::mem::replace(&mut self.0.state.asked, Ok(Asked::default()))
    }

    fn problem(&self) -> Option<String> {
        let plugin = &self.0.state.plugins.enabled["tally"];
        plugin.problems.borrow().get(VIEW).cloned()
    }
}

#[test]
fn a_view_is_drawn_again_only_when_what_it_read_changes() {
    let [project, group] = [id('b'), id('c')];
    let change = |name: &str, text: String| match name {
        "note" => ("concept.update", json!({ "id": CONCEPT, "note": text })),
        "name" => ("concept.update", json!({ "id": CONCEPT, "name": text })),
        "forget" => ("concept.delete", json!({ "id": CONCEPT })),
        "create" => ("project.create", json!({ "id": *project, "name": text })),
        "describe" => ("project.update", json!({ "id": *project, "note": text })),
        "rename" => ("project.update", json!({ "id": *project, "name": text })),
        "pin" => ("project.update", json!({ "id": *project, "pinned": true })),
        "unpin" => ("project.update", json!({ "id": *project, "pinned": null })),
        "delete" => ("project.delete", json!({ "id": *project })),
        "group" => ("group.create", json!({ "id": *group, "name": text })),
        "another-group" => ("group.create", json!({ "name": text })),
        "ungroup" => ("group.delete", json!({ "id": *group })),
        "undo" => ("history.undo", json!({})),
        "redo" => ("history.redo", json!({})),
        _ => unreachable!("{name}"),
    };
    let missing = format!("nesso.get('{project}', [])");
    let refused = format!(
        "if (nesso.list('project', null, []).length) try {{ nesso.get('{group}') }} catch {{}}"
    );
    // What it reads, and the changes in order: those with a `!` draw it again.
    for (code, changes) in [
        (
            "nesso.get(ctx.project, ['name'])",
            "note undo name! undo! redo! create",
        ),
        ("nesso.get(ctx.project)", "note! name!"),
        ("nesso.list('concept')", "note! name! create"),
        (
            "nesso.list('project', { pinned: true }, ['name'])",
            "create! describe pin! rename! unpin! delete! undo!",
        ),
        (&missing, "group create! rename delete!"),
        // It can't read groups: a refusal tells that this one is there, and nothing of the others.
        (&refused, "group create! another-group ungroup!"),
        (
            "try { nesso.get(ctx.project, ['title']) } catch {}",
            "name create forget!",
        ),
        // Only the first time, as in a part that Rune keeps.
        (
            "state.read ??= nesso.get(ctx.project, ['name'])",
            "name! name! note",
        ),
    ] {
        let mut window = Window::new(code, "");
        assert_eq!(window.problem(), None);
        let mut drawn = 1;
        for (i, name) in changes.split(' ').enumerate() {
            let (command, params) = change(name.trim_end_matches('!'), i.to_string());
            drawn += u64::from(name.ends_with('!'));
            // Each change also finds the document released.
            let found = [window.drawn(command, params), window.frame()];
            assert_eq!(found, [drawn; 2], "{code}: {name}, change {i}");
        }
        // An event can change the variables of the plugin.
        window.press().unwrap();
        assert_eq!(window.frame(), drawn + 1);
    }
}

#[test]
fn a_view_is_drawn_again_when_the_theme_changes() {
    let mut window = Window::new("", "");
    assert_eq!(window.frame(), 1);
    window.0.state.plugins.redraw();
    assert_eq!([window.frame(), window.frame()], [2, 2]);
}

#[test]
fn a_view_that_shows_the_time_is_drawn_again_every_minute() {
    let nothing = ("concept.update", json!({ "id": CONCEPT, "note": "" }));
    for (code, times) in [
        ("nesso.now()", 2),
        ("nesso.fromNow(0)", 2),
        ("nesso.date(0)", 1),
    ] {
        NOW.set(5 * MINUTE + 1);
        let mut window = Window::new(code, "");
        let next = (times == 2).then_some(6 * MINUTE);
        assert_eq!(window.0.state.plugins.next_draw(), next, "{code}");
        NOW.set(6 * MINUTE - 1);
        assert_eq!(window.drawn(nothing.0, nothing.1.clone()), 1, "{code}");
        NOW.set(6 * MINUTE);
        assert_eq!(window.frame(), times, "{code}");
    }
}

#[test]
fn an_event_reads_at_once_and_asks_for_the_rest() {
    let mut window = Window::new(
        "",
        r#"const [concept] = nesso.list("concept");
        nesso.run("tally.test", { name: concept.fields.name });
        nesso.select([], { rename: true });
        nesso.select([ctx.project, concept.id]);"#,
    );
    let asked = window.press().unwrap();
    let command = ("tally.test".into(), json!({ "name": "Memory" }));
    assert_eq!(asked.commands, [command]);
    // The last one counts.
    let select = Select {
        ids: vec![CONCEPT.into(); 2],
        rename: false,
    };
    assert_eq!(asked.select, Some(select));
}

#[test]
fn a_view_that_fails_says_why_until_it_is_tried_again() {
    for (code, problem) in [
        (r#"nesso.run("tally.test")"#, "run can't be used while"),
        ("nesso.apply([])", "apply can't be used while"),
        ("nesso.select([])", "select can't be used while"),
        (
            r#"nesso.list("relation", {}, ["type"])"#,
            "No permission to read relation",
        ),
        (
            r#"nesso.get(ctx.project, ["title"])"#,
            "no field title; it has name, note",
        ),
        (
            r#"nesso.list("concept", {}, "name")"#,
            r#"a list of names, like ["name"]"#,
        ),
        ("while (true) {}", "ran longer than"),
    ] {
        let mut window = Window::new(code, "");
        let found = window.problem().unwrap();
        assert!(found.contains(problem), "{code}: {found}");

        // The rest of the plugin works, and nothing tries again alone.
        let before = window.frame();
        assert_eq!(window.drawn("tally.test", json!({})), before);
        window.0.state.plugins.retry(VIEW);
        assert_eq!(window.frame(), before + 1, "{code}");
        assert_eq!(window.problem(), Some(found));
    }
}

#[test]
fn a_view_that_fails_only_for_a_picture_stays_on_screen() {
    let mut window = Window::new("if (ctx.picture) null.x", "");
    let nesso = &window.0.state;
    let context = Context {
        project: Some(CONCEPT),
        picture: true,
        ..Context::default()
    };
    let drawn = nesso
        .plugins
        .draw::<Nesso>(VIEW, &context, false, &nesso.storage);
    assert!(drawn.err().unwrap().contains("init.tsx"));
    window.frame();
    assert_eq!(window.problem(), None);
}

#[test]
fn an_event_that_fails_says_why_and_stops_nothing() {
    for (code, problem) in [
        (r#"nesso.run("concept.create")"#, "only the commands of"),
        (
            r#"nesso.run("tally.test"); try { nesso.run("concept.create") } catch (e) {}"#,
            "only the commands of",
        ),
        (
            r#"nesso.run("tally.test"); nesso.run("tally.open", { file: "" })"#,
            "tally.open takes or returns a file",
        ),
        (
            r#"nesso.run("tally.save")"#,
            "tally.save takes or returns a file",
        ),
        (
            r#"nesso.run("tally.draw")"#,
            "tally.draw takes or returns a file",
        ),
        ("nesso.apply([])", "by running a command"),
        ("nesso.select([1])", "a list of ids"),
        ("null.x", "init.tsx"),
        ("while (true) {}", "ran longer than"),
    ] {
        // What it asked for before failing is lost too.
        let mut window = Window::new("", &format!("nesso.select([]); {code}"));
        // The script starts again, and the view answers again.
        for _ in 0..2 {
            let found = window.press().unwrap_err();
            assert!(found.contains(problem), "{code}: {found}");
            assert_eq!(window.problem(), None, "{code}");
        }
    }
}

#[test]
fn a_plugin_turned_off_after_it_was_drawn_does_nothing() {
    let nesso = Nesso::new();
    nesso.plugins.retry(VIEW);
    let run = || unreachable!("it ran");
    let asked = nesso.plugins.event("tally", &nesso.storage, run);
    assert_eq!(asked.unwrap().select, None);
}

#[test]
fn a_text_is_as_wide_as_it_is_drawn() {
    let code = r#"const [small, large] = [14, 28].map((size) => nesso.measure("Memory", { size }));
        const bold = nesso.measure("Memory", { size: 28, bold: true });
        if (!(small > 30 && large > 1.8 * small && bold > large && bold < 160)) throw new Error(`${small} ${large} ${bold}`)"#;
    assert_eq!(Window::new(code, "").problem(), None);
}

#[test]
fn a_plugin_can_not_use_the_elements_of_rune() {
    const REFUSED: &str = "use the components of nesso";
    for code in [
        r#"require("@rune/ui").row({})"#,
        r#"const { text } = require("@rune/ui"); text("A")"#,
        r#"const ui = require("@rune/ui"); ui.h("col", null)"#,
        r#"require("@rune/ui").virtualList({})"#,
        "<row />",
        r#"<row gap={8} align="center"><text size={14}>A</text></row>"#,
        "<box {...{ p: 8 }} />",
        r#"require("./other.tsx").tag()"#,
    ] {
        let in_view = Window::new(code, "").problem();

        let in_event = Window::new("", code).press().err();

        let left = format!("state.command = () => {{ {code} }}");
        let mut window = Window::new(&left, "");
        let in_command = window.0.state.run("tally.test", json!({}));
        let in_command = in_command.err().map(|error| error.message);

        let mut window = Window::new(
            "",
            &format!(
                "if (state.late) throw state.late;
                (async () => {{ await 0; {code} }})().catch((error) => {{ state.late = error }});"
            ),
        );
        window.press().unwrap();
        let after_await = window.press().err();

        for found in [in_view, in_event, in_command, after_await] {
            let found = found.unwrap_or_default();
            assert!(found.contains(REFUSED), "{code}: {found}");
        }
    }
}
