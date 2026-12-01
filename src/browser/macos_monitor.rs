#[cfg(target_os = "macos")]
use std::ptr::NonNull;
#[cfg(target_os = "macos")]
use std::sync::Arc;
#[cfg(target_os = "macos")]
use std::sync::atomic::Ordering;

#[cfg(target_os = "macos")]
use crate::key_map::{AppShortcut, FocusDir};
use crate::platform::{AppProxy, ModifiersState};
use crate::terminal_pane::AppEvent;

#[cfg(target_os = "macos")]
fn is_native_terminal_view(win: &objc2_app_kit::NSWindow, obj: &objc2::runtime::NSObject) -> bool {
    let name = obj.class().name().to_string_lossy();
    name.contains("TentMetalView")
        || name.contains("TentRootView")
        || crate::platform::is_url_field_or_editor(win, obj)
}

#[cfg(target_os = "macos")]
fn is_native_text_field_focused(win: &objc2_app_kit::NSWindow) -> bool {
    win.firstResponder()
        .is_some_and(|fr| crate::platform::is_url_field_or_editor(win, &fr))
}

/// WKWebView にフォーカスがある間も TenT のグローバルショートカット
/// （Cmd+1..0, Cmd+B, Cmd+Shift+B, Cmd+L, Cmd+R, Cmd+D, Cmd+W 等）を受け取り、
/// 分割内のブラウザクリックでもペインフォーカスを同期するための macOS AppKit モニタ
#[cfg(target_os = "macos")]
pub fn install_macos_shortcut_monitor(proxy: AppProxy) {
    use block2::RcBlock;
    use objc2::MainThreadMarker;
    use objc2::runtime::NSObject;
    use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags, NSEventType};
    use std::sync::atomic::AtomicUsize;

    let last_hovered_view = Arc::new(AtomicUsize::new(0));
    let last_hovered_clone = Arc::clone(&last_hovered_view);

    let block = RcBlock::new(move |event_ptr: NonNull<NSEvent>| -> *mut NSEvent {
        // モーダルダイアログ（NSAlert 等）表示中はクリックやショートカットを横取りせず AppKit へそのまま渡す
        if let Some(mtm) = MainThreadMarker::new()
            && objc2_app_kit::NSApplication::sharedApplication(mtm)
                .modalWindow()
                .is_some()
        {
            return event_ptr.as_ptr();
        }

        let event = unsafe { event_ptr.as_ref() };
        let ev_type = event.r#type();

        if ev_type == NSEventType::MouseMoved {
            if let Some(mtm) = MainThreadMarker::new()
                && let Some(win) = event.window(mtm)
                && win.isKeyWindow()
                && let Some(content) = win.contentView()
            {
                let loc = event.locationInWindow();
                if let Some(hit_view) = content.hitTest(loc) {
                    let obj: &NSObject = &hit_view;
                    if is_native_terminal_view(&win, obj) {
                        last_hovered_clone.store(0, Ordering::Relaxed);
                    } else {
                        let ptr = std::ptr::from_ref(obj) as usize;
                        if last_hovered_clone.swap(ptr, Ordering::Relaxed) != ptr {
                            let scale = win.backingScaleFactor();
                            let content_h = content.frame().size.height;
                            let px = (loc.x * scale) as f32;
                            let py = ((content_h - loc.y) * scale) as f32;
                            let _ = proxy.send_event(AppEvent::WebViewHovered { px, py });
                        }
                    }
                }
            }
            return event_ptr.as_ptr();
        }

        if ev_type == NSEventType::LeftMouseDown {
            if let Some(mtm) = MainThreadMarker::new()
                && let Some(win) = event.window(mtm)
                && let Some(content) = win.contentView()
            {
                let loc = event.locationInWindow();
                let hit_is_terminal = content
                    .hitTest(loc)
                    .map(|v| {
                        let obj: &NSObject = &v;
                        is_native_terminal_view(&win, obj)
                    })
                    .unwrap_or(true);
                if !hit_is_terminal {
                    let scale = win.backingScaleFactor();
                    let content_h = content.frame().size.height;
                    let px = (loc.x * scale) as f32;
                    let py = ((content_h - loc.y) * scale) as f32;
                    let _ = proxy.send_event(AppEvent::WebViewClicked { px, py });
                }
            }
            return event_ptr.as_ptr();
        }

        if ev_type == NSEventType::KeyDown {
            let flags = event.modifierFlags();
            let has_cmd = flags.contains(NSEventModifierFlags::Command);
            let has_ctrl = flags.contains(NSEventModifierFlags::Control);

            if has_cmd && has_ctrl {
                let shift = flags.contains(NSEventModifierFlags::Shift);
                let opt = flags.contains(NSEventModifierFlags::Option);
                if !shift && !opt {
                    let dir = match event.keyCode() {
                        123 => Some(FocusDir::Left),
                        124 => Some(FocusDir::Right),
                        125 => Some(FocusDir::Down),
                        126 => Some(FocusDir::Up),
                        _ => None,
                    };
                    if let Some(dir) = dir {
                        let _ = proxy.send_event(AppEvent::Shortcut(AppShortcut::ResizePane(dir)));
                        return std::ptr::null_mut();
                    }
                }
            } else if has_cmd && !has_ctrl {
                // WinitView / WryWebView / IME / performKeyEquivalent の差異に左右されず
                // TenT の全グローバルショートカットを確実に1箇所で捕捉し、null 返却で二重発火を防ぐ
                let shift = flags.contains(NSEventModifierFlags::Shift);
                let opt = flags.contains(NSEventModifierFlags::Option);
                let key_code = event.keyCode();

                let shortcut = match_macos_keycode_shortcut(key_code, shift, opt).or_else(|| {
                    if !opt {
                        let ch = event.charactersIgnoringModifiers().map(|s| s.to_string());
                        match ch.as_deref() {
                            Some("+") | Some("=") => Some(AppShortcut::FontSizeIncrease),
                            Some("-") if !shift => Some(AppShortcut::FontSizeDecrease),
                            _ => None,
                        }
                    } else {
                        None
                    }
                });
                if let Some(shortcut) = shortcut {
                    // ネイティブ URL バー（NSTextField）編集中は Cmd+←/→ を行頭/行末移動へ譲る
                    if matches!(
                        shortcut,
                        AppShortcut::BrowserBack | AppShortcut::BrowserForward
                    ) && let Some(mtm) = MainThreadMarker::new()
                        && let Some(win) = event.window(mtm)
                        && is_native_text_field_focused(&win)
                    {
                        return event_ptr.as_ptr();
                    }
                    // ネイティブ URL バー（NSTextField）編集中はフォントサイズ／ズーム系ショートカットを透過する
                    if matches!(
                        shortcut,
                        AppShortcut::FontSizeIncrease
                            | AppShortcut::FontSizeDecrease
                            | AppShortcut::FontSizeReset
                    ) && let Some(mtm) = MainThreadMarker::new()
                        && let Some(win) = event.window(mtm)
                        && is_native_text_field_focused(&win)
                    {
                        return event_ptr.as_ptr();
                    }
                    let _ = proxy.send_event(AppEvent::Shortcut(shortcut));
                    return std::ptr::null_mut();
                }
            }
        }
        event_ptr.as_ptr()
    });

    // アプリ終了まで常駐させる
    unsafe {
        let mask = NSEventMask::KeyDown | NSEventMask::LeftMouseDown | NSEventMask::MouseMoved;
        let _monitor = NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &block);
        std::mem::forget(_monitor);
        std::mem::forget(block);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn install_macos_shortcut_monitor(_proxy: AppProxy) {}

