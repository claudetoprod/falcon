//! Folders: tree lookups and counts, dropping items on a folder, selecting rows in
//! the folder tree, and cleaning folder names.

use super::scope::Scope;
use crate::locale::tr_n;
use falcon_library::model::{Folder, Item};
use std::collections::{HashMap, HashSet};

/// Finds a folder by id anywhere in the tree.
pub fn find_folder<'a>(roots: &'a [Folder], id: &str) -> Option<&'a Folder> {
    let mut found = None;
    for r in roots {
        r.walk(&mut |f| {
            if f.id == id {
                found = Some(f);
            }
        });
    }
    found
}

/// A folder's names from the top level down, joined with ` / ` (the
/// folder chip's tooltip, as Eagle titles it).
pub fn folder_path(roots: &[Folder], id: &str) -> Option<String> {
    fn down<'a>(list: &'a [Folder], id: &str, path: &mut Vec<&'a str>) -> bool {
        for f in list {
            path.push(&f.name);
            if f.id == id || down(&f.children, id, path) {
                return true;
            }
            path.pop();
        }
        false
    }
    let mut path = Vec::new();
    down(roots, id, &mut path).then(|| path.join(" / "))
}

/// The folder `id` and its ancestors, nearest first and the top-level
/// folder last, as `(id, name)` pairs. Empty when the folder is unknown.
pub fn ancestor_chain(roots: &[Folder], id: &str) -> Vec<(String, String)> {
    fn down(list: &[Folder], id: &str, chain: &mut Vec<(String, String)>) -> bool {
        for f in list {
            chain.push((f.id.clone(), f.name.clone()));
            if f.id == id || down(&f.children, id, chain) {
                return true;
            }
            chain.pop();
        }
        false
    }
    let mut chain = Vec::new();
    if down(roots, id, &mut chain) {
        chain.reverse();
        chain
    } else {
        Vec::new()
    }
}

#[derive(Default)]
pub struct FolderCounts<'a> {
    direct: HashMap<&'a str, usize>,
    folded: HashMap<&'a str, usize>,
}

impl FolderCounts<'_> {
    pub fn direct(&self, id: &str) -> Option<usize> {
        self.direct.get(id).copied()
    }

    /// A closed password gate hides its badge. A collapsed row includes its
    /// subfolders, while an expanded row shows only its direct count.
    pub fn sidebar(&self, id: &str, folded: bool, shut: bool) -> Option<usize> {
        if shut {
            None
        } else if folded {
            self.folded.get(id).copied()
        } else {
            self.direct(id)
        }
    }
}

/// Count live items once per direct folder and once per collapsed subtree.
/// Eagle counts items in protected descendants in the collapsed total.
pub fn folder_counts<'a>(
    items: &'a [Item],
    roots: &'a [Folder],
    folded: &HashSet<String>,
) -> FolderCounts<'a> {
    fn index<'a>(
        roots: &'a [Folder],
        folded: &HashSet<String>,
        parent: Option<&'a str>,
        parents: &mut HashMap<&'a str, &'a str>,
    ) {
        for f in roots {
            if let Some(parent) = parent {
                parents.insert(&f.id, parent);
            }
            let ancestor = if folded.contains(&f.id) {
                Some(f.id.as_str())
            } else {
                parent
            };
            index(&f.children, folded, ancestor, parents);
        }
    }

    let mut parents = HashMap::new();
    if !folded.is_empty() {
        index(roots, folded, None, &mut parents);
    }

    let mut counts = FolderCounts::default();
    let mut direct_seen = HashSet::new();
    let mut folded_seen = HashSet::new();
    for item in items.iter().filter(|i| !i.is_deleted) {
        direct_seen.clear();
        folded_seen.clear();
        for id in item.folders.iter().map(String::as_str) {
            if !direct_seen.insert(id) {
                continue;
            }
            *counts.direct.entry(id).or_default() += 1;
            if folded.is_empty() {
                continue;
            }
            let mut current = if folded.contains(id) {
                Some(id)
            } else {
                parents.get(id).copied()
            };
            while let Some(id) = current {
                if !folded_seen.insert(id) {
                    break;
                }
                *counts.folded.entry(id).or_default() += 1;
                current = parents.get(id).copied();
            }
        }
    }
    counts
}

