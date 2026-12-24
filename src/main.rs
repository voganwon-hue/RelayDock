#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use gpui::*;
use relaydock::config::ConfigStore;
use relaydock::platform::{
    InstanceCheck, extract_deeplink_from_args, register_url_scheme_if_needed, start_ipc_listener,
};
use std::sync::mpsc;

mod app;
mod ui;

use app::MainWindow;

actions!(relaydock, [Quit, CloseWindow, Hide, HideOthers, ShowAll]);

fn main() {
    let config = ConfigStore::default_store()
        .unwrap_or_else(|_| ConfigStore::with_dir(std::path::PathBuf::from(".relaydock")));

    let profiles = match config.load_profiles() {
        Ok(p) => p,
        Err(err) => {
            eprintln!("[RelayDock] 读取 profiles.json 失败: {err}");
            Default::default()
        }
    };
    let settings = match config.load_settings() {
        Ok(s) => s,
        Err(err) => {
            eprintln!("[RelayDock] 读取 settings.json 失败: {err}");
            Default::default()
        }
    };

    let initial_deeplink = extract_deeplink_from_args(std::env::args());

    let (ipc_tx, ipc_rx) = mpsc::channel::<String>();
    let open_url_tx = ipc_tx.clone();
    let guard = match start_ipc_listener(config.data_dir(), initial_deeplink.clone(), ipc_tx) {
        Ok(InstanceCheck::Primary(guard)) => Some(guard),
        Ok(InstanceCheck::ForwardedToExisting) => {
            // Another RelayDock instance is already running and received the deep link.
            return;
        }
        Err(err) => {
            eprintln!("[RelayDock] 启动单实例 IPC 监听失败: {err}");
            None
        }
    };
    let _ = register_url_scheme_if_needed();
    // start_ipc_listener already forwards initial_deeplink into ipc_rx when Primary.
    let fallback_initial_deeplink = if guard.is_some() {
        None
    } else {
        initial_deeplink
    };

    let app = gpui_platform::application();
    app.on_open_urls(move |urls| {
        for url in urls {
            let _ = open_url_tx.send(url);
        }
    });
    app.run(move |cx: &mut App| {
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.on_action(|_: &CloseWindow, cx| {
            if let Some(window) = cx.active_window() {
                let _ = window.update(cx, |_, window, _| window.remove_window());
            }
        });
        cx.on_action(|_: &Hide, cx| cx.hide());
        cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
        cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
        cx.on_window_closed(|cx, _window_id| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        #[cfg(target_os = "macos")]
        {
            cx.bind_keys([
                KeyBinding::new("cmd-q", Quit, None),
                KeyBinding::new("cmd-w", CloseWindow, None),
                KeyBinding::new("cmd-h", Hide, None),
                KeyBinding::new("cmd-alt-h", HideOthers, None),
            ]);
            cx.set_menus(vec![
                Menu::new("RelayDock").items(vec![
                    MenuItem::action("Hide RelayDock", Hide),
                    MenuItem::action("Hide Others", HideOthers),
                    MenuItem::action("Show All", ShowAll),
                    MenuItem::separator(),
                    MenuItem::action("Quit RelayDock", Quit),
                ]),
                Menu::new("Window").items(vec![MenuItem::action("Close Window", CloseWindow)]),
            ]);
        }

        ui::text_input::bind_keys(cx);
        let bounds = Bounds::centered(None, size(px(1100.0), px(760.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("RelayDock".into()),
                    appears_transparent: cfg!(target_os = "macos"),
                    traffic_light_position: if cfg!(target_os = "macos") {
                        Some(point(px(18.0), px(18.0)))
                    } else {
                        None
                    },
                }),
                window_min_size: Some(size(px(820.0), px(540.0))),
                ..Default::default()
            },
            {
                let config = config.clone();
                move |_window, cx| {
                    cx.new(move |cx| {
                        MainWindow::new(
                            cx,
                            config,
                            profiles,
                            settings,
                            guard,
                            Some(ipc_rx),
                            fallback_initial_deeplink,
                        )
                    })
                }
            },
        )
        .detach();
        cx.activate(true);
    });
}
