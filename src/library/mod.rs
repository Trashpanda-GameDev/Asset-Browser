//! The files of the library's folders (its roots), sorted, with one folder tree over all of them
//! and fast filtering.
//!
//! The tree's top (`dirs[0]`, "All folders") holds every root, and each root's folders are under
//! its own node. A folder is known across rescans by its lowercase absolute path (`DirNode::key`).

mod build;
mod paths;
mod query;
mod sort;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::asset::{AssetKind, KindSet};
use crate::scan::ScannedFile;

pub use paths::{add_root, folder_name, is_within, path_key, root_string};
pub use query::Query;
pub use sort::{Order, SortBy};

/// One of the folders the library is made of.
pub struct Root {
    pub path: PathBuf,
    /// `root_string(path)`: the root's identity in the index and in every cache key.
    pub key: String,
    /// `path_key(path)`, for finding files by absolute path.
    pub path_key: String,
    /// The folder's own name ("Resources" for F:\Resources).
    pub name: String,
}

pub struct Entry {
    /// Index into `Library::roots`.
    pub root: u16,
    /// Path relative to the root, with `/` separators.
    pub rel: String,
    /// `rel` in lowercase, for sorting and search.
    pub lower: String,
    pub kind: AssetKind,
    pub size: u64,
    pub mtime: i64,
    /// Index into `Library::dirs` of the folder holding this file.
    pub dir: u32,
    /// Identifies this exact file version in the thumbnail cache.
    pub key: i64,
}

impl Entry {
    pub fn name(&self) -> &str {
        self.rel.rsplit('/').next().unwrap_or(&self.rel)
    }

    pub fn extension(&self) -> &str {
        let name = self.name();
        name.rsplit_once('.').map_or("", |(_, ext)| ext)
    }

    /// The folder part of `rel` ("" for files directly in the root).
    pub fn folder(&self) -> &str {
        self.rel.rsplit_once('/').map_or("", |(folder, _)| folder)
    }

    fn lower_name(&self) -> &str {
        self.lower.rsplit('/').next().unwrap_or(&self.lower)
    }

    fn lower_extension(&self) -> &str {
        self.lower_name().rsplit_once('.').map_or("", |(_, ext)| ext)
    }
}

pub struct DirNode {
    pub name: String,
    /// Lowercase path relative to its root ("" for a root itself, and for the top).
    pub lower: String,
    /// The lowercase absolute path ("" for the top): how a folder is found again after a rescan.
    pub key: String,
    /// The root it's in; `None` for the top, which holds them all.
    pub root: Option<u16>,
    pub parent: Option<u32>,
    pub children: Vec<u32>,
    /// Assets of each kind in this folder and everything below it.
    pub totals: [u32; 3],
}

impl DirNode {
    /// Assets of the enabled kinds in this folder and below it.
    pub fn total(&self, kinds: KindSet) -> u32 {
        kinds.count(self.totals)
    }
}

pub struct Library {
    roots: Vec<Root>,
    /// Sorted by root, then lowercase path: `find` searches it by halves.
    entries: Vec<Entry>,
    /// `dirs[0]` is the top ("All folders"); `dirs[1 + n]` is root `n`.
    dirs: Vec<DirNode>,
    kind_totals: [usize; 3],
}

/// Where a file is, by its absolute path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Located {
    Found(u32),
    /// Under one of the roots, but not there (moved, renamed or deleted).
    Missing,
    /// In none of the roots.
    Outside,
}

impl Library {
    /// The folders the library is made of, in the order they were added.
    pub fn roots(&self) -> &[Root] {
        &self.roots
    }

    pub fn root(&self, index: u16) -> &Root {
        &self.roots[index as usize]
    }

    /// Every file, in library order: by root, then by lowercase path.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The file at `index` in `entries`, the index views and selections hold.
    pub fn entry(&self, index: u32) -> &Entry {
        &self.entries[index as usize]
    }

    /// Every folder: the top ("All folders"), each root, then the folders inside them.
    pub fn dirs(&self) -> &[DirNode] {
        &self.dirs
    }

    pub fn dir(&self, index: u32) -> &DirNode {
        &self.dirs[index as usize]
    }

    /// Files of each kind, in `AssetKind::index` order.
    pub fn kind_totals(&self) -> [usize; 3] {
        self.kind_totals
    }

    /// Where the folder tree starts: the top when there are several roots, the root itself when
    /// there's one.
    pub fn home(&self) -> u32 {
        if self.roots.len() == 1 { 1 } else { 0 }
    }

