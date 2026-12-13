//! Local recording hosts and headless input; never contacts a provider.
use crate::traits::*;
use chrono::{DateTime, Utc};
use egui::{Event, Pos2, Rect, Shape, Vec2};
use std::sync::Arc;

#[derive(Debug, PartialEq)]
pub enum Action {
    Submit(String),
    Stop,
    Load(String),
    Create(String, Option<String>),
    Delete(String),
    Rename(String, String),
    Workspace(String),
    Model(String),
    Prompt(Option<String>),
    Toggle,
    New,
    ShowRename(String),
    Hide,
}
#[derive(Default)]
pub struct Host {
    pub actions: Vec<Action>,
}
impl UiActions for Host {
    fn submit_message(&mut self, s: String) {
        self.actions.push(Action::Submit(s));
    }
    fn stop_processing(&mut self) {
        self.actions.push(Action::Stop);
    }
    fn load_session(&mut self, s: &str) {
        self.actions.push(Action::Load(s.into()));
    }
    fn create_session(&mut self, s: String, p: Option<String>) {
        self.actions.push(Action::Create(s, p));
    }
    fn delete_session(&mut self, s: &str) {
        self.actions.push(Action::Delete(s.into()));
    }
    fn rename_session(&mut self, s: &str, n: String) {
        self.actions.push(Action::Rename(s.into(), n));
    }
    fn select_workspace(&mut self, s: &str) {
        self.actions.push(Action::Workspace(s.into()));
    }
    fn select_model(&mut self, s: &str) {
        self.actions.push(Action::Model(s.into()));
    }
    fn set_system_prompt(&mut self, s: Option<String>) {
        self.actions.push(Action::Prompt(s));
    }
    fn toggle_system_prompt(&mut self) {
        self.actions.push(Action::Toggle);
    }
    fn show_new_session_dialog(&mut self) {
        self.actions.push(Action::New);
    }
    fn show_rename_dialog(&mut self, s: String) {
        self.actions.push(Action::ShowRename(s));
    }
    fn hide_dialogs(&mut self) {
        self.actions.push(Action::Hide);
    }
    fn get_sessions(&self) -> Vec<Arc<dyn SessionListItem>> {
        vec![Arc::new(Session::default())]
    }
}
pub struct Message {
    pub text: String,
    pub user: bool,
    pub stamp: i64,
}
impl MessageView for Message {
    fn content(&self) -> &str {
        &self.text
    }
    fn is_user(&self) -> bool {
        self.user
    }
    fn timestamp(&self) -> DateTime<Utc> {
        DateTime::from_timestamp(self.stamp, 0).unwrap()
    }
    fn command(&self) -> Option<&str> {
        None
    }
}
pub fn message(text: &str, user: bool) -> Arc<dyn MessageView> {
    Arc::new(Message {
        text: text.into(),
        user,
        stamp: 1_700_000_000,
    })
}
pub struct Session {
    pub id: String,
    pub messages: Vec<Arc<dyn MessageView>>,
    pub summary: bool,
}
impl Default for Session {
    fn default() -> Self {
        Self {
            id: "session-123".into(),
            messages: vec![],
            summary: false,
        }
    }
}
impl SessionView for Session {
    fn id(&self) -> &str {
        &self.id
    }
    fn name(&self) -> &str {
        "Local chat"
    }
    fn messages(&self) -> Vec<Arc<dyn MessageView>> {
        self.messages.clone()
    }
    fn system_prompt(&self) -> Option<&str> {
        Some("Be precise")
    }
    fn json_summary(&self) -> Option<Arc<dyn JsonSummaryView>> {
        self.summary.then(|| Arc::new(Summary) as _)
    }
}
impl SessionListItem for Session {
    fn id(&self) -> &str {
        &self.id
    }
    fn name(&self) -> &str {
        "Local chat"
    }
    fn message_count(&self) -> usize {
        self.messages.len()
    }
    fn created_at(&self) -> DateTime<Utc> {
        DateTime::from_timestamp(1_700_000_000, 0).unwrap()
    }
    fn updated_at(&self) -> DateTime<Utc> {
        self.created_at()
    }
    fn hidden(&self) -> bool {
        false
    }
}
pub struct Summary;
impl JsonSummaryView for Summary {
    fn turn_count(&self) -> usize {
        2
    }
    fn total_tokens(&self) -> u64 {
        30
    }
    fn estimated_cost(&self) -> Option<f64> {
        Some(0.01)
    }
    fn model(&self) -> &str {
        "tiny"
    }
    fn to_full_json(&self) -> String {
        r#"{"response_count":2,"model":"tiny","total_input_tokens":10,"total_output_tokens":20,"total_cost_usd":0.01,"turn_history":[{"ok":true},"done"]}"#.into()
    }
}
pub struct Provider;
impl ProviderInfo for Provider {
    fn display_name(&self) -> &str {
        "Local fixture"
    }
    fn provider_key(&self) -> &str {
        "fixture"
    }
}
pub struct Processing(pub bool);
impl ProcessingState for Processing {
    fn is_processing(&self) -> bool {
        self.0
    }
    fn is_local_processing(&self) -> bool {
        self.0
    }
}
pub struct Catalog(pub String);
impl Default for Catalog {
    fn default() -> Self {
        Self("tiny".into())
    }
}
impl ModelCatalog for Catalog {
    fn available_models(&self) -> Vec<(&'static str, &'static str)> {
        vec![("tiny", "Tiny model"), ("large", "Large model")]
    }
    fn selected_model_id(&self) -> &str {
        &self.0
    }
    fn select_model(&mut self, s: &str) {
        self.0 = s.into();
    }
}
pub struct Workspaces(pub Option<String>);
impl WorkspaceList for Workspaces {
    fn workspaces(&self) -> Vec<String> {
        vec!["/fixture/alpha".into(), "/fixture/beta".into()]
    }
    fn selected(&self) -> Option<&str> {
        self.0.as_deref()
    }
    fn select(&mut self, s: &str) {
        self.0 = Some(s.into());
    }
}

