use super::install::Layout;
use gpui::{prelude::*, *};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use windows::{
    Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW},
    core::HSTRING,
};

fn error(message: String) {
    // Both strings live through the synchronous dialog.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(message),
            &HSTRING::from("Plexa Glide Setup"),
            MB_ICONERROR,
        );
    }
}
pub fn run() {
    let layout = match Layout::user() {
        Ok(l) => l,
        Err(e) => return error(e.to_string()),
    };
    let remove = std::env::args_os().skip(1).any(|s| s == "--uninstall");
    if remove
        && let Some(parent) = layout.root.parent()
        && parent.is_dir()
        && let Err(e) = std::env::set_current_dir(parent)
    {
        return error(e.to_string());
    }
    let desktop = layout.has_desktop();
    let installed = layout.installed();
    Application::new().run(move |cx| {
        let bounds = Bounds::centered(None, size(px(660.), px(488.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            is_resizable: false,
            titlebar: Some(TitlebarOptions {
                title: Some("Plexa Glide Setup".into()),
                appears_transparent: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        if let Err(e) = cx.open_window(options, move |win, cx| {
            let busy = Arc::new(AtomicBool::new(false));
            let guard = busy.clone();
            win.on_window_should_close(cx, move |_, _| !guard.load(Ordering::Acquire));
            cx.new(|_| Wizard {
                layout,
                desktop,
                remove,
                installed,
                busy,
                done: false,
                message: None,
            })
        }) {
            error(e.to_string());
            cx.quit();
            return;
        }
        cx.on_window_closed(|cx| cx.quit()).detach();
        cx.activate(true);
    });
}
struct Wizard {
    layout: Layout,
    desktop: bool,
    remove: bool,
    installed: bool,
    busy: Arc<AtomicBool>,
    done: bool,
    message: Option<String>,
}
fn text(value: impl Into<SharedString>, size: f32, color: u32) -> Div {
    div()
        .text_size(px(size))
        .text_color(rgb(color))
        .child(value.into())
}
fn button(id: &'static str, caption: &'static str, bg: u32) -> Stateful<Div> {
    div()
        .id(id)
        .focusable()
        .tab_index(0)
        .cursor_pointer()
        .flex()
        .justify_center()
        .items_center()
        .h(px(38.))
        .px(px(23.))
        .rounded(px(8.))
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(bg))
        .hover(|s| s.border_color(rgb(0xb7adff)))
        .focus(|s| s.border_color(rgb(0xffffff)))
        .child(text(caption, 14., 0xffffff).font_weight(FontWeight::SEMIBOLD))
}

// A family of offset curves converges into one steady trajectory.
fn artwork() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |b, _, win, _| {
            for i in 0..34 {
                let u = i as f32 / 33.;
                let mut line = PathBuilder::stroke(px(1.05));
                for j in 0..=160 {
                    let t = j as f32 / 160.;
                    let spread = (t * 3.8).min(1.);
                    let y = 87.
                        + (u - 0.5) * 35. * spread
                        + (t * 7.5 + u * 2.9).sin() * (15. + 42. * t) * spread;
                    let pt = point(b.left() + b.size.width * t, b.top() + px(y));
                    if j == 0 {
                        line.move_to(pt)
                    } else {
                        line.line_to(pt)
                    }
                }
                if let Ok(path) = line.build() {
                    let c = if i < 17 {
                        0x493292 + i * 0x050605
                    } else {
                        0x9d96ff - (i - 17) * 0x060002 + (i - 17) * 0x0300
                    };
                    win.paint_path(path, rgb(c));
                }
            }
        },
    )
    .size_full()
}
fn mark() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |b, _, win, _| {
            let mut line = PathBuilder::stroke(px(3.));
            for (i, (x, y)) in [(2., 17.), (10., 7.), (18., 17.), (26., 7.)]
                .into_iter()
                .enumerate()
            {
                let p = point(b.left() + px(x), b.top() + px(y));
                if i == 0 {
                    line.move_to(p)
                } else {
                    line.line_to(p)
                }
            }
            if let Ok(path) = line.build() {
                win.paint_path(path, rgb(0xb1a2ff));
            }
        },
    )
    .w(px(28.))
    .h(px(24.))
}
impl Wizard {
    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.busy.load(Ordering::Acquire) {
            return;
        }
        if self.done {
            if !self.remove
                && let Err(e) = std::process::Command::new(self.layout.exe())
                    .current_dir(&self.layout.root)
                    .spawn()
            {
                self.message = Some(format!("Could not launch Plexa Glide. {e}"));
                cx.notify();
                return;
            }
            cx.quit();
            return;
        }
        self.message = None;
        self.busy.store(true, Ordering::Release);
        let (layout, remove, desktop) = (self.layout.clone(), self.remove, self.desktop);
        let task = cx.background_executor().spawn(async move {
            std::thread::spawn(move || layout.apply(remove, desktop))
                .join()
                .unwrap_or_else(|_| Err("Setup stopped unexpectedly.".into()))
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |v, cx| {
                v.busy.store(false, Ordering::Release);
                match result {
                    Ok(()) => v.done = true,
                    Err(e) => v.message = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
impl Render for Wizard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.busy.load(Ordering::Acquire);
        let (title, sub, action) = match (self.remove, self.done, self.installed) {
            (true, true, _) => (
                "Plexa Glide removed",
                "Your profiles are still available for future installations.",
                "Finish",
            ),
            (false, true, _) => (
                "You're ready to go",
                "Open Plexa Glide now or find it in your Start menu.",
                "Open Plexa Glide",
            ),
            (true, false, _) => (
                "Uninstall Plexa Glide?",
                "Setup will remove the app and its shortcuts for this account.",
                "Uninstall",
            ),
            (false, false, true) => (
                "Reinstall Plexa Glide",
                "Replace the app and refresh its shortcuts for this account.",
                "Reinstall",
            ),
            _ => (
                "Install Plexa Glide",
                "Setup will add Plexa Glide to your Start menu for this account.",
                "Install",
            ),
        };
        let accent = if self.remove && !self.done {
            0xbf455d
        } else {
            0x7054df
        };
        let path = std::env::var_os("LOCALAPPDATA")
            .and_then(|base| self.layout.root.strip_prefix(base).ok())
            .map(|tail| format!(r"%LOCALAPPDATA%\{}", tail.display()))
            .unwrap_or_else(|| self.layout.root.display().to_string());
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x101116))
            .text_color(rgb(0xfafaff))
            .child(
                div()
                    .relative()
                    .h(px(164.))
                    .flex_none()
                    .overflow_hidden()
                    .bg(rgb(0x19172c))
                    .child(
                        div()
                            .absolute()
                            .right_0()
                            .top_0()
                            .w(px(334.))
                            .h_full()
                            .child(artwork()),
                    )
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .w_full()
                            .h(px(42.))
                            .flex()
                            .child(
                                div()
                                    .flex_1()
                                    .h_full()
                                    .window_control_area(WindowControlArea::Drag),
                            )
                            .when(!busy, |d| {
                                d.child(
                                    div()
                                        .id("close")
                                        .w(px(42.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(rgb(0xba4056)))
                                        .child("×")
                                        .on_click(|_, _, cx| cx.quit()),
                                )
                            }),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(45.))
                            .left(px(34.))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div().flex().items_center().gap_2().child(mark()).child(
                                    text("PLEXA", 12., 0xbab0ff).font_weight(FontWeight::BOLD),
                                ),
                            )
                            .child(
                                text("Plexa Glide", 36., 0xffffff)
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(text("Real-time cursor protection", 14., 0xbdb9d6)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .px(px(34.))
                    .pt(px(21.))
                    .gap(px(7.))
                    .child(text(title, 22., 0xf5f4fc).font_weight(FontWeight::SEMIBOLD))
                    .child(text(sub, 14., 0xbac0d0))
                    .when(!self.done, |d| {
                        d.child(
                            div()
                                .mt_2()
                                .px_3()
                                .py_2()
                                .rounded(px(8.))
                                .bg(rgb(0x191b23))
                                .border_1()
                                .border_color(rgb(0x303240))
                                .child(text("Installation folder", 12., 0xa7abbe))
                                .child(text(path, 14., 0xe9ebff).truncate()),
                        )
                    })
                    .when(!self.done && !self.remove && !busy, |d| {
                        d.child(
                            div()
                                .id("desktop")
                                .focusable()
                                .tab_index(0)
                                .flex()
                                .items_center()
                                .mt_1()
                                .gap_2()
                                .cursor_pointer()
                                .child(
                                    div()
                                        .size(px(17.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(px(4.))
                                        .border_1()
                                        .border_color(rgb(0x9985fa))
                                        .bg(rgb(if self.desktop { accent } else { 0x181923 }))
                                        .when(self.desktop, |d| d.child("✓")),
                                )
                                .child(text("Create a desktop shortcut", 14., 0xe2e1ed))
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.desktop = !v.desktop;
                                    cx.notify();
                                })),
                        )
                    })
                    .when(self.remove && !self.done && !busy, |d| {
                        d.child(text(
                            "Your settings and saved profiles will be kept.",
                            14.,
                            0xc3b7ff,
                        ))
                    })
                    .when(self.done, |d| {
                        d.child(div().mt_4().child(text(
                            if self.remove {
                                "✓   Uninstallation complete"
                            } else {
                                "✓   Installation complete"
                            },
                            16.,
                            0x65e1b4,
                        )))
                    })
                    .when(busy, |d| {
                        d.child(text(
                            if self.remove {
                                "Removing files…"
                            } else {
                                "Installing files and shortcuts…"
                            },
                            14.,
                            0xb3a7ff,
                        ))
                    })
                    .when_some(self.message.clone(), |d, m| d.child(text(m, 13., 0xff9aab))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .h(px(76.))
                    .flex_none()
                    .px(px(34.))
                    .border_t_1()
                    .border_color(rgb(0x292a34))
                    .child(
                        text(
                            concat!("v", env!("CARGO_PKG_VERSION"), "    ·    Windows x64"),
                            13.,
                            0x969aad,
                        )
                        .flex_1(),
                    )
                    .when(!busy && !(self.done && self.remove), |d| {
                        d.child(
                            button(
                                "cancel",
                                if self.done { "Close" } else { "Cancel" },
                                0x252731,
                            )
                            .on_click(|_, _, cx| cx.quit()),
                        )
                    })
                    .when(!busy, |d| {
                        d.child(
                            button("submit", action, accent)
                                .on_click(cx.listener(|v, _, _, cx| v.submit(cx))),
                        )
                    }),
            )
    }
}
