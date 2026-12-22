//! Every component in every state, and screens made of them on sample data.
//!
//! ```sh
//! cargo run -p nesso-ui --example gallery
//! cargo run -p nesso-ui --example gallery -- --scene tree --settle --snap tree.png --theme dark
//! ```

mod explorer;

use nesso_ui::components::button::{Button, ButtonVariant};
use nesso_ui::components::context_menu::{MenuItem, context_menu};
use nesso_ui::components::icon_button::icon_button;
use nesso_ui::components::panel_header::panel_header;
use nesso_ui::{FAMILIES, FONTS, Theme, icons, root, theme, tooltips};
use rune::{App, AppSpec, Cx, El, PointerPress, ScrollSpec, col, row, text};
use rune_kit::State;

type Scene = fn(&Gallery, &'static Theme, &mut Vec<El>) -> El;
type Open = fn(&mut Gallery);

struct Gallery {
    scene: Scene,
    /// With the list of scenes beside it; `--scene` shows the scene alone.
    listed: bool,
    dark: Option<bool>,
    explorer: explorer::Explorer,
    menu: Option<PointerPress>,
}

impl Gallery {
    fn new() -> Self {
        Self {
            scene: explorer::view,
            listed: true,
            dark: None,
            explorer: explorer::Explorer::new(),
            menu: None,
        }
    }

    fn show(&mut self, scene: Scene) {
        *self = Self {
            scene,
            listed: false,
            dark: self.dark,
            ..Self::new()
        };
    }
}

/// A component's scenes start with the name of its file.
const SCENES: &[(&str, Open)] = &[
    ("button", |g| g.show(buttons)),
    ("icon-button", |g| g.show(icon_buttons)),
    ("panel-header", |g| g.show(panel_headers)),
    ("context-menu", |g| {
        g.show(menu);
        g.menu = Some(PointerPress { x: 24.0, y: 72.0 });
    }),
    ("tree", |g| g.show(explorer::tree)),
    ("tree-rename", |g| {
        g.show(explorer::tree);
        g.explorer.rename("cells");
    }),
    ("explorer", |g| g.show(explorer::view)),
    ("explorer-narrow", |g| {
        g.show(explorer::view);
        g.explorer.width = 200.0;
    }),
    ("explorer-rename", |g| {
        g.show(explorer::view);
        g.explorer.rename("cells");
    }),
    ("explorer-menu", |g| {
        g.show(explorer::view);
        g.explorer.menu = Some(("cells".into(), PointerPress { x: 120.0, y: 190.0 }));
    }),
];

fn buttons(_: &Gallery, theme: &'static Theme, _: &mut Vec<El>) -> El {
    let variants = [
        ("Primary", ButtonVariant::Submit),
        ("Outline", ButtonVariant::Outline),
        ("Ghost", ButtonVariant::Ghost),
    ];
    let button = |(name, variant)| Button::new(name).variant(variant);
    let line = |label, make: &dyn Fn((&'static str, ButtonVariant)) -> Button| {
        states(theme, label, variants.map(|v| make(v).build(theme)))
    };
    col().gap(12.0).children([
        line("Rest", &button),
        line("Hover", &|v| button(v).state(State::Hover)),
        line("Pressed", &|v| button(v).state(State::Pressed)),
        line("Focus", &|v| button(v).state(State::Focus)),
        line("Disabled", &|v| button(v).disabled(true)),
        line("Icon", &|v| button(v).icon(&icons::PLUS)),
    ])
}

fn icon_buttons(_: &Gallery, theme: &'static Theme, _: &mut Vec<El>) -> El {
    let line = |label, state| {
        let buttons = [
            (&icons::PLUS, "New project"),
            (&icons::FOLDER_PLUS, "New group"),
        ];
        let button = |(icon, name)| icon_button(icon, name).state(state).build(theme);
        states(theme, label, buttons.map(button))
    };
    col().gap(12.0).children([
        line("Rest", State::Rest),
        line("Hover", State::Hover),
        line("Pressed", State::Pressed),
        line("Focus", State::Focus),
        line("Disabled", State::Disabled),
    ])
}

fn states<const N: usize>(theme: &Theme, label: &'static str, items: [El; N]) -> El {
    let name = text(label)
        .font(theme.ty.ui)
        .color(theme.c.text_muted)
        .w(72.0);
    row()
        .key(label)
        .gap(12.0)
        .center_y()
        .child(name)
        .children(items)
}

fn panel_headers(_: &Gallery, theme: &'static Theme, _: &mut Vec<El>) -> El {
    let action = || icon_button(&icons::PLUS, "New project").build(theme);
    let long = "A title too long for the panel it is in";
    col().w(240.0).gap(24.0).children([
        panel_header(theme, "Projects", []),
        panel_header(theme, "Projects", [action()]),
        panel_header(theme, long, [action()]),
    ])
}

fn menu(g: &Gallery, theme: &'static Theme, overlays: &mut Vec<El>) -> El {
    let close = |g: &mut Gallery| g.menu = None;
    context_menu("menu", g.menu, "open-menu")
        .item(
            MenuItem::new("Rename")
                .icon(&icons::PENCIL)
                .on_select(close),
        )
        .item(
            MenuItem::new("Unavailable")
                .icon(&icons::PIN)
                .aria_disabled(true),
        )
        .separator()
        .item(MenuItem::new("Delete").icon(&icons::TRASH).on_select(close))
        .on_close(close)
        .build_overlay(theme, overlays);
    let open = Button::new("Open menu")
        .variant(ButtonVariant::Outline)
        .on_press(|g: &mut Gallery| g.menu = Some(PointerPress { x: 24.0, y: 72.0 }));
    row().child(open.build(theme).key("open-menu"))
}

fn view(g: &Gallery, cx: &mut Cx<Gallery>) -> El {
    let dark = g.dark.unwrap_or(cx.system_dark());
    let theme = theme(dark);
    cx.help_look(tooltips(theme));
    let mut overlays = Vec::new();
    let scene = (g.scene)(g, theme, &mut overlays);
    let scene = col()
        .key("scene")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .px(24.0)
        .py(24.0)
        .child(scene);
    let list = g.listed.then(|| {
        let item = |label: &str| Button::new(label).variant(ButtonVariant::Ghost);
        let scenes = SCENES.iter().map(|&(name, open)| {
            let open = move |g: &mut Gallery| {
                open(g);
                g.listed = true;
            };
            item(name).on_press(open).build(theme).key(name)
        });
        let switch = item(if dark { "Light theme" } else { "Dark theme" })
            .on_press(move |g: &mut Gallery| g.dark = Some(!dark))
            .build(theme)
            .key("theme");
        col()
            .key("scenes")
            .h_full()
            .px(12.0)
            .pt(40.0)
            .pb(12.0)
            .gap(2.0)
            .fill(theme.c.bg_deep)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(switch)
            .children(scenes)
    });
    let frame = row()
        .w_full()
        .h_full()
        .fill(theme.c.bg_base)
        .children(list)
        .child(scene);
    root(frame, overlays)
}

fn main() {
    App::new(AppSpec {
        scenes: SCENES,
        fonts: FONTS,
        families: FAMILIES,
        ..AppSpec::new("Nesso components", (900.0, 640.0), Gallery::new, view)
    })
    .run();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_component_has_a_scene() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/src/components");
        for file in std::fs::read_dir(folder).expect("the components folder exists") {
            let path = file.expect("the file can be read").path();
            let name = path
                .file_stem()
                .expect("it has a name")
                .to_string_lossy()
                .replace('_', "-");
            let has_scene = SCENES.iter().any(|(scene, _)| scene.starts_with(&name));
            assert!(
                has_scene,
                "add a scene named {name:?} to SCENES in the gallery"
            );
        }
    }
}