/// What dropping grid items onto a sidebar folder does, after Eagle's
/// `classifySelected`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderDrop {
    /// Take the items out of these folders (the open one, or every folder
    /// picked in the sidebar) and put them in the target.
    Move(Vec<String>),
    /// Put the items in the target as well, keeping their other folders.
    Add,
}

/// The drop's effect for the open `scope`, with ⌥ held or not. Inside a
/// folder a drop moves the items to the target and ⌥ adds them instead;
/// from every other view (All, a tag, a smart folder, the Trash…) it adds.
/// Dropping on the folder that is open changes nothing (`None`).
#[cfg(test)]
pub fn folder_drop(scope: &Scope, target: &str, alt: bool) -> Option<FolderDrop> {
    folder_drop_picked(scope, &[], target, alt)
}

/// [`folder_drop`] while `picked` folders are selected in the sidebar
/// (⌘- or ⇧-clicks). With two or more picked, a drop without ⌥ takes the
/// items out of every picked folder, as Eagle does with its selected
/// folders, whichever view is open.
pub fn folder_drop_picked(
    scope: &Scope,
    picked: &[String],
    target: &str,
    alt: bool,
) -> Option<FolderDrop> {
    match scope {
        _ if picked.len() > 1 && !alt => Some(FolderDrop::Move(picked.to_vec())),
        Scope::Folder(open) if open == target => None,
        Scope::Folder(open) if !alt => Some(FolderDrop::Move(vec![open.clone()])),
        _ => Some(FolderDrop::Add),
    }
}

/// Applies a folder drop to one item: it leaves the open folder on a move,
/// joins the target, gets the target's `auto_tags` it lacks (even when it
/// was in the target already, as in Eagle) and comes out of the Trash.
/// Returns whether the item changed.
pub fn apply_folder_drop(
    item: &mut Item,
    target: &str,
    drop: &FolderDrop,
    auto_tags: &[String],
) -> bool {
    let before = (item.folders.clone(), item.is_deleted, item.tags.len());
    falcon_library::autotag::append_new(&mut item.tags, auto_tags);
    if let FolderDrop::Move(from) = drop {
        item.folders.retain(|f| !from.contains(f));
    }
    if !item.folders.iter().any(|f| f == target) {
        item.folders.push(target.to_string());
    }
    item.is_deleted = false;
    (item.folders.clone(), item.is_deleted, item.tags.len()) != before
}

/// The notice after a folder drop up to the folder name ("Moved 3 items to");
/// the toast shows the name as a link.
pub fn folder_drop_lead(drop: &FolderDrop, n: usize) -> String {
    match drop {
        FolderDrop::Move(_) => tr_n(n, "Moved {n} item to", "Moved {n} items to"),
        FolderDrop::Add => tr_n(n, "Added {n} item to", "Added {n} items to"),
    }
}

/// Several sidebar folders, or several smart folders, picked with ⌘ and ⇧
/// clicks, as in Eagle. The view then shows the items of all of them, and
/// the context menu acts on all of them. Empty means the plain single
/// view of the open scope.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TreeSel {
    /// Picked ids, in the order they were picked.
    pub ids: Vec<String>,
    /// Where a ⇧-click range starts: the last row a ⌘-click added (Eagle's
    /// current row). Without one the range starts at the open folder.
    pub anchor: Option<String>,
}

impl TreeSel {
    /// Two or more picked: the batch menu applies.
    pub fn is_multi(&self) -> bool {
        self.ids.len() > 1
    }

    pub fn contains(&self, id: &str) -> bool {
        self.ids.iter().any(|x| x == id)
    }

    pub fn clear(&mut self) {
        self.ids.clear();
        self.anchor = None;
    }

    /// What a drag that begins on row `id` carries: every picked row if `id`
    /// is one of them, as Eagle's `draggedFolders`, else just `id`.
    pub fn dragged(&self, id: &str) -> Vec<String> {
        if self.contains(id) {
            self.ids.clone()
        } else {
            vec![id.to_string()]
        }
    }

    /// A ⌘-click on `id` while `open` is the folder shown. A first ⌘-click
    /// picks the open folder too; after that the click toggles `id`, but
    /// the last picked row stays picked. Adding a row makes it the anchor.
    pub fn toggle(&mut self, open: Option<&str>, id: &str) {
        if self.ids.is_empty()
            && let Some(o) = open
        {
            self.ids.push(o.to_string());
        }
        match self.ids.iter().position(|x| x == id) {
            Some(at) if self.ids.len() > 1 => {
                self.ids.remove(at);
            }
            Some(_) => {}
            None => {
                self.ids.push(id.to_string());
                self.anchor = Some(id.to_string());
            }
        }
    }

