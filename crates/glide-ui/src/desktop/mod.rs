mod components;
mod graph;
mod pages;

use glide_charts::{Metric, Telemetry};
use glide_engine::{Mode, Profile};
use glide_settings::Settings;
use glide_windows::{BALANCED, EXIT, Engine, LIGHT, OPEN, OPEN_SETTINGS, STRONG};
use gpui::{prelude::*, *};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{sync::Arc, time::Duration};

use components::{Palette, button, indicator, label, mode_name, title};

pub fn run() -> std::io::Result<()> {
    let options = glide_windows::LaunchOptions::parse(std::env::args_os().skip(1));
    let Some((runtime, mut settings)) = glide_windows::start_with(options)? else {
        return Ok(());
    };
    settings.startup = glide_windows::startup_enabled();
    let engine = runtime.engine.clone();
    let updates = runtime.updates.clone();
    let startup = runtime.startup;
    let remembered_profile = runtime.remembered_profile;
    let show_on_open = !startup.minimized && startup.delay.is_zero();
    Application::new().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1100.0), px(720.0)), cx);
        let open = cx.open_window(
            WindowOptions {
                show: show_on_open,
                focus: show_on_open,
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(850.0), px(560.0))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Plexa Glide".into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                ..Default::default()
            },
            {
                let engine = engine.clone();
                move |window, cx| {
                    if let Ok(handle) = HasWindowHandle::window_handle(window)
                        && let RawWindowHandle::Win32(handle) = handle.as_raw()
                    {
                        engine.set_window(handle.hwnd.get());
                    }
                    let close_engine = engine.clone();
                    window.on_window_should_close(cx, move |_, cx| {
                        if close_engine.can_close_to_tray() {
                            close_engine.hide_window();
                            false
                        } else {
                            close_engine.safety.shutdown();
                            cx.quit();
                            true
                        }
                    });
                    cx.new(|_| Dashboard::new(engine, settings, remembered_profile))
                }
            },
        );
        let window = match open {
            Ok(window) => window,
            Err(error) => {
                glide_windows::show_error(&format!("Could not open the GPUI window: {error}"));
                cx.quit();
                return;
            }
        };
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        if show_on_open {
            cx.activate(true);
        }
        if startup.autostart || startup.minimized {
            let timer = cx.background_executor().clone();
            let startup_engine = engine.clone();
            cx.spawn(async move |_| {
                timer.timer(startup.delay).await;
                for _ in 0..20 {
                    if startup_engine.startup_ready() && startup_engine.can_close_to_tray() {
                        break;
                    }
                    timer.timer(Duration::from_millis(50)).await;
                }
                if (!startup.minimized && !startup.delay.is_zero())
                    || (startup.minimized && !startup_engine.can_close_to_tray())
                {
                    startup_engine.restore_window();
                }
                startup_engine.finish_launch(startup);
            })
            .detach();
        }
        cx.spawn(async move |cx| {
            while updates.recv().await.is_ok() {
                let commands = engine.commands();
                if commands & EXIT != 0 {
                    let _ = cx.update(|cx| cx.quit());
                    break;
                }
                if commands & (OPEN | OPEN_SETTINGS) != 0 {
                    engine.restore_window();
                }
                if commands == 0 && engine.window_minimized() {
                    continue;
                }
                if window
                    .update(cx, |view, _, cx| {
                        for (flag, profile) in [
                            (LIGHT, Profile::Light),
                            (BALANCED, Profile::Balanced),
                            (STRONG, Profile::Strong),
                        ] {
                            if commands & flag != 0 {
                                view.pick_profile(profile, cx);
                            }
                        }
                        if commands & OPEN_SETTINGS != 0 {
                            view.page = Page::Settings;
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    });
    drop(runtime);
    Ok(())
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Overview,
    Performance,
    Protection,
    Calibration,
    History,
    Profiles,
    Settings,
    About,
}

impl Page {
    const ALL: [Self; 8] = [
        Self::Overview,
        Self::Performance,
        Self::Protection,
        Self::Calibration,
        Self::History,
        Self::Profiles,
        Self::Settings,
        Self::About,
    ];
    fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Performance => "Performance",
            Self::Protection => "Protection",
            Self::Calibration => "Calibration",
            Self::History => "Event History",
            Self::Profiles => "Profiles",
            Self::Settings => "Settings",
            Self::About => "About",
        }
    }
    fn icon(self) -> &'static str {
        match self {
            Self::Overview => "▦",
            Self::Performance => "⌁",
            Self::Protection => "◇",
            Self::Calibration => "⊙",
            Self::History => "☷",
            Self::Profiles => "▱",
            Self::Settings => "⚙",
            Self::About => "ⓘ",
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Column {
    #[default]
    Time,
    Distance,
    Dx,
    Dy,
    Speed,
    Score,
    Reason,
    Decision,
}

#[derive(Default)]
struct EventView {
    query: String,
    decision: usize,
    reason: usize,
    column: Column,
    ascending: bool,
    frozen: Option<Vec<Telemetry>>,
    matching: Vec<Telemetry>,
    selected: Option<Telemetry>,
}

struct Dashboard {
    advanced_detection: bool,
    engine: Arc<Engine>,
    settings: Settings,
    remembered_profile: Option<Profile>,
    page: Page,
    metric: Metric,
    seconds: u64,
    frozen: Option<glide_windows::Snapshot>,
    history: EventView,
    profile_name: String,
    profiles: Vec<String>,
    feedback: Option<String>,
    calibration_generation: u64,
    calibration_mouse: u32,
    problem_surface: bool,
    sensitivity_preview: Option<f64>,
}

impl Dashboard {
    fn new(engine: Arc<Engine>, settings: Settings, remembered_profile: Option<Profile>) -> Self {
        let (profiles, feedback) = match engine.store.profiles() {
            Ok(profiles) => (profiles, None),
            Err(error) => (
                Vec::new(),
                Some(format!("Could not list profiles: {error}")),
            ),
        };
        Self {
            advanced_detection: false,
            engine,
            settings,
            remembered_profile,
            page: Page::Overview,
            metric: Metric::Speed,
            seconds: 30,
            frozen: None,
            history: EventView::default(),
            profile_name: String::new(),
            profiles,
            feedback,
            calibration_generation: 0,
            calibration_mouse: 0,
            problem_surface: false,
            sensitivity_preview: None,
        }
    }

    fn save(&self, cx: &mut Context<Self>) {
        let mut stored = self.settings.clone();
        if let Some(profile) = self.remembered_profile {
            stored.profile = profile;
        }
        self.engine
            .update_active_settings(stored, self.settings.config());
        cx.notify();
    }

    fn pick_profile(&mut self, profile: Profile, cx: &mut Context<Self>) {
        self.sensitivity_preview = None;
        self.remembered_profile = None;
        self.settings.profile = profile;
        self.save(cx);
    }

    fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if mode != Mode::Protect && self.engine.safety.mode() == Mode::Calibrate {
            self.calibration_generation = self.calibration_generation.wrapping_add(1);
            self.engine.calibration_cancel();
        }
        self.feedback = if self.engine.set_mode(mode) {
            None
        } else {
            Some("Protection requires a working mouse hook, a registered emergency shortcut, and no active calibration.".into())
        };
        cx.notify();
    }

    fn start_calibration(&mut self, cx: &mut Context<Self>) {
        if !self
            .engine
            .begin_calibration(self.calibration_mouse, self.problem_surface)
        {
            self.feedback = Some("Check the mouse hook and select an available mouse.".into());
            cx.notify();
            return;
        }
        self.feedback = None;
        self.calibration_generation = self.calibration_generation.wrapping_add(1);
        let generation = self.calibration_generation;
        let timer = cx.background_executor().clone();
        cx.spawn(async move |view, cx| {
            loop {
                timer.timer(Duration::from_millis(250)).await;
                let active = view.update(cx, |view, cx| {
                    if view.calibration_generation != generation {
                        return false;
                    }
                    if view.engine.safety.mode() != Mode::Calibrate {
                        view.engine.calibration_cancel();
                        cx.notify();
                        return false;
                    }
                    if view.engine.calibration_status().0 == Some(glide_engine::Stage::Complete) {
                        view.engine.set_mode(Mode::Monitor);
                        cx.notify();
                        return false;
                    }
                    if view.page == Page::Calibration && !view.engine.window_minimized() {
                        cx.notify();
                    }
                    true
                });
                if !matches!(active, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }
}

impl Render for Dashboard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.page != Page::Protection {
            self.sensitivity_preview = None;
        }
        let p = Palette::new(self.settings.theme, window.appearance());
        let mode = self.engine.safety.mode();
        let hook_ok = self.engine.safety.hook_ok();
        let pane = match self.page {
            Page::Overview => self.overview(p, cx),
            Page::Performance => self.performance(p, cx),
            Page::Protection => self.protection(p, cx),
            Page::Calibration => self.calibration(p, cx),
            Page::History => self.event_history(p, cx),
            Page::Profiles => self.profiles(p, cx),
            Page::Settings => self.settings_page(p, cx),
            Page::About => self.about(p),
        };
        let content = if self.page == Page::History {
            pane
        } else {
            div()
                .id("pane-scroll")
                .size_full()
                .overflow_y_scroll()
                .child(pane)
                .into_any_element()
        };
        div()
            .size_full()
            .bg(rgb(p.window))
            .text_color(rgb(p.text))
            .font_family("Segoe UI Variable")
            .on_key_down(|event, window, cx| {
                if event.keystroke.key == "tab" {
                    if event.keystroke.modifiers.shift {
                        window.focus_prev();
                    } else {
                        window.focus_next();
                    }
                    cx.stop_propagation();
                }
            })
            .text_size(px(13.))
            .flex()
            .flex_col()
            .child(self.title_bar(p))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_hidden()
                    .child(self.sidebar(p, cx))
                    .child(div().flex_1().min_w(px(0.)).h_full().child(content)),
            )
            .child(
                div()
                    .h(px(29.))
                    .flex_none()
                    .border_t_1()
                    .border_color(rgb(p.border))
                    .px_3()
                    .flex()
                    .items_center()
                    .justify_between()
                    .bg(rgb(p.sidebar))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(indicator(if hook_ok { p.success } else { p.danger }))
                            .child(label(
                                if hook_ok {
                                    "Mouse hook active"
                                } else {
                                    "Mouse hook unavailable"
                                },
                                p.text,
                            ))
                            .child(label("·", p.dim))
                            .child(label(mode_name(mode), p.dim)),
                    )
                    .child(label("Emergency disable   Ctrl + Alt + Shift + G", p.dim))
                    .child(label("0.1.0-beta", p.dim)),
            )
    }
}

impl Dashboard {
    fn title_bar(&self, p: Palette) -> impl IntoElement {
        let engine = self.engine.clone();
        div()
            .h(px(36.))
            .flex_none()
            .flex()
            .items_center()
            .bg(rgb(p.sidebar))
            .border_b_1()
            .border_color(rgb(p.border))
            .child(
                div()
                    .window_control_area(WindowControlArea::Drag)
                    .flex_1()
                    .h_full()
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .size(px(20.))
                            .rounded(px(5.))
                            .bg(rgb(p.primary))
                            .text_color(rgb(p.on_primary))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child("‹"),
                    )
                    .child(title("Plexa Glide", 13., p)),
            )
            .child(
                div()
                    .h_full()
                    .flex()
                    .items_center()
                    .child(
                        button("minimize-window", "−", false, p)
                            .window_control_area(WindowControlArea::Min)
                            .on_click(|_, window, _| window.minimize_window()),
                    )
                    .child(
                        button("maximize-window", "□", false, p)
                            .window_control_area(WindowControlArea::Max)
                            .on_click(|_, window, _| window.zoom_window()),
                    )
                    .child(
                        button("close-window", "×", false, p)
                            .window_control_area(WindowControlArea::Close)
                            .on_click(move |_, window, cx| {
                                if engine.can_close_to_tray() {
                                    engine.hide_window();
                                } else {
                                    window.remove_window();
                                    cx.quit();
                                }
                            }),
                    ),
            )
    }

    fn sidebar(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = self.settings.collapsed;
        let mode = self.engine.safety.mode();
        let mut sidebar = div()
            .w(px(if compact { 57. } else { 176. }))
            .flex_none()
            .h_full()
            .px_2()
            .py_3()
            .bg(rgb(p.sidebar))
            .border_r_1()
            .border_color(rgb(p.border))
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pb_2()
                    .pl_1()
                    .when(!compact, |row| row.child(label("Workspace", p.dim)))
                    .child(
                        button(
                            "collapse-sidebar",
                            if compact { "»" } else { "«" },
                            false,
                            p,
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.settings.collapsed = !view.settings.collapsed;
                            view.save(cx);
                        })),
                    ),
            );
        for page in Page::ALL {
            sidebar = sidebar.child(
                button(page.label(), page.icon(), self.page == page, p)
                    .w_full()
                    .justify_start()
                    .gap_3()
                    .px_2()
                    .h(px(34.))
                    .when(!compact, |row| row.child(page.label()))
                    .tooltip(move |_, cx| {
                        cx.new(|_| components::Tooltip(page.label().into(), p))
                            .into()
                    })
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.page = page;
                        view.feedback = None;
                        cx.notify();
                    })),
            );
        }
        sidebar.child(div().flex_1()).child(
            div()
                .px_2()
                .h(px(32.))
                .flex()
                .items_center()
                .gap_2()
                .child(indicator(p.mode(mode)))
                .when(!compact, |row| row.child(label(mode_name(mode), p.dim))),
        )
    }
}
