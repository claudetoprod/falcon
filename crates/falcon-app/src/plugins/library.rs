//! The plugin API view of the current library.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Cursor, Read};
use std::path::{Component, Path};

use base64::Engine as _;
use falcon_library::Library;
use falcon_library::model::{Folder, FolderOrder, Item};
use falcon_library::search::{self, OrderBy, Shape};
use falcon_library::smart::SmartFolder;
use falcon_library::thumbnail::NO_THUMBNAIL_SIZE;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::organize;

#[derive(Debug, PartialEq)]
pub(super) enum Reply {
    Value(Value),
    Navigate(Navigation),
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Navigation {
    OpenAll { sort_recent: bool },
    OpenItem { id: String, new_window: bool },
    OpenFolder(String),
    OpenSmartFolder(String),
    SelectItems(Vec<String>),
}

pub(super) fn identity(library: &Library) -> Value {
    let root = library.root();
    let path = blake3::hash(root.as_os_str().as_encoded_bytes());
    json!({
        "name": root.file_stem().map(|name| name.to_string_lossy()).unwrap_or_default(),
        "path": format!("falcon-library:{path}"),
    })
}

/// Resolve a request against the library and folder locks at the time of the call.
pub(super) fn dispatch(
    library: Option<&Library>,
    app_locked: bool,
    unlocked: &HashSet<String>,
    selected: &[String],
    method: &str,
    args: &Value,
) -> Result<Reply, String> {
    if app_locked {
        return Err("Falcon is locked".into());
    }
    let library = library.ok_or("No library is open")?;
    let args = args.as_array().ok_or("Expected a list of arguments")?;
    let view = LibraryView::new(library, unlocked, selected);
    let first = args.first().unwrap_or(&Value::Null);
    let second = args.get(1).unwrap_or(&Value::Null);
    let value = match method {
        "library.info" => view.info(),
        "library.openAll" => {
            let sort_recent = match first {
                Value::Null => false,
                Value::Object(options) if options.is_empty() => false,
                Value::Object(options)
                    if options.get("orderBy").is_some_and(|v| v == "importedAt")
                        && options.get("sortIncrease").is_none_or(|v| v == true) =>
                {
                    true
                }
                _ => return Err("Expected the newest-first import order".into()),
            };
            return Ok(Reply::Navigate(Navigation::OpenAll { sort_recent }));
        }
        "item.get" | "item.count" => view.items(
            library.items().iter(),
            query(first)?,
            method == "item.count",
        ),
        "item.getAll" | "item.countAll" => view.items(
            library.items().iter(),
            ItemQuery::default(),
            method == "item.countAll",
        ),
        "item.getSelected" | "item.countSelected" => view.items(
            selected.iter().filter_map(|id| view.item(id)),
            ItemQuery {
                is_selected: Some(true),
                ..Default::default()
            },
            method == "item.countSelected",
        ),
        "item.getById" => view.item(id(first)?).map(|i| item_value(i, None)).into(),
        "item.getByIds" => view.items(
            ids(first)?.iter().filter_map(|id| view.item(id)),
            ItemQuery::default(),
            false,
        ),
        "item.getIdsWithModifiedAt" => view.items(
            library.items().iter(),
            ItemQuery {
                fields: Some(vec!["id".into(), "modifiedAt".into()]),
                ..Default::default()
            },
            false,
        ),
        "item.getThumbnail" => view
            .item(id(first)?)
            .and_then(|item| thumbnail(library, item))
            .into(),
        "folder.get" | "folder.getAll" | "folder.getById" | "folder.getByIds" => {
            folders(method, first, view.folders(), "Folder")?
        }
        "smartFolder.get"
        | "smartFolder.getAll"
        | "smartFolder.getById"
        | "smartFolder.getByIds" => folders(method, first, view.smart_folders(), "Smart folder")?,
        "smartFolder.getItems" => {
            let id = id(first)?;
            let mut options = query(second)?;
            if options.order_by.is_none() {
                let roots = library.smart_folders();
                if let Some(folder) = organize::find(&roots, id) {
                    options.order_by.clone_from(&folder.order_by);
                    options.sort_increase = folder.sort_increase;
                }
            }
            view.items(library.smart_folder_items(id), options, false)
        }
        "item.open" => {
            let id = id(first)?;
            if view.item(id).is_some() {
                return Ok(Reply::Navigate(Navigation::OpenItem {
                    id: id.into(),
                    new_window: second.get("window").and_then(Value::as_bool) == Some(true),
                }));
            }
            json!(false)
        }
        "item.select" => {
            let ids = ids(first)?;
            if ids.iter().all(|id| view.item(id).is_some()) {
                return Ok(Reply::Navigate(Navigation::SelectItems(ids)));
            }
            json!(false)
        }
        "folder.open" | "smartFolder.open" => {
            let id = id(first)?;
            if method == "folder.open" && view.folder(id).is_some() {
                return Ok(Reply::Navigate(Navigation::OpenFolder(id.into())));
            }
            if organize::find(&library.smart_folders(), id).is_some() {
                return Ok(Reply::Navigate(Navigation::OpenSmartFolder(id.into())));
            }
            json!(false)
        }
        _ => return Err(format!("Unsupported plugin API method: {method}")),
    };
    Ok(Reply::Value(value))
}

pub(super) struct LibraryView<'a> {
    library: &'a Library,
    hidden: HashSet<String>,
    selected: &'a [String],
}

