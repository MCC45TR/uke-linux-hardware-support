// SPDX-License-Identifier: MIT
//! Each output, desktop and activity owns an independent MRU list.
//! Handles are process-local integers. No titles or pointers enter the model.
use std::collections::{HashMap, HashSet};

type Id = u32;
type Group = Vec<Id>;

#[derive(Default)]
struct Board {
    groups: Vec<Group>,
    apps: HashMap<Id, Id>,
    separated: HashSet<Id>,
    desktop: bool,
    single: bool,
}

impl Board {
    fn restore_groups(&mut self, relocated: &mut Vec<Group>) {
        if relocated.is_empty() {
            return;
        }
        let foreground = self.foreground().first().copied();
        let members: HashSet<Id> = relocated.iter().flatten().copied().collect();
        for row in &mut self.groups {
            row.retain(|id| !members.contains(id));
        }
        self.groups.retain(|row| !row.is_empty());
        self.groups.append(relocated);
        if let Some(index) = foreground.and_then(|id| self.position(id)) {
            let row = self.groups.remove(index);
            self.groups.insert(0, row);
        }
    }

    fn position(&self, id: Id) -> Option<usize> {
        self.groups.iter().position(|g| g.contains(&id))
    }

    fn reconcile(&mut self, entries: &[(Id, Id)], single: bool) {
        if self.single != single {
            self.single = single;
            self.groups.clear();
        }
        self.apps.clear();
        self.apps.extend(entries.iter().copied());
        self.separated.retain(|id| self.apps.contains_key(id));
        let mut retained = 0;
        self.groups.retain_mut(|group| {
            group.retain(|id| self.apps.contains_key(id));
            retained += group.len();
            !group.is_empty()
        });
        if retained == self.apps.len() {
            return;
        }
        let mut assigned = HashSet::with_capacity(self.apps.len());
        let mut first_group_by_app: HashMap<Id, usize> = HashMap::new();
        for (index, group) in self.groups.iter().enumerate() {
            for &id in group {
                assigned.insert(id);
                let app = self.apps[&id];
                if !single && app != 0 && !(group.len() == 1 && self.separated.contains(&id)) {
                    first_group_by_app.entry(app).or_insert(index);
                }
            }
        }
        // Input order is topmost first. Do not undo a manual split on refresh.
        for &(id, app) in entries {
            if !assigned.insert(id) {
                continue;
            }
            let group = first_group_by_app.get(&app).filter(|_| !self.separated.contains(&id));
            let index = if let Some(&index) = group {
                self.groups[index].push(id);
                index
            } else {
                let index = self.groups.len();
                self.groups.push(vec![id]);
                index
            };
            let actual_app = self.apps[&id];
            if !single && actual_app != 0 && !self.separated.contains(&id) {
                let first = first_group_by_app.entry(actual_app).or_insert(index);
                *first = (*first).min(index);
            }
        }
    }

    fn select(&mut self, id: Id, join: bool) {
        let Some(i) = self.position(id) else { return };
        let mut group = self.groups.remove(i);
        group.retain(|&w| w != id);
        group.insert(0, id);
        if join && i != 0 && !self.desktop {
            group.append(&mut self.groups.remove(0));
        } else if self.single && !self.desktop && i != 0 && group.len() == 1
            && self.groups[0].len() == 1 && self.apps[&id] != 0
            && !self.separated.contains(&id) && !self.separated.contains(&self.groups[0][0])
            && self.apps[&id] == self.apps[&self.groups[0][0]]
        {
            // Rotate a pile instead of alternating its two most recent windows.
            let previous = self.groups.remove(0);
            let end = self.groups.iter().rposition(|g| {
                g.len() == 1 && !self.separated.contains(&g[0]) && self.apps[&g[0]] == self.apps[&id]
            }).map_or(0, |n| n + 1);
            self.groups.insert(end, previous);
        }
        self.groups.insert(0, group);
        self.desktop = false;
    }

    fn act(&mut self, action: u32, id: Id) {
        match action {
            1 => self.select(id, false),
            2 => self.select(id, true),
            3 if self.position(id) == Some(0) && !self.desktop => {
                if self.groups[0].len() == 1 {
                    self.desktop = true;
                } else {
                    self.groups[0].retain(|&w| w != id);
                    self.groups.insert(1, vec![id]);
                }
            }
            4 => self.desktop = true,
            5 => {
                let i = usize::from(!self.desktop);
                if let Some(g) = self.groups.get(i) {
                    self.select(g[0], false);
                }
            }
            8 => {
                if let Some(index) = self.position(id) {
                    if self.groups[index].len() > 1 {
                        let members = self.groups.remove(index);
                        self.separated.extend(members.iter().copied());
                        self.groups.splice(index..index, members.into_iter().map(|member| vec![member]));
                    }
                }
            }
            _ => {}
        }
    }

