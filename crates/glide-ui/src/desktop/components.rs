use glide_engine::Mode;
use glide_settings::Theme;
use gpui::{prelude::*, *};

#[derive(Clone, Copy)]
pub struct Palette {
    pub window: u32,
    pub sidebar: u32,
    pub surface: u32,
    pub hover: u32,
    pub border: u32,
    pub primary: u32,
    pub on_primary: u32,
    pub text: u32,
    pub dim: u32,
    pub success: u32,
    pub warning: u32,
    pub danger: u32,
    pub teal: u32,
}

impl Palette {
    pub fn new(theme: Theme, appearance: WindowAppearance) -> Self {
        let light = theme == Theme::Light
            || (theme == Theme::System
                && matches!(
                    appearance,
                    WindowAppearance::Light | WindowAppearance::VibrantLight
                ));
        if light {
            Self {
                window: 0xf7f8fa,
                sidebar: 0xf0f1f5,
                surface: 0xffffff,
                hover: 0xe9e7fb,
                border: 0xe2e4ea,
                primary: 0x6954e8,
                on_primary: 0xffffff,
                text: 0x191b23,
                dim: 0x596272,
                success: 0x087448,
                warning: 0x8f5a10,
                danger: 0xb62943,
                teal: 0x127e82,
            }
        } else {
            Self {
                window: 0x101116,
                sidebar: 0x14151b,
                surface: 0x191b22,
                hover: 0x22252e,
                border: 0x2b2e38,
                primary: 0x8b7cff,
                on_primary: 0x101116,
                text: 0xf1f2f5,
                dim: 0xa1a6b4,
                success: 0x45d19a,
                warning: 0xeab85a,
                danger: 0xf16b79,
                teal: 0x49c7c2,
            }
        }
    }

    pub fn mode(self, mode: Mode) -> u32 {
        match mode {
            Mode::Off => self.dim,
            Mode::Monitor => self.primary,
            Mode::Protect => self.success,
            Mode::Calibrate => self.warning,
        }
    }
}

pub fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Off => "Disabled",
        Mode::Monitor => "Monitor Only",
        Mode::Protect => "Protection enabled",
        Mode::Calibrate => "Calibrating",
    }
}

pub fn label(value: impl Into<SharedString>, color: u32) -> Div {
    div()
        .text_color(rgb(color))
        .text_size(px(12.))
        .child(value.into())
}

pub fn title(value: impl Into<SharedString>, size: f32, p: Palette) -> Div {
    div()
        .text_color(rgb(p.text))
        .text_size(px(size))
        .font_weight(FontWeight::SEMIBOLD)
        .child(value.into())
}

pub fn indicator(color: u32) -> Div {
    div().size(px(7.)).flex_none().rounded_full().bg(rgb(color))
}

pub fn card(p: Palette) -> Div {
    div()
        .bg(rgb(p.surface))
        .border_1()
        .border_color(rgb(p.border))
        .rounded(px(8.))
}

pub fn button(
    id: impl Into<ElementId>,
    value: impl Into<SharedString>,
    selected: bool,
    p: Palette,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(28.))
        .px_2()
        .rounded(px(5.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .focusable()
        .tab_index(0)
        .text_size(px(12.))
        .border_1()
        .border_color(rgb(if selected { p.primary } else { p.border }))
        .bg(rgb(if selected { p.hover } else { p.surface }))
        .text_color(rgb(if selected { p.primary } else { p.text }))
        .hover(move |style| style.bg(rgb(p.hover)).border_color(rgb(p.dim)))
        .focus(move |style| style.border_color(rgb(p.primary)))
        .child(value.into())
}

pub struct Tooltip(pub SharedString, pub Palette);

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        card(self.1)
            .px_2()
            .py_1()
            .child(label(self.0.clone(), self.1.text))
    }
}