/// macOS の現在の物理修飾キー状態をライブ取得する（WKWebView ⇔ TentMetalView フォーカス切替時の修飾キーずれ防止）
#[cfg(target_os = "macos")]
pub fn current_macos_modifiers() -> ModifiersState {
    use objc2_app_kit::{NSEvent, NSEventModifierFlags};

    let flags = NSEvent::modifierFlags_class();
    let mut state = ModifiersState::empty();
    if flags.contains(NSEventModifierFlags::Shift) {
        state |= ModifiersState::SHIFT;
    }
    if flags.contains(NSEventModifierFlags::Control) {
        state |= ModifiersState::CONTROL;
    }
    if flags.contains(NSEventModifierFlags::Option) {
        state |= ModifiersState::ALT;
    }
    if flags.contains(NSEventModifierFlags::Command) {
        state |= ModifiersState::SUPER;
    }
    state
}

#[cfg(not(target_os = "macos"))]
pub fn current_macos_modifiers() -> ModifiersState {
    ModifiersState::empty()
}

/// macOS Carbon 仮想キーコードから TenT ショートカットへ変換
#[cfg(target_os = "macos")]
fn match_macos_keycode_shortcut(key_code: u16, shift: bool, opt: bool) -> Option<AppShortcut> {
    if shift && !opt {
        return match key_code {
            0x02 => Some(AppShortcut::SplitHorizontal),        // D
            0x0B => Some(AppShortcut::SplitBrowser),           // B
            0x1F => Some(AppShortcut::ToggleMinimizeAllPanes), // O
            0x2C => Some(AppShortcut::ToggleHelp),             // ? (Shift+/)
            0x1D => Some(AppShortcut::FontSizeReset),          // Shift+0
            _ => None,
        };
    }
    if opt && !shift {
        return match key_code {
            0x12 => Some(AppShortcut::ToggleCol(0)),               // 1
            0x13 => Some(AppShortcut::ToggleCol(1)),               // 2
            0x1D => Some(AppShortcut::FontSizeReset),              // Opt+0
            0x0F => Some(AppShortcut::RestartApp),                 // R
            0x7B => Some(AppShortcut::FocusPane(FocusDir::Left)),  // Left
            0x7C => Some(AppShortcut::FocusPane(FocusDir::Right)), // Right
            0x7E => Some(AppShortcut::FocusPane(FocusDir::Up)),    // Up
            0x7D => Some(AppShortcut::FocusPane(FocusDir::Down)),  // Down
            _ => None,
        };
    }
    if shift || opt {
        return None;
    }
    match key_code {
        0x12 => Some(AppShortcut::SelectSlot(0)),               // 1
        0x13 => Some(AppShortcut::SelectSlot(1)),               // 2
        0x14 => Some(AppShortcut::SelectSlot(2)),               // 3
        0x15 => Some(AppShortcut::SelectSlot(3)),               // 4
        0x17 => Some(AppShortcut::SelectSlot(4)),               // 5
        0x16 => Some(AppShortcut::SelectSlot(5)),               // 6
        0x1A => Some(AppShortcut::SelectSlot(6)),               // 7
        0x1C => Some(AppShortcut::SelectSlot(7)),               // 8
        0x19 => Some(AppShortcut::SelectSlot(8)),               // 9
        0x1D => Some(AppShortcut::SelectSlot(9)),               // 0
        0x2A => Some(AppShortcut::ToggleAllCols),               // \
        0x02 => Some(AppShortcut::SplitVertical),               // D
        0x0D => Some(AppShortcut::ClosePane),                   // W
        0x0B => Some(AppShortcut::ToggleBrowser),               // B
        0x25 => Some(AppShortcut::FocusUrlBar),                 // L
        0x0F => Some(AppShortcut::ReloadBrowser),               // R
        0x7B => Some(AppShortcut::BrowserBack),                 // Left
        0x7C => Some(AppShortcut::BrowserForward),              // Right
        0x2C => Some(AppShortcut::ToggleHelp),                  // /
        0x21 => Some(AppShortcut::FocusPane(FocusDir::Prev)),   // [
        0x1E => Some(AppShortcut::FocusPane(FocusDir::Next)),   // ]
        0x03 => Some(AppShortcut::Find),                        // F
        0x1F => Some(AppShortcut::ToggleMinimizePane),          // O
        0x10 => Some(AppShortcut::StatusFeedbackCorrect),       // Y
        0x2D => Some(AppShortcut::StatusFeedbackFalsePositive), // N
        0x45 => Some(AppShortcut::FontSizeIncrease),            // Numpad +
        0x4E => Some(AppShortcut::FontSizeDecrease),            // Numpad -
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::escape_js_string;

    #[test]
    fn test_escape_js_string_and_find_shortcut() {
        assert_eq!(escape_js_string(r#"a"b\c"#), r#"a\"b\\c"#);
        assert_eq!(escape_js_string("line1\nline2"), r"line1\nline2");
        #[cfg(target_os = "macos")]
        assert_eq!(
            match_macos_keycode_shortcut(0x03, false, false),
            Some(AppShortcut::Find)
        );
    }
}
