//! Settings → General → Appearance → Language: the menu of the interface's languages.

use gpui_kit::component::UiText as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::setting::{RenderOptions, SettingField};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use i18n::{Language, tr};

use crate::app::settings::AppSettings;

/// The Language picker: each language as it calls itself, with its English name beside it.
pub(super) fn field() -> SettingField<SharedString> {
    SettingField::render(|options: &RenderOptions, _: &mut Window, cx: &mut App| {
        let chosen = cx.global::<AppSettings>().language();
        Button::new("language-picker")
            .icon(IconName::Globe)
            .label(chosen.map_or_else(|| tr!("Follow system"), Language::own_name))
            .dropdown_caret(true)
            .outline()
            .with_size(options.size())
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                let menu = menu
                    .min_w(px(290.))
                    .inset_separators()
                    .item(item(None, chosen))
                    .separator();
                Language::ALL.into_iter().fold(menu, |menu, language| {
                    menu.item(item(Some(language), chosen))
                })
            })
    })
}

fn item(language: Option<Language>, chosen: Option<Language>) -> PopupMenuItem {
    let name = language.map_or_else(|| tr!("Follow system"), Language::own_name);
    let english = language
        .filter(|language| *language != Language::English)
        .map(Language::english_name);
    PopupMenuItem::element(move |_, cx| {
        h_flex()
            .id(name)
            .role(Role::Label)
            .aria_label(match english {
                Some(english) => format!("{name}, {english}"),
                None => name.to_owned(),
            })
            .flex_1()
            // Out to the edges of the menu's own row, so the current one's color fills it.
            .mx(rems(-0.5))
            .px(px(10.))
            .h(px(32.))
            .rounded(px(6.))
            .when(language == chosen, |this| {
                this.bg(cx.theme().secondary_hover)
            })
            .gap_2()
            .child(div().flex_1().child(name))
            .children(english.map(|english| {
                div()
                    .text_detail()
                    .text_color(cx.theme().muted_foreground)
                    .child(english)
            }))
            .child(div().w_4().children((language == chosen).then(|| {
                Icon::new(IconName::Check)
                    .small()
                    .text_color(widgets::theme::palette(cx).accent)
            })))
    })
    .on_click(move |_, _, cx| {
        AppSettings::update(cx, |s| {
            language
                .map_or_default(Language::id)
                .clone_into(&mut s.language);
        });
    })
}
