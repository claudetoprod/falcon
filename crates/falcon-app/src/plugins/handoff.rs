//! The image handoff available to a project opened for a single item.

use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::{BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use eframe::egui;
use falcon_library::{Library, model::Item};
use falcon_plugin_protocol::{HandoffItem, HostMessage, ImageHandoff};
use image::{ImageDecoder as _, ImageFormat, RgbaImage};
use serde::Deserialize;
use serde_json::Value;
use url::{Host, Url};

use super::library::{LibraryView, thumbnail};
use crate::locale::tr;

const MAX_SOURCE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_PIXELS: u64 = 64 * 1024 * 1024;

#[derive(Debug, Deserialize)]
pub(super) struct Definition {
    destinations: BTreeMap<String, Destination>,
}

#[derive(Clone, Debug, Deserialize)]
struct Destination {
    url: String,
    method: Method,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Method {
    CopyImage,
    SavePng,
}

impl Definition {
    pub fn parse(value: &Value) -> Result<Self, String> {
        let mut definition: Self = serde_json::from_value(value.clone())
            .map_err(|error| format!("Invalid image handoff: {error}"))?;
        if !(1..=16).contains(&definition.destinations.len()) {
            return Err("Image handoff needs 1 to 16 destinations.".into());
        }
        for (id, destination) in &mut definition.destinations {
            if id.is_empty()
                || id.len() > 32
                || !id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
            {
                return Err("Invalid image handoff destination ID.".into());
            }
            destination.url = public_https(&destination.url)?.into();
        }
        Ok(definition)
    }
}

fn public_https(value: &str) -> Result<Url, String> {
    let invalid = || "Image handoff needs a public HTTPS URL.".to_string();
    let url = Url::parse(value).map_err(|_| invalid())?;
    let Some(Host::Domain(host)) = url.host() else {
        return Err(invalid());
    };
    let host = host.trim_end_matches('.');
    if !value.starts_with("https://")
        || url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || value.chars().any(char::is_whitespace)
        || value.contains('\\')
        || !host.contains('.')
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
        || host.ends_with(".localdomain")
        || host == "home.arpa"
        || host.ends_with(".home.arpa")
    {
        return Err(invalid());
    }
    Ok(url)
}

pub(super) fn eligible(item: &Item) -> bool {
    !item.is_deleted
        && matches!(
            ImageFormat::from_extension(&item.ext),
            Some(
                ImageFormat::Png
                    | ImageFormat::Jpeg
                    | ImageFormat::Bmp
                    | ImageFormat::Gif
                    | ImageFormat::WebP
                    | ImageFormat::Tiff
            )
        )
}

pub(super) struct Session {
    definition: Definition,
    item: Option<HandoffItem>,
    pending: Option<Pending>,
}

impl Session {
    pub fn new(definition: Definition, item: Option<&Item>) -> Self {
        Self {
            definition,
            item: item.map(|item| HandoffItem {
                id: item.id.clone(),
                name: item.name.clone(),
                ext: item.ext.clone(),
            }),
            pending: None,
        }
    }

    pub fn context(&self) -> ImageHandoff {
        ImageHandoff {
            item: self.item.clone(),
        }
    }

    pub fn has_item(&self) -> bool {
        self.item.is_some()
    }

    fn item<'a>(&self, lib: &'a Library, unlocked: &HashSet<String>) -> Option<&'a Item> {
        let bound = self.item.as_ref()?;
        LibraryView::new(lib, unlocked, &[])
            .item(&bound.id)
            .filter(|item| eligible(item))
    }

    pub fn preview(&self, lib: &Library, unlocked: &HashSet<String>) -> Value {
        self.item(lib, unlocked)
            .and_then(|item| thumbnail(lib, item))
            .into()
    }

    pub fn start(
        &mut self,
        lib: &Library,
        unlocked: &HashSet<String>,
        request: u64,
        destination_id: &str,
        ctx: egui::Context,
    ) -> Result<(), String> {
        if self.pending.is_some() {
            return Err(tr("An image handoff is already in progress").into());
        }
        let destination = self
            .definition
            .destinations
            .get(destination_id)
            .ok_or_else(|| tr("Unknown image destination").to_string())?
            .clone();
        let item = self.item(lib, unlocked).ok_or_else(unavailable)?;
        let path = original(lib, item).ok_or_else(unavailable)?;
        let file = File::open(&path).map_err(|_| unavailable())?;
        let name = format!("{}.png", falcon_library::disk_name::on_disk(&item.name));
        let revision = item.last_modified;
        let ready = match destination.method {
            Method::CopyImage => worker(ctx, move || {
                decode(file).map(|image| Some(Prepared::Clipboard(image)))
            })?,
            Method::SavePng => {
                crate::dock::bring_to_front();
                let save = crate::dialog_owner::async_file_dialog()
                    .set_title(tr("Save Image"))
                    .add_filter("PNG", &["png"])
                    .set_file_name(name)
                    .save_file();
                worker(ctx, move || {
                    let Some(dest) = pollster::block_on(save) else {
                        return Ok(None);
                    };
                    let mut png = std::io::Cursor::new(Vec::new());
                    decode(file)?
                        .write_to(&mut png, ImageFormat::Png)
                        .map_err(|_| unavailable())?;
                    Ok(Some(Prepared::Save {
                        path: dest.path().to_owned(),
                        png: png.into_inner(),
                    }))
                })?
            }
        };
        self.pending = Some(Pending {
            request,
            revision,
            path,
            destination,
            phase: Phase::Preparing(ready),
        });
        Ok(())
    }

    pub fn poll(
        &mut self,
        lib: &Library,
        unlocked: &HashSet<String>,
        clipboard: &mut Option<arboard::Clipboard>,
        ctx: egui::Context,
    ) -> Option<HostMessage> {
        let mut pending = self.pending.take()?;
        let id = pending.request;
        let result = match &mut pending.phase {
            Phase::Preparing(ready) => match ready.try_recv() {
                Ok(Ok(Some(prepared))) => {
                    let current = self.item(lib, unlocked).is_some_and(|item| {
                        item.last_modified == pending.revision
                            && original(lib, item).as_ref() == Some(&pending.path)
                    });
                    if !current {
                        Err(unavailable())
                    } else if matches!(&prepared, Prepared::Save { path, .. } if path.canonicalize().is_ok_and(|path| path == pending.path))
                    {
                        Err(tr("Choose a destination other than the original image").into())
                    } else {
                        match transfer(prepared, clipboard, pending.destination.url.clone(), ctx) {
                            Ok(done) => {
                                pending.phase = Phase::Opening(done);
                                self.pending = Some(pending);
                                return None;
                            }
                            Err(error) => Err(error),
                        }
                    }
                }
                Ok(Ok(None)) => Ok(false),
                Ok(Err(error)) => Err(error),
                Err(TryRecvError::Empty) => {
                    self.pending = Some(pending);
                    return None;
                }
                Err(TryRecvError::Disconnected) => Err(unavailable()),
            },
            Phase::Opening(done) => match done.try_recv() {
                Ok(result) => result.map(|()| true),
                Err(TryRecvError::Empty) => {
                    self.pending = Some(pending);
                    return None;
                }
                Err(TryRecvError::Disconnected) => Err(unavailable()),
            },
        };
        Some(match result {
            Ok(success) => HostMessage::Result {
                id,
                result: Value::Bool(success),
            },
            Err(message) => HostMessage::Error { id, message },
        })
    }
}