    // A title-bar drag moves only that window, even from an existing group.
    fn drop_on(&mut self, source: Id, target: Id) {
        if self.desktop || self.position(source) != Some(0) {
            return;
        }
        let Some(index) = self.position(target) else { return };
        if index == 0 { return; }
        let mut destination = self.groups.remove(index);
        self.groups[0].retain(|&w| w != source);
        if self.groups[0].is_empty() { self.groups.remove(0); }
        destination.insert(0, source);
        self.groups.insert(0, destination);
    }

    fn foreground(&self) -> &[Id] {
        if self.desktop {
            return &[];
        }
        self.groups.first().map_or(&[], Vec::as_slice)
    }

    fn parked(&self) -> &[Group] {
        &self.groups[usize::from(!self.desktop && !self.groups.is_empty())..]
    }

    #[cfg(test)]
    fn rows(&self) -> Vec<Group> {
        if self.single {
            let mut piles = SingleRows::default();
            piles.update(self);
            return piles.rows;
        }
        std::iter::once(self.foreground().to_vec())
            .chain(self.parked().iter().cloned())
            .collect()
    }
}

#[derive(Default)]
struct SingleRows {
    rows: Vec<Group>,
    by_app: HashMap<Id, usize>,
}

impl SingleRows {
    fn set_row(&mut self, index: usize, members: &[Id]) {
        if let Some(row) = self.rows.get_mut(index) {
            row.clear();
            row.extend_from_slice(members);
        } else {
            self.rows.push(members.to_vec());
        }
    }

    fn update(&mut self, board: &Board) {
        self.by_app.clear();
        self.set_row(0, board.foreground());
        let mut count = 1;
        // The next window of each application stays at the front of its pile.
        for group in board.parked() {
            if group.len() == 1 && !board.separated.contains(&group[0]) {
                let app = board.apps[&group[0]];
                if app != 0 {
                    let index = *self.by_app.entry(app).or_insert(count);
                    if index < count {
                        self.rows[index].push(group[0]);
                        continue;
                    }
                }
            }
            self.set_row(count, group);
            count += 1;
        }
        self.rows.truncate(count);
    }
}

// Qt owns each handle exclusively, calls synchronously on its GUI thread,
// and copies the result before the next update. No callbacks cross the ABI.
#[derive(Default)]
pub struct Engine {
    board: Board,
    input: Vec<(Id, Id)>,
    relocated: Vec<Group>,
    piles: SingleRows,
}

#[no_mangle]
pub extern "C" fn stage_new() -> *mut Engine {
    Box::into_raw(Box::default())
}

#[no_mangle]
pub unsafe extern "C" fn stage_free(engine: *mut Engine) {
    drop(Box::from_raw(engine));
}

#[no_mangle]
pub extern "C" fn stage_add(engine: &mut Engine, id: Id, app: Id, separated: bool) {
    engine.input.push((id, app));
    if separated {
        engine.board.separated.insert(id);
    }
}

#[no_mangle]
pub extern "C" fn stage_is_separated(engine: &Engine, id: Id) -> bool {
    engine.board.separated.contains(&id)
}

#[no_mangle]
pub unsafe extern "C" fn stage_relocate(engine: &mut Engine, ids: *const Id, len: usize) {
    // The calling Qt thread owns the list until the synchronous copy ends.
    engine.relocated.push(std::slice::from_raw_parts(ids, len).to_vec());
}

#[repr(C)]
pub struct StageRow {
    pub members: *const Id,
    pub count: usize,
}

impl StageRow {
    fn from_group(group: Option<&Group>) -> Self {
        group.map_or(Self { members: std::ptr::null(), count: 0 }, |members| Self {
            members: members.as_ptr(),
            count: members.len(),
        })
    }
}

#[no_mangle]
pub extern "C" fn stage_saved_row(engine: &Engine, row: usize) -> StageRow {
    StageRow::from_group(engine.board.groups.get(row))
}