    /// A ⇧-click on `id`: every row of `rows` (the rows shown, top to
    /// bottom) from the anchor, or else the open folder, through `id` joins
    /// the picked ones; the anchor stays. Returns false, changing nothing,
    /// when there is no start row among `rows`, as Eagle ignores the click.
    pub fn extend(&mut self, rows: &[String], open: Option<&str>, id: &str) -> bool {
        let Some(start) = self.anchor.as_deref().or(open) else {
            return false;
        };
        let (Some(a), Some(b)) = (
            rows.iter().position(|r| r == start),
            rows.iter().position(|r| r == id),
        ) else {
            return false;
        };
        for r in &rows[a.min(b)..=a.max(b)] {
            if !self.contains(r) {
                self.ids.push(r.clone());
            }
        }
        true
    }
}

/// A folder name typed for New Folder with Selection, cleaned as Eagle
/// does on macOS: runs of white space become one space, `:`, `/` and `\`
/// become spaces, and the ends are trimmed.
pub fn clean_folder_name(name: &str) -> String {
    let squeezed = name.split_whitespace().collect::<Vec<_>>().join(" ");
    squeezed.replace([':', '/', '\\'], " ").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::test_util::fixture;

    #[test]
    fn folder_paths_join_ancestors() {
        let (roots, _) = fixture();
        assert_eq!(folder_path(&roots, "B").as_deref(), Some("A-name / B-name"));
        assert_eq!(folder_path(&roots, "C").as_deref(), Some("C-name"));
        assert_eq!(folder_path(&roots, "Z"), None);
    }

    #[test]
    fn ancestor_chain_runs_from_the_folder_up_to_the_top() {
        let (roots, _) = fixture();
        let ids = |id: &str| {
            ancestor_chain(&roots, id)
                .into_iter()
                .map(|(i, _)| i)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids("B"), ["B", "A"]);
        assert_eq!(ids("C"), ["C"]);
        assert_eq!(ancestor_chain(&roots, "B")[1].1, "A-name");
        assert!(ancestor_chain(&roots, "Z").is_empty());
    }

    #[test]
    fn folder_counts_are_direct_and_skip_trash() {
        let (roots, items) = fixture();
        let c = folder_counts(&items, &roots, &HashSet::new());
        assert_eq!(c.direct("A"), Some(2));
        assert_eq!(c.direct("B"), Some(2));
        assert_eq!(c.direct("C"), None);
    }

    #[test]
    fn collapsed_rows_count_each_live_descendant_once() {
        use crate::logic::test_util::{folder, item};

        let roots = vec![
            folder(
                "A",
                vec![folder("B", vec![folder("C", vec![])]), folder("D", vec![])],
            ),
            folder("E", vec![]),
        ];
        let items = vec![
            item("I1", "1", &["A", "A"], &[], false, 1, 1, 1),
            item("I2", "2", &["C", "A", "B", "D"], &[], false, 2, 1, 1),
            item("I3", "3", &["B"], &[], false, 3, 1, 1),
            item("I4", "4", &["C", "E"], &[], false, 4, 1, 1),
            item("I5", "5", &["C"], &[], true, 5, 1, 1),
        ];
        let folded = HashSet::from(["A".into(), "B".into()]);
        let c = folder_counts(&items, &roots, &folded);

        assert_eq!(c.sidebar("A", true, false), Some(4));
        assert_eq!(c.sidebar("B", true, false), Some(3));
        assert_eq!(c.sidebar("A", false, false), Some(2));
        assert_eq!(c.sidebar("B", false, false), Some(2));
        assert_eq!(c.sidebar("C", false, false), Some(2));
        assert_eq!(c.direct("E"), Some(1));
    }

    #[test]
    fn collapsed_parent_includes_protected_assets_without_showing_a_shut_badge() {
        use crate::logic::test_util::{folder, item};

        let mut locked = folder("B", vec![folder("C", vec![])]);
        locked.password = "eA==".into();
        let roots = vec![folder("A", vec![locked])];
        let items = vec![
            item("I1", "1", &["B"], &[], false, 1, 1, 1),
            item("I2", "2", &["C"], &[], false, 2, 1, 1),
        ];
        let folded = HashSet::from(["A".into(), "B".into()]);
        let counts = folder_counts(&items, &roots, &folded);
        let locked = &roots[0].children[0];
        let shut = crate::organize::is_shut(locked, &HashSet::new());
        assert_eq!(counts.sidebar("A", true, false), Some(2));
        assert_eq!(counts.sidebar("A", false, false), None);
        assert_eq!(counts.sidebar("B", true, shut), None);
        let shut = crate::organize::is_shut(locked, &HashSet::from(["B".into()]));
        assert_eq!(counts.sidebar("B", true, shut), Some(2));
        assert_eq!(counts.sidebar("B", false, shut), Some(1));
    }
}

