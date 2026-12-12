pub(crate) mod footer;
mod handoff;
mod home;
#[cfg(target_os = "linux")]
mod inline_linux;
mod library;
mod registry;
pub(crate) mod session;

use std::collections::HashSet;
use std::sync::{Arc, Mutex, Weak, mpsc};

use eframe::egui::{self, Pos2, Ui};
use falcon_library::{Library, model::Item};
use falcon_plugin_protocol::{HostMessage, WindowConfig, WindowMessage};
use serde_json::Value;

use self::library::{LibraryView, Navigation, Reply, dispatch, identity};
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
    OpenWindow(String),
    OpenForItem(String, ChosenItem),
    ToggleFooter(String),
    Remove(String),
}

struct ChosenItem {
    id: String,
    library: Weak<Mutex<Library>>,
}

struct Init {
    name: String,
    message: HostMessage,
    image_handoff: Option<handoff::Session>,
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
    home: home::Home,
    footer_id: Option<String>,
    handoff_clipboard: Option<arboard::Clipboard>,
}

impl State {
    fn registry(&mut self) -> Result<&mut Registry, &str> {
        self.registry
            .get_or_insert_with(Registry::load)
            .as_mut()
            .map_err(|error| error.as_str())
    }

    pub(crate) fn restore_footer(&mut self, id: Option<String>) {
        self.footer_id = id;
    }

    pub(crate) fn footer_id(&self) -> Option<&str> {
        self.footer_id.as_deref()
    }

    fn active_footer(&mut self) -> Option<(&str, &footer::Definition)> {
        let id = self.footer_id.as_deref()?;
        let registry = self
            .registry
            .get_or_insert_with(Registry::load)
            .as_ref()
            .ok()?;
        let project = registry
            .projects()
            .iter()
            .find(|project| project.manifest.id == id)?;
        Some((id, project.footer.as_ref()?))
    }

    fn toggle_footer(&mut self, id: &str) -> Result<(), String> {
        self.footer_id = if self.footer_id() == Some(id) {
            None
        } else {
            self.registry()?.reload_footer(id)?;
            Some(id.to_owned())
        };
        Ok(())
    }

    fn remove_project(&mut self, id: &str) -> Result<(), String> {
        self.registry()?.remove(id)?;
        if self.footer_id() == Some(id) {
            self.footer_id = None;
        }
        Ok(())
    }

    pub(crate) fn close_all(&mut self) {
        self.windows.clear();
        self.home.close();
        self.binding = None;
        self.toggle_menu = false;
    }

    pub(crate) fn detect_inline_support(&mut self, frame: &eframe::Frame) {
        self.home.supported = home::supported(frame);
    }

    pub(crate) fn hide_inline(&mut self, ctx: &egui::Context) {
        self.home.rect = None;
        if let Some(pane) = &mut self.home.pane
            && pane.show(None, ctx.theme() == egui::Theme::Dark).is_err()
        {
            self.home.close();
        }
    }

