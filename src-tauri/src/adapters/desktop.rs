//! 桌面壳能力：系统托盘、关闭到托盘与系统通知。
//!
//! 托盘与窗口关闭拦截放在 Tauri 适配层；偏好由前端持久化并通过命令同步到
//! [`DesktopState`]，这样 Rust 侧处理关闭事件时不需要反过来查询 `WebView`。

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    App, AppHandle, Manager, Window, WindowEvent,
};
use tauri_plugin_notification::NotificationExt;

/// 前端同步过来的桌面偏好。
#[derive(Debug, Default)]
pub struct DesktopState {
    close_to_tray: AtomicBool,
    notify_transfers: AtomicBool,
}

impl DesktopState {
    pub fn set(&self, close_to_tray: bool, notify_transfers: bool) {
        self.close_to_tray.store(close_to_tray, Ordering::Relaxed);
        self.notify_transfers
            .store(notify_transfers, Ordering::Relaxed);
    }

    pub fn close_to_tray(&self) -> bool {
        self.close_to_tray.load(Ordering::Relaxed)
    }

    pub fn notify_transfers(&self) -> bool {
        self.notify_transfers.load(Ordering::Relaxed)
    }
}

fn show_main(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

/// 创建托盘图标与右键菜单。托盘常驻，关闭行为由 [`on_window_event`] 决定。
pub fn setup_tray(app: &App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "显示主窗口", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出 CoreTerm", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;

    let mut builder = TrayIconBuilder::with_id("coreterm-tray")
        .tooltip("CoreTerm")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show_main(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

/// 关闭主窗口时，如果开了「关闭到托盘」就拦截关闭并隐藏窗口。
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event {
        if window.label() == "main" && window.state::<DesktopState>().close_to_tray() {
            api.prevent_close();
            let _ = window.hide();
        }
    }
}

/// 发一条系统通知；前端已按开关过滤，这里失败只返回错误文本不打断主流程。
pub fn notify(app: &AppHandle, title: &str, body: &str) -> Result<(), String> {
    app.notification()
        .builder()
        .title(title)
        .body(body)
        .show()
        .map_err(|e| e.to_string())
}
