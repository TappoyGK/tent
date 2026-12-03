use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObjectProtocol, Sel};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSColor, NSControl, NSEvent, NSFocusRingType, NSFont, NSTextField, NSTextView, NSView, NSWindow,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{MainThreadMarker, NSNotification, NSObject, NSRange, NSString};

use crate::layout::Rect;
use crate::platform::AppProxy;
use crate::terminal_pane::AppEvent;

const MAX_SUGGESTIONS: usize = 8;
const SUGGESTION_ROW_H: f64 = 24.0;
const SUGGESTION_PAD_Y: f64 = 4.0;

static ACTIVE_URL_FIELD_PTR: AtomicUsize = AtomicUsize::new(0);
static ACTIVE_URL_POPUP_PTR: AtomicUsize = AtomicUsize::new(0);

/// 指定オブジェクトが TenT のネイティブ URL バー（`NSTextField`・補完ポップアップ・Field Editor）かをポインタで判定する
pub fn is_url_field_or_editor(win: &NSWindow, obj: &AnyObject) -> bool {
    let field_addr = ACTIVE_URL_FIELD_PTR.load(Ordering::Relaxed);
    let popup_addr = ACTIVE_URL_POPUP_PTR.load(Ordering::Relaxed);
    if field_addr == 0 && popup_addr == 0 {
        return false;
    }
    let obj_ptr: *const AnyObject = obj;
    if field_addr != 0 && std::ptr::eq(obj_ptr, field_addr as *const AnyObject) {
        return true;
    }
    if popup_addr != 0 && std::ptr::eq(obj_ptr, popup_addr as *const AnyObject) {
        return true;
    }
    unsafe {
        if field_addr != 0 {
            let field_ptr = field_addr as *const AnyObject;
            let editor: *mut AnyObject =
                msg_send![win, fieldEditor: Bool::NO, forObject: field_ptr];
            if !editor.is_null() && std::ptr::eq(obj_ptr, editor) {
                return true;
            }
        }
        // NSWindow 等の NSView 以外のレスポンダへ isDescendantOf: を送らないようクラスを確認する
        if let Some(view_cls) = objc2::runtime::AnyClass::get(c"NSView") {
            let is_view: Bool = msg_send![obj_ptr, isKindOfClass: view_cls];
            if is_view.as_bool() {
                if field_addr != 0 {
                    let is_desc: Bool =
                        msg_send![obj_ptr, isDescendantOf: field_addr as *const AnyObject];
                    if is_desc.as_bool() {
                        return true;
                    }
                }
                if popup_addr != 0 {
                    let is_desc: Bool =
                        msg_send![obj_ptr, isDescendantOf: popup_addr as *const AnyObject];
                    if is_desc.as_bool() {
                        return true;
                    }
                }
            }
        }
        false
    }
}

struct SuggestionRowIvars {
    proxy: AppProxy,
    suppress_end_editing: Rc<Cell<bool>>,
    url: RefCell<String>,
}

define_class!(
    #[unsafe(super(NSTextField))]
    #[thread_kind = MainThreadOnly]
    #[ivars = SuggestionRowIvars]
    struct TentSuggestionRow;

    unsafe impl NSObjectProtocol for TentSuggestionRow {}

    impl TentSuggestionRow {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> Bool {
            Bool::YES
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            let url = self.ivars().url.borrow().clone();
            if !url.is_empty() {
                self.ivars().suppress_end_editing.set(true);
                let _ = self.ivars().proxy.send_event(AppEvent::UrlBarSubmit(url));
            }
        }
    }
);