    /// The folder node of root `index`.
    pub fn root_dir(index: u16) -> u32 {
        1 + index as u32
    }

    pub fn path_of(&self, entry: &Entry) -> PathBuf {
        self.roots[entry.root as usize].path.join(&entry.rel)
    }

    /// Entries in `dir` (and below it) of the enabled kinds whose path contains every word of
    /// `query` (lowercase, whitespace separated).
    pub fn filter(&self, dir: u32, kinds: KindSet, query: &str) -> Vec<u32> {
        self.filter_with(dir, kinds, query, |_, _| false)
    }

    /// `filter`, where a word missing from an entry's path can still match through `also`
    /// (entry index, word): e.g. the names of the categories the entry is in.
    pub fn filter_with(&self, dir: u32, kinds: KindSet, query: &str, also: impl Fn(u32, &str) -> bool) -> Vec<u32> {
        let (root, prefix) = match self.dirs.get(dir as usize) {
            Some(node) if !node.lower.is_empty() => (node.root, format!("{}/", node.lower)),
            Some(node) => (node.root, String::new()),
            None => (None, String::new()),
        };
        let words: Vec<&str> = query.split_whitespace().collect();
        self.entries
            .iter()
            .enumerate()
            .filter(|(index, entry)| {
                root.is_none_or(|root| entry.root == root)
                    && entry.lower.starts_with(&prefix)
                    && self.matches(*index as u32, kinds, &words, &also)
            })
            .map(|(index, _)| index as u32)
            .collect()
    }

    /// Whether the entry is of an enabled kind and has every word in its path (or in `also`).
    pub fn matches(&self, index: u32, kinds: KindSet, words: &[&str], also: &impl Fn(u32, &str) -> bool) -> bool {
        let entry = &self.entries[index as usize];
        kinds.contains(entry.kind) && words.iter().all(|word| entry.lower.contains(word) || also(index, word))
    }

    /// The entry of root `root` whose lowercase relative path is `lower`.
    pub fn find(&self, root: u16, lower: &str) -> Option<u32> {
        self.entries
            .binary_search_by(|entry| (entry.root, entry.lower.as_str()).cmp(&(root, lower)))
            .ok()
            .map(|index| index as u32)
    }

    /// Where the file with this `path_key` is.
    pub fn locate(&self, key: &str) -> Located {
        for (index, root) in self.roots.iter().enumerate() {
            let rel = key.strip_prefix(root.path_key.as_str()).and_then(|rest| rest.strip_prefix('/'));
            if let Some(rel) = rel {
                return match self.find(index as u16, rel) {
                    Some(found) => Located::Found(found),
                    None => Located::Missing,
                };
            }
        }
        Located::Outside
    }

    /// Same folders and the same files in them, at the same versions: a rescan found nothing new.
    pub fn same_files_as(&self, other: &Library) -> bool {
        self.roots.len() == other.roots.len()
            && self.roots.iter().zip(&other.roots).all(|(a, b)| a.key == b.key)
            && self.entries.len() == other.entries.len()
            && self.entries.iter().zip(&other.entries).all(|(a, b)| a.key == b.key)
    }

    /// The files of root `root` as a scan reports them, for building the library again with a
    /// root added, removed or rescanned.
    pub fn files_of(&self, root: u16) -> Vec<ScannedFile> {
        self.files_without(root, &[])
    }

    /// The files of root `root` other than those at or below `gone` (lowercase paths relative to
    /// the root, as `place_of` gives them): what's left after they were deleted.
    pub fn files_without(&self, root: u16, gone: &[String]) -> Vec<ScannedFile> {
        let removed = |lower: &str| {
            gone.iter().any(|gone| {
                lower
                    .strip_prefix(gone.as_str())
                    .is_some_and(|rest| gone.is_empty() || rest.is_empty() || rest.starts_with('/'))
            })
        };
        let start = self.entries.partition_point(|entry| entry.root < root);
        self.entries[start..]
            .iter()
            .take_while(|entry| entry.root == root)
            .filter(|entry| !removed(&entry.lower))
            .map(|entry| ScannedFile { rel: entry.rel.clone(), kind: entry.kind, size: entry.size, mtime: entry.mtime })
            .collect()
    }

