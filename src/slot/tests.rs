use std::path::PathBuf;

use crate::daemon::{DaemonClient, ReplayedPane};
use crate::key_map::FocusDir;
use crate::layout::Rect;
use crate::state::SavedPaneTree;

use super::pane_tree::select_next_pane;
use super::{SplitAxis, Workspace};

#[test]
fn test_visual_pane_focus_order() {
    let mut rects = vec![
        (1, Rect::new(0.0, 0.0, 100.0, 100.0)),
        (2, Rect::new(0.0, 106.0, 100.0, 100.0)),
        (3, Rect::new(106.0, 0.0, 100.0, 100.0)),
        (4, Rect::new(106.0, 106.0, 100.0, 100.0)),
    ];
    assert_eq!(select_next_pane(&mut rects, 1, FocusDir::Next), 3);
    assert_eq!(select_next_pane(&mut rects, 3, FocusDir::Next), 2);
    assert_eq!(select_next_pane(&mut rects, 2, FocusDir::Next), 4);
    assert_eq!(select_next_pane(&mut rects, 4, FocusDir::Next), 1);
    assert_eq!(select_next_pane(&mut rects, 1, FocusDir::Prev), 4);

    assert_eq!(select_next_pane(&mut rects, 1, FocusDir::Right), 3);
    assert_eq!(select_next_pane(&mut rects, 1, FocusDir::Down), 2);
    assert_eq!(select_next_pane(&mut rects, 4, FocusDir::Up), 3);
    assert_eq!(select_next_pane(&mut rects, 4, FocusDir::Left), 2);
}

#[test]
fn test_session_restore_never_duplicates_browser_pane_ids() {
    let mut saved_slots = crate::state::SavedState::default_home().slots;
    // スロット0: 保存済み browser_tree (ID=3)
    saved_slots[0].is_browser_mode = true;
    saved_slots[0].browser_tree = Some(SavedPaneTree::Browser {
        pane_id: 3,
        url: "https://example.com/a".to_string(),
        minimized: false,
    });
    // スロット1: 通常ペイン木に 生存端末(ID=1) + ブラウザ(ID=2)
    saved_slots[1].tree = Some(SavedPaneTree::Split {
        axis: SplitAxis::Vertical,
        ratio: 0.5,
        first: Box::new(SavedPaneTree::Leaf {
            pane_id: 1,
            cwd: PathBuf::from("/tmp"),
            minimized: false,
        }),
        second: Box::new(SavedPaneTree::Browser {
            pane_id: 2,
            url: "https://example.com/b".to_string(),
            minimized: false,
        }),
    });

    let replayed = vec![ReplayedPane {
        pane_id: 1,
        cols: 80,
        rows: 24,
        cwd: PathBuf::from("/tmp"),
        replay_bytes: Vec::new(),
    }];

    let ws = Workspace::from_session(
        Rect::new(0.0, 0.0, 1200.0, 800.0),
        6.0,
        10.0,
        20.0,
        saved_slots,
        1,
        replayed,
        2, // デーモン側の次IDが2（ブラウザID=2,3を知らない状態）
        DaemonClient::dummy_for_test(),
    );

    let ids = ws.all_browser_ids();
    assert_eq!(ids.len(), 2);
    assert_ne!(
        ids[0], ids[1],
        "browser pane IDs must be unique across slots: {ids:?}"
    );
}