#[cfg(test)]
mod folder_drop_tests {
    use super::*;
    use crate::logic::scope::Scope;
    use serde_json::json;

    fn item(folders: &[&str], deleted: bool) -> Item {
        let v = json!({
            "id": "I1", "name": "a", "size": 1, "btime": 0, "mtime": 0, "ext": "png",
            "tags": [], "folders": folders, "isDeleted": deleted, "url": "",
            "annotation": "", "modificationTime": 0, "height": 10, "width": 10,
            "lastModified": 0, "palettes": []
        });
        Item::from_json_str(&v.to_string()).unwrap()
    }

    #[test]
    fn a_folder_moves_and_alt_adds() {
        let open = Scope::Folder("A".into());
        assert_eq!(
            folder_drop(&open, "B", false),
            Some(FolderDrop::Move(vec!["A".into()]))
        );
        assert_eq!(folder_drop(&open, "B", true), Some(FolderDrop::Add));
    }

    #[test]
    fn other_views_add() {
        for scope in [
            Scope::All,
            Scope::Uncategorized,
            Scope::Untagged,
            Scope::Recent,
            Scope::Random(3),
            Scope::Trash,
            Scope::Tag("t".into()),
            Scope::Smart("S".into()),
        ] {
            assert_eq!(
                folder_drop(&scope, "B", false),
                Some(FolderDrop::Add),
                "{scope:?}"
            );
            assert_eq!(
                folder_drop(&scope, "B", true),
                Some(FolderDrop::Add),
                "{scope:?}"
            );
        }
    }

    #[test]
    fn dropping_on_the_open_folder_does_nothing() {
        let open = Scope::Folder("A".into());
        assert_eq!(folder_drop(&open, "A", false), None);
        assert_eq!(folder_drop(&open, "A", true), None);
    }

    #[test]
    fn applying_a_move() {
        let mut it = item(&["A", "C"], false);
        assert!(apply_folder_drop(
            &mut it,
            "B",
            &FolderDrop::Move(vec!["A".into()]),
            &[]
        ));
        assert_eq!(it.folders, ["C", "B"]);
        // Already there and not in the open folder: nothing to write.
        assert!(!apply_folder_drop(
            &mut it,
            "B",
            &FolderDrop::Move(vec!["A".into()]),
            &[]
        ));
        assert_eq!(it.folders, ["C", "B"]);
    }

    #[test]
    fn applying_an_add() {
        let mut it = item(&["A"], false);
        assert!(apply_folder_drop(&mut it, "B", &FolderDrop::Add, &[]));
        assert_eq!(it.folders, ["A", "B"]);
        assert!(!apply_folder_drop(&mut it, "B", &FolderDrop::Add, &[]));
        // A trashed item already in the folder still comes back.
        let mut gone = item(&["B"], true);
        assert!(apply_folder_drop(&mut gone, "B", &FolderDrop::Add, &[]));
        assert!(!gone.is_deleted);
        assert_eq!(gone.folders, ["B"]);
    }

    #[test]
    fn a_drop_adds_auto_tags_even_when_already_filed() {
        let tags = ["k".to_string(), "new".to_string()];
        let mut it = item(&["B"], false);
        it.tags = vec!["k".into()];
        // Nothing moves, but the missing auto-tag is still added.
        assert!(apply_folder_drop(&mut it, "B", &FolderDrop::Add, &tags));
        assert_eq!(
            (it.folders.as_slice(), it.tags.as_slice()),
            (["B".to_string()].as_slice(), tags.as_slice())
        );
        assert!(!apply_folder_drop(&mut it, "B", &FolderDrop::Add, &tags));
    }

    #[test]
    fn a_drag_carries_the_picked_rows_if_it_begins_on_one() {
        let sel = TreeSel {
            ids: vec!["a".into(), "b".into()],
            anchor: None,
        };
        assert_eq!(sel.dragged("b"), ["a", "b"]);
        assert_eq!(sel.dragged("c"), ["c"]);
        assert_eq!(TreeSel::default().dragged("c"), ["c"]);
    }

