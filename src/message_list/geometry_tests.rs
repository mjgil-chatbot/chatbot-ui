use super::geometry::{Geometry, Row};
use super::paging::{bounded_range, latest_range, next_range, target_range};

#[test]
fn page_step_keeps_visible_rows_at_capacity() {
    let current = 100..244;
    assert_eq!(
        next_range(&current, 400, 110..237, true, false),
        Some(93..237)
    );
    assert_eq!(
        next_range(&current, 400, 107..234, false, true),
        Some(107..251)
    );
    assert_eq!(next_range(&current, 400, current.clone(), true, true), None);
}

#[test]
fn range_selection_handles_empty_history_and_the_index_limit() {
    let max = usize::MAX;
    let current = max - 50..max - 2;
    assert_eq!(latest_range(0), 0..0);
    assert_eq!(latest_range(max), max - 48..max);
    assert_eq!(target_range(max, max), max - 48..max);
    assert_eq!(bounded_range(max..0, 1), 1..1);
    assert_eq!(
        next_range(&current, max, current.clone(), false, true),
        Some(max - 50..max)
    );
}

fn rows(start: u64, n: usize) -> Vec<Row> {
    (start..start + n as u64)
        .map(|id| Row {
            id,
            height: 30.0 + (id % 7) as f32 * 17.0,
        })
        .collect()
}
fn g(start: u64, n: usize) -> Geometry {
    Geometry::new(rows(start, n), 8.0)
}
fn close(a: f32, b: f32) {
    assert!((a - b).abs() < 0.02, "{a} != {b}");
}
#[test]
fn empty_total() {
    close(g(0, 0).total(), 0.0);
}
#[test]
fn empty_visible() {
    assert_eq!(g(0, 0).visible(0.0, 500.0, 0.0), 0..0);
}
#[test]
fn empty_anchor() {
    assert_eq!(g(0, 0).anchor(0.0), None);
}
#[test]
fn one_row_has_no_trailing_gap() {
    close(g(0, 1).total(), 30.0);
}
#[test]
fn exact_gap_between_variable_rows() {
    let a = g(0, 100);
    for i in 0..99 {
        close(a.top(i + 1) - a.top(i), rows(i as u64, 1)[0].height + 8.0);
    }
}
#[test]
fn total_is_measured_sum() {
    close(
        g(0, 100).total(),
        rows(0, 100).iter().map(|r| r.height).sum::<f32>() + 99.0 * 8.0,
    );
}
#[test]
fn partial_first_row_is_visible() {
    assert_eq!(g(0, 50).visible(15.0, 10.0, 0.0), 0..1);
}
#[test]
fn range_spans_rows() {
    assert_eq!(g(0, 50).visible(15.0, 55.0, 0.0), 0..2);
}
#[test]
fn exact_boundary_does_not_include_previous_row() {
    assert_eq!(g(0, 50).visible(38.0, 1.0, 0.0), 1..2);
}
#[test]
fn overscan_is_bounded() {
    assert!(g(0, 10000).visible(50000.0, 600.0, 300.0).len() < 30);
}
#[test]
fn anchor_round_trip() {
    let a = g(0, 100);
    for y in (0..7000).step_by(13) {
        close(
            a.restore(a.anchor(y as f32).unwrap(), 600.0).unwrap(),
            (y as f32).min(a.max_offset(600.0)),
        );
    }
}
#[test]
fn prepend_preserves_visible_pixel() {
    let a = g(40, 80);
    let b = g(20, 100);
    let x = a.anchor(500.0).unwrap();
    let y = a.reconcile(&b, 500.0, 600.0, 600.0, true);
    assert_eq!(b.anchor(y), Some(x));
}
#[test]
fn append_while_reading_does_not_move() {
    let a = g(0, 80);
    close(a.reconcile(&g(0, 100), 500.0, 600.0, 600.0, true), 500.0);
}
#[test]
fn append_follows_only_at_bottom() {
    let a = g(0, 80);
    let b = g(0, 100);
    close(
        a.reconcile(&b, a.max_offset(600.0), 600.0, 600.0, true),
        b.max_offset(600.0),
    );
}
#[test]
fn follow_can_be_disabled() {
    let a = g(0, 80);
    close(
        a.reconcile(&g(0, 100), a.max_offset(600.0), 600.0, 600.0, false),
        a.max_offset(600.0),
    );
}
#[test]
fn eviction_above_preserves_anchor() {
    let a = g(0, 100);
    let b = g(20, 80);
    let y = a.top(40) + 17.0;
    assert_eq!(
        b.anchor(a.reconcile(&b, y, 600.0, 600.0, true)),
        a.anchor(y)
    );
}
#[test]
fn eviction_below_preserves_anchor() {
    let a = g(0, 100);
    close(a.reconcile(&g(0, 80), 500.0, 600.0, 600.0, true), 500.0);
}
#[test]
fn reflow_above_preserves_anchor() {
    let a = g(0, 100);
    let mut r = rows(0, 100);
    r[..10].iter_mut().for_each(|r| r.height *= 2.0);
    let b = Geometry::new(r, 8.0);
    let y = a.top(20) + 12.0;
    assert_eq!(
        b.anchor(a.reconcile(&b, y, 600.0, 600.0, true)),
        a.anchor(y)
    );
}
#[test]
fn shrink_anchor_row_clamps_within_row() {
    let a = g(0, 100);
    let mut r = rows(0, 100);
    r[20].height = 20.0;
    let b = Geometry::new(r, 8.0);
    let y = a.top(20) + 100.0;
    let new = a.reconcile(&b, y, 600.0, 600.0, false);
    close(new, b.top(20) + 20.0);
}
#[test]
fn resize_at_bottom_stays_at_bottom() {
    let a = g(0, 100);
    close(
        a.reconcile(&a, a.max_offset(600.0), 600.0, 300.0, true),
        a.max_offset(300.0),
    );
}
#[test]
fn resize_while_reading_preserves_anchor() {
    let a = g(0, 100);
    close(a.reconcile(&a, 500.0, 600.0, 300.0, true), 500.0);
}
#[test]
fn very_tall_row_covers_viewport() {
    let a = Geometry::new(
        vec![Row {
            id: 0,
            height: 100000.0,
        }],
        8.0,
    );
    assert_eq!(a.visible(90000.0, 500.0, 0.0), 0..1);
}
#[test]
fn short_list_cannot_scroll() {
    close(g(0, 1).max_offset(600.0), 0.0);
}
#[test]
fn repeated_sliding_window_round_trip() {
    let mut a = g(1000, 100);
    let mut y = a.top(50) + 7.0;
    let anchor = a.anchor(y);
    for start in (970..1000).rev().chain(970..1001) {
        let b = g(start, 100);
        y = a.reconcile(&b, y, 600.0, 600.0, false);
        assert_eq!(b.anchor(y), anchor);
        a = b;
    }
}
