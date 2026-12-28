//! The input editor: a multiline draft with a cursor, the readline-style edits the keymap names, a
//! one-entry kill ring for `editor.yank`, and removable multimodal file/image attachment chips.
//!
//! Opt-in Vim modal editing: motions, operators, undo snapshots and the key dispatcher.

use crossterm::event::{KeyCode, KeyModifiers};

use super::buffer::is_word;
use super::{Editor, EditorMode, MAX_UNDO, VimKeyResult, VimState};

fn vim_class(c: char) -> u8 {
    if c.is_whitespace() {
        0
    } else if is_word(c) {
        1
    } else {
        2
    }
}

/// Opt-in Vim modal editing. Nothing here runs unless [`EditorMode::Vim`] is set.
impl Editor {
    /// The editor mode.
    pub fn editor_mode(&self) -> EditorMode {
        self.mode
    }

    /// Set the editor mode; Vim starts in Insert so typing works at once.
    pub fn set_editor_mode(&mut self, mode: EditorMode) {
        self.mode = mode;
        self.vim_pending = None;
        self.vim = VimState::Insert;
        self.vim_insert_dirty = false;
    }

    /// The Vim sub-state, or `None` outside Vim mode.
    pub fn vim_state(&self) -> Option<VimState> {
        (self.mode == EditorMode::Vim).then_some(self.vim)
    }

    /// Set the Vim sub-state and drop any pending operator.
    pub fn set_vim_state(&mut self, state: VimState) {
        self.vim_pending = None;
        if state != self.vim {
            self.vim_insert_dirty = false;
        }
        self.vim = state;
    }