pub struct Harness {
    pub ctx: egui::Context,
    pub texts: Vec<(String, Rect)>,
    pub copied: String,
    pub width: f32,
    pub(crate) time: f64,
}
impl Default for Harness {
    fn default() -> Self {
        Self {
            ctx: Default::default(),
            texts: vec![],
            copied: String::new(),
            width: 1000.,
            time: 0.,
        }
    }
}
impl Harness {
    pub fn frame(&mut self, events: Vec<Event>, mut render: impl FnMut(&egui::Context)) {
        self.time += 0.1;
        let out = self.ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(self.width, 1000.),
                )),
                time: Some(self.time),
                events,
                ..Default::default()
            },
            |ctx| render(ctx),
        );
        self.copied = out.platform_output.copied_text;
        self.texts.clear();
        fn collect(s: &Shape, texts: &mut Vec<(String, Rect)>) {
            match s {
                Shape::Text(t) => texts.push((
                    t.galley.text().to_string(),
                    Rect::from_min_size(t.pos, t.galley.size()),
                )),
                Shape::Vec(v) => {
                    for s in v {
                        collect(s, texts);
                    }
                }
                _ => (),
            }
        }
        for s in out.shapes {
            collect(&s.shape, &mut self.texts);
        }
    }
    pub fn ui(&mut self, events: Vec<Event>, mut render: impl FnMut(&mut egui::Ui)) {
        self.frame(events, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| render(ui));
        });
    }
    pub fn pos(&self, label: &str) -> Pos2 {
        self.texts
            .iter()
            .find(|(t, _)| t == label)
            .unwrap_or_else(|| panic!("missing {label:?}: {:?}", self.texts))
            .1
            .center()
    }
    pub fn has(&self, label: &str) -> bool {
        self.texts.iter().any(|(t, _)| t.contains(label))
    }
    pub fn click(&mut self, label: &str, mut render: impl FnMut(&egui::Context)) {
        let pos = self.pos(label);
        for pressed in [true, false] {
            self.frame(
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
                &mut render,
            );
        }
    }
    pub fn click_ui(&mut self, label: &str, mut render: impl FnMut(&mut egui::Ui)) {
        self.click(label, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| render(ui));
        });
    }
}

#[derive(Default)]
pub struct HeightStore(
    pub std::collections::HashMap<String, std::collections::HashMap<u32, HeightCacheEntry>>,
);
impl HeightCacheStore for HeightStore {
    fn save(&mut self, id: &str, widths: std::collections::HashMap<u32, HeightCacheEntry>) {
        self.0.insert(id.into(), widths);
    }
    fn load(&mut self, id: &str) -> Option<std::collections::HashMap<u32, HeightCacheEntry>> {
        self.0.get(id).cloned()
    }
}

pub struct TranscriptMessage {
    pub content: String,
    pub is_user: bool,
    pub timestamp: DateTime<Utc>,
    pub command: Option<String>,
    pub retrieved_memory: Option<String>,
}

impl MessageView for TranscriptMessage {
    fn content(&self) -> &str {
        &self.content
    }
    fn is_user(&self) -> bool {
        self.is_user
    }
    fn timestamp(&self) -> DateTime<Utc> {
        self.timestamp
    }
    fn command(&self) -> Option<&str> {
        self.command.as_deref()
    }
    fn retrieved_memory(&self) -> Option<&str> {
        self.retrieved_memory.as_deref()
    }
}
