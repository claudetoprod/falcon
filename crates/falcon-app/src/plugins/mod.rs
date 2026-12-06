mod library;
mod registry;
pub(crate) mod session;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak, mpsc};

use eframe::egui::{self, Pos2, Ui};
use falcon_library::Library;
use falcon_plugin_protocol::{HostMessage, WindowConfig, WindowMessage};
use serde_json::Value;

use self::library::{Navigation, Reply, dispatch, identity};
use self::registry::{Project, Registry};
use self::session::Session;
use crate::app::{App, Shared, lock};
use crate::icons as ic;
use crate::locale::{tr, trf};
use crate::logic::Scope;
use crate::shortcuts::Command;
use crate::ui::widgets::icon_button;

enum Action {
    Import,
    Open(String),
    Remove(String),
}

struct Binding {
    library: Weak<Mutex<Library>>,
    hidden_folders: HashSet<String>,
    generation: u64,
}

impl Binding {
    fn matches(&self, library: Option<&Shared>) -> bool {
        library.is_some_and(|current| std::ptr::eq(self.library.as_ptr(), Arc::as_ptr(current)))
    }
}

#[derive(Default)]
pub(crate) struct State {
    registry: Option<Result<Registry, String>>,
    action: Option<Action>,
    toggle_menu: bool,
    windows: Vec<(String, Session)>,
    binding: Option<Binding>,
    generation: u64,
}

impl State {
    fn registry(&mut self) -> Result<&mut Registry, &str> {
        self.registry
            .get_or_insert_with(Registry::load)
            .as_mut()
            .map_err(|error| error.as_str())
    }

    pub(crate) fn close_all(&mut self) {
        self.windows.clear();
        self.binding = None;
        self.toggle_menu = false;
    }

    pub(crate) fn close_gracefully(&mut self) {
        Session::finish(self.windows.drain(..).map(|(_, session)| session));
        self.close_all();
    }

    pub(crate) fn toggle_menu(&mut self) {
        self.toggle_menu = !self.toggle_menu;
    }

    pub(crate) fn active_workspace_changed(&mut self, library: Option<&Shared>) {
        if self.binding.as_ref().is_some_and(|b| !b.matches(library)) {
            self.close_all();
        }
    }

    fn bind(&mut self, shared: &Shared, hidden_folders: HashSet<String>) -> u64 {
        self.active_workspace_changed(Some(shared));
        if let Some(binding) = &mut self.binding {
            if hidden_folders.is_subset(&binding.hidden_folders) {
                binding.hidden_folders = hidden_folders;
                return binding.generation;
            }
            self.close_all();
        }
        self.generation += 1;
        self.binding = Some(Binding {
            library: Arc::downgrade(shared),
            hidden_folders,
            generation: self.generation,
        });
        self.generation
    }
}

impl App {
    pub(crate) fn plugins_button(&mut self, ui: &mut Ui, center: Pos2) {
        let tip = self
            .shortcuts
            .tooltip(ui.ctx(), tr("Plugins"), Command::PluginsPanel);
        let button = icon_button(ui, center, ic::PUZZLE_PIECE, 18.0, true, &tip);
        if std::mem::take(&mut self.plugins.toggle_menu) {
            egui::Popup::toggle_id(ui.ctx(), egui::Popup::default_response_id(&button));
        }
        egui::Popup::menu(&button).show(|ui| {
            let projects = match self.plugins.registry() {
                Ok(registry) => registry.projects(),
                Err(error) => {
                    ui.label(error);
                    return;
                }
            };
            let mut action = None;
            if ui.button(tr("Import Local Project…")).clicked() {
                action = Some(Action::Import);
            }
            if !projects.is_empty() {
                ui.separator();
                for project in projects {
                    if ui.button(&project.manifest.name).clicked() {
                        action = Some(Action::Open(project.manifest.id.clone()));
                    }
                }
                ui.separator();
                ui.menu_button(tr("Remove Local Project"), |ui| {
                    for project in projects {
                        if ui.button(&project.manifest.name).clicked() {
                            action = Some(Action::Remove(project.manifest.id.clone()));
                        }
                    }
                });
            }
            if action.is_some() {
                self.plugins.action = action;
                ui.close();
            }
        });
    }