    /// The status badge (`NOR`, `INS`, `VIS`), or `None` outside Vim mode.
    pub fn vim_badge(&self) -> Option<&'static str> {
        self.vim_state().map(VimState::badge)
    }

    /// Restore the last undo snapshot; false when there is none.
    pub fn undo(&mut self) -> bool {
        let Some((chars, cursor)) = self.undo_stack.pop() else {
            return false;
        };
        self.chars = chars;
        self.cursor = cursor.min(self.chars.len());
        if self.mode == EditorMode::Vim && self.vim == VimState::Normal {
            self.clamp_normal_cursor();
        }
        true
    }

    /// Feed one key to the Vim layer. In Default mode, always `PassThrough`.
    pub fn handle_vim_key(&mut self, code: KeyCode, mods: KeyModifiers) -> VimKeyResult {
        if self.mode != EditorMode::Vim {
            return VimKeyResult::PassThrough;
        }
        match self.vim {
            VimState::Insert => self.vim_insert_key(code, mods),
            VimState::Normal => self.vim_normal_key(code, mods),
            VimState::Visual { anchor } => self.vim_visual_key(anchor, code, mods),
        }
    }

    /// Before a change in a Vim Insert session: the session's first change snapshots the draft as
    /// it was, so one `u` in Normal mode undoes the whole session. Outside Vim Insert, nothing.
    pub(super) fn touch_vim_insert(&mut self) {
        if self.mode == EditorMode::Vim && self.vim == VimState::Insert && !self.vim_insert_dirty {
            self.push_undo();
            self.vim_insert_dirty = true;
        }
    }

    pub(super) fn push_undo(&mut self) {
        if let Some((chars, cursor)) = self.undo_stack.last()
            && *chars == self.chars
            && *cursor == self.cursor
        {
            return;
        }
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push((self.chars.clone(), self.cursor));
    }

    /// In Normal and Visual mode the cursor rests on a character, never past a non-empty line's end.
    pub(super) fn clamp_normal_cursor(&mut self) {
        self.cursor = self.cursor.min(self.chars.len());
        if self.cursor > 0
            && (self.cursor == self.chars.len() || self.chars[self.cursor] == '\n')
            && self.chars[self.cursor - 1] != '\n'
        {
            self.cursor -= 1;
        }
    }

    fn vim_next_word_start(&self, from: usize) -> usize {
        let n = self.chars.len();
        let mut i = from.min(n);
        if i < n {
            let class = vim_class(self.chars[i]);
            if class != 0 {
                while i < n && vim_class(self.chars[i]) == class {
                    i += 1;
                }
            }
        }
        while i < n && vim_class(self.chars[i]) == 0 {
            i += 1;
        }
        i
    }

    fn vim_prev_word_start(&self, from: usize) -> usize {
        let mut i = from.min(self.chars.len());
        while i > 0 && vim_class(self.chars[i - 1]) == 0 {
            i -= 1;
        }
        if i == 0 {
            return 0;
        }
        let class = vim_class(self.chars[i - 1]);
        while i > 0 && vim_class(self.chars[i - 1]) == class {
            i -= 1;
        }
        i
    }

    fn vim_word_end(&self, from: usize) -> usize {
        let n = self.chars.len();
        if from + 1 >= n {
            return from.min(n.saturating_sub(1));
        }
        let mut i = from + 1;
        while i < n && vim_class(self.chars[i]) == 0 {
            i += 1;
        }
        if i >= n {
            return n - 1;
        }
        let class = vim_class(self.chars[i]);
        while i + 1 < n && vim_class(self.chars[i + 1]) == class {
            i += 1;
        }
        i
    }

    /// The run of same-class characters (within one line) under the cursor.
    fn vim_inner_word(&self) -> Option<(usize, usize)> {
        let n = self.chars.len();
        if self.cursor >= n || self.chars[self.cursor] == '\n' {
            return None;
        }
        let class = vim_class(self.chars[self.cursor]);
        let same = |c: char| c != '\n' && vim_class(c) == class;
        let mut start = self.cursor;
        while start > 0 && same(self.chars[start - 1]) {
            start -= 1;
        }
        let mut end = self.cursor;
        while end < n && same(self.chars[end]) {
            end += 1;
        }
        Some((start, end))
    }

    /// Move the cursor for a motion key shared by Normal and Visual; false when `code` is no motion.
    fn vim_motion(&mut self, code: KeyCode) -> bool {
        match code {
            KeyCode::Char('h') | KeyCode::Left | KeyCode::Backspace => {
                if self.cursor > 0 && self.chars[self.cursor - 1] != '\n' {
                    self.cursor -= 1;
                }
            }
            KeyCode::Char('l') | KeyCode::Right => {
                if self.cursor + 1 < self.chars.len()
                    && self.chars[self.cursor] != '\n'
                    && self.chars[self.cursor + 1] != '\n'
                {
                    self.cursor += 1;
                }
            }
            KeyCode::Char('j') | KeyCode::Down => self.next_line(),
            KeyCode::Char('k') | KeyCode::Up => self.previous_line(),
            KeyCode::Char('w') => self.cursor = self.vim_next_word_start(self.cursor),
            KeyCode::Char('b') => self.cursor = self.vim_prev_word_start(self.cursor),
            KeyCode::Char('e') => self.cursor = self.vim_word_end(self.cursor),
            KeyCode::Char('0') => self.cursor = self.line_start(),
            KeyCode::Char('$') => self.cursor = self.line_end(),
            _ => return false,
        }
        self.clamp_normal_cursor();
        true
    }

    fn vim_delete_range(&mut self, from: usize, to: usize) {
        let to = to.min(self.chars.len());
        if from < to {
            self.killed = self.chars.drain(from..to).collect();
            self.yank_linewise = false;
        }
        self.cursor = from.min(self.chars.len());
    }

    fn vim_insert_key(&mut self, code: KeyCode, mods: KeyModifiers) -> VimKeyResult {
        if code == KeyCode::Esc && mods.difference(KeyModifiers::SHIFT).is_empty() {
            self.vim_pending = None;
            self.vim = VimState::Normal;
            self.vim_insert_dirty = false;
            if self.cursor > self.line_start() {
                self.cursor -= 1;
            }
            return VimKeyResult::Handled;
        }
        VimKeyResult::PassThrough
    }

    fn vim_normal_key(&mut self, code: KeyCode, mods: KeyModifiers) -> VimKeyResult {
        if mods.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER) {
            self.vim_pending = None;
            return VimKeyResult::PassThrough;
        }
        match code {
            KeyCode::Esc => {
                return if self.vim_pending.take().is_some() {
                    VimKeyResult::Handled
                } else {
                    VimKeyResult::PassThrough
                };
            }
            KeyCode::Enter => {
                self.vim_pending = None;
                return VimKeyResult::PassThrough;
            }
            _ => {}
        }
        if let Some(pending) = self.vim_pending.take() {
            self.vim_pending_key(&pending, code);
            return VimKeyResult::Handled;
        }
        if self.vim_motion(code) {
            return VimKeyResult::Handled;
        }
        let KeyCode::Char(c) = code else {
            return VimKeyResult::PassThrough;
        };
        match c {
            'i' => self.vim_enter_insert(self.cursor),
            'a' => {
                let at = if self.cursor < self.chars.len() && self.chars[self.cursor] != '\n' {
                    self.cursor + 1
                } else {
                    self.cursor
                };
                self.vim_enter_insert(at);
            }
            'I' => self.vim_enter_insert(self.line_start()),
            'A' => self.vim_enter_insert(self.line_end()),
            'o' => {
                self.push_undo();
                let end = self.line_end();
                self.chars.insert(end, '\n');
                self.cursor = end + 1;
                self.vim = VimState::Insert;
                self.vim_insert_dirty = true;
            }
            'O' => {
                self.push_undo();
                let start = self.line_start();
                self.chars.insert(start, '\n');
                self.cursor = start;
                self.vim = VimState::Insert;
                self.vim_insert_dirty = true;
            }
            'v' => {
                self.vim = VimState::Visual {
                    anchor: self.cursor,
                }
            }
            'x' => {
                if self.cursor < self.chars.len() && self.chars[self.cursor] != '\n' {
                    self.push_undo();
                    self.vim_delete_range(self.cursor, self.cursor + 1);
                    self.clamp_normal_cursor();
                }
            }
            'p' => self.vim_paste(),
            'u' => {
                self.undo();
            }
            'd' | 'c' | 'y' => self.vim_pending = Some(c.to_string()),
            _ => {}
        }
        VimKeyResult::Handled
    }

    /// `i`, `a`, `I`, `A`: no snapshot yet; the session's first change takes it
    /// ([`Editor::touch_vim_insert`]), so an Insert session that changes nothing costs no undo step.
    fn vim_enter_insert(&mut self, at: usize) {
        self.cursor = at.min(self.chars.len());
        self.vim = VimState::Insert;
        self.vim_insert_dirty = false;
    }

    fn vim_paste(&mut self) {
        if self.killed.is_empty() {
            return;
        }
        self.push_undo();
        let text: Vec<char> = self.killed.chars().collect();
        if self.yank_linewise {
            let end = self.line_end();
            let mut ins = vec!['\n'];
            ins.extend(text);
            self.chars.splice(end..end, ins);
            self.cursor = end + 1;
        } else {
            let at = if self.cursor < self.chars.len() && self.chars[self.cursor] != '\n' {
                self.cursor + 1
            } else {
                self.cursor
            };
            let len = text.len();
            self.chars.splice(at..at, text);
            self.cursor = at + len - 1;
        }
        self.clamp_normal_cursor();
    }

    fn vim_pending_key(&mut self, pending: &str, code: KeyCode) {
        let KeyCode::Char(c) = code else {
            return;
        };
        match (pending, c) {
            ("d", 'd') => self.vim_delete_line(),
            ("d", 'w') => {
                self.push_undo();
                let end = self.vim_next_word_start(self.cursor).min(self.line_end());
                self.vim_delete_range(self.cursor, end);
                self.clamp_normal_cursor();
            }
            ("y", 'y') => {
                let (start, end) = (self.line_start(), self.line_end());
                self.killed = self.chars[start..end].iter().collect();
                self.yank_linewise = true;
            }
            ("c", 'w') => {
                self.push_undo();
                let line_end = self.line_end();
                let end = match self.vim_inner_word() {
                    Some((_, end)) if !self.chars[self.cursor].is_whitespace() => end,
                    _ => self.vim_next_word_start(self.cursor).min(line_end),
                };
                self.vim_delete_range(self.cursor, end);
                self.vim = VimState::Insert;
                self.vim_insert_dirty = true;
            }
            ("d" | "c", 'i') => self.vim_pending = Some(format!("{pending}i")),
            ("di", 'w') => {
                if let Some((start, end)) = self.vim_inner_word() {
                    self.push_undo();
                    self.vim_delete_range(start, end);
                    self.clamp_normal_cursor();
                }
            }
            ("ci", 'w') => {
                self.push_undo();
                if let Some((start, end)) = self.vim_inner_word() {
                    self.vim_delete_range(start, end);
                }
                self.vim = VimState::Insert;
                self.vim_insert_dirty = true;
            }
            _ => {}
        }
    }

    fn vim_delete_line(&mut self) {
        self.push_undo();
        let (start, end) = (self.line_start(), self.line_end());
        let line: String = self.chars[start..end].iter().collect();
        let (from, to) = if end < self.chars.len() {
            (start, end + 1)
        } else if start > 0 {
            (start - 1, end)
        } else {
            (start, end)
        };
        self.chars.drain(from..to);
        self.killed = line;
        self.yank_linewise = true;
        self.cursor = from.min(self.chars.len());
        self.cursor = self.line_start();
        self.clamp_normal_cursor();
    }

    fn vim_visual_key(&mut self, anchor: usize, code: KeyCode, mods: KeyModifiers) -> VimKeyResult {
        if mods.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER) {
            return VimKeyResult::PassThrough;
        }
        if code == KeyCode::Esc {
            self.vim = VimState::Normal;
            return VimKeyResult::Handled;
        }
        if self.vim_motion(code) {
            return VimKeyResult::Handled;
        }
        let KeyCode::Char(c) = code else {
            return VimKeyResult::PassThrough;
        };
        let lo = anchor.min(self.cursor).min(self.chars.len());
        let hi = (anchor.max(self.cursor) + 1).min(self.chars.len());
        match c {
            'v' => self.vim = VimState::Normal,
            'y' => {
                self.killed = self.chars[lo..hi.max(lo)].iter().collect();
                self.yank_linewise = false;
                self.cursor = lo;
                self.vim = VimState::Normal;
                self.clamp_normal_cursor();
            }
            'd' | 'x' => {
                self.push_undo();
                self.vim_delete_range(lo, hi);
                self.vim = VimState::Normal;
                self.clamp_normal_cursor();
            }
            'c' => {
                self.push_undo();
                self.vim_delete_range(lo, hi);
                self.vim = VimState::Insert;
                self.vim_insert_dirty = true;
            }
            _ => {}
        }
        VimKeyResult::Handled
    }
}
