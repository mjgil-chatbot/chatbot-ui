use crate::{test_support::*, *};
use std::time::{Duration, Instant};

#[test]
fn message_copy_unicode_json_markdown_and_feedback_expiry() {
    for (content, user) in [
        ("hello 世界", true),
        ("**answer** with mcp__tool", false),
        (r#"{"items":[1,2]}"#, false),
        ("{broken", false),
    ] {
        let mut h = Harness::default();
        let m = message(content, user);
        let mut cache = tmc::egui::MarkdownCache::default();
        let mut feedback = CopyFeedback::default();
        let mut render = |ui: &mut egui::Ui| {
            assert!(render_message(ui, &m, &mut cache, &mut feedback).is_finite());
        };
        h.ui(vec![], &mut render);
        h.click_ui("📋 Copy", &mut render);
        assert_eq!(h.copied, content);
        h.ui(vec![], &mut render);
        assert!(h.has("✓ Copied"));
        assert!(feedback.get_and_cleanup(1_700_000_000_000));
        feedback
            .feedback
            .insert(1_700_000_000_000, Instant::now() - Duration::from_secs(3));
        assert!(!feedback.get_and_cleanup(1_700_000_000_000));
        assert!(feedback.feedback.is_empty());
        assert!(!feedback.get_and_cleanup(7));
    }
}

#[test]
fn virtualized_transcript_frames_remeasure_and_consume_scroll_override() {
    let mut state = MessageListState::default();
    let mut cache = tmc::egui::MarkdownCache::default();
    let mut feedback = CopyFeedback::default();
    for width in [220., 900.] {
        for n in [0, 1, 40, 2] {
            for processing in [false, true] {
                let session: Arc<dyn SessionView> = Arc::new(Session {
                    messages: (0..n)
                        .map(|i| {
                            message(
                                &format!("row {i} {}", "long content ".repeat(i % 5)),
                                i % 2 == 0,
                            )
                        })
                        .collect(),
                    ..Default::default()
                });
                let mut h = Harness {
                    width,
                    ..Default::default()
                };
                state.scroll_offset_override = Some(500.);
                h.ui(vec![], |ui| {
                    render_message_area(
                        ui,
                        &session,
                        &Processing(processing),
                        &mut cache,
                        &mut feedback,
                        &mut state,
                    )
                });
                // ScrollArea applies the requested offset before measuring and
                // clamping its contents. Paint the settled frame as well.
                h.ui(vec![], |ui| {
                    render_message_area(
                        ui,
                        &session,
                        &Processing(processing),
                        &mut cache,
                        &mut feedback,
                        &mut state,
                    )
                });
                assert_eq!(state.row_heights.len(), n);
                assert!(state.row_heights.iter().all(|h| h.is_finite() && *h >= 28.));
                assert_eq!(
                    state.scroll_offset_session_id.as_deref(),
                    Some("session-123")
                );
                assert!(state.scroll_offset_override.is_none());
                if n == 0 && processing {
                    assert!(h.has("Thinking..."));
                }
            }
        }
    }
    let mut h = Harness::default();
    h.ui(vec![], |ui| render_empty_message_area(ui, "empty"));
    assert!(!h.has("Thinking..."));
}

#[test]
fn ephemeral_state_cache_and_feedback_own_their_values() {
    let mut s = UiState::new();
    assert!(s.input_text.is_empty());
    assert!(s.get_cached_markdown("missing").is_none());
    s.cache_markdown(
        "a".into(),
        CachedMarkdown {
            html: "<p>λ</p>".into(),
            render_time_ms: 2.,
        },
    );
    let retained = s.get_cached_markdown("a").unwrap();
    s.cache_markdown(
        "a".into(),
        CachedMarkdown {
            html: "replacement".into(),
            render_time_ms: 1.,
        },
    );
    assert_eq!(retained.html, "<p>λ</p>");
    assert_eq!(s.get_cached_markdown("a").unwrap().html, "replacement");
    s.touch_copy_feedback("message".into());
    assert_eq!(s.copy_feedback.as_ref().unwrap().0, "message");
    s.clear_copy_feedback();
    assert!(s.copy_feedback.is_none());
}

#[test]
fn recording_host_and_height_store_keep_frames_and_sessions_separate() {
    let mut host = Host::default();
    host.submit_message("draft".into());
    let views = host.get_sessions();
    assert_eq!(views[0].id(), "session-123");
    assert_eq!(host.actions, [Action::Submit("draft".into())]);
    host.actions.clear();
    assert!(host.actions.is_empty());
    let mut store = HeightStore::default();
    assert!(store.load("missing").is_none());
    let entry = HeightCacheEntry {
        row_heights: vec![30., 50.],
        total_height: 80.,
        message_count: 2,
        updated_at: chrono::DateTime::from_timestamp(1_700_000_000, 0).unwrap(),
    };
    store.save("a", [(200, entry)].into_iter().collect());
    let mut loaded = store.load("a").unwrap();
    loaded.get_mut(&200).unwrap().row_heights[0] = 100.;
    assert_eq!(store.load("a").unwrap()[&200].row_heights, [30., 50.]);
    assert!(store.load("b").is_none());
}

#[test]
fn visible_content_and_width_changes_are_measured_again() {
    let mut state = MessageListState::new();
    let mut cache = tmc::egui::MarkdownCache::default();
    let mut feedback = CopyFeedback::new();
    let mut measure = |width, text: &str| {
        let session: Arc<dyn SessionView> = Arc::new(Session {
            messages: vec![message(text, true)],
            ..Default::default()
        });
        let mut h = Harness {
            width,
            ..Default::default()
        };
        h.ui(vec![], |ui| {
            render_message_area(
                ui,
                &session,
                &Processing(false),
                &mut cache,
                &mut feedback,
                &mut state,
            )
        });
        state.row_heights[0]
    };
    let short = measure(240., "short");
    let long = "word ".repeat(80);
    let narrow = measure(240., &long);
    let wide = measure(900., &long);
    assert!(narrow > short);
    assert!(narrow > wide);
    assert!(wide >= 28.);
}