struct Pending {
    request: u64,
    revision: u64,
    path: PathBuf,
    destination: Destination,
    phase: Phase,
}

enum Phase {
    Preparing(Receiver<Result<Option<Prepared>, String>>),
    Opening(Receiver<Result<(), String>>),
}

enum Prepared {
    Clipboard(RgbaImage),
    Save { path: PathBuf, png: Vec<u8> },
}

fn unavailable() -> String {
    tr("The selected image is unavailable").into()
}

fn original(lib: &Library, item: &Item) -> Option<PathBuf> {
    let root = lib.root();
    let path = item.original_path(root);
    let expected_dir = root
        .canonicalize()
        .ok()?
        .join("images")
        .join(format!("{}.info", item.id));
    let canonical = path.canonicalize().ok()?;
    if !super::library::one_component(&item.id)
        || path.parent()? != item.info_dir(root)
        || canonical != expected_dir.join(path.file_name()?)
        || crate::icloud::is_dataless(&canonical)
    {
        return None;
    }
    let metadata = fs::metadata(&canonical).ok()?;
    (metadata.is_file() && metadata.len() <= MAX_SOURCE_BYTES).then_some(canonical)
}

fn decode(file: File) -> Result<RgbaImage, String> {
    let mut reader = image::ImageReader::new(BufReader::new(file))
        .with_guessed_format()
        .map_err(|_| unavailable())?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(MAX_PIXELS * 8);
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|_| unavailable())?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(tr("The image is too large to hand off").into());
    }
    let orientation = decoder.orientation().map_err(|_| unavailable())?;
    let profile = decoder.icc_profile().ok().flatten();
    let mut pixels = image::DynamicImage::from_decoder(decoder).map_err(|_| unavailable())?;
    pixels.apply_orientation(orientation);
    if let Some(profile) = profile {
        pixels = falcon_library::color::to_srgb(pixels, &profile);
    }
    Ok(pixels.into_rgba8())
}

fn transfer(
    prepared: Prepared,
    clipboard: &mut Option<arboard::Clipboard>,
    url: String,
    ctx: egui::Context,
) -> Result<Receiver<Result<(), String>>, String> {
    let save = match prepared {
        Prepared::Clipboard(pixels) => {
            let (width, height) = pixels.dimensions();
            let copy = || tr("Could not copy the image to the clipboard").to_string();
            if clipboard.is_none() {
                *clipboard = Some(arboard::Clipboard::new().map_err(|_| copy())?);
            }
            clipboard
                .as_mut()
                .ok_or_else(copy)?
                .set_image(arboard::ImageData {
                    width: width as usize,
                    height: height as usize,
                    bytes: pixels.into_raw().into(),
                })
                .map_err(|_| copy())?;
            None
        }
        Prepared::Save { path, png } => Some((path, png)),
    };
    worker(ctx, move || {
        if let Some((path, png)) = save {
            write_png(&path, &png).map_err(|_| tr("Could not save the image").to_string())?;
        }
        crate::open_with::open_url_checked(&url)
            .map_err(|_| tr("Could not open the web browser").to_string())
    })
}

