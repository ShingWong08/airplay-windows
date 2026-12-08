//! Which row of a list is selected, and which rows fit on the screen around it.

use std::ops::Range;

use super::keys::{DOWN, END, HOME, PAGE_DOWN, PAGE_UP, UP};

/// A list's selection and scroll position.
#[derive(Default)]
pub struct List {
    pub selected: usize,
    // The first row on screen.
    top: usize,
    // Rows that fit when it was last drawn; Page Up and Page Down move by this many.
    visible: usize,
}

impl List {
    /// A list with the given row selected.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - selected (usize): The row to start on.
    /// Returns:
    ///     List: Not yet scrolled; the first draw scrolls it to the selection.
    pub fn at(selected: usize) -> Self {
        List {
            selected,
            ..List::default()
        }
    }

    /// Move the selection for an arrow, Home, End, Page Up or Page Down key.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - code (u16): The key's virtual-key code.
    ///         - count (usize): Rows in the list.
    /// Returns:
    ///     bool: Whether the key was one of these.
    pub fn navigate(&mut self, code: u16, count: usize) -> bool {
        let last = count.saturating_sub(1);
        let page = self.visible.max(1);

        self.selected = match code {
            UP => self.selected.saturating_sub(1),
            DOWN => (self.selected + 1).min(last),
            PAGE_UP => self.selected.saturating_sub(page),
            PAGE_DOWN => (self.selected + page).min(last),
            HOME => 0,
            END => last,
            _ => return false,
        };

        true
    }

    /// The rows to draw, scrolled so the selected one shows.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - count (usize): Rows in the list.
    ///         - visible (usize): Rows that fit on the screen.
    /// Returns:
    ///     Range<usize>: Indexes of the rows to draw.
    pub fn window(&mut self, count: usize, visible: usize) -> Range<usize> {
        self.visible = visible;
        self.selected = self.selected.min(count.saturating_sub(1));
        if self.selected < self.top {
            self.top = self.selected;
        }
        if self.selected >= self.top + visible {
            self.top = self.selected + 1 - visible;
        }
        self.top = self.top.min(count.saturating_sub(visible));

        self.top..(self.top + visible).min(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selectionStaysInsideTheList() {
        let mut list = List::default();
        list.navigate(UP, 5);
        assert_eq!(list.selected, 0);
        list.navigate(END, 5);
        assert_eq!(list.selected, 4);
        list.navigate(DOWN, 5);
        assert_eq!(list.selected, 4);
    }

    #[test]
    fn windowFollowsTheSelection() {
        let mut list = List::default();
        assert_eq!(list.window(10, 3), 0..3);
        list.navigate(PAGE_DOWN, 10);
        list.navigate(PAGE_DOWN, 10);
        assert_eq!(list.selected, 6);
        assert_eq!(list.window(10, 3), 4..7);
        list.navigate(HOME, 10);
        assert_eq!(list.window(10, 3), 0..3);
    }
}