#[no_mangle]
pub extern "C" fn stage_apply(engine: &mut Engine, single: bool, action: u32, id: Id, source: Id, select_source: bool) -> usize {
    engine.board.reconcile(&engine.input, single);
    engine.input.clear();
    engine.board.restore_groups(&mut engine.relocated);
    if select_source {
        engine.board.select(source, false);
    }
    if action == 7 {
        engine.board.drop_on(source, id);
    } else {
        engine.board.act(action, id);
    }
    if single && !engine.board.parked().is_empty() {
        engine.piles.update(&engine.board);
        return engine.piles.rows.len();
    }
    if !engine.piles.rows.is_empty() {
        engine.piles = SingleRows::default();
    }
    engine.board.parked().len() + 1
}

// Qt copies each borrowed row before the next stage_apply or stage_free.
#[no_mangle]
pub extern "C" fn stage_row(engine: &Engine, row: usize) -> StageRow {
    let group = if !engine.piles.rows.is_empty() {
        engine.piles.rows.get(row)
    } else {
        row.checked_sub(usize::from(engine.board.desktop))
            .and_then(|index| engine.board.groups.get(index))
    };
    StageRow::from_group(group)
}

#[cfg(test)]
mod tests {
    use super::*;
    const CLIENTS: &[(Id, Id)] = &[(1,10),(2,20),(3,10),(4,30)];

    fn stage_member(engine: &Engine, row: usize, col: usize) -> Id {
        let view = stage_row(engine, row);
        if col >= view.count {
            return 0;
        }
        // The engine is still borrowed and col is inside the returned row.
        unsafe { *view.members.add(col) }
    }

    #[test]
    fn split_preserves_focus_and_separates_same_app_windows() {
        for single in [false, true] {
            let mut board = Board::default();
            board.reconcile(&[(1, 10), (2, 20), (3, 10), (4, 30)], single);
            if single {
                board.act(2, 3);
                board.act(1, 1);
            }
            board.act(1, 2);
            board.act(8, 3);
            assert_eq!(board.rows(), vec![vec![2], vec![1], vec![3], vec![4]]);
            board.reconcile(&[(1, 10), (2, 20), (3, 10), (4, 30), (5, 10)], single);
            assert_eq!(board.rows(), vec![vec![2], vec![1], vec![3], vec![4], vec![5]]);
            board.act(2, 1);
            board.act(8, 1);
            assert_eq!(board.rows(), vec![vec![1], vec![2], vec![3], vec![4], vec![5]]);
        }
    }

    fn board() -> Board {
        let mut b = Board::default();
        b.reconcile(CLIENTS, false);
        b
    }

    #[test]
    fn relocated_group_keeps_its_members_and_destination_focus() {
        let mut b = board();
        b.act(1, 2);
        b.restore_groups(&mut vec![vec![3, 4]]);
        assert_eq!(b.rows(), [vec![2], vec![1], vec![3, 4]]);
        b.act(1, 3);
        assert_eq!(b.rows(), [vec![3, 4], vec![2], vec![1]]);
    }

    #[test]
    fn app_piles_and_focus_order() {
        let mut b = board();
        b.act(1,3);
        b.act(1,4);
        assert_eq!(b.rows(), [vec![4],vec![3,1],vec![2]]);
    }

    #[test]
    fn join_split_and_refresh() {
        let mut b = board();
        b.act(2,2);
        assert_eq!(b.rows()[0], [2,1,3]);
        b.act(3,1);
        b.reconcile(CLIENTS,false);
        assert_eq!(b.rows(), [vec![2,3],vec![1],vec![4]]);
    }

    #[test]
    fn desktop_and_return() {
        let mut b = board();
        b.act(4,0);
        assert!(b.rows()[0].is_empty());
        b.act(5,0);
        assert_eq!(b.rows()[0], [1,3]);
        b.act(5,0);
        b.act(3,2);
        assert!(b.rows()[0].is_empty());
    }

    #[test]
    fn closure_and_stale_selection() {
        let mut b = board();
        b.reconcile(&[(2,20)], false);
        b.act(2,3);
        assert_eq!(b.rows(), [vec![2]]);
        b.reconcile(&[], false);
        b.act(5,0);
        assert_eq!(b.rows(), [Vec::<Id>::new()]);
    }

    #[test]
    fn single_mode_and_manual_group() {
        let mut b = board();
        b.reconcile(CLIENTS,true);
        b.act(1,2);
        assert_eq!(b.rows(), [vec![2],vec![1,3],vec![4]]);
        b.act(2,1);
        assert_eq!(b.rows(), [vec![1,2],vec![3],vec![4]]);
        b.act(1,3);
        assert_eq!(b.rows()[0], [3]);
    }

