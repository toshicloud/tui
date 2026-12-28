//! Inline tab-rename editor state: a one-line text buffer with a cursor.

use crate::geometry::TabId;

/// Active inline tab-rename editing state rendered directly inside the tab bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabRenameState {
    /// Tab currently being renamed.
    pub tab_id: TabId,
    /// Current editor buffer.
    pub input: String,
    /// Character cursor offset (`0..=input.chars().count()`).
    pub cursor: usize,
    /// True right after opening with pre-filled text so typing or Backspace replaces cleanly.
    pub select_all: bool,
}

impl TabRenameState {
    /// Starts an inline rename session pre-filled and selected.
    pub fn new(tab_id: TabId, initial: String) -> Self {
        let cursor = initial.chars().count();
        Self {
            tab_id,
            input: initial,
            cursor,
            select_all: cursor != 0,
        }
    }

    fn byte_index(&self, char_idx: usize) -> usize {
        self.input
            .char_indices()
            .nth(char_idx)
            .map_or(self.input.len(), |(byte_idx, _)| byte_idx)
    }

    /// Empties the buffer.
    pub fn clear(&mut self) {
        self.input.clear();
        self.cursor = 0;
        self.select_all = false;
    }

    /// Types `c` at the cursor, replacing a selected buffer.
    pub fn insert_char(&mut self, c: char) {
        if self.select_all {
            self.clear();
        }
        let byte_idx = self.byte_index(self.cursor);
        self.input.insert(byte_idx, c);
        self.cursor += 1;
    }

    /// Deletes the character before the cursor, or a selected buffer.
    pub fn backspace(&mut self) {
        if self.select_all {
            self.clear();
            return;
        }
        if self.cursor == 0 {
            return;
        }
        let end = self.byte_index(self.cursor);
        let start = self.byte_index(self.cursor - 1);
        self.input.replace_range(start..end, "");
        self.cursor -= 1;
    }

    /// Deletes the character under the cursor, or a selected buffer.
    pub fn delete(&mut self) {
        if self.select_all {
            self.clear();
            return;
        }
        let len = self.input.chars().count();
        if self.cursor >= len {
            return;
        }
        let start = self.byte_index(self.cursor);
        let end = self.byte_index(self.cursor + 1);
        self.input.replace_range(start..end, "");
    }

    /// Deletes the word before the cursor and the spaces after it, or a selected buffer.
    pub fn delete_word_backward(&mut self) {
        if self.select_all {
            self.clear();
            return;
        }
        let chars: Vec<char> = self.input.chars().collect();
        let mut target = self.cursor.min(chars.len());
        while target > 0 && chars[target - 1].is_whitespace() {
            target -= 1;
        }
        while target > 0 && !chars[target - 1].is_whitespace() {
            target -= 1;
        }
        let start = self.byte_index(target);
        let end = self.byte_index(self.cursor);
        self.input.replace_range(start..end, "");
        self.cursor = target;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(state: &mut TabRenameState, text: &str) {
        text.chars().for_each(|c| state.insert_char(c));
    }

    #[test]
    fn typing_over_the_selected_name_replaces_it() {
        let mut state = TabRenameState::new(TabId(3), "old".to_owned());
        assert!(state.select_all);
        assert_eq!(state.cursor, 3);
        typed(&mut state, "new");
        assert_eq!((state.input.as_str(), state.cursor), ("new", 3));
        assert!(!state.select_all);
        assert!(!TabRenameState::new(TabId(3), String::new()).select_all);
    }

    #[test]
    fn every_delete_clears_a_selected_name() {
        for delete in [
            TabRenameState::backspace,
            TabRenameState::delete,
            TabRenameState::delete_word_backward,
        ] {
            let mut state = TabRenameState::new(TabId(0), "two words".to_owned());
            delete(&mut state);
            assert_eq!((state.input.as_str(), state.cursor), ("", 0));
            assert!(!state.select_all);
        }
    }

    #[test]
    fn edits_count_characters_not_bytes() {
        let mut state = TabRenameState::new(TabId(0), "aéコb".to_owned());
        state.select_all = false;
        state.cursor = 3;
        state.backspace();
        assert_eq!((state.input.as_str(), state.cursor), ("aéb", 2));
        state.insert_char('ü');
        assert_eq!((state.input.as_str(), state.cursor), ("aéüb", 3));
        state.delete();
        assert_eq!((state.input.as_str(), state.cursor), ("aéü", 3));
        state.delete();
        assert_eq!(state.input, "aéü", "nothing under the cursor");
        state.cursor = 0;
        state.backspace();
        assert_eq!(state.input, "aéü", "nothing before the cursor");
    }

    #[test]
    fn deleting_a_word_takes_the_spaces_after_it() {
        let mut state = TabRenameState::new(TabId(0), "api  server  x".to_owned());
        state.select_all = false;
        state.cursor = 13;
        state.delete_word_backward();
        assert_eq!((state.input.as_str(), state.cursor), ("api  x", 5));
        state.delete_word_backward();
        assert_eq!((state.input.as_str(), state.cursor), ("x", 0));
    }
}
