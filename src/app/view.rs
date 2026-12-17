//! What's browsed: the mode, the folder or group, the search and the order give the view (the
//! assets shown, in display order), and the selection within it.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::asset::AssetKind;
use crate::groups::{Membership, UNCATEGORIZED};
use crate::library::{Library, Order, Query, SortBy};
use crate::ui::browse::BrowseOutput;
use crate::ui::display::Display;
use crate::ui::mode::{Layout as ViewLayout, Mode, ModeView};
use crate::ui::organize::Targets;
use crate::ui::previews::Previews;

use super::BrowserApp;

/// What's browsed: the mode, the folder or group, the search, and how it's shown.
pub(super) struct Browsing {
    pub(super) mode: Mode,
    pub(super) modes: [ModeView; 4],
    /// Indices into `library.entries()` shown for the mode, folder and search, in display order.
    pub(super) view: Vec<u32>,
    pub(super) view_dirty: bool,
    pub(super) selected_dir: u32,
    /// Browsing one of the groups instead of the folder.
    pub(super) group: Option<i64>,
    pub(super) query: String,
    /// The membership changed by the user's hand: an asset that leaves the group being browsed
    /// hands the focus on to the next one.
    pub(super) follow_focus: bool,
    /// Assets per row and rows per screen in the current view, for the keyboard.
    pub(super) columns: usize,
    pub(super) page_rows: usize,
    /// The current view's scroll offset and height, last frame.
    pub(super) scroll: (f32, f32),
    pub(super) scroll_to_focus: bool,
    /// The backdrop behind pictures, and the 3D view's turntable and triangles.
    pub(super) display: Display,
    /// When the view is next built again for the files measured since, while they come in.
    measured_refresh: Option<Instant>,
}

/// How often the view is built again while files it's ordered or filtered by are measured: often
/// enough to see them come in, seldom enough that the view holds still to be read.
const MEASURED_REFRESH: Duration = Duration::from_millis(500);

impl Default for Browsing {
    fn default() -> Self {
        Self {
            mode: Mode::All,
            modes: Mode::ALL.map(ModeView::new),
            view: Vec::new(),
            view_dirty: false,
            selected_dir: 0,
            group: None,
            query: String::new(),
            follow_focus: false,
            columns: 1,
            page_rows: 1,
            scroll: (0.0, 0.0),
            scroll_to_focus: false,
            display: Display::default(),
            measured_refresh: None,
        }
    }
}

impl Browsing {
    pub(super) fn mode_view(&self) -> &ModeView {
        &self.modes[self.mode.index()]
    }

    pub(super) fn mode_view_mut(&mut self) -> &mut ModeView {
        &mut self.modes[self.mode.index()]
    }

    /// Whether the browsed assets are in a group's own order (the order they were added) or
    /// ordered like a folder's. Uncategorized was never added to, so it's ordered like a folder.
    /// Shows the mode's assets as a grid or a list, keeping the focused one in sight.
    pub(super) fn set_layout(&mut self, layout: ViewLayout) {
        self.mode_view_mut().layout = layout;
        self.scroll_to_focus = true;
    }

    /// Orders the mode's assets: a group's own order when it has one, or the folders'.
    pub(super) fn set_order(&mut self, order: Order) {
        let in_group = self.in_group_order();
        self.mode_view_mut().set_order(in_group, order);
        self.view_dirty = true;
    }

    /// A column's heading was clicked: orders by it, or the other way round when it already does.
    pub(super) fn sort_by(&mut self, sort: SortBy) {
        let current = self.mode_view().order(self.in_group_order());
        let order = if current.by == sort {
            Order { by: sort, descending: !current.descending }
        } else {
            Order::starting(sort)
        };
        self.set_order(order);
    }

    /// Whether the view is ordered or filtered by what's measured of the files, so it changes as
    /// more are measured.
    fn by_measures(&self) -> bool {
        let order = self.mode_view().order(self.in_group_order());
        order.by.measures().is_some() || Query::parse(&self.query).measures().next().is_some()
    }

    pub(super) fn in_group_order(&self) -> bool {
        self.group.is_some_and(|id| id != UNCATEGORIZED)
    }

    /// Browse a group instead of a folder, or go back to the folder.
    pub(super) fn show_group(&mut self, group: Option<i64>) {
        if self.group != group {
            self.group = group;
            self.view_dirty = true;
            self.scroll_to_focus = true;
        }
    }

    /// The selection in display order, focus first.
    pub(super) fn selected_in_order(&self) -> Vec<u32> {
        let selection = &self.mode_view().selection;
        let mut items: Vec<u32> = self.view.iter().copied().filter(|&index| selection.contains(index)).collect();
        if let Some(focus) = selection.focus {
            items.retain(|&index| index != focus);
            items.insert(0, focus);
        }
        items
    }