impl<'a> LibraryView<'a> {
    pub(super) fn new(
        library: &'a Library,
        unlocked: &HashSet<String>,
        selected: &'a [String],
    ) -> Self {
        Self {
            library,
            hidden: organize::hidden_folders(&library.metadata.folders, unlocked),
            selected,
        }
    }

    fn visible(&self, item: &Item) -> bool {
        !item.is_deleted && !organize::in_hidden(item, &self.hidden)
    }

    pub(super) fn item(&self, id: &str) -> Option<&'a Item> {
        // Library items are kept sorted by id.
        let items = self.library.items();
        let idx = items.binary_search_by(|i| i.id.as_str().cmp(id)).ok()?;
        Some(&items[idx]).filter(|item| self.visible(item))
    }

    fn folder(&self, id: &str) -> Option<&'a Folder> {
        organize::find(&self.library.metadata.folders, id).filter(|_| !self.hidden.contains(id))
    }

    fn info(&self) -> Value {
        let lib = self.library;
        let smart = lib.smart_folders();
        let pins: Vec<_> = lib
            .metadata
            .quick_access
            .iter()
            .filter_map(|entry| {
                let (id, kind) = match entry.as_str() {
                    Some(id) => (id, "folder"),
                    None => (entry.get("id")?.as_str()?, entry.get("type")?.as_str()?),
                };
                let visible = match kind {
                    "folder" => self.folder(id).is_some(),
                    "smartFolder" => organize::find(&smart, id).is_some(),
                    _ => false,
                };
                visible.then(|| json!({"id": id, "type": kind}))
            })
            .collect();
        let groups: Vec<_> = lib
            .metadata
            .tags_groups
            .iter()
            .map(|group| {
                json!({
                    "id": group.id, "name": group.name, "tags": group.tags,
                    "color": group.color, "description": group.description,
                })
            })
            .collect();
        let mut info = identity(lib);
        info["modificationTime"] = json!(lib.metadata.modification_time);
        info["applicationVersion"] = json!(lib.metadata.application_version);
        info["folders"] = json!(self.folders());
        info["smartFolders"] = json!(self.smart_folders());
        info["quickAccess"] = json!(pins);
        info["tagsGroups"] = json!(groups);
        if let Some(mode) = lib
            .metadata
            .extra
            .get("storageMode")
            .and_then(Value::as_str)
        {
            info["storageMode"] = json!(mode);
        }
        info
    }

    fn folders(&self) -> Vec<Value> {
        self.library
            .metadata
            .folders
            .iter()
            .filter_map(|folder| self.folder_value(folder, None))
            .collect()
    }

    fn folder_value(&self, folder: &Folder, parent: Option<&str>) -> Option<Value> {
        if self.hidden.contains(&folder.id) {
            return None;
        }
        let children: Vec<_> = folder
            .children
            .iter()
            .filter_map(|child| self.folder_value(child, Some(&folder.id)))
            .collect();
        let cover = folder.cover_id.as_deref().and_then(|id| self.item(id));
        Some(json!({
            "id": folder.id, "name": folder.name, "description": folder.description,
            "icon": folder.icon, "iconColor": folder.icon_color, "parent": parent,
            "tags": folder.tags, "children": children, "coverId": cover.map(|i| &i.id),
            "createdAt": folder.modification_time, "modificationTime": folder.modification_time,
            "orderBy": folder.order_by, "sortIncrease": folder.sort_increase,
        }))
    }

    fn smart_folders(&self) -> Vec<Value> {
        self.library
            .smart_folders()
            .iter()
            .map(|folder| smart_value(folder, None))
            .collect()
    }

    fn items(
        &self,
        items: impl IntoIterator<Item = &'a Item>,
        query: ItemQuery,
        count: bool,
    ) -> Value {
        let selected: HashSet<_> = self.selected.iter().map(String::as_str).collect();
        let matches = items
            .into_iter()
            .filter(|i| self.visible(i) && query.matches(i, &selected));
        if count {
            return json!(matches.count());
        }
        let mut items: Vec<_> = matches.collect();
        if query.is_selected.is_some() && query.order_by.is_none() {
            // Selection order is the order in the application view.
            let positions: HashMap<_, _> = self
                .selected
                .iter()
                .enumerate()
                .map(|(index, id)| (id.as_str(), index))
                .collect();
            items.sort_by_key(|item| positions.get(item.id.as_str()));
        } else {
            let order = query
                .order_by
                .as_deref()
                .and_then(plugin_order)
                .unwrap_or(OrderBy::Import);
            search::sort(&mut items, order, query.sort_increase.unwrap_or(true));
        }
        Value::Array(
            items
                .into_iter()
                .skip(query.offset)
                .take(query.limit.unwrap_or(usize::MAX))
                .map(|item| item_value(item, query.fields.as_deref()))
                .collect(),
        )
    }
}

