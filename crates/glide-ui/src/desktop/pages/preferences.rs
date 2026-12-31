use super::*;

type StartupField = fn(&mut glide_settings::Settings) -> &mut bool;

const STARTUP_TOGGLES: [(&str, &str, StartupField); 4] = [
    (
        "Start minimized to system tray",
        "Keep the window hidden when launched at Windows sign-in.",
        |settings| &mut settings.startup_minimized,
    ),
    (
        "Enable protection automatically",
        "At sign-in, enable filtering after the delay when the emergency shortcut and mouse hook are available.",
        |settings| &mut settings.startup_protection,
    ),
    (
        "Restore last active profile",
        "Apply the last selected profile at sign-in. Otherwise use Adaptive.",
        |settings| &mut settings.startup_restore_profile,
    ),
    (
        "Show startup notification",
        "Let the tray report whether protection started enabled.",
        |settings| &mut settings.startup_notification,
    ),
];
use glide_engine::Config;
use glide_settings::{Settings, Store, Theme};
use std::path::Path;

impl Dashboard {
    pub fn profiles(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        self.section(
            p,
            "Use a built-in sensitivity profile or save your current configuration under a name.",
        )
        .child(
            card(p)
                .p_3()
                .flex()
                .flex_col()
                .gap_2()
                .child(title("Built-in profiles", 15., p))
                .when(self.settings.config().device_id!=0,|node|{
                    let c=self.settings.config();
                    let mouse=self.engine.input_health().mice.into_iter().find(|m|m.identity==c.device_id);
                    let name=mouse.map_or_else(||"Calibrated device not seen yet".to_owned(),|m|format!("Calibrated for Mouse {}",m.number));
                    node.child(label(format!("{name}  ·  Peak motion {} Hz  ·  Desktop filter applies to all pointers",c.device_motion_hz),p.dim))
                })
                .child(self.profile_buttons(p, cx)),
        )
        .child(
            card(p)
                .p_3()
                .flex()
                .flex_col()
                .gap_2()
                .child(title("Saved profiles", 15., p))
                .when(self.profiles.is_empty(), |node| {
                    node.child(label("No named profiles.", p.dim))
                })
                .children(self.profiles.iter().map(|name| {
                    let name = name.clone();
                    button(
                        SharedString::from(format!("load-{name}")),
                        SharedString::from(format!("Apply {name}")),
                        false,
                        p,
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        match view.engine.store.load_profile(&name) {
                            Ok(config) => {
                                view.settings.apply_named_profile(config);
                                view.pick_profile(Profile::Custom, cx);
                                view.feedback = Some(format!("Applied {name}."));
                            }
                            Err(error) => view.feedback = Some(error.to_string()),
                        }
                        cx.notify();
                    }))
                })),
        )
        .child(
            div()
                .flex()
                .gap_2()
                .items_center()
                .child(edit_field(
                    "profile-name",
                    &self.profile_name,
                    "Profile name",
                    p,
                    cx.listener(|view, event: &KeyDownEvent, _, cx| {
                        edit_text(&mut view.profile_name, event, 48, cx);
                        cx.notify();
                    }),
                ))
                .child(
                    button("save-profile", "Save current profile", true, p).on_click(
                        cx.listener(|view, _, _, cx| view.save_profile(view.settings.config(), cx)),
                    ),
                ),
        )
        .into_any_element()
    }

    fn save_profile(&mut self, config: Config, cx: &mut Context<Self>) {
        let name = self.profile_name.clone();
        let store = self.engine.store.clone();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |view, cx| {
            let result = executor
                .spawn(async move {
                    store
                        .save_profile(&name, &config)
                        .and_then(|()| store.profiles())
                        .map(|profiles| (name, profiles))
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                match result {
                    Ok((name, profiles)) => {
                        view.profiles = profiles;
                        view.feedback = Some(format!("Saved {name}."));
                    }
                    Err(error) => view.feedback = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn settings_page(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        use glide_settings::StartupDelay;
        use glide_windows::{StartupRegistration, startup_registration};
        let registration = startup_registration();
        let present = registration.as_ref().is_ok_and(|state| state.present());
        let repair = matches!(
            registration,
            Ok(StartupRegistration::DifferentExecutable | StartupRegistration::Legacy)
        );
        let description = match &registration {
            Ok(StartupRegistration::Registered) => {
                "Windows has a sign-in entry for this executable."
            }
            Ok(StartupRegistration::Missing) => "Windows sign-in launch is off.",
            Ok(StartupRegistration::DisabledByWindows) => {
                "Windows Startup Apps has disabled this entry. Re-enable it there to allow sign-in launch."
            }
            Ok(StartupRegistration::DifferentExecutable) => {
                "The sign-in entry points to a different executable. Update it to use this copy."
            }
            Ok(StartupRegistration::Legacy) => {
                "Update the older Plexa Glide sign-in entry to use these background settings."
            }
            Err(_) => "Windows startup registration could not be read.",
        };
        self.section(
            p,
            "Change local preferences and manage configuration backups.",
        )
        .child(
            card(p)
                .p_3()
                .flex()
                .flex_col()
                .gap_2()
                .child(title("Appearance", 15., p))
                .child(
                    div().flex().gap_2().children(
                        [
                            (Theme::System, "System"),
                            (Theme::Dark, "Dark"),
                            (Theme::Light, "Light"),
                        ]
                        .map(|(theme, name)| {
                            button(name, name, self.settings.theme == theme, p).on_click(
                                cx.listener(move |view, _, _, cx| {
                                    view.settings.theme = theme;
                                    view.save(cx);
                                }),
                            )
                        }),
                    ),
                )
                .child(
                    button(
                        "settings-sidebar",
                        if self.settings.collapsed {
                            "Expand sidebar"
                        } else {
                            "Collapse sidebar"
                        },
                        false,
                        p,
                    )
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.settings.collapsed = !view.settings.collapsed;
                        view.save(cx);
                    })),
                ),
        )
        .child(
            card(p)
                .p_3()
                .flex()
                .flex_col()
                .gap_2()
                .child(title("Startup & Background", 15., p))
                .child(label(description, p.dim))
                .child(
                    button(
                        "startup-setting",
                        if present {
                            "Remove Windows sign-in entry"
                        } else {
                            "Launch Plexa Glide at Windows sign-in"
                        },
                        present,
                        p,
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        let enabled = !present;
                        match glide_windows::set_startup(enabled) {
                            Ok(()) => {
                                view.settings.startup = glide_windows::startup_enabled();
                                view.save(cx);
                            }
                            Err(error) => view.feedback = Some(error.to_string()),
                        }
                        cx.notify();
                    })),
                )
                .when(repair, |panel| {
                    panel.child(
                        button("repair-startup", "Use this executable at sign-in", false, p)
                            .on_click(cx.listener(|view, _, _, cx| {
                                match glide_windows::set_startup(true) {
                                    Ok(()) => {
                                        view.settings.startup = glide_windows::startup_enabled();
                                        view.save(cx);
                                    }
                                    Err(error) => view.feedback = Some(error.to_string()),
                                }
                                cx.notify();
                            })),
                    )
                })
                .children(STARTUP_TOGGLES.map(|(name, help, field)| {
                    let enabled = *field(&mut self.settings.clone());
                    div()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap_1()
                        .child(
                            button(
                                name,
                                format!("{name}  ·  {}", if enabled { "On" } else { "Off" }),
                                enabled,
                                p,
                            )
                            .on_click(cx.listener(
                                move |view, _, _, cx| {
                                    let value = field(&mut view.settings);
                                    *value = !*value;
                                    view.save(cx);
                                },
                            )),
                        )
                        .child(label(help, p.dim))
                }))
                .child(title("Startup delay", 13., p))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .children(StartupDelay::ALL.map(|delay| {
                            let name = if delay.seconds() == 0 {
                                "Immediately".to_owned()
                            } else {
                                format!("{} seconds", delay.seconds())
                            };
                            button(
                                SharedString::from(name.clone()),
                                name,
                                self.settings.startup_delay == delay,
                                p,
                            )
                            .on_click(cx.listener(
                                move |view, _, _, cx| {
                                    view.settings.startup_delay = delay;
                                    view.save(cx);
                                },
                            ))
                        })),
                ),
        )
        .child(
            card(p)
                .p_3()
                .flex()
                .flex_col()
                .gap_2()
                .child(title("Local data", 15., p))
                .child(label(
                    self.engine.store.directory().display().to_string(),
                    p.dim,
                ))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .flex_wrap()
                        .child(
                            button("import-settings", "Import settings…", false, p)
                                .on_click(cx.listener(|view, _, _, cx| view.import(cx))),
                        )
                        .child(
                            button("export-settings", "Export settings…", false, p).on_click(
                                cx.listener(|view, _, _, cx| {
                                    let settings = view.settings.clone();
                                    view.export_file(
                                        "plexa-glide-settings.json",
                                        cx,
                                        move |path| Store::export(path, &settings),
                                    );
                                }),
                            ),
                        )
                        .child(
                            button("reset-settings", "Reset settings", false, p).on_click(
                                cx.listener(|view, _, _, cx| {
                                    match glide_windows::set_startup(false) {
                                        Ok(()) => {
                                            view.settings = Settings::default();
                                            view.remembered_profile = None;
                                            view.save(cx);
                                            view.set_mode(Mode::Monitor, cx);
                                        }
                                        Err(error) => {
                                            view.feedback = Some(error.to_string());
                                            cx.notify();
                                        }
                                    }
                                }),
                            ),
                        ),
                )
                .child(label(
                    "Only aggregate counters and configuration are saved automatically.",
                    p.dim,
                )),
        )
        .into_any_element()
    }

    fn import(&mut self, cx: &mut Context<Self>) {
        let file = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import settings".into()),
        });
        let executor = cx.background_executor().clone();
        cx.spawn(async move |view, cx| match file.await {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    let result = executor.spawn(async move { Store::import(&path) }).await;
                    let _ = view.update(cx, |view, cx| {
                        match result {
                            Ok(mut settings) => {
                                settings.startup = view.settings.startup;
                                view.settings = settings;
                                view.remembered_profile = None;
                                view.save(cx);
                                view.set_mode(Mode::Monitor, cx);
                                view.feedback = Some("Settings imported.".into());
                            }
                            Err(error) => view.feedback = Some(error.to_string()),
                        }
                        cx.notify();
                    });
                }
            }
            Ok(Err(error)) => {
                let _ = view.update(cx, |view, cx| {
                    view.feedback = Some(error.to_string());
                    cx.notify();
                });
            }
            _ => {}
        })
        .detach();
    }

    pub(super) fn export_file(
        &self,
        filename: &str,
        cx: &mut Context<Self>,
        write: impl FnOnce(&Path) -> std::io::Result<()> + Send + 'static,
    ) {
        let directory = self.engine.store.directory();
        let file = cx.prompt_for_new_path(directory, Some(filename));
        let executor = cx.background_executor().clone();
        cx.spawn(async move |view, cx| {
            let result = match file.await {
                Ok(Ok(Some(path))) => executor
                    .spawn(
                        async move { write(&path).map(|_| format!("Exported {}", path.display())) },
                    )
                    .await
                    .map_err(|error| error.to_string()),
                Ok(Err(error)) => Err(error.to_string()),
                _ => return,
            };
            let _ = view.update(cx, |view, cx| {
                view.feedback =
                    Some(result.unwrap_or_else(|error| format!("Export failed: {error}")));
                cx.notify();
            });
        })
        .detach();
    }
}