    pub(crate) fn plugins_tick(&mut self) {
        if self.lock.is_locked() {
            self.plugins.close_all();
            self.plugins.action = None;
            return;
        }
        if self.quit.allowed {
            self.plugins.action = None;
            return;
        }

        let mut open = None;
        match self.plugins.action.take() {
            Some(Action::Import) => self.import_local_plugin(),
            Some(Action::Remove(id)) => self.remove_local_plugin(&id),
            Some(Action::Open(id)) => open = Some(id),
            None => {}
        }
        if open.is_none() && self.plugins.windows.is_empty() {
            return;
        }

        let Some(shared) = self.ws.lib.clone() else {
            self.plugins.close_all();
            return;
        };
        let lib = lock(&shared);
        // The HTTP API can replace the Library inside this mutex before the app
        // moves it into its own workspace.
        if self.ws.root.as_deref() != Some(lib.root()) {
            self.plugins.close_all();
            return;
        }
        let hidden = crate::organize::hidden_folders(&lib.metadata.folders, &self.ws.org.unlocked);
        let generation = self.plugins.bind(&shared, hidden);
        let mut windows = std::mem::take(&mut self.plugins.windows);
        windows.retain_mut(|(_, session)| self.poll_plugin(session, &lib, generation));
        self.plugins.windows = windows;

        if let Some(id) = open
            && let Err(error) = self.open_local_plugin(&id, &lib, generation)
        {
            self.plugin_error(tr("Could not open plugin"), &error);
        }
    }

    fn import_local_plugin(&mut self) {
        let Some(folder) = crate::dialog_owner::file_dialog()
            .set_title(tr("Import Local Project"))
            .pick_folder()
        else {
            return;
        };
        match self
            .plugins
            .registry()
            .map_err(str::to_owned)
            .and_then(|r| r.import(&folder))
        {
            Ok(()) => {
                self.flash(tr("Local plugin project imported"));
                self.ctx.request_repaint();
            }
            Err(error) => self.plugin_error(tr("Could not import plugin"), &error),
        }
    }

    fn remove_local_plugin(&mut self, id: &str) {
        match self
            .plugins
            .registry()
            .map_err(str::to_owned)
            .and_then(|r| r.remove(id))
        {
            Ok(()) => {
                if let Some(index) = self.plugins.windows.iter().position(|(key, _)| key == id) {
                    Session::finish([self.plugins.windows.remove(index).1]);
                }
                self.flash(tr("Local plugin project removed"));
                self.ctx.request_repaint();
            }
            Err(error) => self.plugin_error(tr("Could not remove plugin"), &error),
        }
    }

    fn open_local_plugin(
        &mut self,
        id: &str,
        lib: &Library,
        generation: u64,
    ) -> Result<(), String> {
        if let Some(index) = self.plugins.windows.iter().position(|(key, _)| key == id) {
            if self.plugins.windows[index].1.send(HostMessage::Show) {
                return Ok(());
            }
            self.plugins.windows.remove(index);
        }

        let registry = self.plugins.registry()?;
        let registered = registry
            .projects()
            .iter()
            .find(|p| p.manifest.id == id)
            .ok_or_else(|| tr("This local plugin project is no longer registered").to_string())?;
        let Project { root, manifest } = Project::read(&registered.root)?;
        if root != registered.root {
            return Err(
                tr("The plugin folder changed. Remove the project and import it again.").into(),
            );
        }
        if manifest.id != id {
            return Err(
                tr("The plugin ID changed. Remove the project and import it again.").into(),
            );
        }
        let window = &manifest.main;
        let config = WindowConfig {
            entry: PathBuf::from(&window.url),
            title: manifest.name.clone(),
            width: window.width,
            height: window.height,
            min_width: window.min_width,
            min_height: window.min_height,
        };
        let storage_dir = registry.storage_dir(id);
        std::fs::create_dir_all(&storage_dir).map_err(|error| error.to_string())?;
        let init = HostMessage::Init {
            root,
            config,
            generation,
            library: identity(lib),
            storage_dir,
            manifest: serde_json::to_value(&manifest).map_err(|error| error.to_string())?,
        };
        let session = Session::spawn(manifest.name, init, &self.ctx).map_err(|e| e.to_string())?;
        self.plugins.windows.push((id.to_string(), session));
        Ok(())
    }

