//! What the views of plugins are made of.

use super::*;
use nesso_host::Sources;

pub fn plugin(package: &str, code: &str) -> Window {
    let mut window = Window::scene("concept");
    let files = Sources::new()
        .with("package.json", package)
        .with("init.tsx", code);
    window.update(move |nesso| {
        nesso.camera = Rc::default();
        map::enable(nesso, files);
    });
    window
}

/// A plugin in the place of the map, with this code in its view.
pub fn with_view(code: &str) -> Window {
    let package = json!({ "nesso": {
        "api": "0.1",
        "label": "Test",
        "id": "test",
        "commands": { "fail": { "label": "Fail" } },
        "views": { "view": { "label": "Test" } },
    } });
    let code = format!(
        "import nesso, {{ Button, ColorPicker, Column, Footer, Group, Item, Note, Progress, Row, Scene, Text }} from \"nesso\";\n\
        let open = false; const press = (): void => nesso.select([]);\n\
        export const commands = {{ fail() {{ throw new Error(\"no\"); }} }};\n\
        export const views = {{ view(_, context) {{\n{code}\n}} }};"
    );
    plugin(&package.to_string(), &code)
}

/// A view of a plugin that gives this.
fn drawing(jsx: &str) -> Window {
    with_view(&format!("return (\n{jsx}\n);"))
}

/// Everything written, one a line.
pub fn says(window: &Window) -> String {
    fn read(node: &rune::rune_json::Value, all: &mut String) {
        let name = node["name"].as_str().unwrap_or_default();
        *all += &format!("{name}\n");
        for child in node["children"].as_array().into_iter().flatten() {
            read(child, all);
        }
    }
    let mut all = String::new();
    read(&window.ui.accessibility_json(), &mut all);
    all
}

#[test]
fn a_press_draws_the_view_again() {
    let mut window = Window::scene("components");
    assert!(says(&window).contains("3 concepts, pressed 0 times"));
    window.click("Start");
    window.click("Start");
    assert!(says(&window).contains("3 concepts, pressed 2 times"));
    assert!(says(&window).contains("Only after a press"));
}

#[test]
fn a_key_presses_its_button_when_nothing_else_has_it() {
    let mut window = Window::scene("components");
    let pressed = |window: &Window, times: usize| {
        let shown = format!("3 concepts, pressed {times} times");
        assert!(says(window).contains(&shown), "not {times}");
    };
    window.write(" 3");
    pressed(&window, 2);
    // Held.
    window.ui.repeat_key(KeyEvent::from(Key::Text("3".into())));
    window.frame();
    pressed(&window, 2);
    window.press_with(command(), Key::Text("3".into()));
    pressed(&window, 2);

    // Escape first closes what the app has open.
    assert!(!window.ui.state.details.selected.is_empty());
    window.press(Key::Escape);
    pressed(&window, 2);
    window.press(Key::Escape);
    pressed(&window, 3);

    // The search keeps its keys, and in the graph the button isn't there.
    window.update(crate::search::open);
    window.write("3");
    window.press(Key::Escape);
    pressed(&window, 3);
    window.click_on("list-item", "Graph, 3 concepts");
    window.write("3");
    window.click_on("tree-item", "Memory");
    pressed(&window, 3);
}

#[test]
fn a_view_that_shows_the_time_wakes_the_window() {
    for (time, wakes) in [("0", false), ("nesso.now()", true)] {
        let window = drawing(&format!("<Text>{{{time}}}</Text>"));
        let clock = window.ui.wake_deadline().is_some();
        assert_eq!(clock, wakes, "{time}");
    }
}

#[test]
fn a_note_keeps_its_lines_and_tags() {
    let says = says(&drawing("<Note>{\"one\\ntwo <name> three\"}</Note>"));
    assert!(says.contains("one\ntwo <name> three"), "{says}");
}

