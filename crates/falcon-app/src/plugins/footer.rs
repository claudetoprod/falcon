//! The declarative footer and its bindings to the current library view.

use std::collections::HashSet;

use falcon_library::Library;
use serde::Deserialize;
use serde_json::Value;

use crate::icons as ic;
use crate::locale::tr;
use crate::logic::{Scope, ancestor_chain};
use crate::organize;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Definition {
    segments: Vec<Binding>,
    pub separator: Separator,
    pub height: u8,
    pub max_label_width: u16,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    source: Source,
    #[serde(default)]
    navigate: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Source {
    ScopePath,
    ViewerItem,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Separator {
    Chevron,
    Slash,
}

pub(crate) struct Segment {
    pub label: String,
    pub icon: &'static str,
    pub target: Option<Scope>,
}

impl Definition {
    pub(super) fn parse(value: &Value) -> Result<Self, String> {
        let footer = Self::deserialize(value).map_err(|e| format!("Invalid falcon.footer: {e}"))?;
        if !(20..=40).contains(&footer.height) || !(40..=600).contains(&footer.max_label_width) {
            return Err("The footer height must be 20–40 and maxLabelWidth must be 40–600.".into());
        }
        let mut sources = HashSet::new();
        if footer.segments.is_empty()
            || footer.segments.iter().any(|binding| {
                !sources.insert(binding.source)
                    || (binding.source == Source::ViewerItem && binding.navigate)
            })
        {
            return Err("Use unique footer segment sources. Only scopePath can navigate.".into());
        }
        Ok(footer)
    }

    pub(super) fn segments(
        &self,
        lib: &Library,
        scope: &Scope,
        combined: Option<String>,
        viewer: Option<&str>,
        unlocked: &HashSet<String>,
    ) -> Vec<Segment> {
        let folders = &lib.metadata.folders;
        let hidden = organize::hidden_folders(folders, unlocked);
        let mut segments = Vec::new();
        for binding in &self.segments {
            match binding.source {
                Source::ScopePath => {
                    segments.extend(
                        scope_path(lib, scope, combined.as_deref(), &hidden)
                            .into_iter()
                            .map(|mut segment| {
                                if !binding.navigate {
                                    segment.target = None;
                                }
                                segment
                            }),
                    );
                }
                Source::ViewerItem => {
                    if let Some(item) = viewer.and_then(|id| lib.item(id)).filter(|item| {
                        (!item.is_deleted || *scope == Scope::Trash)
                            && !organize::in_hidden(item, &hidden)
                    }) {
                        segments.push(Segment {
                            label: item.name.clone(),
                            icon: ic::FILE,
                            target: None,
                        });
                    }
                }
            }
        }
        segments
    }
}

fn scope_path(
    lib: &Library,
    scope: &Scope,
    combined: Option<&str>,
    hidden: &HashSet<String>,
) -> Vec<Segment> {
    let icon = match scope {
        Scope::Home => ic::HOUSE,
        Scope::All => ic::IMAGES,
        Scope::Uncategorized => ic::FOLDER_DASHED,
        Scope::Untagged | Scope::AllTags | Scope::Tag(_) => ic::BOOKMARK_SIMPLE,
        Scope::Recent => ic::CLOCK,
        Scope::Random(_) => ic::SHUFFLE,
        Scope::Duplicates => ic::COPY,
        Scope::Trash => ic::TRASH,
        Scope::Folder(_) => ic::FOLDER,
        Scope::Smart(_) => ic::FOLDER_STAR,
    };
    if let Some(label) = combined {
        return vec![Segment {
            label: label.into(),
            icon,
            target: None,
        }];
    }
    let folders = &lib.metadata.folders;
    let (label, target) = match scope {
        Scope::Folder(id) => {
            let path = ancestor_chain(folders, id)
                .into_iter()
                .rev()
                .take_while(|(id, _)| !hidden.contains(id))
                .map(|(id, label)| Segment {
                    label,
                    icon,
                    target: Some(Scope::Folder(id)),
                })
                .collect::<Vec<_>>();
            if !path.is_empty() {
                return path;
            }
            (tr("Folder").into(), None)
        }
        Scope::Smart(id) => organize::find(&lib.smart_folders(), id).map_or_else(
            || (scope.title(folders), None),
            |folder| (folder.name.clone(), Some(scope.clone())),
        ),
        _ => (scope.title(folders), Some(scope.clone())),
    };
    vec![Segment {
        label,
        icon,
        target,
    }]
}

#[cfg(test)]
mod tests {
    use falcon_library::model::Folder;
    use serde_json::json;

    use super::*;

    #[test]
    fn a_footer_only_displays_visible_folders_and_items() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::create(dir.path().join("Footer.library")).unwrap();
        let mut parent = Folder::new("parent", "Parent", 1);
        let mut locked = Folder::new("locked", "Secret", 2);
        locked.password = "c2VjcmV0".into();
        locked.children.push(Folder::new("child", "Child", 3));
        parent.children.push(locked);
        lib.metadata.folders.push(parent);
        lib.items_mut().push(
            serde_json::from_value(json!({
                "id": "item", "name": "Item", "ext": "png", "folders": ["child"]
            }))
            .unwrap(),
        );
        let definition = Definition::parse(&json!({
            "segments": [{"source": "scopePath", "navigate": true}, {"source": "viewerItem"}],
            "separator": "chevron", "height": 24, "maxLabelWidth": 400
        }))
        .unwrap();
        let scope = Scope::Folder("child".into());
        let render = |combined, unlocked| {
            definition
                .segments(&lib, &scope, combined, Some("item"), &unlocked)
                .into_iter()
                .map(|segment| (segment.label, segment.target))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            render(None, HashSet::new()),
            [("Parent".into(), Some(Scope::Folder("parent".into())))]
        );
        let unlocked = HashSet::from(["locked".into()]);
        assert_eq!(
            render(None, unlocked.clone()),
            [
                ("Parent".into(), Some(Scope::Folder("parent".into()))),
                ("Secret".into(), Some(Scope::Folder("locked".into()))),
                ("Child".into(), Some(scope.clone())),
                ("Item".into(), None),
            ]
        );
        assert_eq!(
            render(Some("2 folders selected".into()), unlocked),
            [("2 folders selected".into(), None), ("Item".into(), None)]
        );
    }
}