    /// Which root `path` is in, and its lowercase path relative to that root ("" for the root
    /// itself).
    pub fn place_of(&self, path: &Path) -> Option<(u16, String)> {
        let key = path_key(path);
        self.roots.iter().enumerate().find_map(|(index, root)| {
            let rest = key.strip_prefix(root.path_key.as_str())?;
            let rel = if rest.is_empty() { "" } else { rest.strip_prefix('/')? };
            Some((index as u16, rel.to_owned()))
        })
    }

    /// The root `path` is, if it is one (by `root_string`).
    pub fn root_index(&self, path: &Path) -> Option<u16> {
        let key = root_string(path);
        self.roots.iter().position(|root| root.key == key).map(|index| index as u16)
    }

    /// The entry's folder for showing in a list: relative to its root, after the root's name
    /// when the library has several.
    pub fn folder_label(&self, entry: &Entry) -> String {
        let folder = entry.folder();
        if self.roots.len() < 2 {
            return folder.to_owned();
        }
        let root = &self.roots[entry.root as usize].name;
        if folder.is_empty() { root.clone() } else { format!("{root}/{folder}") }
    }

    /// The folder whose `DirNode::key` (lowercase absolute path, "" for the top) is `key`.
    pub fn find_dir(&self, key: &str) -> Option<u32> {
        self.dirs.iter().position(|node| node.key == key).map(|index| index as u32)
    }

    /// The folder's path on disk (`None` for the top, which is all the roots).
    pub fn dir_path(&self, dir: u32) -> Option<PathBuf> {
        let chain = self.dir_chain(dir);
        let root = self.dirs.get(dir as usize)?.root?;
        // The chain is the top, the root, then the folders down to `dir`, each with its own name.
        let mut path = self.roots[root as usize].path.clone();
        for &index in chain.iter().skip(2) {
            path.push(&self.dirs[index as usize].name);
        }
        Some(path)
    }

    /// `dir` and its parents, root first.
    pub fn dir_chain(&self, dir: u32) -> Vec<u32> {
        let mut chain = Vec::new();
        let mut node = Some(dir);
        while let Some(index) = node {
            chain.push(index);
            node = self.dirs.get(index as usize).and_then(|dir| dir.parent);
        }
        chain.reverse();
        chain
    }