    fn home_project(&mut self) -> Option<&Project> {
        if !self.home.supported {
            return None;
        }
        let registry = self
            .registry
            .get_or_insert_with(Registry::load)
            .as_ref()
            .ok()?;
        let mut eligible = registry
            .projects()
            .iter()
            .filter(|project| project.is_home());
        if let Some(id) = &self.home.selected
            && let Some(project) = eligible.clone().find(|project| project.manifest.id == *id)
        {
            return Some(project);
        }
        eligible.next()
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
    pub(crate) fn plugin_item_menu(&mut self, ui: &mut Ui, lib: &Library, item: &Item) {
        if !handoff::eligible(item) || self.ws.scope == Scope::Trash {
            return;
        }
        let Some(library) = self.ws.lib.as_ref() else {
            return;
        };
        let Ok(registry) = self.plugins.registry() else {
            return;
        };
        let mut projects = registry
            .projects()
            .iter()
            .filter(|project| project.is_image_handoff());
        if projects.clone().next().is_none()
            || LibraryView::new(lib, &self.ws.org.unlocked, &[])
                .item(&item.id)
                .is_none()
        {
            return;
        }
        if let Some(project) = projects.find(|project| ui.button(&project.manifest.name).clicked())
        {
            self.plugins.action = Some(Action::OpenForItem(
                project.manifest.id.clone(),
                ChosenItem {
                    id: item.id.clone(),
                    library: Arc::downgrade(library),
                },
            ));
            ui.close();
        }
    }

    pub(crate) fn plugin_home_available(&mut self) -> bool {
        self.plugins.home_project().is_some()
    }

    pub(crate) fn plugin_footer(&mut self, ui: &mut Ui, lib: &Library) {
        if self.modes.presenting
            || self.lock.is_locked()
            || self.quit.allowed
            || self.ws.root.as_deref() != Some(lib.root())
            || self.plugins.footer_id().is_none()
        {
            return;
        }
        let combined = self.combined_title();
        let interactive = !self.any_modal_open();
        let Some((id, definition)) = self.plugins.active_footer() else {
            return;
        };
        let segments = definition.segments(
            lib,
            &self.ws.scope,
            combined,
            self.ws.viewer.as_deref(),
            &self.ws.org.unlocked,
        );
        if let Some(target) =
            crate::ui::plugin_footer::draw(ui, id, definition, segments, interactive)
        {
            self.ws.viewer = None;
            self.go(target);
        }
    }

    pub(crate) fn plugin_footer_key(&mut self, ctx: &egui::Context) {
        if self.modes.presenting || self.ws.lib.is_none() || self.plugins.action.is_some() {
            return;
        }
        let pressed = ctx.input(|input| {
            input.events.iter().any(|event| {
                let egui::Event::Key {
                    key: egui::Key::P,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } = event
                else {
                    return false;
                };
                modifiers.command
                    && modifiers.alt
                    && !modifiers.shift
                    && !(modifiers.mac_cmd && modifiers.ctrl)
                    && self.shortcuts.resolve(egui::Key::P, *modifiers).is_none()
            })
        });
        if !pressed {
            return;
        }
        let current = self.plugins.footer_id.clone();
        let Ok(registry) = self.plugins.registry() else {
            return;
        };
        let mut options = registry
            .projects()
            .iter()
            .filter(|project| project.footer.is_some());
        let active =
            current.and_then(|id| options.clone().find(|project| project.manifest.id == id));
        if let Some(project) = active.or_else(|| {
            let first = options.next()?;
            options.next().is_none().then_some(first)
        }) {
            self.plugins.action = Some(Action::ToggleFooter(project.manifest.id.clone()));
        }
    }

    pub(crate) fn plugins_button(&mut self, ui: &mut Ui, center: Pos2) {
        let tip = self
            .shortcuts
            .tooltip(ui.ctx(), tr("Plugins"), Command::PluginsPanel);
        let button = icon_button(ui, center, ic::PUZZLE_PIECE, 18.0, true, &tip);
        if std::mem::take(&mut self.plugins.toggle_menu) {
            egui::Popup::toggle_id(ui.ctx(), egui::Popup::default_response_id(&button));
        }
        egui::Popup::menu(&button).show(|ui| {
            let inline_supported = self.plugins.home.supported;
            let footer_id = self.plugins.footer_id.clone();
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
                    if project.is_footer() {
                        let mut shown = project.footer.is_some()
                            && footer_id.as_deref() == Some(project.manifest.id.as_str());
                        let checkbox = egui::Checkbox::new(&mut shown, &project.manifest.name);
                        if ui.add_enabled(project.footer.is_some(), checkbox).changed() {
                            action = Some(Action::ToggleFooter(project.manifest.id.clone()));
                        }
                    } else if ui.button(&project.manifest.name).clicked() {
                        action = Some(Action::Open(project.manifest.id.clone()));
                    }
                }
                if inline_supported && projects.iter().any(Project::is_home) {
                    ui.menu_button(tr("Open in New Window"), |ui| {
                        for project in projects.iter().filter(|project| project.is_home()) {
                            if ui.button(&project.manifest.name).clicked() {
                                action = Some(Action::OpenWindow(project.manifest.id.clone()));
                            }
                        }
                    });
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

    pub(crate) fn plugins_tick(&mut self, frame: &eframe::Frame) {
        if self.lock.is_locked() || !self.show_plugin_home() {
            crate::ui::plugin_drag::cancel(&self.ctx);
        }
        if self.lock.is_locked() {
            self.plugins.close_all();
            self.plugins.action = None;
            return;
        }
        if self.quit.allowed {
            self.plugins.action = None;
            self.plugins.home.close();
            return;
        }

        let mut open = None;
        match self.plugins.action.take() {
            Some(Action::Import) => self.import_local_plugin(),
            Some(Action::Remove(id)) => self.remove_local_plugin(&id),
            Some(Action::ToggleFooter(id)) => self.toggle_plugin_footer(&id),
            Some(Action::Open(id)) => {
                if !self.select_home_project(&id) {
                    open = Some((id, None));
                }
            }
            Some(Action::OpenWindow(id)) => open = Some((id, None)),
            Some(Action::OpenForItem(id, item)) => open = Some((id, Some(item))),
            None => {}
        }
        if self.ws.scope == Scope::Home && !self.plugin_home_available() {
            self.clear_plugin_home();
        }
        if !self.show_plugin_home() {
            self.plugins.home.close();
        }
        if open.is_none() && self.plugins.windows.is_empty() && !self.show_plugin_home() {
            return;
        }
        let bounds = self.plugins.home.rect.take().and_then(|rect| {
            if self.any_modal_open() {
                None
            } else {
                home::bounds(&self.ctx, rect)
            }
        });
        if bounds.is_none() {
            crate::ui::plugin_drag::cancel(&self.ctx);
            self.plugins.hide_inline(&self.ctx);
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

        if let Some((id, item)) = open
            && let Err(error) =
                self.open_local_plugin(&id, &lib, generation, item.as_ref(), &shared)
        {
            self.plugin_error(tr("Could not open plugin"), &error);
        }

        self.poll_plugin_home(&lib, generation);
        if self.ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            crate::ui::plugin_drag::cancel(&self.ctx);
        }
        let start =
            if self.show_plugin_home() && self.plugins.home.pane.is_none() && bounds.is_some() {
                self.plugins
                    .home_project()
                    .map(|project| project.manifest.id.clone())
                    .map(|id| {
                        let init = self.plugin_init(&id, &lib, generation, None)?;
                        if init.image_handoff.is_some() {
                            return Err("Image handoff projects open in their own windows.".into());
                        }
                        Ok((id, init.name, init.message))
                    })
            } else {
                None
            };
        drop(lib);
        self.sync_plugin_home(frame, bounds, start);
    }

    fn select_home_project(&mut self, id: &str) -> bool {
        if !self.plugins.home.supported
            || !self.plugins.registry().is_ok_and(|registry| {
                registry
                    .projects()
                    .iter()
                    .any(|project| project.manifest.id == id && project.is_home())
            })
        {
            return false;
        }
        if self
            .plugins
            .home_project()
            .is_none_or(|project| project.manifest.id != id)
        {
            self.plugins.home.close();
        }
        self.plugins.home.selected = Some(id.to_string());
        self.ws.viewer = None;
        self.go(Scope::Home);
        self.ctx.request_repaint();
        true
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
        match self.plugins.remove_project(id) {
            Ok(()) => {
                if let Some(index) = self.plugins.windows.iter().position(|(key, _)| key == id) {
                    Session::finish([self.plugins.windows.remove(index).1]);
                }
                self.plugins.home.remove(id);
                if !self.plugin_home_available() {
                    self.clear_plugin_home();
                }
                self.flash(tr("Local plugin project removed"));
                self.ctx.request_repaint();
            }
            Err(error) => self.plugin_error(tr("Could not remove plugin"), &error),
        }
    }

    fn toggle_plugin_footer(&mut self, id: &str) {
        if let Err(error) = self.plugins.toggle_footer(id) {
            self.plugin_error(tr("Could not open plugin"), &error);
        }
        self.ctx.request_repaint();
    }

    fn open_local_plugin(
        &mut self,
        id: &str,
        lib: &Library,
        generation: u64,
        chosen: Option<&ChosenItem>,
        shared: &Shared,
    ) -> Result<(), String> {
        if chosen.is_some_and(|item| !item.library.ptr_eq(&Arc::downgrade(shared))) {
            return Err(tr("The active library changed").into());
        }
        if let Some(index) = self.plugins.windows.iter().position(|(key, _)| key == id) {
            let session = &self.plugins.windows[index].1;
            if chosen.is_none()
                && session.image_handoff.is_none()
                && session.send(HostMessage::Show)
            {
                return Ok(());
            }
            self.plugins.windows.remove(index);
        }

        let selected = chosen.map(|item| item.id.clone()).or_else(|| {
            let [id] = self.ws.selected.as_slice() else {
                return None;
            };
            Some(id.clone())
        });
        let init = self.plugin_init(id, lib, generation, selected.as_deref())?;
        if chosen.is_some()
            && init
                .image_handoff
                .as_ref()
                .is_none_or(|handoff| !handoff.has_item())
        {
            return Err(tr("The selected image is unavailable").into());
        }
        let mut session =
            Session::spawn(init.name, init.message, &self.ctx).map_err(|e| e.to_string())?;
        session.image_handoff = init.image_handoff;
        self.plugins.windows.push((id.to_string(), session));
        Ok(())
    }

    fn plugin_init(
        &mut self,
        id: &str,
        lib: &Library,
        generation: u64,
        selected: Option<&str>,
    ) -> Result<Init, String> {
        let registry = self.plugins.registry()?;
        let registered = registry
            .projects()
            .iter()
            .find(|p| p.manifest.id == id)
            .ok_or_else(|| tr("This local plugin project is no longer registered").to_string())?;
        let Project { root, manifest, .. } = registered.reload()?;
        let image_handoff = manifest.image_handoff()?.map(|definition| {
            let item = (self.ws.scope != Scope::Trash)
                .then_some(selected)
                .flatten()
                .and_then(|id| LibraryView::new(lib, &self.ws.org.unlocked, &[]).item(id))
                .filter(|item| handoff::eligible(item));
            handoff::Session::new(definition, item)
        });
        let window = manifest
            .main
            .as_ref()
            .ok_or("This project does not open a window.")?;
        let config = WindowConfig {
            entry: std::path::PathBuf::from(&window.url),
            title: manifest.name.clone(),
            width: window.width,
            height: window.height,
            min_width: window.min_width,
            min_height: window.min_height,
        };
        let storage_dir = registry.storage_dir(id);
        std::fs::create_dir_all(&storage_dir).map_err(|error| error.to_string())?;
        let message = HostMessage::Init {
            root,
            config: Box::new(config),
            generation,
            library: if image_handoff.is_some() {
                Value::Null
            } else {
                identity(lib)
            },
            image_handoff: image_handoff
                .as_ref()
                .map(|handoff| Box::new(handoff.context())),
            storage_dir,
            manifest: serde_json::to_value(&manifest).map_err(|error| error.to_string())?,
        };
        Ok(Init {
            name: manifest.name,
            message,
            image_handoff,
        })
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
                    let result = if requested != generation {
                        Err(tr("The active library changed").into())
                    } else if let Some(handoff) = &mut session.image_handoff {
                        match (method.as_str(), args.as_array().map(Vec::as_slice)) {
                            ("falcon.imageHandoff.preview", Some([])) => {
                                Ok(Some(handoff.preview(lib, &self.ws.org.unlocked)))
                            }
                            ("falcon.imageHandoff.open", Some([Value::String(destination)]))
                                if session.ready && !self.any_modal_open() =>
                            {
                                handoff
                                    .start(
                                        lib,
                                        &self.ws.org.unlocked,
                                        id,
                                        destination,
                                        self.ctx.clone(),
                                    )
                                    .map(|()| None)
                            }
                            _ => Err("This call is unavailable in an image handoff window".into()),
                        }
                    } else {
                        self.plugin_call(lib, &method, &args, false).map(Some)
                    };
                    let response = match result {
                        Ok(Some(result)) => HostMessage::Result { id, result },
                        Ok(None) => continue,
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
                Err(mpsc::TryRecvError::Empty) => {
                    if let Some(handoff) = &mut session.image_handoff
                        && let Some(response) = handoff.poll(
                            lib,
                            &self.ws.org.unlocked,
                            &mut self.plugins.handoff_clipboard,
                            self.ctx.clone(),
                        )
                    {
                        return session.send(response);
                    }
                    return true;
                }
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

    fn plugin_call(
        &mut self,
        lib: &Library,
        method: &str,
        args: &Value,
        inline: bool,
    ) -> Result<Value, String> {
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
                if self.any_modal_open() || (inline && egui::Popup::is_any_open(&self.ctx)) {
                    return Err(tr("Close the open Falcon dialog first").into());
                }
                Ok(Value::Bool(self.plugin_navigate(lib, navigation, inline)))
            }
        }
    }

    fn plugin_navigate(&mut self, lib: &Library, navigation: Navigation, inline: bool) -> bool {
        match navigation {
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
                if inline {
                    self.ws.selected = vec![id.clone()];
                    self.ws.viewer = Some(id);
                } else {
                    self.open_item_location(&id, None);
                }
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
            Navigation::OpenAll { sort_recent } => {
                self.ws.viewer = None;
                self.go(Scope::All);
                if sort_recent {
                    self.ws.sort = falcon_library::search::OrderBy::Import;
                    self.ws.increase = true;
                }
            }
        }
        if inline {
            self.ctx.request_repaint();
        } else {
            self.show_falcon(&self.ctx.clone(), false);
        }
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
