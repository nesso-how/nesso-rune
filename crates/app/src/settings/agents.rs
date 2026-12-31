//! The page of the agents: the command they run in the terminal, and what each can do.

use crate::{
    agents::{Event, Link, Phase, Shown, change_link, on_event, show},
    backups::in_home,
    messages::{About, explain},
    window::Nesso,
};
use nesso_host::{
    Error,
    cli::{Access, NAMELESS},
};
use nesso_ui::components::button::{Button, ButtonVariant};
use nesso_ui::components::icon_button::icon_button;
use nesso_ui::components::select::select;
use nesso_ui::components::settings::{heading, rows, setting, setting_with};
use nesso_ui::{Theme, icons, t};
use rune::{El, Tx, col, el, row, text};
use std::collections::BTreeMap;

pub fn page(nesso: &Nesso, theme: &'static Theme, lists: &mut Vec<El>) -> El {
    let line = |line: &str| text(line.to_owned()).font(theme.ty.ui).wrap();
    let shown = nesso.agents.shown.as_ref();
    let link = shown.and_then(|shown| link(nesso, theme, shown));
    let agents = shown.map(|shown| match with_refused(nesso, shown) {
        Err(error) => line(&explain(&error, About::Document)).color(theme.c.text_base),
        Ok(agents) if agents.is_empty() => line(t!("agents.none")).color(theme.c.text_muted),
        Ok(agents) => {
            let agents = agents.iter();
            rows(
                theme,
                agents.map(|(name, access)| agent(nesso, theme, name, *access, lists)),
            )
        }
    });
    let title = heading(theme, t!("settings.agents"));
    let what = line(t!("agents.what")).color(theme.c.text_base);
    let subtitle = text(t!("agents.permissions")).font(theme.ty.ui);
    let subtitle = subtitle.color(theme.c.text_muted).role("heading");
    let agents = col().gap(4.0).child(subtitle).children(agents);
    let agents = agents.key("permissions");
    let link = link.map(|link| rows(theme, [link]).key("command"));
    col().children([title, what]).children(link).child(agents)
}

/// Those refused have no permission on disk either.
fn with_refused(nesso: &Nesso, shown: &Shown) -> Result<BTreeMap<String, Option<Access>>, Error> {
    let mut agents = shown.agents.clone()?;
    for (name, phase) in &nesso.agents.requests {
        if matches!(phase, Phase::Refused) {
            agents.entry(name.clone()).or_default();
        }
    }
    Ok(agents)
}

fn link(nesso: &Nesso, theme: &'static Theme, shown: &Shown) -> Option<El> {
    let name = t!("agents.command");
    let (folder, link) = shown.link.as_ref()?;
    let (folder, path) = (in_home(folder), in_home(&folder.join("nesso")));
    let (more, install) = match link {
        Ok(Link::Missing) => (t!("agents.command-missing").into(), Some(true)),
        Ok(Link::Here(_)) => (t!("agents.command-here", folder = folder), Some(false)),
        Ok(Link::Elsewhere(to)) => {
            let to = in_home(to);
            (t!("agents.command-elsewhere", to = to), Some(true))
        }
        Ok(Link::Foreign(None)) => (t!("agents.command-taken", path = path), None),
        Ok(Link::Foreign(Some(to))) => {
            let to = in_home(to);
            (t!("agents.command-foreign", path = path, to = to), None)
        }
        Ok(Link::Unmoved) => {
            return Some(setting_with(
                theme,
                name,
                t!("agents.command-unmoved"),
                el(),
            ));
        }
        Err(error) => (explain(error, About::Document), None),
    };
    let (label, variant) = match install {
        Some(true) => (t!("agents.install"), ButtonVariant::Submit),
        Some(false) => (t!("agents.remove"), ButtonVariant::Outline),
        None => (t!("retry"), ButtonVariant::Outline),
    };
    let press = move |nesso: &mut Nesso| match install {
        Some(install) => change_link(nesso, install),
        None => show(nesso),
    };
    let button = Button::new(label).variant(variant).on_press(press);
    let button = button.aria_disabled(nesso.agents.linking).build(theme);
    let button = button.label(format!("{name}: {label}"));
    Some(setting_with(theme, name, &more, button))
}

fn agent(
    nesso: &Nesso,
    theme: &'static Theme,
    name: &str,
    access: Option<Access>,
    lists: &mut Vec<El>,
) -> El {
    let choose = {
        let name = name.to_owned();
        move |nesso: &mut Nesso, access, tx: &mut Tx| {
            on_event(nesso, &name, Event::Choose(access), tx);
        }
    };
    let options = [
        ("read", t!("agent.read").to_owned()),
        ("edit", t!("agent.edit").to_owned()),
    ];
    let chosen = match access {
        Some(Access::Read) => "read",
        Some(Access::Edit) => "edit",
        None => "",
    };
    let menus = &nesso.agents.menus;
    let of = name.to_owned();
    let permission = select(
        &format!("permission-{name}"),
        &t!("agents.permission", agent = name),
        &options,
        chosen,
        &menus.get(name).copied().unwrap_or_default(),
        move |nesso: &mut Nesso| nesso.agents.menus.entry(of.clone()).or_default(),
    );
    let permission = permission.placeholder(t!("agents.choose")).on_choose({
        let choose = choose.clone();
        move |nesso, id, tx| {
            let access = match id {
                "edit" => Access::Edit,
                _ => Access::Read,
            };
            choose(nesso, Some(access), tx);
        }
    });
    let forget = icon_button(&icons::X, t!("agents.forget"))
        .on_press(move |nesso: &mut Nesso, tx: &mut Tx| choose(nesso, None, tx));
    // Without it, once this row goes the keyboard would be on the button of the next one.
    let forget = forget.build(theme).key(format!("forget-{name}"));
    let control = row().gap(6.0).center_y().children([
        permission.build(theme, lists),
        forget.label(t!("agents.forget-one", agent = name)),
    ]);
    match access {
        None => {
            let refused = |(it, phase): &(String, _)| it == name && matches!(phase, Phase::Refused);
            let why = match nesso.agents.requests.iter().any(refused) {
                true => t!("agents.refused"),
                false => t!("agents.unreadable"),
            };
            setting_with(theme, name, why, control)
        }
        Some(_) if name == NAMELESS => setting_with(theme, name, t!("agents.nameless"), control),
        Some(_) => setting(theme, name, control),
    }
}
