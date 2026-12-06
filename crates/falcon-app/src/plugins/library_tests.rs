use super::*;

fn fixture() -> (tempfile::TempDir, Library) {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::create(dir.path().join("Dashboard.library")).unwrap();
    let mut public = Folder::new("public", "Public", 10);
    public.cover_id = Some("hidden".into());
    let mut private = Folder::new("private", "Private", 11);
    private.password = "c2VjcmV0".into();
    private.password_tips = "secret hint".into();
    private
        .children
        .push(Folder::new("child", "Private Child", 12));
    lib.metadata.folders = vec![public, private];
    lib.metadata.smart_folders = vec![json!({
        "id": "smart", "name": "PNG", "conditions": [{ "match": "AND", "rules": [
            {"property": "type", "method": "equal", "value": "png"},
        ] }],
    })];
    lib.metadata.quick_access = vec![
        json!({"id": "private", "type": "folder"}),
        json!("child"),
        json!({"id": "public", "type": "folder", "path": "/unexposed"}),
        json!({"id": "smart", "type": "smartFolder"}),
        json!({"id": "stale", "type": "folder"}),
    ];
    let items = [
        json!({"id": "hidden", "name": "Hidden", "ext": "png", "folders": ["child", "public"], "modificationTime": 24}),
        json!({"id": "new", "name": "New Asset", "ext": "png", "tags": ["Demo"], "folders": ["public"], "modificationTime": 22, "lastModified": 27, "width": 640, "height": 480, "star": 4, "filePath": "/unexposed"}),
        json!({"id": "old", "name": "Old Asset", "ext": "jpg", "modificationTime": 20, "lastModified": 29}),
        json!({"id": "trashed", "name": "Trash", "ext": "png", "isDeleted": true, "modificationTime": 25}),
    ];
    for data in items {
        let item: Item = serde_json::from_value(data).unwrap();
        fs::create_dir(item.info_dir(lib.root())).unwrap();
        let thumb = item.info_dir(lib.root()).join(item.thumbnail_name());
        image::RgbaImage::new(2, 2).save(thumb).unwrap();
        lib.items_mut().push(item);
    }
    (dir, lib)
}

fn call(lib: &Library, method: &str, args: Value) -> Reply {
    dispatch(Some(lib), false, &HashSet::new(), &[], method, &args).unwrap()
}

fn value(reply: Reply) -> Value {
    match reply {
        Reply::Value(value) => value,
        Reply::Navigate(intent) => panic!("Unexpected navigation: {intent:?}"),
    }
}

#[test]
fn library_info_filters_pins_covers_and_folder_details() {
    let (_dir, lib) = fixture();
    let info = value(call(&lib, "library.info", json!([])));
    assert_eq!(info["name"], "Dashboard");
    assert!(
        info["path"]
            .as_str()
            .unwrap()
            .starts_with("falcon-library:")
    );
    assert_eq!(info["folders"].as_array().unwrap().len(), 1);
    assert_eq!(info["folders"][0]["id"], "public");
    assert!(info["folders"][0]["coverId"].is_null());
    assert_eq!(
        info["quickAccess"],
        json!([
            {"id": "public", "type": "folder"},
            {"id": "smart", "type": "smartFolder"},
        ])
    );
    assert_eq!(info["smartFolders"][0]["id"], "smart");

    let unlocked = HashSet::from(["private".into()]);
    let info = value(
        dispatch(
            Some(&lib),
            false,
            &unlocked,
            &[],
            "library.info",
            &json!([]),
        )
        .unwrap(),
    );
    assert_eq!(info["folders"][0]["coverId"], "hidden");
    assert_eq!(info["folders"][1]["children"][0]["id"], "child");
    assert!(info["folders"][1].get("password").is_none());
    assert!(info["folders"][1].get("passwordTips").is_none());
    assert_eq!(info["quickAccess"].as_array().unwrap().len(), 4);
    assert_eq!(
        info["quickAccess"][1],
        json!({"id": "child", "type": "folder"})
    );
}

#[test]
fn item_queries_apply_visibility_filters_projection_and_import_order() {
    let (_dir, lib) = fixture();
    let query = json!([{"fields": ["id", "importedAt", "modifiedAt", "filePath"]}]);
    assert_eq!(
        value(call(&lib, "item.get", query)),
        json!([
            {"id": "new", "importedAt": 22, "modifiedAt": 27},
            {"id": "old", "importedAt": 20, "modifiedAt": 29},
        ])
    );
    let query = json!([{
        "ids": ["new", "hidden", "trashed"], "ext": "png", "tags": ["Demo"],
        "folders": ["public"], "keywords": ["new", "asset"], "shape": "landscape",
        "rating": 4, "fields": ["id"],
    }]);
    assert_eq!(value(call(&lib, "item.get", query)), json!([{"id": "new"}]));
    assert_eq!(
        value(call(
            &lib,
            "item.get",
            json!([{"fields": ["id"], "offset": 1, "limit": 1}])
        )),
        json!([{"id": "old"}])
    );
    assert_eq!(
        value(call(&lib, "item.count", json!([{"isUnfiled": true}]))),
        1
    );
    assert_eq!(
        value(call(&lib, "item.count", json!([{"isUnfiled": false}]))),
        1
    );
    assert_eq!(
        value(call(&lib, "item.getById", json!(["hidden"]))),
        Value::Null
    );
    let selected = vec!["old".into(), "hidden".into(), "trashed".into()];
    let args = json!([{"isSelected": true, "fields": ["id"]}]);
    assert_eq!(
        value(
            dispatch(
                Some(&lib),
                false,
                &HashSet::new(),
                &selected,
                "item.get",
                &args
            )
            .unwrap()
        ),
        json!([{"id": "old"}])
    );

    let smart = value(call(&lib, "smartFolder.getById", json!(["smart"])));
    assert_eq!(smart["name"], "PNG");
    let items = value(call(
        &lib,
        "smartFolder.getItems",
        json!(["smart", {"fields": ["id"]}]),
    ));
    assert_eq!(items, json!([{"id": "new"}]));
}