impl TentSuggestionRow {
    fn new(
        mtm: MainThreadMarker,
        proxy: AppProxy,
        suppress_end_editing: Rc<Cell<bool>>,
    ) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(SuggestionRowIvars {
            proxy,
            suppress_end_editing,
            url: RefCell::new(String::new()),
        });
        let row: Retained<Self> = unsafe {
            msg_send![super(this), initWithFrame: CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(100.0, SUGGESTION_ROW_H))]
        };
        row.setBordered(false);
        row.setBezeled(false);
        row.setDrawsBackground(true);
        row.setEditable(false);
        row.setSelectable(false);
        row.setUsesSingleLineMode(true);
        let font = NSFont::fontWithName_size(&NSString::from_str("Menlo"), 11.0)
            .unwrap_or_else(|| NSFont::systemFontOfSize(11.0));
        row.setFont(Some(&font));
        row.setTextColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(
            0.84, 0.88, 0.94, 1.0,
        )));
        row.setBackgroundColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(
            0.09, 0.11, 0.16, 0.98,
        )));
        row.setHidden(true);
        row
    }

    fn set_highlighted(&self, selected: bool) {
        let bg = if selected {
            NSColor::colorWithSRGBRed_green_blue_alpha(0.20, 0.36, 0.58, 1.0)
        } else {
            NSColor::colorWithSRGBRed_green_blue_alpha(0.09, 0.11, 0.16, 0.98)
        };
        let fg = if selected {
            NSColor::whiteColor()
        } else {
            NSColor::colorWithSRGBRed_green_blue_alpha(0.84, 0.88, 0.94, 1.0)
        };
        self.setBackgroundColor(Some(&bg));
        self.setTextColor(Some(&fg));
    }
}

struct SuggestionState {
    items: Vec<(String, String)>,
    selected: Option<usize>,
    rows: Vec<Retained<TentSuggestionRow>>,
}

impl SuggestionState {
    fn step_selection(&mut self, delta: isize) -> Option<String> {
        let len = self.items.len();
        if len == 0 {
            return None;
        }
        let next = match self.selected {
            None => {
                if delta >= 0 {
                    0
                } else {
                    len - 1
                }
            }
            Some(cur) => ((cur as isize + delta).rem_euclid(len as isize)) as usize,
        };
        self.selected = Some(next);
        self.refresh_highlights();
        self.items.get(next).map(|(url, _)| url.clone())
    }

    fn refresh_highlights(&self) {
        for (idx, row) in self.rows.iter().enumerate() {
            if idx < self.items.len() {
                row.set_highlighted(self.selected == Some(idx));
            }
        }
    }
}

/// URL 文字列の末尾セグメント（例: `.../issues/123` の `123`）の UTF-16 `(location, length)` を返す。
/// 末尾の連続 `/` は無視し、直前の区切り文字（`/` `?` `#` `&` `=`）の後ろを選択対象とする。
/// 全体と同一または空の場合は `None` を返す。
pub(crate) fn url_tail_segment_utf16_range(url: &str) -> Option<(usize, usize)> {
    let trimmed = url.trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    let start_byte = trimmed
        .rfind(['/', '?', '#', '&', '='])
        .map_or(0, |idx| idx + 1);
    let end_byte = trimmed.len();
    if start_byte >= end_byte || (start_byte == 0 && end_byte == url.len()) {
        return None;
    }
    let loc = url[..start_byte].encode_utf16().count();
    let len = url[start_byte..end_byte].encode_utf16().count();
    (len > 0).then_some((loc, len))
}

#[cfg(test)]
mod tests {
    use super::url_tail_segment_utf16_range;

    fn slice_utf16(s: &str, range: (usize, usize)) -> String {
        let u16s: Vec<u16> = s.encode_utf16().collect();
        String::from_utf16(&u16s[range.0..range.0 + range.1]).unwrap()
    }

    #[test]
    fn test_url_tail_segment_utf16_range() {
        let u1 = "https://github.com/TappoyGK/tent/issues/123";
        assert_eq!(
            slice_utf16(u1, url_tail_segment_utf16_range(u1).unwrap()),
            "123"
        );

        let u2 = "https://github.com/TappoyGK/tent/issues/123/";
        assert_eq!(
            slice_utf16(u2, url_tail_segment_utf16_range(u2).unwrap()),
            "123"
        );

        let u3 = "https://example.com/search?q=rust";
        assert_eq!(
            slice_utf16(u3, url_tail_segment_utf16_range(u3).unwrap()),
            "rust"
        );

        let u4 = "https://github.com/TappoyGK/tent/issues/123#comment-5";
        assert_eq!(
            slice_utf16(u4, url_tail_segment_utf16_range(u4).unwrap()),
            "comment-5"
        );

        let u5 = "https://example.com/日本語/123";
        assert_eq!(
            slice_utf16(u5, url_tail_segment_utf16_range(u5).unwrap()),
            "123"
        );

        assert_eq!(url_tail_segment_utf16_range("hello"), None);
        assert_eq!(url_tail_segment_utf16_range(""), None);
    }
}

