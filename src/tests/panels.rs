use crate::{test_support::*, *};
use egui::{Event, Key, Modifiers};

#[test]
fn composer_buttons_focus_keyboard_and_disabled_controls() {
    for width in [200., 900.] {
        let mut h = Harness {
            width,
            ..Default::default()
        };
        let mut host = Host::default();
        let mut text = "hello 世界".to_string();
        let mut focus = true;
        let mut render = |ui: &mut egui::Ui| {
            let s = main_panel::input::render_input_area(
                ui, &mut text, &mut focus, &mut host, true, false,
            );
            assert!(s.rect.is_finite());
        };
        h.ui(vec![], &mut render);
        h.click_ui("Send", &mut render);
        assert_eq!(host.actions, [Action::Submit("hello 世界".into())]);
        assert!(text.is_empty());
        assert!(!focus);
        for processing in [false, true] {
            host.actions.clear();
            text = "retained".into();
            let mut render = |ui: &mut egui::Ui| {
                main_panel::input::render_input_area(
                    ui, &mut text, &mut focus, &mut host, false, processing,
                );
            };
            h.ui(vec![], &mut render);
            h.click_ui("Send", &mut render);
            assert!(host.actions.is_empty());
            assert_eq!(text, "retained");
        }
    }
    let mut h = Harness::default();
    let mut calls = 0;
    let enter = |modifiers| Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    h.frame(vec![enter(Modifiers::NONE)], |ctx| {
        main_panel::input::handle_global_input(ctx, "draft", true, || calls += 1)
    });
    assert_eq!(calls, 0);
    for modifiers in [Modifiers::NONE, Modifiers::SHIFT, Modifiers::CTRL] {
        h.frame(vec![enter(modifiers)], |ctx| {
            ctx.memory_mut(|m| m.request_focus(egui::Id::new("main_chat_input")));
            main_panel::input::handle_global_input(ctx, "draft", true, || calls += 1)
        });
        h.frame(
            vec![Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers,
            }],
            |_| {},
        );
    }
    assert_eq!(calls, 3); // Current public handler accepts modified Enter as well.
    h.frame(vec![enter(Modifiers::NONE)], |ctx| {
        ctx.memory_mut(|m| m.request_focus(egui::Id::new("main_chat_input")));
        main_panel::input::handle_global_input(ctx, "draft", false, || calls += 1)
    });
    assert_eq!(calls, 3);
    let input = main_panel::input::InputState::default();
    assert!(input.input_text.is_empty() && input.input_history_index.is_none());
}

#[test]
fn composer_text_input_is_retained_until_send() {
    let mut h = Harness::default();
    let mut host = Host::default();
    let mut text = String::new();
    let mut focus = true;
    let mut render = |ui: &mut egui::Ui| {
        main_panel::input::render_input_area(ui, &mut text, &mut focus, &mut host, true, false);
    };
    h.ui(vec![], &mut render);
    h.ui(vec![Event::Text("typed λ".into())], &mut render);
    h.click_ui("Send", &mut render);
    assert_eq!(host.actions, [Action::Submit("typed λ".into())]);
}

#[test]
fn dialogs_confirm_cancel_and_missing_id_preserve_drafts() {
    for prompt in ["  ", "system λ"] {
        let mut h = Harness::default();
        let mut host = Host::default();
        let mut s = DialogState {
            show_new_session_dialog: true,
            new_session_name: "".into(),
            system_prompt_text: prompt.into(),
            ..Default::default()
        };
        let mut render = |ctx: &egui::Context| render_new_session_dialog(ctx, &mut host, &mut s);
        h.frame(vec![], &mut render);
        h.frame(vec![], &mut render);
        h.click("Create", &mut render);
        assert_eq!(
            host.actions,
            [Action::Create(
                "".into(),
                (!prompt.trim().is_empty()).then(|| prompt.into())
            )]
        );
        assert!(!s.show_new_session_dialog); // Host validates names; the UI forwards drafts verbatim.
        host.actions.clear();
        s.show_new_session_dialog = true;
        s.new_session_name = "keep".into();
        let mut render = |ctx: &egui::Context| render_new_session_dialog(ctx, &mut host, &mut s);
        h.frame(vec![], &mut render);
        h.click("Cancel", &mut render);
        assert!(host.actions.is_empty());
        assert_eq!(s.new_session_name, "keep");
    }
    for id in [None, Some("session-123".into())] {
        let mut h = Harness::default();
        let mut host = Host::default();
        let mut s = DialogState {
            show_rename_dialog: true,
            rename_session_id: id.clone(),
            rename_session_name: "renamed".into(),
            ..Default::default()
        };
        let mut render = |ctx: &egui::Context| render_rename_session_dialog(ctx, &mut host, &mut s);
        h.frame(vec![], &mut render);
        h.frame(vec![], &mut render);
        h.click("Rename", &mut render);
        assert_eq!(
            host.actions,
            id.map(|id| vec![Action::Rename(id, "renamed".into())])
                .unwrap_or_default()
        );
        assert!(!s.show_rename_dialog);
        host.actions.clear();
        s.show_rename_dialog = true;
        let mut render = |ctx: &egui::Context| render_rename_session_dialog(ctx, &mut host, &mut s);
        h.frame(vec![], &mut render);
        h.click("Cancel", &mut render);
        assert!(host.actions.is_empty());
        assert_eq!(s.rename_session_name, "renamed");
    }
}

