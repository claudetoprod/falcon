//! The sidebar view to show when a library opens.

use crate::app::App;
use crate::locale::{tr, tr_key};
use crate::logic::{Scope, find_folder};
use eframe::egui;
use falcon_library::Library;

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Destination {
    #[default]
    Home,
    LastOpened,
    SpecificFolder,
    All,
}

impl Destination {
    fn label(self) -> &'static str {
        match self {
            Self::Home => tr_key("Home Dashboard"),
            Self::LastOpened => tr_key("Last Opened Location"),
            Self::SpecificFolder => tr_key("Specific Folder"),
            Self::All => tr_key("All Assets"),
        }
    }

    fn resolve(
        self,
        lib: &Library,
        default: Scope,
        previous: Option<&Scope>,
        folder: Option<&str>,
    ) -> Scope {
        match self {
            Self::All => Scope::All,
            Self::Home => default,
            Self::SpecificFolder => folder
                .and_then(|id| find_folder(&lib.metadata.folders, id))
                .map_or(default, |f| Scope::Folder(f.id.clone())),
            Self::LastOpened => match previous {
                Some(Scope::Folder(id)) if find_folder(&lib.metadata.folders, id).is_some() => {
                    Scope::Folder(id.clone())
                }
                Some(Scope::Smart(id)) if lib.smart_folders().iter().any(|s| s.id == *id) => {
                    Scope::Smart(id.clone())
                }
                Some(Scope::Tag(tag)) if lib.items().iter().any(|i| i.tags.contains(tag)) => {
                    Scope::Tag(tag.clone())
                }
                Some(
                    scope @ (Scope::All
                    | Scope::Uncategorized
                    | Scope::Untagged
                    | Scope::Recent
                    | Scope::Random(_)
                    | Scope::AllTags
                    | Scope::Duplicates
                    | Scope::Trash),
                ) => scope.clone(),
                _ => default,
            },
        }
    }
}

pub(super) fn settings(ui: &mut egui::Ui, prefs: &mut super::Prefs) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(tr("Startup destination"));
        egui::ComboBox::from_id_salt("startup-destination")
            .selected_text(tr(prefs.startup_destination.label()))
            .show_ui(ui, |ui| {
                for choice in [
                    Destination::Home,
                    Destination::LastOpened,
                    Destination::SpecificFolder,
                    Destination::All,
                ] {
                    ui.selectable_value(&mut prefs.startup_destination, choice, tr(choice.label()));
                }
            });
    });
    if prefs.startup_destination == Destination::SpecificFolder {
        ui.horizontal(|ui| {
            ui.label(tr("Folder ID"));
            let mut id = prefs.startup_folder_id.clone().unwrap_or_default();
            if ui.text_edit_singleline(&mut id).changed() {
                let id = id.trim();
                prefs.startup_folder_id = (!id.is_empty()).then(|| id.to_owned());
            }
        });
    }
}

impl App {
    /// `default` is Home when a plugin can supply it, and All otherwise.
    pub(crate) fn startup_scope(&self, lib: &Library, default: Scope) -> Scope {
        self.prefs.startup_destination.resolve(
            lib,
            default,
            self.last_scopes.get(lib.root()),
            self.prefs.startup_folder_id.as_deref().map(str::trim),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_startup_target_must_still_exist_in_the_opened_library() {
        let tmp = tempfile::tempdir().unwrap();
        let mut library = Library::create(tmp.path().join("Photos.library")).unwrap();
        let id = library.create_folder(None, "Sketches").unwrap();
        let saved = Scope::Folder(id.clone());
        assert_eq!(
            Destination::LastOpened.resolve(&library, Scope::All, Some(&saved), None),
            saved
        );
        assert_eq!(
            Destination::SpecificFolder.resolve(&library, Scope::All, None, Some(&id)),
            saved
        );
        library.delete_folder(&id).unwrap();
        assert_eq!(
            Destination::LastOpened.resolve(&library, Scope::All, Some(&saved), None),
            Scope::All
        );
        assert_eq!(
            Destination::SpecificFolder.resolve(&library, Scope::All, None, Some(&id)),
            Scope::All
        );
    }
}