fn apply_url_and_move_caret_to_end(control: &NSControl, text_view: &NSTextView, url: &str) {
    let ns_url = NSString::from_str(url);
    control.setStringValue(&ns_url);
    let range = NSRange {
        location: ns_url.length(),
        length: 0,
    };
    unsafe {
        let editor: *mut AnyObject = msg_send![control, currentEditor];
        if !editor.is_null() {
            let _: () = msg_send![editor, setSelectedRange: range];
        } else {
            let _: () = msg_send![text_view, setSelectedRange: range];
        }
    }
}

struct TentUrlFieldDelegateIvars {
    proxy: AppProxy,
    suppress_end_editing: Rc<Cell<bool>>,
    suggestions: Rc<RefCell<SuggestionState>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = TentUrlFieldDelegateIvars]
    struct TentUrlFieldDelegate;

    unsafe impl NSObjectProtocol for TentUrlFieldDelegate {}

    impl TentUrlFieldDelegate {
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn control_text_view_do_command(
            &self,
            control: &NSControl,
            text_view: &NSTextView,
            command_selector: Sel,
        ) -> Bool {
            if command_selector == sel!(moveDown:) || command_selector == sel!(insertTab:) {
                if let Some(url) = self.ivars().suggestions.borrow_mut().step_selection(1) {
                    apply_url_and_move_caret_to_end(control, text_view, &url);
                    return Bool::YES;
                }
                return Bool::NO;
            }
            if command_selector == sel!(moveUp:) || command_selector == sel!(insertBacktab:) {
                if let Some(url) = self.ivars().suggestions.borrow_mut().step_selection(-1) {
                    apply_url_and_move_caret_to_end(control, text_view, &url);
                    return Bool::YES;
                }
                return Bool::NO;
            }
            if command_selector == sel!(insertNewline:) {
                self.ivars().suppress_end_editing.set(true);
                let selected_url = {
                    let st = self.ivars().suggestions.borrow();
                    st.selected
                        .and_then(|i| st.items.get(i))
                        .map(|(url, _)| url.clone())
                };
                let text = selected_url.unwrap_or_else(|| control.stringValue().to_string());
                let _ = self.ivars().proxy.send_event(AppEvent::UrlBarSubmit(text));
                return Bool::YES;
            }
            if command_selector == sel!(cancelOperation:) {
                self.ivars().suppress_end_editing.set(true);
                let _ = self.ivars().proxy.send_event(AppEvent::UrlBarCancel);
                return Bool::YES;
            }
            Bool::NO
        }

        #[unsafe(method(controlTextDidChange:))]
        fn control_text_did_change(&self, notification: &NSNotification) {
            self.ivars().suggestions.borrow_mut().selected = None;
            let text = unsafe {
                let obj: *mut AnyObject = msg_send![notification, object];
                if obj.is_null() {
                    return;
                }
                let ns_str: Retained<NSString> = msg_send![obj, stringValue];
                ns_str.to_string()
            };
            let _ = self.ivars().proxy.send_event(AppEvent::UrlBarChanged(text));
        }

        #[unsafe(method(controlTextDidEndEditing:))]
        fn control_text_did_end_editing(&self, _notification: &NSNotification) {
            if !self.ivars().suppress_end_editing.replace(false) {
                let _ = self.ivars().proxy.send_event(AppEvent::UrlBarCancel);
            }
        }
    }
);

impl TentUrlFieldDelegate {
    fn new(
        mtm: MainThreadMarker,
        proxy: AppProxy,
        suppress_end_editing: Rc<Cell<bool>>,
        suggestions: Rc<RefCell<SuggestionState>>,
    ) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(TentUrlFieldDelegateIvars {
            proxy,
            suppress_end_editing,
            suggestions,
        });
        unsafe { msg_send![super(this), init] }
    }
}

/// macOS ネイティブ `NSTextField` による URL バー編集コントロールと履歴補完ポップアップ
pub(crate) struct NativeUrlField {
    field: Retained<NSTextField>,
    popup: Retained<NSView>,
    delegate: Retained<TentUrlFieldDelegate>,
    suppress_end_editing: Rc<Cell<bool>>,
    suggestions: Rc<RefCell<SuggestionState>>,
}