fn write_png(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let directory = path
        .parent()
        .ok_or_else(|| std::io::Error::other("No destination folder"))?;
    let mut staging = tempfile::NamedTempFile::new_in(directory)?;
    staging.write_all(bytes)?;
    staging.persist(path)?;
    Ok(())
}

fn worker<T: Send + 'static>(
    ctx: egui::Context,
    run: impl FnOnce() -> T + Send + 'static,
) -> Result<Receiver<T>, String> {
    let (sender, receiver) = mpsc::channel();
    std::thread::Builder::new()
        .name("falcon-image-handoff".into())
        .spawn(move || {
            let _ = sender.send(run());
            ctx.request_repaint();
        })
        .map_err(|_| tr("Could not start the image handoff").to_string())?;
    Ok(receiver)
}

#[cfg(test)]
mod tests {
    use super::*;
    use falcon_library::model::Folder;
    use serde_json::json;

    fn definition() -> Definition {
        Definition::parse(&json!({
            "destinations": {"paste": {"url": "https://example.org/images", "method": "copyImage"}},
        }))
        .unwrap()
    }

    fn sample() -> (tempfile::TempDir, Library, RgbaImage) {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::create(dir.path().join("Handoff.library")).unwrap();
        let item: Item = serde_json::from_value(json!({
            "id": "image", "name": "Example", "ext": "png", "folders": ["subfolder"], "lastModified": 12,
        })).unwrap();
        let pixels = RgbaImage::from_pixel(3, 2, image::Rgba([18, 42, 76, 255]));
        fs::create_dir(item.info_dir(lib.root())).unwrap();
        pixels.save(item.original_path(lib.root())).unwrap();
        pixels
            .save(item.info_dir(lib.root()).join(item.thumbnail_name()))
            .unwrap();
        let mut private = Folder::new("private", "Private", 12);
        private
            .children
            .push(Folder::new("subfolder", "Subfolder", 12));
        lib.metadata.folders.push(private);
        lib.items_mut().push(item);
        (dir, lib, pixels)
    }

    #[test]
    fn validates_destinations_before_the_window_opens() {
        assert_eq!(
            definition().destinations["paste"].url,
            "https://example.org/images"
        );
        for url in [
            "http://example.org",
            "https:example.org",
            "file:///tmp/test.png",
            "https://127.0.0.1/",
            "https://[::1]/",
            "https://example.org:444/",
            "https://name:secret@example.org/",
            "https://local.example.local/",
            "https://a.localhost/",
            "https://example.org/windows\\path",
        ] {
            assert!(public_https(url).is_err(), "{url}");
        }
        assert!(
            Definition::parse(&json!({
                "destinations": {"test": {"url":"https://example.org/", "method":"upload"}},
            }))
            .is_err()
        );
    }

    #[test]
    fn rechecks_visibility_after_the_save_dialog_and_before_writing() {
        let (dir, mut lib, _) = sample();
        let item = lib.item("image").unwrap();
        let mut handoff = Session::new(definition(), Some(item));
        assert!(
            handoff
                .preview(&lib, &HashSet::new())
                .as_str()
                .unwrap()
                .starts_with("data:image/png;")
        );
        let path = dir.path().join("out.png");
        let (send, receive) = mpsc::channel();
        send.send(Ok(Some(Prepared::Save {
            path: path.clone(),
            png: vec![1],
        })))
        .unwrap();
        handoff.pending = Some(Pending {
            request: 42,
            revision: item.last_modified,
            path: original(&lib, item).unwrap(),
            destination: definition().destinations.remove("paste").unwrap(),
            phase: Phase::Preparing(receive),
        });
        lib.metadata.folders[0].password = "locked".into();
        assert!(matches!(
            handoff.poll(&lib, &HashSet::new(), &mut None, egui::Context::default()),
            Some(HostMessage::Error { id: 42, .. })
        ));
        assert_eq!(handoff.preview(&lib, &HashSet::new()), Value::Null);
        assert!(!path.exists());
        lib.items_mut()[0].is_deleted = true;
        assert!(
            handoff
                .item(&lib, &HashSet::from(["private".into()]))
                .is_none()
        );
    }

    #[test]
    fn saves_the_full_raster_pixels_as_png() {
        let (dir, lib, expected) = sample();
        let item = lib.item("image").unwrap();
        let decoded = decode(File::open(original(&lib, item).unwrap()).unwrap()).unwrap();
        assert_eq!(decoded, expected);
        let mut png = std::io::Cursor::new(Vec::new());
        decoded.write_to(&mut png, ImageFormat::Png).unwrap();
        let output = dir.path().join("output.png");
        write_png(&output, &png.into_inner()).unwrap();
        assert_eq!(image::open(output).unwrap().into_rgba8(), expected);
    }
}