#[test]
fn sidebar_select_rename_delete_and_new_emit_separate_actions() {
    let mut h = Harness::default();
    let mut host = Host::default();
    let sessions = host.get_sessions();
    let mut s = side_panel::SidePanelState::default();
    let mut render = |ui: &mut egui::Ui| {
        side_panel::render(ui, &sessions, Some("session-123"), &mut host, &mut s)
    };
    h.ui(vec![], &mut render);
    h.click_ui("+ New Chat", &mut render);
    assert_eq!(host.actions, [Action::New]);
    host.actions.clear();
    let mut render = |ui: &mut egui::Ui| side_panel::render(ui, &sessions, None, &mut host, &mut s);
    h.ui(vec![], &mut render);
    h.click_ui("Local chat (0)", &mut render);
    h.click_ui("Local chat (0)", &mut render);
    assert!(host.actions.contains(&Action::Load("session-123".into())));
    assert!(
        host.actions
            .contains(&Action::ShowRename("session-123".into()))
    );
    host.actions.clear();
    let mut render = |ui: &mut egui::Ui| side_panel::render(ui, &sessions, None, &mut host, &mut s);
    h.click_ui("🗑", &mut render);
    assert_eq!(host.actions, [Action::Delete("session-123".into())]);
}

#[test]
fn header_toggles_and_catalog_pickers_preserve_composer() {
    let mut h = Harness::default();
    let mut host = Host::default();
    let mut s = MainPanelState::default();
    s.input_text = "draft".into();
    let catalog = Catalog::default();
    let workspaces = Workspaces(None);
    let session: Arc<dyn SessionView> = Arc::new(Session::default());
    let mut render = |ui: &mut egui::Ui| {
        main_panel::header::render_header(
            ui,
            Some(&session),
            &Provider,
            Some(&catalog),
            Some(&workspaces),
            &mut host,
            &mut s,
        );
    };
    h.ui(vec![], &mut render);
    h.click_ui("Show System Prompt", &mut render);
    h.click_ui("Show JSON Summary", &mut render);
    h.click_ui("Hide System Prompt", &mut render);
    h.click_ui("Hide JSON Summary", &mut render);
    h.click_ui("Select workspace", &mut render);
    h.ui(vec![], &mut render);
    h.click_ui("beta", &mut render);
    // Retire the previous popup layer before clicking the control beneath it.
    h.ui(vec![], &mut render);
    h.click_ui("Tiny model", &mut render);
    h.ui(vec![], &mut render);
    h.click_ui("Large model", &mut render);
    assert_eq!(
        host.actions,
        [
            Action::Workspace("/fixture/beta".into()),
            Action::Model("large".into())
        ]
    );
    assert!(!s.show_system_prompt && !s.show_json_summary);
    assert_eq!(s.input_text, "draft");
    let mut render = |ui: &mut egui::Ui| {
        main_panel::header::render_header(
            ui,
            None,
            &Provider,
            Some(&Catalog("unknown".into())),
            Some(&Workspaces(Some("/fixture/alpha".into()))),
            &mut host,
            &mut s,
        );
    };
    h.ui(vec![], &mut render);
    assert!(h.has("No Session"));
    assert!(h.has("alpha"));
    assert!(h.has("unknown"));
}

#[test]
fn complete_app_frames_cover_empty_loaded_summary_and_processing() {
    for loaded in [false, true] {
        for processing in [false, true] {
            let mut app = ChatbotUiApp {
                session: loaded.then(|| {
                    Arc::new(Session {
                        messages: vec![message("hello", true), message("**answer**", false)],
                        summary: true,
                        ..Default::default()
                    }) as Arc<dyn SessionView>
                }),
                provider: Arc::new(Provider),
                model_catalog: Some(Arc::new(Catalog::default())),
                processing: Arc::new(Processing(processing)),
                workspaces: None,
                actions: Host::default(),
                message_state: Default::default(),
                dialog_state: Default::default(),
                panel_state: Default::default(),
                markdown_cache: Default::default(),
                copy_feedback: Default::default(),
            };
            app.panel_state.show_system_prompt = true;
            app.panel_state.system_prompt_dirty = true;
            app.panel_state.system_prompt_text = "precision".into();
            app.panel_state.show_json_summary = true;
            let mut h = Harness::default();
            h.frame(vec![], |ctx| app.render_frame(ctx));
            h.frame(vec![], |ctx| app.render_frame(ctx));
            assert_eq!(
                app.actions.actions,
                [Action::Prompt(Some("precision".into()))]
            );
            assert!(!app.panel_state.system_prompt_dirty);
            assert_eq!(app.panel_state.current_json_summary_full.is_some(), loaded);
            assert!(h.has("Chat Sessions"));
            assert!(h.has("System Prompt:"));
        }
    }
    for json in [
        Summary.to_full_json(),
        "[]".into(),
        "invalid".into(),
        "{}".into(),
        r#"{"total_cost_usd":0}"#.into(),
    ] {
        let mut h = Harness::default();
        h.ui(vec![], |ui| {
            let r = main_panel::summary::render_json_summary_area(ui, &json);
            assert!(r.is_finite());
        });
        assert!(h.has("Conversation Summary:"));
        if json == "invalid" {
            assert!(h.has("No conversation data"));
        }
        if json == "[]" {
            assert!(h.has("Summary: []"));
        }
        if json.contains("response_count") {
            assert!(h.has("Responses: 2"));
            assert!(h.has("Output: 20 tokens"));
            assert!(h.has("Turn 2:"));
        }
    }
}