impl NativeUrlField {
    pub(crate) fn new(mtm: MainThreadMarker, root_view: &NSView, proxy: AppProxy) -> Self {
        let suppress_end_editing = Rc::new(Cell::new(false));
        let popup = NSView::initWithFrame(
            mtm.alloc(),
            CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(300.0, 20.0)),
        );
        popup.setHidden(true);

        let mut rows = Vec::with_capacity(MAX_SUGGESTIONS);
        for _ in 0..MAX_SUGGESTIONS {
            let row = TentSuggestionRow::new(mtm, proxy.clone(), Rc::clone(&suppress_end_editing));
            popup.addSubview(&row);
            rows.push(row);
        }
        root_view.addSubview(&popup);
        ACTIVE_URL_POPUP_PTR.store((&*popup as *const NSView) as usize, Ordering::Relaxed);

        let suggestions = Rc::new(RefCell::new(SuggestionState {
            items: Vec::new(),
            selected: None,
            rows,
        }));

        let delegate = TentUrlFieldDelegate::new(
            mtm,
            proxy,
            Rc::clone(&suppress_end_editing),
            Rc::clone(&suggestions),
        );
        let field = NSTextField::initWithFrame(
            mtm.alloc(),
            CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(100.0, 20.0)),
        );
        field.setBordered(false);
        field.setBezeled(false);
        field.setDrawsBackground(true);
        field.setEditable(true);
        field.setSelectable(true);
        field.setFocusRingType(NSFocusRingType::None);
        field.setUsesSingleLineMode(true);

        let bg = NSColor::colorWithSRGBRed_green_blue_alpha(0.07, 0.09, 0.13, 1.0);
        field.setBackgroundColor(Some(&bg));
        field.setTextColor(Some(&NSColor::whiteColor()));

        let font = NSFont::fontWithName_size(&NSString::from_str("Menlo"), 11.5)
            .unwrap_or_else(|| NSFont::systemFontOfSize(11.5));
        field.setFont(Some(&font));

        if let Some(cell) = field.cell() {
            cell.setScrollable(true);
            cell.setWraps(false);
        }

        unsafe {
            let _: () = msg_send![&field, setDelegate: &*delegate];
        }
        field.setHidden(true);
        root_view.addSubview(&field);
        ACTIVE_URL_FIELD_PTR.store((&*field as *const NSTextField) as usize, Ordering::Relaxed);

        Self {
            field,
            popup,
            delegate,
            suppress_end_editing,
            suggestions,
        }
    }

    fn compute_frame(root_view: &NSView, phys_rect: Rect, scale: f64) -> CGRect {
        let s = scale.max(1.0);
        let root_h = root_view.bounds().size.height;
        let pad_x = 5.0;
        let pad_y = 2.0;
        let lx = (f64::from(phys_rect.x) / s) + pad_x;
        let lw = ((f64::from(phys_rect.w) / s) - pad_x * 2.0).max(20.0);
        let lh = ((f64::from(phys_rect.h) / s) - pad_y * 2.0).max(16.0);
        let top_y = (f64::from(phys_rect.y) / s) + pad_y;
        let ly = root_h - top_y - lh;
        CGRect::new(CGPoint::new(lx, ly), CGSize::new(lw, lh))
    }

    pub(crate) fn show(
        &self,
        ns_window: &NSWindow,
        root_view: &NSView,
        phys_rect: Rect,
        scale: f64,
        text: &str,
    ) {
        self.suppress_end_editing.set(true);
        let frame = Self::compute_frame(root_view, phys_rect, scale);
        self.field.setFrame(frame);
        self.field.setStringValue(&NSString::from_str(text));
        self.field.setHidden(false);
        // 兄弟ビュー（WKWebView 等）より確実に前面へ出す
        root_view.addSubview(&self.field);
        self.suppress_end_editing.set(false);
        let _ = ns_window.makeFirstResponder(Some(&self.field));
        // Field Editor の挿入カーソル色を白にしてダーク背景で視認性を確保する
        unsafe {
            let editor: *mut AnyObject =
                msg_send![ns_window, fieldEditor: Bool::NO, forObject: &*self.field];
            if !editor.is_null() {
                let white = NSColor::whiteColor();
                let _: () = msg_send![editor, setInsertionPointColor: &*white];
            }
        }
        let _ = &self.delegate;
    }

    /// URL バー編集中に Cmd+L が押された際、末尾セグメント選択 ⇔ 全体選択をトグルする
    pub(crate) fn toggle_tail_or_all_selection(&self, ns_window: &NSWindow) {
        if self.field.isHidden() {
            return;
        }
        let text = self.field.stringValue().to_string();
        let total_len = text.encode_utf16().count();
        unsafe {
            let mut editor: *mut AnyObject = msg_send![&*self.field, currentEditor];
            if editor.is_null() {
                editor = msg_send![ns_window, fieldEditor: Bool::NO, forObject: &*self.field];
            }
            if editor.is_null() {
                return;
            }
            let cur: NSRange = msg_send![editor, selectedRange];
            let next = match url_tail_segment_utf16_range(&text) {
                Some((loc, len)) if cur.location != loc || cur.length != len => NSRange {
                    location: loc,
                    length: len,
                },
                _ => NSRange {
                    location: 0,
                    length: total_len,
                },
            };
            let _: () = msg_send![editor, setSelectedRange: next];
            let _: () = msg_send![editor, scrollRangeToVisible: next];
        }
    }

    pub(crate) fn set_suggestions(&self, root_view: &NSView, items: &[(String, String)]) {
        if self.field.isHidden() || items.is_empty() {
            self.popup.setHidden(true);
            let mut st = self.suggestions.borrow_mut();
            st.items.clear();
            st.selected = None;
            for row in &st.rows {
                row.setHidden(true);
            }
            return;
        }

        let field_frame = self.field.frame();
        let root_w = root_view.bounds().size.width;
        let popup_w = field_frame
            .size
            .width
            .max(420.0)
            .min((root_w - field_frame.origin.x - 12.0).max(200.0));
        let count = items.len().min(MAX_SUGGESTIONS);
        let popup_h = (count as f64) * SUGGESTION_ROW_H + SUGGESTION_PAD_Y * 2.0;
        let popup_x = field_frame.origin.x;
        let popup_y = (field_frame.origin.y - popup_h - 4.0).max(8.0);
        self.popup.setFrame(CGRect::new(
            CGPoint::new(popup_x, popup_y),
            CGSize::new(popup_w, popup_h),
        ));

        let mut st = self.suggestions.borrow_mut();
        st.items = items.iter().take(MAX_SUGGESTIONS).cloned().collect();
        st.selected = None;

        for (idx, row) in st.rows.iter().enumerate() {
            if let Some((url, title)) = st.items.get(idx) {
                let label = if title.is_empty() {
                    format!("  {url}")
                } else {
                    format!("  {title}  —  {url}")
                };
                *row.ivars().url.borrow_mut() = url.clone();
                row.setStringValue(&NSString::from_str(&label));
                row.set_highlighted(false);
                // AppKit は左下原点のため、先頭候補を最上段へ配置する
                let row_y = popup_h - SUGGESTION_PAD_Y - ((idx + 1) as f64) * SUGGESTION_ROW_H;
                row.setFrame(CGRect::new(
                    CGPoint::new(0.0, row_y),
                    CGSize::new(popup_w, SUGGESTION_ROW_H),
                ));
                row.setHidden(false);
            } else {
                row.ivars().url.borrow_mut().clear();
                row.setHidden(true);
            }
        }
        self.popup.setHidden(false);
        // WKWebView より前面に表示するため末尾へ再追加する
        root_view.addSubview(&self.popup);
    }

    pub(crate) fn reposition(&self, root_view: &NSView, phys_rect: Rect, scale: f64) {
        if !self.field.isHidden() {
            let frame = Self::compute_frame(root_view, phys_rect, scale);
            self.field.setFrame(frame);
            if !self.popup.isHidden() {
                let current_items = self.suggestions.borrow().items.clone();
                self.set_suggestions(root_view, &current_items);
            }
        }
    }

    pub(crate) fn hide(&self) {
        self.popup.setHidden(true);
        {
            let mut st = self.suggestions.borrow_mut();
            st.items.clear();
            st.selected = None;
            for row in &st.rows {
                row.setHidden(true);
            }
        }
        if !self.field.isHidden() {
            self.suppress_end_editing.set(true);
            self.field.setHidden(true);
        }
    }
}