    fn poll_plugin(&mut self, session: &mut Session, lib: &Library, generation: u64) -> bool {
        // A busy window must leave time for Falcon to draw and process input.
        for _ in 0..8 {
            match session.incoming.try_recv() {
                Ok(Ok(WindowMessage::Ready)) => session.ready = true,
                Ok(Ok(WindowMessage::Closed)) => return false,
                Ok(Ok(WindowMessage::Diagnostic { message })) => {
                    session.reported_error = true;
                    self.plugin_error(&session.name, &message);
                }
                Ok(Ok(WindowMessage::Call {
                    id,
                    generation: requested,
                    method,
                    args,
                })) => {
                    let result = if requested == generation {
                        self.plugin_call(lib, &method, &args)
                    } else {
                        Err(tr("The active library changed").into())
                    };
                    let response = match result {
                        Ok(result) => HostMessage::Result { id, result },
                        Err(message) => HostMessage::Error { id, message },
                    };
                    if !session.send(response) {
                        return false;
                    }
                }
                Ok(Err(error)) => {
                    self.plugin_error(&session.name, &error.to_string());
                    return false;
                }
                Err(mpsc::TryRecvError::Empty) => return true,
                Err(mpsc::TryRecvError::Disconnected) => {
                    if !session.ready && !session.reported_error {
                        let Some(error) = session.startup_error() else {
                            self.ctx
                                .request_repaint_after(std::time::Duration::from_millis(20));
                            return true;
                        };
                        self.plugin_error(&session.name, error);
                    }
                    return false;
                }
            }
        }
        self.ctx.request_repaint();
        true
    }

    fn plugin_call(&mut self, lib: &Library, method: &str, args: &Value) -> Result<Value, String> {
        match dispatch(
            Some(lib),
            self.lock.is_locked(),
            &self.ws.org.unlocked,
            &self.ws.selected,
            method,
            args,
        )? {
            Reply::Value(value) => Ok(value),
            Reply::Navigate(navigation) => {
                if self.any_modal_open() {
                    return Err(tr("Close the open Falcon dialog first").into());
                }
                Ok(Value::Bool(self.plugin_navigate(lib, navigation)))
            }
        }
    }

    fn plugin_navigate(&mut self, lib: &Library, navigation: Navigation) -> bool {
        match navigation {
            Navigation::OpenAll { sort_recent } => {
                self.ws.viewer = None;
                self.go(Scope::All);
                if sort_recent {
                    self.ws.sort = falcon_library::search::OrderBy::Import;
                    self.ws.increase = true;
                }
            }
            Navigation::OpenItem {
                id,
                new_window: true,
            } => {
                let count = self.preview.len();
                self.open_preview_items(lib, &[id]);
                if self.preview.len() == count {
                    return false;
                }
                crate::dock::bring_to_front();
                self.ctx.request_repaint();
                return true;
            }
            Navigation::OpenItem {
                id,
                new_window: false,
            } => {
                self.open_item_location(&id, None);
            }
            Navigation::OpenFolder(id) => {
                self.ws.viewer = None;
                self.go(Scope::Folder(id));
            }
            Navigation::OpenSmartFolder(id) => {
                self.ws.viewer = None;
                self.go(Scope::Smart(id));
            }
            Navigation::SelectItems(ids) => {
                self.ws.viewer = None;
                self.ws.anchor = ids.first().cloned();
                self.ws.scroll_to = self.ws.anchor.clone();
                self.ws.selected = ids;
            }
        }
        self.show_falcon(&self.ctx.clone(), false);
        true
    }

    fn plugin_error(&mut self, plugin: &str, error: &str) {
        self.flash_error(trf(
            "{plugin}: {error}",
            &[("plugin", &plugin), ("error", &error)],
        ));
        self.ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_and_permission_changes_invalidate_plugin_bindings() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Test.library");
        let first = Arc::new(Mutex::new(Library::create(&path).unwrap()));
        let second = Arc::new(Mutex::new(Library::open(&path).unwrap()));
        let mut state = State::default();
        let hidden = HashSet::from([String::from("private")]);

        let generation = state.bind(&first, hidden.clone());
        assert_eq!(state.bind(&first, HashSet::new()), generation);
        let relocked = state.bind(&first, hidden.clone());
        assert_ne!(relocked, generation);

        state.active_workspace_changed(Some(&second));
        assert!(state.binding.is_none());
        assert_ne!(state.bind(&second, hidden), relocked);
        state.active_workspace_changed(None);
        assert!(state.binding.is_none());
    }
}