    #[test]
    fn manual_pair_is_separate_from_singletons_of_same_app() {
        let mut b = Board::default();
        b.reconcile(&[(1,5),(2,5),(3,5),(4,5)], true);
        b.act(2,2);
        b.act(1,3);
        assert_eq!(b.rows(), [vec![3],vec![2,1],vec![4]]);
        b.act(1,1);
        assert_eq!(b.rows(), [vec![1,2],vec![3,4]]);
    }

    #[test]
    fn drop_only_one_member_onto_another_group() {
        let mut b = board();
        b.drop_on(3, 2);
        assert_eq!(b.rows(), [vec![3,2], vec![1], vec![4]]);
        b.drop_on(3, 99);
        b.drop_on(4, 1);
        b.drop_on(3, 2);
        assert_eq!(b.rows(), [vec![3,2], vec![1], vec![4]]);
        b.act(1,4);
        b.drop_on(4, 2);
        assert_eq!(b.rows(), [vec![4,3,2], vec![1]]);
    }

    #[test]
    fn cycle_all_windows_of_one_app() {
        let mut b = Board::default();
        b.reconcile(&[(1,5),(2,5),(3,5)],true);
        for id in [2,3,1] {
            assert_eq!(b.rows()[1][0],id);
            b.act(1,id);
            assert_eq!(b.rows()[0],[id]);
        }
    }

    #[test]
    fn unknown_apps_stay_separate() {
        let mut b = Board::default();
        b.reconcile(&[(1,0),(2,0)],false);
        assert_eq!(b.rows().len(),2);
    }

    #[test]
    fn new_windows_follow_the_first_remaining_group_for_their_app() {
        let mut board = board();
        board.act(3, 1);
        board.act(1, 1);
        board.reconcile(&[(5, 10), (6, 10), (1, 10), (3, 10), (7, 0), (8, 0)], false);
        assert_eq!(board.rows(), [vec![1, 5, 6], vec![3], vec![7], vec![8]]);
        board.reconcile(&[(9, 10), (3, 10), (7, 0), (8, 0)], false);
        assert_eq!(board.rows(), [vec![3, 9], vec![7], vec![8]]);
    }

    #[test]
    fn apply_can_select_a_parked_source_before_dropping_it() {
        let mut engine = Engine::default();
        engine.input.extend([(1, 10), (2, 20), (3, 30)]);
        assert_eq!(stage_apply(&mut engine, false, 7, 3, 2, true), 2);
        assert_eq!(stage_member(&engine, 0, 0), 2);
        assert_eq!(stage_member(&engine, 0, 1), 3);
        assert_eq!(stage_member(&engine, 0, 2), 0);
        assert_eq!(stage_member(&engine, 1, 0), 1);
    }

    #[test]
    fn reused_rows_drop_closed_windows_and_preserve_desktop_row() {
        let mut engine = Engine::default();
        engine.input.extend([(1, 10), (2, 20), (3, 20), (4, 30)]);
        assert_eq!(stage_apply(&mut engine, true, 4, 0, 0, false), 4);
        assert_eq!(stage_member(&engine, 0, 0), 0);
        assert_eq!(stage_member(&engine, 2, 1), 3);
        engine.input.extend([(1, 10), (2, 20)]);
        assert_eq!(stage_apply(&mut engine, true, 0, 0, 0, false), 3);
        assert_eq!(stage_member(&engine, 2, 0), 2);
        assert_eq!(stage_member(&engine, 2, 1), 0);
        assert_eq!(stage_member(&engine, 3, 0), 0);
        engine.input.extend([(1, 10), (2, 20)]);
        assert_eq!(stage_apply(&mut engine, false, 5, 0, 0, false), 2);
        assert_eq!(stage_member(&engine, 0, 0), 1);
        assert!(engine.piles.rows.is_empty());
    }

    #[test]
    fn every_window_appears_once() {
        let mut b = board();
        for n in 0..1000 {
            b.reconcile(CLIENTS,n % 73 < 36);
            b.act((n / 7) % 6,n % 7);
            let mut ids: Vec<_> = b.rows().into_iter().flatten().collect();
            ids.sort_unstable();
            assert_eq!(ids,[1,2,3,4]);
        }
    }
}