    #[test]
    fn several_picked_folders_all_lose_the_items() {
        let picked = vec!["A".to_string(), "C".to_string()];
        let open = Scope::Folder("A".into());
        assert_eq!(
            folder_drop_picked(&open, &picked, "B", false),
            Some(FolderDrop::Move(picked.clone()))
        );
        // ⌥ still only adds; one picked folder is the plain rule.
        assert_eq!(
            folder_drop_picked(&open, &picked, "B", true),
            Some(FolderDrop::Add)
        );
        assert_eq!(folder_drop_picked(&open, &picked[..1], "A", false), None);
        // Dropping on one of the picked folders: out of the others, kept in it.
        let mut it = item(&["A", "C", "D"], false);
        assert!(apply_folder_drop(
            &mut it,
            "C",
            &FolderDrop::Move(picked),
            &[]
        ));
        assert_eq!(it.folders, ["D", "C"]);
    }

    #[test]
    fn notices() {
        assert_eq!(
            folder_drop_lead(&FolderDrop::Move(vec!["A".into()]), 3),
            "Moved 3 items to"
        );
        assert_eq!(folder_drop_lead(&FolderDrop::Add, 1), "Added 1 item to");
    }
}

#[cfg(test)]
mod tree_sel_tests {
    use super::*;

    fn rows(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn command_click_picks_the_open_folder_then_toggles() {
        let mut s = TreeSel::default();
        s.toggle(Some("A"), "C");
        assert_eq!(s.ids, ["A", "C"]);
        assert_eq!(s.anchor.as_deref(), Some("C"));
        s.toggle(Some("A"), "B");
        assert_eq!(s.ids, ["A", "C", "B"]);
        // Toggling off keeps the anchor where it was.
        s.toggle(Some("A"), "C");
        assert_eq!(s.ids, ["A", "B"]);
        assert_eq!(s.anchor.as_deref(), Some("B"));
        s.toggle(Some("A"), "A");
        assert_eq!(s.ids, ["B"]);
        // The last one can't be taken away.
        s.toggle(Some("A"), "B");
        assert_eq!(s.ids, ["B"]);
        assert!(!s.is_multi());
        // ⌘-clicking the open folder alone picks only it.
        let mut s = TreeSel::default();
        s.toggle(Some("A"), "A");
        assert_eq!(s.ids, ["A"]);
        assert_eq!(s.anchor, None);
    }

    #[test]
    fn shift_click_adds_the_rows_between() {
        let shown = rows(&["A", "A1", "A2", "B", "C"]);
        let mut s = TreeSel::default();
        assert!(s.extend(&shown, Some("A1"), "B"));
        assert_eq!(s.ids, ["A1", "A2", "B"]);
        // Upwards from the open folder, adding to what is picked.
        assert!(s.extend(&shown, Some("A1"), "A"));
        assert_eq!(s.ids, ["A1", "A2", "B", "A"]);
        // From the ⌘-click anchor rather than the open folder.
        let mut s = TreeSel::default();
        s.toggle(Some("A"), "C");
        assert!(s.extend(&shown, Some("A"), "A2"));
        assert_eq!(s.ids, ["A", "C", "A2", "B"]);
        assert_eq!(s.anchor.as_deref(), Some("C"));
    }

    #[test]
    fn shift_click_without_a_start_row_does_nothing() {
        let shown = rows(&["A", "B"]);
        let mut s = TreeSel::default();
        assert!(!s.extend(&shown, None, "B"));
        // The open folder is hidden (collapsed or filtered out).
        assert!(!s.extend(&shown, Some("Z"), "B"));
        assert!(s.ids.is_empty());
        s.clear();
        assert_eq!(s, TreeSel::default());
    }
}

#[cfg(test)]
mod clean_name_tests {
    use super::*;

    #[test]
    fn folder_names_are_cleaned_like_eagle() {
        assert_eq!(
            clean_folder_name("  Mood\tboard   2026 "),
            "Mood board 2026"
        );
        assert_eq!(clean_folder_name("a/b:c\\d"), "a b c d");
        assert_eq!(
            clean_folder_name("a / b"),
            "a   b",
            "slashes go after the spaces are squeezed"
        );
        assert_eq!(clean_folder_name(" / "), "");
    }
}
