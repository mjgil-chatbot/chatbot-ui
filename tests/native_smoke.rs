//! Invoke the real native entry on the process main thread without a provider.
//! In a headless Linux builder, successful error reporting is the capability gate.
use chatbot_ui::*;
use std::sync::Arc;
struct Local;
impl ProviderInfo for Local {
    fn display_name(&self) -> &str {
        "Local smoke"
    }
    fn provider_key(&self) -> &str {
        "local"
    }
}
impl ProcessingState for Local {
    fn is_processing(&self) -> bool {
        false
    }
    fn is_local_processing(&self) -> bool {
        false
    }
}
impl UiActions for Local {
    fn submit_message(&mut self, _: String) {}
    fn stop_processing(&mut self) {}
    fn load_session(&mut self, _: &str) {}
    fn create_session(&mut self, _: String, _: Option<String>) {}
    fn delete_session(&mut self, _: &str) {}
    fn rename_session(&mut self, _: &str, _: String) {}
    fn select_workspace(&mut self, _: &str) {}
    fn select_model(&mut self, _: &str) {}
    fn set_system_prompt(&mut self, _: Option<String>) {}
    fn toggle_system_prompt(&mut self) {}
    fn show_new_session_dialog(&mut self) {}
    fn show_rename_dialog(&mut self, _: String) {}
    fn hide_dialogs(&mut self) {}
    fn get_sessions(&self) -> Vec<Arc<dyn SessionListItem>> {
        vec![]
    }
}
fn main() {
    let has_display = ["DISPLAY", "WAYLAND_DISPLAY"].iter().any(|key| {
        std::env::var_os(key)
            .map(|value| !value.is_empty())
            .unwrap_or(false)
    });
    if cfg!(target_os = "linux") && !has_display {
        let result = run(ChatbotUiArgs {
            session: None,
            provider: Arc::new(Local),
            model_catalog: None,
            processing: Arc::new(Local),
            workspaces: None,
            actions: Local,
        });
        match result {
            Err(error) => {
                let text = error.to_string();
                assert!(
                    text.contains("DISPLAY")
                        || text.contains("display")
                        || text.contains("XdgRuntimeDir"),
                    "unexpected native error: {text}"
                );
                println!("Native display unavailable (real entry attempted): {text}");
            }
            Ok(()) => panic!("unexpected native launch without display"),
        }
    } else {
        println!(
            "Headless error-path probe skipped: display environment is present; interactive native smoke remains manual."
        );
    }
}
