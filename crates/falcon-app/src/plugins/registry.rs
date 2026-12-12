//! Local projects. Registration stores a reference to the source folder.

use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{footer, handoff};
use crate::locale::tr;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Project {
    pub root: PathBuf,
    pub manifest: Manifest,
    #[serde(skip)]
    source_valid: bool,
    #[serde(skip)]
    pub footer: Option<footer::Definition>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub main: Option<WindowEntry>,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct WindowEntry {
    pub url: String,
    #[serde(default = "default_width")]
    pub width: u32,
    #[serde(default = "default_height")]
    pub height: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_height: Option<u32>,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

fn default_width() -> u32 {
    800
}
fn default_height() -> u32 {
    600
}

fn project_file(root: &Path, relative: &Path) -> Result<PathBuf, String> {
    let file = relative
        .canonicalize()
        .map_err(|e| format!("{}: {e}", relative.display()))?;
    if !file.starts_with(root) || !file.is_file() {
        return Err(format!(
            "Choose a regular file inside the plugin folder: {}",
            relative.display()
        ));
    }
    Ok(file)
}

impl Project {
    pub fn read(folder: &Path) -> Result<Self, String> {
        let root = folder
            .canonicalize()
            .map_err(|e| format!("{}: {e}", folder.display()))?;
        let file = project_file(&root, &root.join("manifest.json"))?;
        let manifest: Manifest =
            serde_json::from_reader(fs::File::open(file).map_err(|e| e.to_string())?)
                .map_err(|e| format!("Invalid plugin manifest: {e}"))?;
        if [manifest.id.as_str(), &manifest.name, &manifest.version]
            .iter()
            .any(|s| s.trim().is_empty())
        {
            return Err("The plugin needs an id, a name and a version.".into());
        }
        let platform = match std::env::consts::OS {
            "macos" => "mac",
            "windows" => "win",
            other => other,
        };
        let arch = match std::env::consts::ARCH {
            "aarch64" => "arm64",
            "x86_64" => "x64",
            other => other,
        };
        for (key, current) in [("platform", platform), ("arch", arch)] {
            if let Some(v) = manifest.other.get(key)
                && v != "all"
                && v != current
            {
                return Err(format!(
                    "This plugin requires {key} {v}. This device uses {current}."
                ));
            }
        }
        let mut manifest = manifest;
        let footer = if manifest.placement() == Some("footer") {
            if manifest.main.is_some() || manifest.handoff_value().is_some() {
                return Err("A footer project cannot use main or imageHandoff.".into());
            }
            let spec = manifest
                .other
                .get("falcon")
                .and_then(|v| v.get("footer"))
                .ok_or("A footer project needs falcon.footer.")?;
            Some(footer::Definition::parse(spec)?)
        } else {
            manifest.image_handoff()?;
            let window = manifest
                .main
                .as_mut()
                .ok_or("A window project needs main.url.")?;
            window.validate(&root)?;
            None
        };
        Ok(Self {
            root,
            manifest,
            source_valid: true,
            footer,
        })
    }

    /// Revalidates the source of an existing registration before use.
    pub fn reload(&self) -> Result<Self, String> {
        let project = Self::read(&self.root)?;
        if project.root != self.root {
            return Err(
                tr("The plugin folder changed. Remove the project and import it again.").into(),
            );
        }
        if project.manifest.id != self.manifest.id {
            return Err(
                tr("The plugin ID changed. Remove the project and import it again.").into(),
            );
        }
        Ok(project)
    }

    pub fn is_home(&self) -> bool {
        self.source_valid && !self.is_image_handoff() && self.manifest.placement() == Some("home")
    }

    pub fn is_image_handoff(&self) -> bool {
        self.source_valid && self.manifest.handoff_value().is_some()
    }

    pub fn is_footer(&self) -> bool {
        self.manifest.placement() == Some("footer")
    }
}

impl WindowEntry {
    fn validate(&mut self, root: &Path) -> Result<(), String> {
        if self
            .other
            .get("serviceMode")
            .is_some_and(|v| v != &Value::Bool(false))
        {
            return Err(
                "Falcon supports window plugins. This project requests a background service."
                    .into(),
            );
        }
        let url = &self.url;
        if url.starts_with("//") || url.contains([':', '\\', '?', '#']) {
            return Err("main.url must name a local HTML file in the plugin folder.".into());
        }
        let relative = Path::new(url.trim_start_matches('/'));
        if relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
            || !relative
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm")
                })
        {
            return Err("main.url must name a local HTML file in the plugin folder.".into());
        }
        project_file(root, &root.join(relative))?;
        self.url = relative
            .components()
            .filter_map(|c| match c {
                Component::Normal(s) => s.to_str(),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("/");
        Ok(())
    }
}

impl Manifest {
    fn placement(&self) -> Option<&str> {
        self.other.get("falcon")?.get("placement")?.as_str()
    }

    fn handoff_value(&self) -> Option<&Value> {
        self.other.get("falcon")?.get("imageHandoff")
    }

    pub fn image_handoff(&self) -> Result<Option<handoff::Definition>, String> {
        self.handoff_value()
            .map(handoff::Definition::parse)
            .transpose()
    }
}

pub(super) struct Registry {
    dir: PathBuf,
    projects: Vec<Project>,
}

impl Registry {
    pub fn load() -> Result<Self, String> {
        let dir =
            eframe::storage_dir("Falcon").ok_or("Cannot locate Falcon's application data.")?;
        Self::from_dir(dir.join("plugins"))
    }

    fn from_dir(dir: PathBuf) -> Result<Self, String> {
        let mut registry = Self {
            dir,
            projects: Vec::new(),
        };
        let files = match fs::read_dir(registry.dir.join("projects")) {
            Ok(files) => files,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(registry),
            Err(e) => return Err(e.to_string()),
        };
        for file in files {
            let path = file.map_err(|e| e.to_string())?.path();
            if path.extension().is_none_or(|ext| ext != "json") {
                continue;
            }
            // Keep a missing or moved project visible so its owner can remove it.
            match fs::File::open(&path).and_then(|f| Ok(serde_json::from_reader::<_, Project>(f)?))
            {
                Ok(p) if registry.record_path(&p.manifest.id) == path => {
                    registry.projects.push(p.reload().unwrap_or(p));
                }
                _ => crate::errlog::error(&format!(
                    "Invalid plugin registration: {}",
                    path.display()
                )),
            }
        }
        registry.sort();
        Ok(registry)
    }

    fn record_path(&self, id: &str) -> PathBuf {
        self.dir
            .join("projects")
            .join(format!("{}.json", blake3::hash(id.as_bytes()).to_hex()))
    }

    pub fn storage_dir(&self, id: &str) -> PathBuf {
        self.dir
            .join("storage")
            .join(blake3::hash(id.as_bytes()).to_hex().as_str())
    }

    pub fn projects(&self) -> &[Project] {
        &self.projects
    }

    pub fn reload_footer(&mut self, id: &str) -> Result<(), String> {
        let registered = self
            .projects
            .iter_mut()
            .find(|p| p.manifest.id == id)
            .ok_or_else(|| tr("This local plugin project is no longer registered").to_string())?;
        let loaded = registered.reload()?;
        if loaded.footer.is_none() {
            return Err("This project does not provide a footer.".into());
        }
        *registered = loaded;
        self.sort();
        Ok(())
    }

    pub fn import(&mut self, folder: &Path) -> Result<(), String> {
        let project = Project::read(folder)?;
        let path = self.record_path(&project.manifest.id);
        let parent = self.dir.join("projects");
        fs::create_dir_all(&parent).map_err(|e| e.to_string())?;
        // One record per ID lets two Falcon instances import different projects independently.
        let mut stage = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        serde_json::to_writer(&mut stage, &project).map_err(|e| e.to_string())?;
        stage.flush().map_err(|e| e.to_string())?;
        if let Err(e) = stage.persist_noclobber(&path) {
            if e.error.kind() != io::ErrorKind::AlreadyExists {
                return Err(e.error.to_string());
            }
            let old: Project =
                serde_json::from_reader(fs::File::open(&path).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
            if old.root != project.root {
                return Err(format!(
                    "A different project uses plugin id {}. Remove it before importing this folder.",
                    project.manifest.id
                ));
            }
            e.file.persist(&path).map_err(|e| e.error.to_string())?;
        }
        self.projects
            .retain(|p| p.manifest.id != project.manifest.id);
        self.projects.push(project);
        self.sort();
        Ok(())
    }

    fn sort(&mut self) {
        self.projects.sort_by(|a, b| {
            a.manifest
                .name
                .cmp(&b.manifest.name)
                .then_with(|| a.manifest.id.cmp(&b.manifest.id))
        });
    }

    pub fn remove(&mut self, id: &str) -> Result<(), String> {
        match fs::remove_file(self.record_path(id)) {
            Ok(()) => (),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.to_string()),
        }
        self.projects.retain(|p| p.manifest.id != id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(path: &Path, id: &str, main: Value) {
        fs::create_dir_all(path).unwrap();
        fs::write(path.join("index.html"), "<title>Plugin</title>").unwrap();
        let manifest = serde_json::json!({"id":id,"version":"1","name":"Demo","main":main});
        fs::write(path.join("manifest.json"), manifest.to_string()).unwrap();
    }

    #[test]
    fn registration_survives_restart_and_keeps_the_source_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("first");
        let copy = tmp.path().join("second");
        let state = tmp.path().join("state");
        for dir in [&source, &copy] {
            project(dir, "demo", serde_json::json!({"url":"./index.html"}));
        }
        let mut r = Registry::from_dir(state.clone()).unwrap();
        r.import(&source).unwrap();
        r.import(&source).unwrap();
        assert!(r.import(&copy).is_err());
        let mut r = Registry::from_dir(state.clone()).unwrap();
        assert_eq!(r.projects().len(), 1);
        assert_eq!(
            r.projects()[0].manifest.main.as_ref().unwrap().url,
            "index.html"
        );
        assert_eq!(r.projects()[0].root, source.canonicalize().unwrap());
        r.remove("demo").unwrap();
        assert!(Registry::from_dir(state).unwrap().projects().is_empty());
        assert!(source.join("index.html").is_file());
    }

    #[test]
    fn import_rejects_nonlocal_pages_and_service_plugins() {
        let tmp = tempfile::tempdir().unwrap();
        for entry in [
            serde_json::json!({"url":"../index.html"}),
            serde_json::json!({"url":"https://example.org/index.html"}),
            serde_json::json!({"url":"index.html","serviceMode":true}),
        ] {
            project(tmp.path(), "demo", entry);
            assert!(Project::read(tmp.path()).is_err());
        }
    }

    #[test]
    fn footer_selection_survives_reload_and_removal_clears_it() {
        use super::super::State;

        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("footer");
        let state = tmp.path().join("state");
        let manifest = serde_json::json!({
            "id": "demo", "version": "1", "name": "Demo",
            "falcon": {"placement": "footer", "footer": {
                "segments": [{"source": "scopePath", "navigate": true}],
                "separator": "slash", "height": 24, "maxLabelWidth": 300
            }}
        });
        fs::create_dir(&source).unwrap();
        fs::write(source.join("manifest.json"), manifest.to_string()).unwrap();

        let mut registry = Registry::from_dir(state.clone()).unwrap();
        registry.import(&source).unwrap();
        let mut plugins = State {
            registry: Some(Ok(registry)),
            ..Default::default()
        };
        assert!(plugins.active_footer().is_none());
        plugins.toggle_footer("demo").unwrap();
        let selected = plugins.footer_id().map(str::to_owned);
        plugins.toggle_footer("demo").unwrap();
        assert!(plugins.active_footer().is_none());

        let mut plugins = State {
            registry: Some(Ok(Registry::from_dir(state).unwrap())),
            ..Default::default()
        };
        plugins.restore_footer(selected);
        let (id, footer) = plugins.active_footer().unwrap();
        assert_eq!(id, "demo");
        assert_eq!(footer.max_label_width, 300);
        plugins.remove_project("demo").unwrap();
        plugins.registry().unwrap().import(&source).unwrap();
        assert!(plugins.active_footer().is_none());

        let mut invalid = manifest;
        invalid["falcon"]["footer"]["segments"][0]["source"] = "unknown".into();
        fs::write(source.join("manifest.json"), invalid.to_string()).unwrap();
        assert!(plugins.toggle_footer("demo").is_err());
        assert!(plugins.active_footer().is_none());
    }

    #[test]
    fn an_existing_registration_uses_its_current_valid_home_placement() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("plugin");
        let state = tmp.path().join("state");
        project(&source, "example", serde_json::json!({"url":"index.html"}));
        let mut registry = Registry::from_dir(state.clone()).unwrap();
        registry.import(&source).unwrap();
        assert!(!registry.projects()[0].is_home());

        let registration = registry.record_path("example");
        let saved = fs::read(&registration).unwrap();
        let manifest_path = source.join("manifest.json");
        let mut manifest: Value =
            serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
        manifest["falcon"] = serde_json::json!({"placement":"home"});
        fs::write(&manifest_path, manifest.to_string()).unwrap();
        let reloaded = Registry::from_dir(state.clone()).unwrap();
        assert!(reloaded.projects()[0].is_home());
        assert_eq!(fs::read(&registration).unwrap(), saved);

        manifest["id"] = serde_json::json!("replacement");
        fs::write(&manifest_path, manifest.to_string()).unwrap();
        let rejected = Registry::from_dir(state).unwrap();
        assert_eq!(rejected.projects()[0].manifest.id, "example");
        assert!(!rejected.projects()[0].is_home());
    }

    #[cfg(unix)]
    #[test]
    fn entry_symlink_must_stay_in_the_project() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("plugin");
        project(&source, "demo", serde_json::json!({"url":"page.html"}));
        fs::write(tmp.path().join("other.html"), "").unwrap();
        std::os::unix::fs::symlink("../other.html", source.join("page.html")).unwrap();
        assert!(Project::read(&source).is_err());
    }
}