    /// Index of each entry by its cache key, for carrying selections over to a rescanned library.
    pub fn index_by_key(&self) -> HashMap<i64, u32> {
        self.entries.iter().enumerate().map(|(index, entry)| (entry.key, index as u32)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facts::FactTable;

    fn file(rel: &str, kind: AssetKind, size: u64, mtime: i64) -> ScannedFile {
        ScannedFile { rel: rel.to_owned(), kind, size, mtime }
    }

    fn library() -> Library {
        Library::build(vec![(
            PathBuf::from("/assets"),
            vec![
                file("ui/b.png", AssetKind::Image, 30, 3),
                file("ui/A.png", AssetKind::Image, 10, 1),
                file("sfx/hit.wav", AssetKind::Audio, 20, 2),
                file("sfx/deep/boom.ogg", AssetKind::Audio, 20, 5),
                file("rock.fbx", AssetKind::Model, 40, 4),
            ],
        )])
    }

    fn names(library: &Library, view: &[u32]) -> Vec<String> {
        view.iter().map(|&index| library.entries[index as usize].name().to_owned()).collect()
    }

    #[test]
    fn sorts_with_ties_in_library_order() {
        let library = library();
        let all = library.filter(0, KindSet::ALL, "");
        assert_eq!(names(&library, &all), ["rock.fbx", "boom.ogg", "hit.wav", "A.png", "b.png"]);

        let mut view = all.clone();
        library.sort(&mut view, SortBy::Name, false, &FactTable::default());
        assert_eq!(names(&library, &view), ["A.png", "b.png", "boom.ogg", "hit.wav", "rock.fbx"]);
        library.sort(&mut view, SortBy::Size, true, &FactTable::default());
        assert_eq!(
            names(&library, &view),
            ["rock.fbx", "b.png", "boom.ogg", "hit.wav", "A.png"],
            "ties stay in path order"
        );
        library.sort(&mut view, SortBy::Type, false, &FactTable::default());
        assert_eq!(names(&library, &view), ["rock.fbx", "boom.ogg", "A.png", "b.png", "hit.wav"]);
        library.sort(&mut view, SortBy::Modified, true, &FactTable::default());
        assert_eq!(names(&library, &view), ["boom.ogg", "rock.fbx", "b.png", "hit.wav", "A.png"]);
        library.sort(&mut view, SortBy::Folder, false, &FactTable::default());
        assert_eq!(view, all);
    }

    #[test]
    fn sorts_by_what_is_measured_with_the_unknown_last() {
        use crate::facts::{Facts, SoundFacts};
        let library = library();
        let key = |name: &str| library.entries.iter().find(|entry| entry.name() == name).unwrap().key;
        let mut facts = FactTable::default();
        facts.insert(key("A.png"), Facts { dimensions: Some([64, 64]), ..Facts::default() });
        facts.insert(key("b.png"), Facts { dimensions: Some([32, 32]), ..Facts::default() });
        let sound = |duration| Facts {
            sound: Some(SoundFacts { duration, sample_rate: 44_100, channels: 1 }),
            ..Facts::default()
        };
        facts.insert(key("hit.wav"), sound(0.4));

        let mut view = library.filter(0, KindSet::ALL, "");
        library.sort(&mut view, SortBy::Dimensions, true, &facts);
        assert_eq!(names(&library, &view)[..2], ["A.png", "b.png"]);
        library.sort(&mut view, SortBy::Dimensions, false, &facts);
        assert_eq!(names(&library, &view)[..2], ["b.png", "A.png"]);
        assert_eq!(names(&library, &view)[2..], ["rock.fbx", "boom.ogg", "hit.wav"], "the rest last, in library order");

        library.sort(&mut view, SortBy::Length, true, &facts);
        assert_eq!(names(&library, &view)[0], "hit.wav");
        assert_eq!(names(&library, &view)[1], "rock.fbx", "boom.ogg isn't measured yet: last with the rest");
    }

    #[test]
    fn folders_count_each_kind() {
        let library = library();
        let sfx = library.find_dir("/assets/sfx").unwrap();
        let deep = library.find_dir("/assets/sfx/deep").unwrap();
        assert_eq!(library.dirs[sfx as usize].totals, [0, 2, 0]);
        assert_eq!(library.dirs[0].total(KindSet::of(&[AssetKind::Image, AssetKind::Model])), 3);
        assert_eq!(library.home(), 1, "with one root, the tree starts at it");
        assert_eq!(library.dir_chain(deep), [0, 1, sfx, deep]);
        assert_eq!(library.dir_path(deep), Some(PathBuf::from("/assets/sfx/deep")));
        assert_eq!(library.dir_path(1), Some(PathBuf::from("/assets")));
        assert_eq!(library.dir_path(0), None, "the top is every root");
        assert_eq!(library.filter(sfx, KindSet::only(AssetKind::Audio), "boom").len(), 1);
        let by_key = library.index_by_key();
        assert!(library.entries.iter().enumerate().all(|(index, entry)| by_key[&entry.key] == index as u32));
    }

    /// Two folders: `F:\Resources` with ui/a.png, and `D:/Audio` with ui/a.png and hit.wav. Forward
    /// slashes, which every OS splits paths on, so the second is named "Audio" on Linux and macOS too.
    fn two_roots() -> Library {
        Library::build(vec![
            (PathBuf::from("F:\\Resources"), vec![file("ui/a.png", AssetKind::Image, 1, 1)]),
            (
                PathBuf::from("D:/Audio"),
                vec![file("ui/a.png", AssetKind::Image, 1, 1), file("hit.wav", AssetKind::Audio, 1, 1)],
            ),
        ])
    }

    #[test]
    fn several_roots_make_one_tree() {
        let library = two_roots();
        assert_eq!(library.home(), 0, "with several roots, the tree starts above them");
        assert_eq!(library.dirs[0].totals, [2, 1, 0]);
        assert_eq!(library.dirs[Library::root_dir(1) as usize].name, "Audio");
    }

    #[test]
    fn the_same_path_in_two_roots_is_two_files() {
        let library = two_roots();
        let ui_resources = library.find_dir("f:/resources/ui").unwrap();
        let ui_audio = library.find_dir("d:/audio/ui").unwrap();
        assert_ne!(ui_resources, ui_audio);
        assert_eq!(library.filter(ui_audio, KindSet::ALL, "").len(), 1);
        assert_eq!(library.filter(Library::root_dir(1), KindSet::ALL, "").len(), 2);
        assert_eq!(library.filter(0, KindSet::ALL, "").len(), 3);
        let (a, b) = (library.find(0, "ui/a.png").unwrap(), library.find(1, "ui/a.png").unwrap());
        assert_ne!(
            library.entries[a as usize].key, library.entries[b as usize].key,
            "each root's files have their own cache keys"
        );
    }

    #[test]
    fn a_path_is_found_in_its_root() {
        let library = two_roots();
        let found = library.locate("d:/audio/hit.wav");
        assert!(matches!(found, Located::Found(index) if library.entries[index as usize].rel == "hit.wav"));
        assert_eq!(library.locate("d:/audio/gone.wav"), Located::Missing);
        assert_eq!(library.locate("c:/elsewhere/x.png"), Located::Outside);
        let hit = &library.entries[library.find(1, "hit.wav").unwrap() as usize];
        assert_eq!(library.path_of(hit), Path::new("D:/Audio").join("hit.wav"));
        assert_eq!(library.folder_label(hit), "Audio");
        assert_eq!(library.root_index(Path::new("D:/Audio/")), Some(1));
    }

    #[test]
    fn a_roots_files_rebuild_the_library() {
        // Taking a root's files back out gives what built it, so the library can be rebuilt
        // without it, or with it rescanned.
        let library = two_roots();
        let audio: Vec<String> = library.files_of(1).into_iter().map(|file| file.rel).collect();
        assert_eq!(audio, ["hit.wav", "ui/a.png"]);
        let without = Library::build(vec![(PathBuf::from("F:\\Resources"), library.files_of(0))]);
        assert_eq!(without.entries.len(), 1);
        assert!(!without.same_files_as(&library));
        let again = Library::build(vec![
            (PathBuf::from("F:\\Resources"), library.files_of(0)),
            (PathBuf::from("D:/Audio"), library.files_of(1)),
        ]);
        assert!(again.same_files_as(&library));
    }

    #[test]
    fn deleted_files_and_folders_leave_the_rest() {
        let library = Library::build(vec![(
            PathBuf::from("F:\\Art"),
            vec![
                file("ui/A.png", AssetKind::Image, 1, 1),
                file("ui/icons/b.png", AssetKind::Image, 1, 1),
                file("uix/c.png", AssetKind::Image, 1, 1),
                file("d.png", AssetKind::Image, 1, 1),
            ],
        )]);
        assert_eq!(library.place_of(Path::new("f:\\art\\UI")), Some((0, "ui".to_owned())));
        assert_eq!(library.place_of(Path::new("F:\\Art")), Some((0, String::new())));
        assert_eq!(library.place_of(Path::new("F:\\Artwork\\x.png")), None, "a name starting the same isn't inside");
        let rels = |files: Vec<ScannedFile>| files.into_iter().map(|file| file.rel).collect::<Vec<_>>();
        // A folder takes what's below it, but not a sibling whose name starts the same.
        assert_eq!(rels(library.files_without(0, &["ui".to_owned()])), ["d.png", "uix/c.png"]);
        assert_eq!(
            rels(library.files_without(0, &["ui/a.png".to_owned(), "d.png".to_owned()])),
            ["ui/icons/b.png", "uix/c.png"]
        );
    }

    #[test]
    fn each_file_is_in_one_root() {
        assert!(is_within(Path::new("F:/resources/2D"), Path::new("F:\\Resources")));
        assert!(is_within(Path::new("F:\\Resources\\"), Path::new("f:\\resources")));
        assert!(is_within(Path::new("F:\\Resources"), Path::new("F:\\")));
        assert!(!is_within(Path::new("F:\\Resources2"), Path::new("F:\\Resources")));
        assert!(!is_within(Path::new("F:\\Resources"), Path::new("F:\\Resources\\2D")));
        assert!(!is_within(Path::new("D:\\A"), Path::new("F:\\A")));

        let mut roots = vec![PathBuf::from("F:\\Resources")];
        assert_eq!(add_root(&mut roots, PathBuf::from("D:\\Audio")), Ok(vec![]));
        assert_eq!(add_root(&mut roots, PathBuf::from("f:\\resources")), Err(0), "already a root");
        assert_eq!(add_root(&mut roots, PathBuf::from("F:\\Resources\\2D")), Err(0), "inside a root");
        assert_eq!(roots.len(), 2);
        // A folder holding roots takes their place (where the first of them was).
        assert_eq!(add_root(&mut roots, PathBuf::from("F:\\")), Ok(vec![PathBuf::from("F:\\Resources")]));
        assert_eq!(roots, [PathBuf::from("F:\\"), PathBuf::from("D:\\Audio")]);
    }
}