fn smart_value(folder: &SmartFolder, parent: Option<&str>) -> Value {
    let children: Vec<_> = folder
        .children
        .iter()
        .map(|child| smart_value(child, Some(&folder.id)))
        .collect();
    // Rules can contain private folder names. Evaluate them on the host.
    json!({
        "id": folder.id, "name": folder.name, "description": folder.description,
        "icon": folder.icon, "iconColor": folder.icon_color, "parent": parent,
        "children": children, "isGroup": folder.is_group(),
        "orderBy": folder.order_by, "sortIncrease": folder.sort_increase,
    })
}

fn folders(method: &str, arg: &Value, roots: Vec<Value>, label: &str) -> Result<Value, String> {
    fn flatten<'a>(folders: &'a [Value], out: &mut Vec<&'a Value>) {
        for folder in folders {
            out.push(folder);
            if let Some(children) = folder["children"].as_array() {
                flatten(children, out);
            }
        }
    }

    let single = method.ends_with(".getById");
    let one = if single {
        Some(id(arg)?)
    } else {
        arg.get("id").and_then(Value::as_str)
    };
    let many = if method.ends_with(".getByIds") {
        Some(ids(arg)?)
    } else {
        arg.get("ids").map(ids).transpose()?
    };
    if arg.get("isSelected").and_then(Value::as_bool).is_some()
        || arg.get("isRecent").and_then(Value::as_bool) == Some(true)
    {
        return Err(format!("{label} selection and recents are unavailable"));
    }
    if one.is_none() && many.is_none() {
        return Ok(Value::Array(roots));
    }
    let mut all = Vec::new();
    flatten(&roots, &mut all);
    let matches = |folder: &Value, id: &str| folder["id"].as_str() == Some(id);
    if single {
        return Ok(all
            .into_iter()
            .find(|folder| one.is_some_and(|id| matches(folder, id)))
            .cloned()
            .unwrap_or_default());
    }
    Ok(Value::Array(
        all.into_iter()
            .filter(|folder| one.is_none_or(|id| matches(folder, id)))
            .filter(|folder| {
                many.as_ref()
                    .is_none_or(|ids| ids.iter().any(|id| matches(folder, id)))
            })
            .cloned()
            .collect(),
    ))
}

