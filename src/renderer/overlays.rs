use crate::terminal_pane::PaneId;

/// マウス選択範囲
#[derive(Clone, Copy, Debug)]
pub struct SelectionOverlay {
    pub pane_id: PaneId,
    pub start: (u16, u16),
    pub end: (u16, u16),
}

/// ホバー中 URL の下線ハイライト範囲
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UrlHoverOverlay {
    pub pane_id: PaneId,
    pub row: u16,
    pub start_col: u16,
    pub end_col: u16,
}

/// ステータスバー横長タイマーの表示状態
#[derive(Clone, Debug, Default)]
pub struct TimerOverlay {
    /// 残りまたは設定中の割合（0.0 = 0分, 1.0 = 60分）
    pub fraction: f32,
    /// タイマー設定時間に対する残り割合（1.0 = 開始直後, 0.0 = 終了。砂時計用）
    pub progress: f32,
    /// 表示する分数ラベル（例: "25m"、停止中は空）
    pub label: String,
    pub is_dragging: bool,
    pub is_running: bool,
    pub is_finished: bool,
    /// 砂粒落下アニメーション用フレームカウンタ
    pub anim_tick: u32,
}

/// ペイン内検索のビューポート内ハイライト一覧
#[derive(Clone, Debug)]
pub struct SearchHighlightOverlay {
    pub pane_id: PaneId,
    /// `(vp_row, start_col, end_col, is_current)`
    pub matches: Vec<(u16, u16, u16, bool)>,
}

/// ペイン内検索バーの表示状態
#[derive(Clone, Debug)]
pub struct SearchBarOverlay<'a> {
    pub pane_id: PaneId,
    pub is_browser: bool,
    pub query: &'a str,
    pub select_all: bool,
    pub count_label: String,
}

/// ステータスバーのメモリ使用量バー表示状態。
/// 本体分・子プロセス分・1.0 GiB ラインはすべて同じ縮尺で、フルスケールは合計に応じて段階的に広げる。
#[derive(Clone, Debug, Default)]
pub struct MemoryOverlay {
    /// TenT 本体＋デーモンのフルスケールに対する割合（0.0..=1.0）
    pub fraction: f32,
    /// 子プロセス分の割合。`fraction` の右側に続けて描く（合計は 1.0 以下）
    pub child_fraction: f32,
    /// 1.0 GiB 基準ラインの位置（0.0..=1.0）
    pub budget_fraction: f32,
    /// TenT 本体＋デーモンが基準ラインの 75% 以上に達しているか（子プロセス分は含めない）
    pub is_near_budget: bool,
    /// TenT 本体＋デーモンが基準ライン（1.0 GiB）を超過しているか（子プロセス分は含めない）
    pub is_over_budget: bool,
    /// バー中央に表示する現在値ラベル（例: "480M"、子プロセスがあれば "480M+3.2G"）
    pub label: String,
}

impl MemoryOverlay {
    /// ターミナル＋デーモン合計（GPU/Metal フットプリント込み）の基準ライン（1.0 GiB）
    pub const BUDGET_BYTES: u64 = 1024 * 1024 * 1024;
    /// 最小のフルスケール（1.25 GiB。基準ラインがバーの 80% に来る）
    pub const MIN_FULL_SCALE_BYTES: u64 = 1280 * 1024 * 1024;

    /// 合計が収まるフルスケールを 1.25 → 2 → 4 → 8 → 16 … GiB の段階から選ぶ
    fn full_scale_bytes(total_bytes: u64) -> u64 {
        if total_bytes <= Self::MIN_FULL_SCALE_BYTES {
            return Self::MIN_FULL_SCALE_BYTES;
        }
        total_bytes.checked_next_power_of_two().unwrap_or(u64::MAX)
    }

    /// `own_bytes` は TenT 本体＋デーモン、`child_bytes` はペイン内で動く子プロセスの合計
    pub fn from_usage(own_bytes: u64, child_bytes: u64) -> Self {
        if own_bytes == 0 {
            return Self::default();
        }
        let full_scale = Self::full_scale_bytes(own_bytes.saturating_add(child_bytes)) as f64;
        let ratio = |bytes: u64| (bytes as f64 / full_scale).clamp(0.0, 1.0) as f32;
        let mut label = crate::macos::format_memory_bytes(own_bytes);
        if child_bytes > 0 {
            label.push('+');
            label.push_str(&crate::macos::format_memory_bytes(child_bytes));
        }
        Self {
            fraction: ratio(own_bytes),
            child_fraction: ratio(child_bytes),
            budget_fraction: ratio(Self::BUDGET_BYTES),
            is_near_budget: own_bytes >= Self::BUDGET_BYTES / 4 * 3,
            is_over_budget: own_bytes > Self::BUDGET_BYTES,
            label,
        }
    }
}

/// 描画時のオーバーレイ状態（IME・D&D・テキスト選択・URLホバー・URLバー編集・検索・システム状態・ヘルプ）
pub struct RenderOverlays<'a> {
    pub ime_preedit: &'a str,
    pub drag_source_slot: Option<usize>,
    pub drag_hover_slot: Option<usize>,
    pub selection: Option<SelectionOverlay>,
    pub hovered_url: Option<UrlHoverOverlay>,
    pub url_bar_editing: bool,
    pub search_highlights: Option<SearchHighlightOverlay>,
    pub search_bar: Option<SearchBarOverlay<'a>>,
    pub battery: Option<crate::macos::BatteryStatus>,
    pub wifi: Option<crate::macos::WifiStatus>,
    pub show_help: bool,
    pub daemon_version_mismatch: bool,
    pub daemon_upgrade_confirm: bool,
    pub scroll_diag_saved: bool,
    pub version_copied: bool,
    pub timer: TimerOverlay,
    pub memory: &'a MemoryOverlay,
}

/// 1フレーム描画の戻り値
pub struct RenderOutcome {
    pub cursor_area: Option<(f32, f32, f32, f32)>,
    pub needs_redraw: bool,
}