#[test]
fn test_pane_divider_hit_test_drag_resize_keyboard_resize_and_persistence() {
    use crate::browser::BrowserPaneMeta;
    use crate::slot::{Pane, PaneNode, SplitAxis, ratio_from_pointer};
    use crate::state::SavedPaneTree;

    // 左 (id=1) と右 (上 id=2, 下 id=3) の入れ子分割木を構築
    let mut tree = PaneNode::Split {
        axis: SplitAxis::Vertical,
        ratio: 0.5,
        first: Box::new(PaneNode::Leaf(Pane::Browser(Box::new(BrowserPaneMeta {
            id: 1,
            url: "https://a.example".to_string(),
            title: String::new(),
            is_playing_audio: false,
        })))),
        second: Box::new(PaneNode::Split {
            axis: SplitAxis::Horizontal,
            ratio: 0.5,
            first: Box::new(PaneNode::Leaf(Pane::Browser(Box::new(BrowserPaneMeta {
                id: 2,
                url: "https://b.example".to_string(),
                title: String::new(),
                is_playing_audio: false,
            })))),
            second: Box::new(PaneNode::Leaf(Pane::Browser(Box::new(BrowserPaneMeta {
                id: 3,
                url: "https://c.example".to_string(),
                title: String::new(),
                is_playing_audio: false,
            })))),
        }),
    };

    let area = Rect::new(0.0, 0.0, 1006.0, 606.0);
    let gap = 6.0;

    // 1. ルート垂直境界線（x = 500..506, 中心 503）へのヒットテスト
    let v_div = tree
        .hit_test_divider(area, gap, 5.0, 503.0, 300.0)
        .expect("vertical divider hit");
    assert_eq!(v_div.axis, SplitAxis::Vertical);
    assert!(v_div.path.is_empty());

    // 2. 右側内の水平境界線（y = 300..306, 中心 303）へのヒットテスト
    let h_div = tree
        .hit_test_divider(area, gap, 5.0, 750.0, 303.0)
        .expect("horizontal divider hit");
    assert_eq!(h_div.axis, SplitAxis::Horizontal);
    assert_eq!(h_div.path, vec![true]);

    // 3. ドラッグによる比率算出＆更新（最小ペインサイズ 160x80 を守りつつクランプ）
    let min_w = 160.0;
    let min_h = 80.0;
    let new_v = ratio_from_pointer(v_div.axis, v_div.parent_rect, gap, 303.0, 300.0);
    assert!((new_v - 0.3).abs() < 0.01);
    assert!(tree.set_split_ratio(&v_div.path, new_v, area, gap, min_w, min_h));
    assert_eq!(
        ratio_from_pointer(v_div.axis, v_div.parent_rect, gap, -50.0, 300.0),
        0.1
    );
    assert_eq!(
        ratio_from_pointer(v_div.axis, v_div.parent_rect, gap, 2000.0, 300.0),
        0.9
    );

    // 極端に小さい比率 0.1 を指定しても最小幅 160px 未満にならないこと
    assert!(tree.set_split_ratio(&v_div.path, 0.1, area, gap, min_w, min_h));
    let mut clamped_rects = Vec::new();
    tree.compute_rects(area, gap, &mut clamped_rects);
    assert!(clamped_rects.iter().all(|(_, r)| r.w >= min_w - 0.5));
    // テスト用に 0.3 へ戻す
    assert!(tree.set_split_ratio(&v_div.path, 0.3, area, gap, min_w, min_h));

    // 4. キーボード操作による比率調整（id=2 に最も近い Horizontal 分割を +0.1 調整）
    assert!(tree.resize_pane_axis(2, SplitAxis::Horizontal, 0.1, area, gap, min_w, min_h));
    // id=2 に最も近い Vertical 分割（ルート）を +0.05 調整
    assert!(tree.resize_pane_axis(2, SplitAxis::Vertical, 0.05, area, gap, min_w, min_h));

    // 5. state.conf 形式（SavedPaneTree::encode / decode）で比率が保存・復元され、NaN は 0.5 になること
    let nan_decoded = SavedPaneTree::decode("S(V,NaN,B(1,u),B(2,u))").expect("decode NaN");
    assert!(matches!(
        nan_decoded,
        SavedPaneTree::Split { ratio, .. } if (ratio - 0.5).abs() < 1e-4
    ));
    let encoded = tree.to_saved_tree().encode();
    let decoded = SavedPaneTree::decode(&encoded).expect("decode saved tree");
    match decoded {
        SavedPaneTree::Split {
            axis: SplitAxis::Vertical,
            ratio: r_v,
            second,
            ..
        } => {
            assert!((r_v - 0.35).abs() < 0.01);
            match *second {
                SavedPaneTree::Split {
                    axis: SplitAxis::Horizontal,
                    ratio: r_h,
                    ..
                } => assert!((r_h - 0.6).abs() < 0.01),
                other => panic!("expected horizontal split, got {other:?}"),
            }
        }
        other => panic!("expected vertical split, got {other:?}"),
    }

    // 6. 入れ子分割で内側の比率が偏っている状態で外側を動かしても、すべての葉が最小幅 160px を割らないこと
    let mut nested = PaneNode::Split {
        axis: SplitAxis::Vertical,
        ratio: 0.3,
        first: Box::new(PaneNode::Leaf(Pane::Browser(Box::new(BrowserPaneMeta {
            id: 1,
            url: "https://a.example".to_string(),
            title: String::new(),
            is_playing_audio: false,
        })))),
        second: Box::new(PaneNode::Split {
            axis: SplitAxis::Vertical,
            ratio: 0.5,
            first: Box::new(PaneNode::Leaf(Pane::Browser(Box::new(BrowserPaneMeta {
                id: 2,
                url: "https://b.example".to_string(),
                title: String::new(),
                is_playing_audio: false,
            })))),
            second: Box::new(PaneNode::Leaf(Pane::Browser(Box::new(BrowserPaneMeta {
                id: 3,
                url: "https://c.example".to_string(),
                title: String::new(),
                is_playing_audio: false,
            })))),
        }),
    };
    let wide_area = Rect::new(0.0, 0.0, 1600.0, 400.0);
    nested.set_split_ratio(&[true], 0.9, wide_area, 6.0, 160.0, 128.0);
    nested.set_split_ratio(&[], 0.9, wide_area, 6.0, 160.0, 128.0);
    let mut nested_rects = Vec::new();
    nested.compute_rects(wide_area, 6.0, &mut nested_rects);
    assert!(
        nested_rects.iter().all(|(_, r)| r.w >= 160.0 - 0.5),
        "all leaves must respect min width 160px: {nested_rects:?}"
    );
}