#[test]
fn a_group_opens_and_closes_and_its_rows_can_be_pressed() {
    let mut window = drawing(
        "<Group title=\"Later\" detail={1} open={open} onToggle={() => { open = !open; }}>\n\
        <Item detail=\"in 3 days\" onPress={press}>Sleep</Item></Group>",
    );
    assert!(!says(&window).contains("Sleep"));
    window.click("Later");
    window.click_on("list-item", "Sleep, in 3 days");
    assert!(window.ui.state.details.selected.is_empty());
    window.click("Later");
    assert!(!says(&window).contains("Sleep"));
}

#[test]
fn a_footer_stays_at_the_bottom() {
    for rows in [1, 40] {
        let mut window = drawing(&format!(
            "<Column align=\"stretch\">{{[...Array({rows}).keys()].map((i) => <Text key={{i}}>Row {{i}}</Text>)}}\
            <Footer><Button onPress={{press}}>Rate</Button></Footer></Column>"
        ));
        window.frame();
        let tree = window.ui.accessibility_json();
        let [_, top, _, height] = bounds(&tree, "Rate", BUTTONS).unwrap();
        assert_eq!(top + height, 640.0, "{rows}");
    }
}

#[test]
fn a_column_with_a_largest_width_is_in_the_middle() {
    let widest = |width: u32| {
        let button = "<Button onPress={press}>Rate</Button>";
        let column = format!("<Column maxWidth={{{width}}} align=\"stretch\">{button}</Column>");
        let window = drawing(&column);
        bounds(&window.ui.accessibility_json(), "Rate", BUTTONS).unwrap()
    };
    let [all, small] = [2000, 100].map(widest);
    assert_eq!(small[2], 100.0);
    assert_eq!(small[0] + 50.0, all[0] + all[2] / 2.0);
}

#[test]
fn the_plugin_of_the_guide_works() {
    let guide = include_str!("../../../../../docs/plugins.md").replace("\r\n", "\n");
    let block = |language: &str| {
        let (_, rest) = guide.split_once(&format!("```{language}\n")).unwrap();
        rest.split_once("```").unwrap().0
    };
    let mut window = plugin(block("json"), block("tsx"));
    assert!(says(&window).contains("1 to review"));
    window.click("Good");
    assert_eq!(window.ui.state.refused, None);
    let answers = nesso_host::ordered(window.document(), "review.answer");
    assert_eq!(answers.len(), 1);
}

#[test]
fn a_disabled_button_does_nothing() {
    for (disabled, selected) in [("{false}", 0), ("{true}", 1)] {
        let mut window = drawing(&format!(
            "<Button disabled={disabled} onPress={{press}}>Go</Button>"
        ));
        window.click("Go");
        assert_eq!(window.ui.state.details.selected.len(), selected);
    }
}

#[test]
fn a_view_taller_than_the_window_scrolls() {
    let mut window =
        drawing("<Column>{Array(100).fill(0).map((_, n) => <Text>{`Line ${n}`}</Text>)}</Column>");
    let (x, y) = window.find("Line 1", &["label"]);
    window.ui.wheel_xy(x, y, 0.0, -300.0);
    window.frame();
    assert!(window.find("Line 1", &["label"]).1 < y);

    // Another project starts from the top.
    window.click(METHODS);
    assert_eq!(window.find("Line 1", &["label"]), (x, y));
}