#[test]
fn navigation_requires_visible_ids_and_preserves_open_options() {
    let (_dir, lib) = fixture();
    assert_eq!(
        call(&lib, "item.open", json!(["new", {"window": true}])),
        Reply::Navigate(Navigation::OpenItem {
            id: "new".into(),
            new_window: true
        })
    );
    assert_eq!(
        call(&lib, "folder.open", json!(["public"])),
        Reply::Navigate(Navigation::OpenFolder("public".into()))
    );
    assert_eq!(
        call(&lib, "folder.open", json!(["smart"])),
        Reply::Navigate(Navigation::OpenSmartFolder("smart".into()))
    );
    assert_eq!(
        call(&lib, "smartFolder.open", json!(["smart"])),
        Reply::Navigate(Navigation::OpenSmartFolder("smart".into()))
    );
    assert_eq!(
        call(&lib, "item.select", json!([["new", "old"]])),
        Reply::Navigate(Navigation::SelectItems(vec!["new".into(), "old".into()]))
    );
    assert_eq!(
        call(&lib, "item.select", json!([["new", "hidden"]])),
        Reply::Value(json!(false))
    );
    for (method, id) in [
        ("item.open", "hidden"),
        ("item.open", "trashed"),
        ("folder.open", "child"),
        ("folder.open", "missing"),
        ("smartFolder.open", "public"),
        ("smartFolder.open", "missing"),
    ] {
        assert_eq!(call(&lib, method, json!([id])), Reply::Value(json!(false)));
    }
    let unlocked = HashSet::from(["private".into()]);
    for (method, args) in [
        ("library.info", json!([])),
        ("item.get", json!([])),
        ("item.getThumbnail", json!(["new"])),
        ("folder.open", json!(["child"])),
        ("smartFolder.open", json!(["smart"])),
        ("library.openAll", json!([{"orderBy": "importedAt"}])),
    ] {
        assert!(dispatch(Some(&lib), true, &unlocked, &[], method, &args).is_err());
        assert!(dispatch(None, false, &unlocked, &[], method, &args).is_err());
    }
}

#[test]
fn open_all_can_request_recent_import_order() {
    let (_dir, lib) = fixture();
    assert_eq!(
        call(&lib, "library.openAll", json!([])),
        Reply::Navigate(Navigation::OpenAll { sort_recent: false })
    );
    assert_eq!(
        call(
            &lib,
            "library.openAll",
            json!([{"orderBy": "importedAt", "sortIncrease": true}]),
        ),
        Reply::Navigate(Navigation::OpenAll { sort_recent: true })
    );
    for options in [
        json!([{"orderBy": "filename"}]),
        json!([{"orderBy": "importedAt", "sortIncrease": false}]),
    ] {
        assert!(
            dispatch(
                Some(&lib),
                false,
                &HashSet::new(),
                &[],
                "library.openAll",
                &options
            )
            .is_err()
        );
    }
}

#[test]
fn thumbnails_require_visible_items_and_bound_the_payload() {
    let (_dir, lib) = fixture();
    let thumb = value(call(&lib, "item.getThumbnail", json!(["new"])));
    assert!(
        thumb
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
    for id in ["hidden", "trashed", "missing", "../new"] {
        assert_eq!(
            call(&lib, "item.getThumbnail", json!([id])),
            Reply::Value(Value::Null)
        );
    }

    let path = lib.item("new").unwrap().thumbnail_path(lib.root()).unwrap();
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_len(4 * 1024 * 1024 + 1)
        .unwrap();
    assert_eq!(
        call(&lib, "item.getThumbnail", json!(["new"])),
        Reply::Value(Value::Null)
    );
}

#[test]
fn thumbnails_preview_small_originals_without_returning_original_bytes() {
    let (_dir, mut lib) = fixture();
    let root = lib.root().to_path_buf();
    let item = lib
        .items_mut()
        .iter_mut()
        .find(|item| item.id == "new")
        .unwrap();
    item.no_thumbnail = Some(true);
    fs::remove_file(item.thumbnail_path(&root).unwrap()).unwrap();
    image::RgbaImage::new(800, 600)
        .save(item.original_path(&root))
        .unwrap();

    let preview = value(call(&lib, "item.getThumbnail", json!(["new"])));
    let data = preview
        .as_str()
        .unwrap()
        .strip_prefix("data:image/png;base64,")
        .unwrap();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .unwrap();
    let image = image::load_from_memory(&bytes).unwrap();
    assert_eq!((image.width(), image.height()), (512, 384));
}

#[cfg(unix)]
#[test]
fn thumbnails_reject_links_to_other_items() {
    let (_dir, lib) = fixture();
    let visible = lib.item("new").unwrap().thumbnail_path(lib.root()).unwrap();
    let hidden = lib
        .item("hidden")
        .unwrap()
        .thumbnail_path(lib.root())
        .unwrap();
    fs::remove_file(&visible).unwrap();
    std::os::unix::fs::symlink(&hidden, &visible).unwrap();
    assert_eq!(
        call(&lib, "item.getThumbnail", json!(["new"])),
        Reply::Value(Value::Null)
    );
}
