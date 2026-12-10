#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod engine;
mod workbench;

use gpui_kit::{assets::Assets, component::*, *};
use workbench::Workbench;

actions!(reqman, [Quit, SendRequest, CancelRequest]);

fn main() {
    gpui_kit::application().with_assets(Assets).run(|cx| {
        gpui_kit::init(cx);
        Theme::change(ThemeMode::Light, None, cx);
        cx.on_action(|_: &Quit, cx| cx.quit());
        let modifier = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        cx.bind_keys([
            KeyBinding::new(&format!("{modifier}-q"), Quit, None),
            KeyBinding::new(&format!("{modifier}-enter"), SendRequest, Some("Reqman")),
            KeyBinding::new(
                &format!("{modifier}-enter"),
                SendRequest,
                Some("Reqman > Input"),
            ),
            KeyBinding::new("escape", CancelRequest, Some("Reqman")),
        ]);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::centered(size(px(1200.), px(800.)), cx)),
                window_min_size: Some(size(px(980.), px(680.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Reqman".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| Workbench::new(window, cx)),
        )
        .expect("Reqman window");
        cx.activate(true);
    });
}