    /// Switches to `mode`; whether that changed anything.
    pub(super) fn set_mode(&mut self, mode: Mode) -> bool {
        if mode == self.mode {
            return false;
        }
        self.mode = mode;
        self.view_dirty = true;
        self.scroll_to_focus = true;
        true
    }
}

impl BrowserApp {
    pub(super) fn set_mode(&mut self, mode: Mode) {
        if self.browsing.set_mode(mode) {
            self.save_settings();
        }
    }

    /// Re-finds the groups' members in the library after either changed.
    pub(super) fn refresh_membership(&mut self) {
        if !self.organizing.membership_dirty {
            return;
        }
        self.organizing.membership_dirty = false;
        self.organizing.membership = match &self.library {
            Some(library) => Membership::build(library, &self.organizing.groups),
            None => Membership::default(),
        };
        if self.browsing.group.is_some_and(|id| id != UNCATEGORIZED && self.organizing.groups.get(id).is_none()) {
            self.browsing.group = None;
        }
        // Group views and searches (which match category names) both depend on it.
        self.browsing.view_dirty = true;
    }

    /// Files measured since the view was built: builds it again, now and then, when it's ordered
    /// or filtered by what's measured.
    pub(super) fn refresh_measured(&mut self, ctx: &egui::Context) {
        let browsing = &mut self.browsing;
        if self.previews.take_new_facts() && browsing.measured_refresh.is_none() && browsing.by_measures() {
            browsing.measured_refresh = Some(Instant::now() + MEASURED_REFRESH);
        }
        let Some(due) = browsing.measured_refresh else { return };
        let now = Instant::now();
        if now >= due {
            browsing.measured_refresh = None;
            browsing.view_dirty = true;
        } else {
            ctx.request_repaint_after(due - now);
        }
    }

    pub(super) fn rebuild_view(&mut self) {
        self.browsing.view_dirty = false;
        let follow_focus = std::mem::take(&mut self.browsing.follow_focus);
        let Some(library) = &self.library else {
            self.browsing.view.clear();
            self.previews.measure(Vec::new());
            return;
        };
        if self.browsing.selected_dir as usize >= library.dirs().len() {
            self.browsing.selected_dir = library.home();
        }
        let in_group_order = self.browsing.in_group_order();
        let query = Query::parse(&self.browsing.query);
        let words: Vec<&str> = query.words().collect();
        let (groups, membership) = (&self.organizing.groups, &self.organizing.membership);
        let by_category = |index: u32, word: &str| membership.category_matches(groups, index, word);
        let kinds = self.browsing.mode.kinds();
        let mode_view = &mut self.browsing.modes[self.browsing.mode.index()];
        let Order { by: sort, descending } = mode_view.order(in_group_order);
        let mut view = match self.browsing.group {
            Some(id) => {
                let members = membership.entries.get(&id).map_or(&[][..], Vec::as_slice);
                let mut view: Vec<u32> = members
                    .iter()
                    .copied()
                    .filter(|&index| library.matches(index, kinds, &words, &by_category))
                    .collect();
                // The group's own order is the order things were added.
                if in_group_order && sort == SortBy::Added && descending {
                    view.reverse();
                }
                view
            }
            None => library.filter_with(self.browsing.selected_dir, kinds, &words.join(" "), by_category),
        };
        let order = (!(in_group_order && sort == SortBy::Added)).then_some(Order { by: sort, descending });
        self.previews.measure(filter_and_order(library, &self.previews, &query, &mut view, order));
        let mut focus_moved = None;
        if !mode_view.selection.is_empty() {
            let shown: HashSet<u32> = view.iter().copied().collect();
            // Put in a category from Uncategorized, say: the next asset (or else the one before)
            // takes the focus, so working through a group keeps its place.
            let next =
                mode_view.selection.focus.filter(|focus| follow_focus && !shown.contains(focus)).and_then(|focus| {
                    let at = self.browsing.view.iter().position(|&index| index == focus)?;
                    self.browsing.view[at + 1..]
                        .iter()
                        .chain(self.browsing.view[..at].iter().rev())
                        .copied()
                        .find(|i| shown.contains(i))
                });
            mode_view.selection.retain(&shown);
            if let Some(next) = next
                && mode_view.selection.is_empty()
            {
                mode_view.selection.only(next);
                focus_moved = Some(next);
            }
        }
        self.browsing.view = view;
        if let Some(index) = focus_moved {
            self.focused(index);
            self.browsing.scroll_to_focus = true;
        }
    }

    pub(super) fn select_dir(&mut self, dir: u32) {
        self.browsing.selected_dir = dir;
        self.browsing.group = None;
        self.browsing.view_dirty = true;
        if let Some(library) = &self.library {
            self.chrome.folder_tree.reveal(library, dir);
        }
    }