fn id(arg: &Value) -> Result<&str, String> {
    arg.as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Expected an ID".into())
}

fn ids(arg: &Value) -> Result<Vec<String>, String> {
    serde_json::from_value(arg.clone()).map_err(|_| "Expected a list of IDs".into())
}

fn query(arg: &Value) -> Result<ItemQuery, String> {
    if arg.is_null() {
        return Ok(ItemQuery::default());
    }
    serde_json::from_value(arg.clone()).map_err(|e| format!("Invalid item query: {e}"))
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct ItemQuery {
    id: Option<String>,
    ids: Option<HashSet<String>>,
    is_selected: Option<bool>,
    is_untagged: Option<bool>,
    is_unfiled: Option<bool>,
    keywords: Vec<String>,
    tags: Vec<String>,
    folders: Vec<String>,
    ext: Option<String>,
    annotation: Option<String>,
    rating: Option<u64>,
    url: Option<String>,
    shape: Option<String>,
    fields: Option<Vec<String>>,
    order_by: Option<String>,
    sort_increase: Option<bool>,
    offset: usize,
    limit: Option<usize>,
}

impl ItemQuery {
    fn matches(&self, item: &Item, selected: &HashSet<&str>) -> bool {
        // Eagle applies its selected, untagged and unfiled filters to either boolean value.
        self.id.as_ref().is_none_or(|id| item.id == *id)
            && self.ids.as_ref().is_none_or(|ids| ids.contains(&item.id))
            && (self.is_selected.is_none() || selected.contains(item.id.as_str()))
            && (self.is_untagged.is_none() || item.tags.is_empty())
            && (self.is_unfiled.is_none() || item.folders.is_empty())
            && self
                .ext
                .as_ref()
                .is_none_or(|ext| item.ext.eq_ignore_ascii_case(ext))
            && self
                .annotation
                .as_ref()
                .is_none_or(|a| contains(&item.annotation, a))
            && self.url.as_ref().is_none_or(|url| contains(&item.url, url))
            && self.rating.is_none_or(|want| rating(item) == want)
            && self
                .shape
                .as_deref()
                .is_none_or(|shape| shape_matches(item, shape))
            && self.tags.iter().all(|tag| item.tags.contains(tag))
            && self
                .folders
                .iter()
                .all(|folder| item.folders.contains(folder))
            && self
                .keywords
                .iter()
                .all(|keyword| contains(&item.name, keyword))
    }
}

fn contains(text: &str, term: &str) -> bool {
    !term.is_empty() && text.to_lowercase().contains(&term.to_lowercase())
}

fn rating(item: &Item) -> u64 {
    item.extra.get("star").and_then(Value::as_u64).unwrap_or(0)
}

fn shape_matches(item: &Item, value: &str) -> bool {
    if item.width == 0 || item.height == 0 {
        return false;
    }
    let fits = |shape: Shape| shape.matches(item.width, item.height);
    match value {
        "square" => fits(Shape::Square),
        "portrait" => fits(Shape::Portrait) && !fits(Shape::PanoramicPortrait),
        "landscape" => fits(Shape::Landscape) && !fits(Shape::PanoramicLandscape),
        "panoramic-portrait" => fits(Shape::PanoramicPortrait),
        "panoramic-landscape" => fits(Shape::PanoramicLandscape),
        _ => false,
    }
}

fn plugin_order(value: &str) -> Option<OrderBy> {
    match value {
        "importedAt" | "CREATEDATE" => Some(OrderBy::Import),
        "createdAt" => Some(OrderBy::Btime),
        _ => match FolderOrder::parse(value)? {
            FolderOrder::By(order) => Some(order),
            FolderOrder::Duration => Some(OrderBy::Duration),
            FolderOrder::Random | FolderOrder::Manual => None,
        },
    }
}

fn item_value(item: &Item, fields: Option<&[String]>) -> Value {
    const DEFAULT_FIELDS: &[&str] = &[
        "id",
        "name",
        "ext",
        "width",
        "height",
        "size",
        "url",
        "isDeleted",
        "annotation",
        "tags",
        "folders",
        "palettes",
        "star",
        "importedAt",
        "modifiedAt",
        "modificationTime",
        "lastModified",
        "noThumbnail",
        "noPreview",
    ];
    let default_fields = if fields.is_some() {
        &[]
    } else {
        DEFAULT_FIELDS
    };
    let fields = default_fields
        .iter()
        .copied()
        .chain(fields.into_iter().flatten().map(String::as_str));
    let mut value = serde_json::Map::new();
    for field in fields {
        let v = match field {
            "id" => json!(item.id),
            "name" => json!(item.name),
            "ext" => json!(item.ext),
            "width" => json!(item.width),
            "height" => json!(item.height),
            "size" => json!(item.size),
            "url" => json!(item.url),
            "isDeleted" => json!(item.is_deleted),
            "annotation" => json!(item.annotation),
            "tags" => json!(item.tags),
            "folders" => json!(item.folders),
            "palettes" => Value::Array(
                item.palettes
                    .iter()
                    .map(|p| json!({"color": p.color, "ratio": p.ratio}))
                    .collect(),
            ),
            "star" => json!(rating(item)),
            "importedAt" | "modificationTime" => json!(item.modification_time),
            "modifiedAt" | "lastModified" => json!(item.last_modified),
            "noThumbnail" => json!(item.no_thumbnail.unwrap_or_default()),
            "noPreview" => json!(
                item.extra
                    .get(field)
                    .and_then(Value::as_bool)
                    .unwrap_or_default()
            ),
            _ => continue,
        };
        value.insert(field.into(), v);
    }
    Value::Object(value)
}

/// The host sends local thumbnails as raster data URLs and keeps paths private.
fn thumbnail(library: &Library, item: &Item) -> Option<String> {
    const MAX_BYTES: u64 = 4 * 1024 * 1024;

    fn one_component(name: &str) -> bool {
        let mut components = Path::new(name).components();
        matches!(components.next(), Some(Component::Normal(_)))
            && components.next().is_none()
            && !name.contains(['/', '\\'])
    }

    if !one_component(&item.id) || item.remove_thumbnail == Some(true) {
        return None;
    }
    let root = library.root();
    let (path, original) = match item.thumbnail_path(root) {
        Some(path) => (path, false),
        None if item.no_thumbnail == Some(true) => (item.original_path(root), true),
        None => return None,
    };
    let filename = path.file_name()?;
    let item_dir = root
        .canonicalize()
        .ok()?
        .join("images")
        .join(format!("{}.info", item.id));
    if path.parent()? != item.info_dir(root) {
        return None;
    }
    let canonical = path.canonicalize().ok()?;
    if canonical != item_dir.join(filename) {
        return None;
    }
    let metadata = fs::metadata(&canonical).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_BYTES {
        return None;
    }
    let mut file = File::open(&canonical).ok()?.take(MAX_BYTES + 1);
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    let format = image::guess_format(&bytes).ok()?;
    let mut kind = match format {
        image::ImageFormat::Png => "png",
        image::ImageFormat::Jpeg => "jpeg",
        image::ImageFormat::Gif => "gif",
        image::ImageFormat::WebP => "webp",
        _ => return None,
    };
    if original {
        let mut reader = image::ImageReader::with_format(Cursor::new(&bytes), format);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(NO_THUMBNAIL_SIZE);
        limits.max_image_height = Some(NO_THUMBNAIL_SIZE);
        limits.max_alloc = Some(16 * 1024 * 1024);
        reader.limits(limits);
        let mut decoder = reader.into_decoder().ok()?;
        let orientation = image::ImageDecoder::orientation(&mut decoder).ok()?;
        let mut image = image::DynamicImage::from_decoder(decoder).ok()?;
        image.apply_orientation(orientation);
        let mut output = Cursor::new(Vec::new());
        image
            .thumbnail(512, 512)
            .write_to(&mut output, image::ImageFormat::Png)
            .ok()?;
        bytes = output.into_inner();
        kind = "png";
    }
    Some(format!(
        "data:image/{kind};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

#[cfg(test)]
#[path = "library_tests.rs"]
mod tests;
