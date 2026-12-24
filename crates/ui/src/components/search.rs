use rune::{El, Icon, Span, TextStyle, Tx, col, el, icon, rich, row, text};
use rune_kit::headless::Dialog;
use rune_kit::{ComboboxEvent, PopupItem, TextInput};

pub use rune_kit::ComboboxState;
pub use rune_kit::search::Fold;

use super::text_field::characters_left;
use crate::{Theme, icons, options};

pub struct Search<'a> {
    pub key: &'a str,
    /// The dialog's name, also shown in the empty field.
    pub label: &'a str,
    /// Shown when `groups` has no results.
    pub empty: &'a str,
    pub groups: Vec<ResultGroup>,
    /// The most characters that can be typed, for one that also creates what it is given.
    pub limit: usize,
    /// The key of what gets the keyboard back when it closes.
    pub focus_return: &'a str,
}

pub struct ResultGroup {
    pub title: String,
    pub results: Vec<SearchResult>,
}

pub struct SearchResult {
    /// Differs from every other result's, in any group.
    pub id: String,
    pub icon: &'static Icon,
    pub name: String,
    pub detail: String,
}

/// A dialog with a field and the results for what is typed in it, which the caller finds, with
/// [`Fold`] so that the same letters are highlighted. `state` says whether it is open, and what is
/// typed; [`open`] opens it.
pub fn search<S: 'static>(
    theme: &Theme,
    state: &ComboboxState,
    access: fn(&mut S) -> &mut ComboboxState,
    search: Search,
    on_choose: impl Fn(&mut S, &str, &mut Tx) + 'static,
    overlays: &mut Vec<El>,
) {
    if !state.is_open() {
        return;
    }
    let c = &theme.c;
    let query = state.search().text.trim();
    let mut rows = Vec::new();
    for ResultGroup { title, results } in search.groups {
        if !results.is_empty() {
            rows.push(PopupItem::section_header(&title, &title));
        }
        rows.extend(results.into_iter().map(|result| {
            let bold = Fold::default()
                .find(&result.name, query)
                .into_iter()
                .map(|range| Span::new(range.start, range.end).bold())
                .collect();
            let name = rich(result.name.clone(), bold)
                .font(theme.ty.ui)
                .color(c.text_base)
                .truncate();
            let detail = text(result.detail)
                .font(theme.ty.small_medium)
                .color(c.text_muted)
                .truncate()
                .max_w(180.0);
            PopupItem::new(result.id, result.name)
                .label_with(name)
                .leading(icon(result.icon, 16.0).color(c.icon_muted))
                .trailing(detail)
        }));
    }
    let escape = text("esc").font(theme.ty.small_medium).color(c.text_muted);
    let left = characters_left(theme, &state.search().text, search.limit);
    let input = TextInput::new(state.search())
        .max_len(search.limit)
        .label(search.label)
        .placeholder(search.label)
        .text_style(TextStyle::new(15.0, 400.0).lh(22.0))
        .plain()
        .width(None)
        .height(48.0)
        .leading_icon(&icons::SEARCH)
        .trailing(escape)
        .on_change(move |s: &mut S, _: &mut Tx| {
            access(s).step(ComboboxEvent::Edited);
        });
    let (input, list) = options::connect(search.key, state, access, rows, true, input, on_choose);
    let list = list
        .label(search.label)
        .empty_message(search.empty)
        .max_height(360.0)
        .build_list(theme);
    let field = row()
        .w_full()
        .px(8.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border_base)
        .child(input.build(theme));
    let panel = col()
        .w_full()
        .max_w(520.0)
        .shrink()
        .min_h(0.0)
        .radius(16.0)
        .fill(c.layer_01)
        .child(field)
        .children(left.map(|left| left.px(18.0).pt(8.0)))
        .child(col().w_full().shrink().min_h(0.0).padding(6.0).child(list));
    // Rune Kit's dialog stays centered, so the field would move as the results change.
    Dialog::new(search.key)
        .open(true)
        .label(search.label)
        .focus_return(search.focus_return)
        .scrim(el().fill(c.scrim))
        .layer_box(col().padding(16.0).pt(72.0).items_center())
        .content(theme.elevate(panel, &theme.elevation.overlay))
        .on_close(move |s: &mut S| access(s).close())
        .build(overlays);
}

/// Opens an empty search.
pub fn open(state: &mut ComboboxState) {
    if !state.is_open() {
        state.step(ComboboxEvent::Toggle { current: None });
    }
}