#[test]
fn test_pane_minimize_layout_focus_and_persistence() {
    use std::collections::HashSet;

    use crate::browser::BrowserPaneMeta;
    use crate::slot::{Pane, PaneNode, SplitAxis};

    let b = |id: u64| {
        PaneNode::Leaf(Pane::Browser(Box::new(BrowserPaneMeta::new(
            id,
            "https://example.com",
        ))))
    };
    // 左(1) | [右上(2) / 右下(3)]
    let tree = PaneNode::Split {
        axis: SplitAxis::Vertical,
        ratio: 0.4,
        first: Box::new(b(1)),
        second: Box::new(PaneNode::Split {
            axis: SplitAxis::Horizontal,
            ratio: 0.5,
            first: Box::new(b(2)),
            second: Box::new(b(3)),
        }),
    };
    let area = Rect::new(0.0, 0.0, 1006.0, 606.0);
    let gap = 6.0;
    let bar = 26.0;

    // 1. ペイン 1 を最小化 ON（フォーカスは 2）→ 左が 26px の縦バーになり、右が残りを占有
    let mut minimized: HashSet<u64> = [1].into_iter().collect();
    let mut rects = Vec::new();
    tree.compute_rects_with_collapsed(area, gap, bar, Some(2), &minimized, &mut rects);
    let rect_of = |rs: &[(u64, Rect)], id: u64| rs.iter().find(|(i, _)| *i == id).unwrap().1;
    assert!((rect_of(&rects, 1).w - bar).abs() < 0.5);
    assert!((rect_of(&rects, 2).w - (1000.0 - bar)).abs() < 0.5);
    // 折りたたみ側の境界線はドラッグ対象にならないこと
    assert!(
        tree.hit_test_divider_with_collapsed(
            area,
            gap,
            bar,
            Some(2),
            &minimized,
            6.0,
            bar + 3.0,
            300.0
        )
        .is_none()
    );

    // 2. ペイン 1 にフォーカスが当たると元の ratio (0.4) で復元すること
    rects.clear();
    tree.compute_rects_with_collapsed(area, gap, bar, Some(1), &minimized, &mut rects);
    assert!((rect_of(&rects, 1).w - 400.0).abs() < 0.5);

    // 3. 全ペイン最小化 ON（フォーカスは 2）→ 1 は縦バー、3 は横バー、2 が一時最大化
    minimized.insert(2);
    minimized.insert(3);
    rects.clear();
    tree.compute_rects_with_collapsed(area, gap, bar, Some(2), &minimized, &mut rects);
    assert!((rect_of(&rects, 1).w - bar).abs() < 0.5);
    assert!((rect_of(&rects, 3).h - bar).abs() < 0.5);
    assert!((rect_of(&rects, 2).w - (1000.0 - bar)).abs() < 0.5);
    assert!((rect_of(&rects, 2).h - (600.0 - bar)).abs() < 0.5);

    // 4. フォーカスを 3 へ移すと 2 が横バーへ縮み、3 が展開すること
    rects.clear();
    tree.compute_rects_with_collapsed(area, gap, bar, Some(3), &minimized, &mut rects);
    assert!((rect_of(&rects, 2).h - bar).abs() < 0.5);
    assert!((rect_of(&rects, 3).h - (600.0 - bar)).abs() < 0.5);

    // 5. 永続化の往復と旧フォーマット（2トークン）後方互換
    let saved = tree.to_saved_tree_with_minimized(&[1, 3].into_iter().collect());
    let encoded = saved.encode();
    let decoded = SavedPaneTree::decode(&encoded).expect("decode minimized tree");
    assert_eq!(decoded, saved);

    let legacy = SavedPaneTree::decode("S(V,0.5000,L(1,/tmp),B(2,https%3A//example.com))")
        .expect("decode legacy 2-token tree");
    assert!(matches!(
        legacy,
        SavedPaneTree::Split {
            first,
            second,
            ..
        } if matches!(*first, SavedPaneTree::Leaf { minimized: false, .. })
            && matches!(*second, SavedPaneTree::Browser { minimized: false, .. })
    ));

    // 6. 非最小化ペイン(2,3)と共存する最小化ペイン(1)を一時展開したとき、
    //    隣ペイン(2,3)の矩形幅が変わらない（オーバーレイ展開で SIGWINCH を発生させない）こと
    let slot = crate::slot::Slot {
        root: Some(tree),
        focused_pane: Some(2),
        last_cwd: PathBuf::from("/tmp"),
        saved_tree: None,
        view_mode: crate::slot::SlotViewMode::Panes,
        browser_root: None,
        browser_focused_pane: None,
        minimized_panes: [1].into_iter().collect(),
    };
    let rects_when_collapsed = slot.compute_pane_rects(area, gap);
    let mut slot_overlay = slot;
    slot_overlay.focused_pane = Some(1);
    assert_eq!(slot_overlay.overlay_pane_id(), Some(1));
    let rects_when_overlay = slot_overlay.compute_pane_rects(area, gap);
    // 隣ペイン 2 の幅は一切変わらないこと
    assert!((rect_of(&rects_when_overlay, 2).w - rect_of(&rects_when_collapsed, 2).w).abs() < 0.5);
    // オーバーレイペイン 1 は末尾（最前面）にあり、元の ratio (0.4 -> 400px) で展開していること
    assert_eq!(rects_when_overlay.last().unwrap().0, 1);
    assert!((rect_of(&rects_when_overlay, 1).w - 400.0).abs() < 0.5);
}