    /// Counts of each kind in what's browsed: the folder or the group.
    pub(super) fn source_totals(&self) -> [u32; 3] {
        match (self.browsing.group, &self.library) {
            (Some(id), _) => self.organizing.membership.totals(id),
            (None, Some(library)) => {
                library.dirs().get(self.browsing.selected_dir as usize).map_or([0; 3], |dir| dir.totals)
            }
            (None, None) => [0; 3],
        }
    }

    pub(super) fn paths_of(&self, indices: &[u32]) -> Vec<PathBuf> {
        let Some(library) = &self.library else { return Vec::new() };
        indices.iter().map(|&index| library.path_of(library.entry(index))).collect()
    }

    pub(super) fn resolve(&self, targets: Targets) -> Vec<PathBuf> {
        match targets {
            Targets::Selection => self.paths_of(&self.browsing.selected_in_order()),
            Targets::Paths(paths) => paths,
        }
    }

    /// The focus moved to `index` (by click or key): a sound starts when auto-play is on, and the
    /// sounds after it are read into memory so moving on to them starts without a disk wait.
    pub(super) fn focused(&mut self, index: u32) {
        let Some(library) = &self.library else { return };
        if library.entry(index).kind == AssetKind::Audio && self.playback.autoplay {
            self.playback.play(library, index);
        }
        self.playback.read_ahead_around(library, &self.browsing.view, index);
    }

    pub(super) fn apply_browse(&mut self, output: BrowseOutput) {
        self.browsing.scroll = output.scroll;
        if output.columns > 0 {
            self.browsing.columns = output.columns;
            self.browsing.page_rows = output.page_rows;
        }
        let view = &self.browsing.view;
        let selection = &mut self.browsing.modes[self.browsing.mode.index()].selection;
        if let Some((index, modifiers)) = output.clicked {
            if modifiers.command {
                selection.toggle(index);
            } else if modifiers.shift {
                selection.extend_to(view, index);
            } else {
                selection.only(index);
            }
            if selection.focus == Some(index) && !modifiers.shift {
                self.focused(index);
            }
        }
        let selection = &mut self.browsing.modes[self.browsing.mode.index()].selection;
        if let Some(index) = output.secondary_clicked
            && !selection.contains(index)
        {
            selection.only(index);
        }
        if let Some(index) = output.double_clicked {
            self.open_entries(&[index]);
        }
        if let Some(action) = output.action {
            self.run_action(action);
        }
        for command in output.commands {
            self.run_group_command(command);
        }
        if let Some(sort) = output.sort_clicked {
            self.browsing.sort_by(sort);
        }
    }

    /// Shows and selects `index`, switching mode, folder and search as needed.
    pub(super) fn reveal(&mut self, index: u32) {
        let Some(library) = &self.library else { return };
        let entry = library.entry(index);
        let (kind, dir) = (entry.kind, entry.dir);
        let in_folder = library.dir_chain(dir).contains(&self.browsing.selected_dir);
        let query = Query::parse(&self.browsing.query);
        let matches =
            query.words().all(|word| entry.lower.contains(word)) && query.accepts(entry, self.previews.facts());
        if !self.browsing.mode.kinds().contains(kind) {
            self.set_mode(Mode::ALL.into_iter().find(|mode| mode.kind() == Some(kind)).unwrap_or(Mode::All));
        }
        if !matches {
            self.browsing.query.clear();
        }
        if !in_folder {
            self.select_dir(dir);
        }
        self.browsing.view_dirty = true;
        self.browsing.mode_view_mut().selection.only(index);
        self.browsing.scroll_to_focus = true;
    }
}

/// Keeps the files in `view` that pass the query's filters and puts them in `order` (`None` keeps
/// them as they are); returns those still to be measured before it's known whether they pass, or
/// where they go.
fn filter_and_order(
    library: &Library,
    previews: &Previews,
    query: &Query,
    view: &mut Vec<u32>,
    order: Option<Order>,
) -> Vec<u32> {
    let mut unmeasured = Vec::new();
    if query.has_filters() {
        view.retain(|&index| {
            let entry = library.entry(index);
            if query.accepts(entry, previews.facts()) {
                return true;
            }
            if query.might_accept(entry) && !previews.is_measured(entry) {
                unmeasured.push(index);
            }
            false
        });
    }
    let Some(Order { by, descending }) = order else { return unmeasured };
    if let Some((measure, _)) = by.measures() {
        unmeasured.extend(view.iter().copied().filter(|&index| {
            let entry = library.entry(index);
            entry.kind == measure.kind() && !previews.is_measured(entry)
        }));
    }
    library.sort(view, by, descending, previews.facts());
    unmeasured
}
