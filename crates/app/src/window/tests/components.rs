//! What the views of plugins are made of.

use super::*;
use nesso_host::Sources;

fn plugin(package: &str, code: &str) -> Window {
    let mut window = Window::scene("concept");
    let files = Sources::new()
        .with("package.json", package)
        .with("init.tsx", code);
    window.update(move |nesso| map::enable(nesso, files));
    window
}

/// A view of a plugin that gives this.
fn drawing(jsx: &str) -> Window {
    let package = json!({ "nesso": {
        "api": "0.1",
        "id": "test",
        "views": { "view": { "label": "Test" } },
    } });
    let code = format!(
        "import nesso, {{ Button, Column, Row, Text }} from \"nesso\";\n\
        const press = (): void => nesso.select([]);\n\
        export const views = {{ view: () => (\n{jsx}\n) }};"
    );
    plugin(&package.to_string(), &code)
}

/// Everything written, one a line.
fn says(window: &Window) -> String {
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
    window.click("Rate");
    window.click("Rate");
    assert!(says(&window).contains("3 concepts, pressed 2 times"));
    assert!(says(&window).contains("Only after a press"));
}

#[test]
fn the_plugin_of_the_guide_works() {
    let guide = include_str!("../../../../../docs/plugins.md");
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
            "Column has no background; it has gap, padding, align",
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
            "<Button onPress={press} variant=\"danger\">Go</Button>",
            "secondary, primary, ghost",
        ),
        (
            "<Button onPress={press} disabled=\"\">Go</Button>",
            "its disabled is true or false",
        ),
    ] {
        let window = drawing(jsx);
        let says = says(&window);
        assert!(says.contains(problem), "{jsx}: {says}");
        assert!(says.contains("(init.tsx:4:"), "{jsx}: {says}");
    }
}
