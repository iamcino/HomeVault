//! The items in groups, as Classic shows them: what each one is, and the way of
//! the arrow keys through them. A group is a street of the town.

use super::*;

/// The look without a material. The materials count from 0 to 6.
pub const CLASSIC: i32 = 9;

impl Open {
    /// The place of its group: as the streets are, and at the end without one.
    pub(super) fn group_of(&self, entry: &Entry) -> usize {
        let street = self.street_of(entry).map(|one| one.id);
        let at = self.streets.iter().position(|one| Some(one.id) == street);
        at.unwrap_or(self.streets.len())
    }

    /// One line up or down, where each group fills lines of so many.
    pub(super) fn leap(&mut self, down: bool, columns: usize) {
        let found = self.found();
        let mut groups: Vec<Vec<Uuid>> = Vec::new();
        let mut last = None;
        for entry in found {
            let group = self.group_of(entry);
            if last != Some(group) {
                groups.push(Vec::new());
                last = Some(group);
            }
            groups.last_mut().expect("just made").push(entry.id);
        }
        let columns = columns.max(1);
        let lines = groups.iter().flat_map(|group| group.chunks(columns));
        let lines: Vec<_> = lines.collect();
        let here = lines.iter().enumerate().find_map(|(line, all)| {
            let at = all.iter().position(|id| Some(*id) == self.chosen)?;
            Some((line, at))
        });
        let next = match here {
            None => lines.first().and_then(|line| line.first()),
            Some((line, at)) => {
                let line = line.saturating_add_signed(if down { 1 } else { -1 });
                let line = lines[line.min(lines.len() - 1)];
                line.get(at).or(line.last())
            }
        };
        self.chosen = next.copied();
        self.revealed.clear();
    }
}