#[test]
fn a_wrong_value_says_what_is_accepted() {
    for (jsx, problem) in [
        ("<Column gap=\"8\" />", "its gap is a number of points"),
        ("<Column padding={-1} />", "its padding is a number"),
        ("<Row gap={NaN} />", "its gap is a number of points"),
        ("<Row align=\"middle\" />", "center, start, end, stretch"),
        ("<Row wrap=\"no\" />", "its wrap is true or false"),
        ("<Column>{[[1]]}</Column>", "Column: put 1 in a Text"),
        ("<Row>A <Text>B</Text></Row>", "Row: put \"A \" in a Text"),
        (
            "<Column background=\"text\" />",
            "Column has no background; it can have gap, padding, align",
        ),
        (
            "<Text size=\"large\">A</Text>",
            "its size is one of body, small, title",
        ),
        ("<Text color=\"red\">A</Text>", "its color is a name"),
        ("<Text color={press}>A</Text>", "its color is a name"),
        ("<Text><Text>A</Text></Text>", "it can hold only text"),
        (
            "<Text>A <Button onPress={press}>B</Button></Text>",
            "it can hold only text",
        ),
        ("<Button>Go</Button>", "its onPress is the function to call"),
        (
            "<Button onPress=\"press\">Go</Button>",
            "its onPress is the function to call",
        ),
        (
            "<Button onPress={press} onClick={press}>Go</Button>",
            "Button has no onClick",
        ),
        (
            "<Button icon=\"star\" pressed onPress={press}>Go</Button>",
            "its icon is one of bold, italic, strikethrough, group",
        ),
        (
            "<Button icon=\"bold\" onPress={press}>Go</Button>",
            "its pressed is true, false, or \"mixed\"",
        ),
        (
            "<Button icon=\"bold\" pressed onPress={press} />",
            "with an icon it has a text",
        ),
        (
            "<Button pressed onPress={press}>Go</Button>",
            "only with an icon it has pressed",
        ),
        (
            "<ColorPicker onChange={press} />",
            "its label is the text that says of what",
        ),
        (
            "<ColorPicker label=\"A\" />",
            "its onChange is the function to call",
        ),
        (
            "<ColorPicker label=\"A\" color=\"red\" onChange={press} />",
            "its color is neutral",
        ),
        (
            "<ColorPicker label=\"A\" onChange={press}>B</ColorPicker>",
            "ColorPicker can't hold anything",
        ),
        ("<Scene />", "its layers are a list"),
        (
            "<Scene layers={[]} reveal={[1]} />",
            "its reveal is [x, y, width, height]",
        ),
        (
            "<Scene layers={[]} onDrag=\"drag\" />",
            "its onDrag is the function to call",
        ),
        ("<Scene layers={[]}>A</Scene>", "Scene: put \"A\" in a Text"),
        (
            "<Button onPress={press} variant=\"danger\">Go</Button>",
            "secondary, primary, ghost",
        ),
        (
            "<Button onPress={press} disabled=\"\">Go</Button>",
            "its disabled is true or false",
        ),
        (
            "<Button onPress={press} detail={press}>Go</Button>",
            "its detail is a text or a number",
        ),
        (
            "<Button onPress={press} shortcut={1}>Go</Button>",
            "its shortcut is Space, Escape, a digit in quotes",
        ),
        (
            "<Button onPress={press} shortcut=\"f\">Go</Button>",
            "a letter other than F",
        ),
        (
            "<Item color=\"red\" onPress={press}>A</Item>",
            "its color is a name",
        ),
        ("<Item>A</Item>", "its onPress is the function to call"),
        ("<Group open />", "its title is the text above"),
        ("<Group title=\"A\" />", "its onToggle is the function"),
        (
            "<Group title=\"A\" open onToggle={press}>B</Group>",
            "Group: put \"B\" in a Text",
        ),
        (
            "<Note size=\"small\">A</Note>",
            "Note has no size; it can have key",
        ),
        ("<Progress value={0.5} />", "its label is the text"),
        (
            "<Progress label=\"A\" value={2} />",
            "its value is a number from 0 to 1",
        ),
    ] {
        let window = drawing(jsx);
        let says = says(&window);
        assert!(says.contains(problem), "{jsx}: {says}");
        assert!(says.contains("(init.tsx:6:"), "{jsx}: {says}");
    }
}

#[test]
fn a_scene_is_the_whole_view() {
    let scene = "<Scene layers={[]} />";
    assert!(drawing(scene).shows("Show everything", BUTTONS));
    for inside in [
        format!("<Column>{scene}</Column>"),
        format!("<Scene layers={{[]}}>{scene}</Scene>"),
        format!("<>{scene}</>"),
    ] {
        assert!(
            says(&drawing(&inside)).contains("Scene is a whole view"),
            "{inside}"
        );
    }
}
