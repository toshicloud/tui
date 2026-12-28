//! The input editor: a multiline draft with a cursor, the readline-style edits the keymap names, a
//! one-entry kill ring for `editor.yank`, and removable multimodal file/image attachment chips.
//!
//! The readline-style buffer: text, cursor and word/line motion, the kill ring, and attachments.

#[cfg(feature = "attachments")]
use super::{Attachment, AttachmentKind, MAX_ATTACHMENTS, MAX_IMAGE_BYTES, format_bytes};
use super::{Editor, EditorMode, VimState};

pub(super) fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl Editor {
    /// An empty editor.
    pub fn new() -> Editor {
        Editor::default()
    }

    /// The draft.
    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    /// The draft is empty.
    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    /// The cursor, in characters from the start.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Put the cursor `cursor` characters from the start, at most at the end of the draft.
    pub fn set_cursor(&mut self, cursor: usize) {
        self.cursor = cursor.min(self.chars.len());
    }

    /// Replace the draft, the cursor at its end.
    pub fn set(&mut self, text: &str) {
        self.chars = text.chars().collect();
        self.cursor = self.chars.len();
    }

    /// Replace the draft as one edit (`$EDITOR` returning): in Vim mode a changed draft first
    /// snapshots the old one, so `u` restores it.
    pub fn replace_all(&mut self, text: &str) {
        if self.mode == EditorMode::Vim && self.text() != text {
            self.push_undo();
            self.vim_insert_dirty = false;
        }
        self.set(text);
        if self.mode == EditorMode::Vim && self.vim != VimState::Insert {
            self.clamp_normal_cursor();
        }
    }

    /// Empty the draft and return what it held. The kill ring keeps it, so `yank` restores it.
    pub fn take(&mut self) -> String {
        let text = self.text();
        self.chars.clear();
        self.cursor = 0;
        self.undo_stack.clear();
        self.vim_insert_dirty = false;
        text
    }

    /// Empty the draft into the kill ring.
    pub fn clear(&mut self) {
        let text = self.take();
        if !text.is_empty() {
            self.killed = text;
            self.yank_linewise = false;
        }
    }

    /// Insert one character at the cursor.
    pub fn insert(&mut self, c: char) {
        self.touch_vim_insert();
        self.chars.insert(self.cursor, c);
        self.cursor += 1;
    }

    /// Insert text at the cursor, such as a paste. Carriage returns become newlines.
    pub fn insert_str(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        for c in text.chars() {
            self.insert(c);
        }
    }

    /// The draft's characters, borrowed without allocating.
    pub fn chars(&self) -> &[char] {
        &self.chars
    }

    /// The draft's lines.
    pub fn lines(&self) -> Vec<String> {
        self.text().split('\n').map(str::to_owned).collect()
    }

    /// The cursor's line and column, from 0.
    pub fn line_col(&self) -> (usize, usize) {
        let before = &self.chars[..self.cursor];
        let line = before.iter().filter(|c| **c == '\n').count();
        let col = before.iter().rev().take_while(|c| **c != '\n').count();
        (line, col)
    }

    pub(super) fn line_start(&self) -> usize {
        self.chars[..self.cursor]
            .iter()
            .rposition(|c| *c == '\n')
            .map_or(0, |i| i + 1)
    }

    pub(super) fn line_end(&self) -> usize {
        self.chars[self.cursor..]
            .iter()
            .position(|c| *c == '\n')
            .map_or(self.chars.len(), |i| self.cursor + i)
    }

    fn word_end(&self, from: usize) -> usize {
        let mut i = from;
        while i < self.chars.len() && !is_word(self.chars[i]) {
            i += 1;
        }
        while i < self.chars.len() && is_word(self.chars[i]) {
            i += 1;
        }
        i
    }

    fn word_start(&self, from: usize) -> usize {
        let mut i = from;
        while i > 0 && !is_word(self.chars[i - 1]) {
            i -= 1;
        }
        while i > 0 && is_word(self.chars[i - 1]) {
            i -= 1;
        }
        i
    }

    fn kill(&mut self, from: usize, to: usize) {
        if from < to {
            self.touch_vim_insert();
            self.killed = self.chars.drain(from..to).collect();
            self.yank_linewise = false;
            self.cursor = from;
        }
    }

    /// Move to the start of the line.
    pub fn beginning_of_line(&mut self) {
        self.cursor = self.line_start();
    }

    /// Move to the end of the line.
    pub fn end_of_line(&mut self) {
        self.cursor = self.line_end();
    }

    /// Move to the start of the first line (beginning of the draft).
    pub fn beginning_of_buffer(&mut self) {
        self.cursor = 0;
    }

    /// Move to the end of the last line (end of the draft).
    pub fn end_of_buffer(&mut self) {
        self.cursor = self.chars.len();
    }

    /// Move one character forward.
    pub fn forward_char(&mut self) {
        self.cursor = (self.cursor + 1).min(self.chars.len());
    }

    /// Move one character back.
    pub fn backward_char(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    /// Move to the end of the next word.
    pub fn forward_word(&mut self) {
        self.cursor = self.word_end(self.cursor);
    }

    /// Move to the start of the previous word.
    pub fn backward_word(&mut self) {
        self.cursor = self.word_start(self.cursor);
    }

    /// Move up one line, keeping the column where the line is long enough. On the first line, nothing.
    pub fn previous_line(&mut self) {
        let (line, col) = self.line_col();
        if line == 0 {
            return;
        }
        let start = self.line_start();
        let prev_start = self.chars[..start - 1]
            .iter()
            .rposition(|c| *c == '\n')
            .map_or(0, |i| i + 1);
        let prev_len = start - 1 - prev_start;
        self.cursor = prev_start + col.min(prev_len);
    }

    /// Move down one line, keeping the column where the line is long enough. On the last line, nothing.
    pub fn next_line(&mut self) {
        let (_, col) = self.line_col();
        let end = self.line_end();
        if end >= self.chars.len() {
            return;
        }
        let next_start = end + 1;
        let next_end = self.chars[next_start..]
            .iter()
            .position(|c| *c == '\n')
            .map_or(self.chars.len(), |i| next_start + i);
        self.cursor = next_start + col.min(next_end - next_start);
    }

    /// Delete the character at the cursor.
    pub fn delete_char(&mut self) {
        if self.cursor < self.chars.len() {
            self.touch_vim_insert();
            self.chars.remove(self.cursor);
        }
    }

    /// Delete the character before the cursor.
    pub fn backward_delete_char(&mut self) {
        if self.cursor > 0 {
            self.touch_vim_insert();
            self.cursor -= 1;
            self.chars.remove(self.cursor);
        }
    }

    /// Swap the characters before and at the cursor, and move forward; at the end of the line, the two
    /// before it.
    pub fn transpose_chars(&mut self) {
        if self.chars.len() < 2 || self.cursor == 0 {
            return;
        }
        let at = if self.cursor >= self.chars.len() || self.chars[self.cursor] == '\n' {
            self.cursor - 1
        } else {
            self.cursor
        };
        if at == 0 || self.chars[at - 1] == '\n' || self.chars[at] == '\n' {
            return;
        }
        self.touch_vim_insert();
        self.chars.swap(at - 1, at);
        self.cursor = at + 1;
    }

    /// Swap the word before the cursor with the word after it.
    pub fn transpose_words(&mut self) {
        let second_end = self.word_end(self.cursor);
        let second_start = self.word_start(second_end);
        let first_end = {
            let mut i = second_start;
            while i > 0 && !is_word(self.chars[i - 1]) {
                i -= 1;
            }
            i
        };
        let first_start = self.word_start(first_end);
        if first_start >= first_end || second_start >= second_end || first_end > second_start {
            return;
        }
        let first: Vec<char> = self.chars[first_start..first_end].to_vec();
        let gap: Vec<char> = self.chars[first_end..second_start].to_vec();
        let second: Vec<char> = self.chars[second_start..second_end].to_vec();
        let swapped: Vec<char> = second.into_iter().chain(gap).chain(first).collect();
        self.touch_vim_insert();
        self.chars.splice(first_start..second_end, swapped);
        self.cursor = second_end;
    }

    /// Rewrite the word from the cursor, skipping any non-word characters before it, with `f` given each
    /// character's index in the word; the cursor moves to the word's end.
    fn map_word(&mut self, f: impl Fn(usize, char) -> Vec<char>) {
        let end = self.word_end(self.cursor);
        let mut start = self.cursor;
        while start < end && !is_word(self.chars[start]) {
            start += 1;
        }
        let mapped: Vec<char> = self.chars[start..end]
            .iter()
            .enumerate()
            .flat_map(|(i, c)| f(i, *c))
            .collect();
        let len = mapped.len();
        if start < end {
            self.touch_vim_insert();
        }
        self.chars.splice(start..end, mapped);
        self.cursor = start + len;
    }

    /// Upper-case from the cursor to the end of the word.
    pub fn upcase_word(&mut self) {
        self.map_word(|_, c| c.to_uppercase().collect());
    }

    /// Lower-case from the cursor to the end of the word.
    pub fn downcase_word(&mut self) {
        self.map_word(|_, c| c.to_lowercase().collect());
    }

    /// Capitalize the word from the cursor: its first letter upper-case, the rest lower-case.
    pub fn capitalize_word(&mut self) {
        self.map_word(|i, c| {
            if i == 0 {
                c.to_uppercase().collect()
            } else {
                c.to_lowercase().collect()
            }
        });
    }

    /// Delete to the end of the line; at its end, the newline.
    pub fn kill_line(&mut self) {
        let end = self.line_end();
        let end = if end == self.cursor {
            (end + 1).min(self.chars.len())
        } else {
            end
        };
        self.kill(self.cursor, end);
    }

    /// Delete to the start of the line; at its start, the newline before it.
    pub fn backward_kill_line(&mut self) {
        let start = self.line_start();
        let start = if start == self.cursor {
            self.cursor.saturating_sub(1)
        } else {
            start
        };
        self.kill(start, self.cursor);
    }

    /// Delete to the end of the next word.
    pub fn kill_word(&mut self) {
        let end = self.word_end(self.cursor);
        self.kill(self.cursor, end);
    }

    /// Delete back to the start of the previous word.
    pub fn backward_kill_word(&mut self) {
        let start = self.word_start(self.cursor);
        self.kill(start, self.cursor);
    }

    /// Delete back to the previous whitespace.
    pub fn unix_word_rubout(&mut self) {
        let mut i = self.cursor;
        while i > 0 && self.chars[i - 1].is_whitespace() {
            i -= 1;
        }
        while i > 0 && !self.chars[i - 1].is_whitespace() {
            i -= 1;
        }
        self.kill(i, self.cursor);
    }

    /// Insert the last deleted text at the cursor.
    pub fn yank(&mut self) {
        let killed = self.killed.clone();
        self.insert_str(&killed);
    }

    /// Replace the character range `start..end` with `replacement` and place the cursor after it.
    pub fn replace_range(&mut self, start: usize, end: usize, replacement: &str) {
        let start = start.min(self.chars.len());
        let end = end.min(self.chars.len()).max(start);
        let rep: Vec<char> = replacement.chars().collect();
        let new_cursor = start + rep.len();
        self.touch_vim_insert();
        self.chars.splice(start..end, rep);
        self.cursor = new_cursor;
    }

    /// Whether the cursor is on the first line of the draft.
    pub fn on_first_line(&self) -> bool {
        !self.chars[..self.cursor].contains(&'\n')
    }

    /// Whether the cursor is on the last line of the draft.
    pub fn on_last_line(&self) -> bool {
        !self.chars[self.cursor..].contains(&'\n')
    }

    #[cfg(feature = "attachments")]
    /// Attached files and images waiting to be sent with the prompt.
    pub fn attachments(&self) -> &[Attachment] {
        &self.attachments
    }

    /// Whether the composer has text (or attachments when the `attachments` feature is enabled).
    pub fn has_content(&self) -> bool {
        #[cfg(feature = "attachments")]
        {
            !self.chars.is_empty() || !self.attachments.is_empty()
        }
        #[cfg(not(feature = "attachments"))]
        {
            !self.chars.is_empty()
        }
    }

    #[cfg(feature = "attachments")]
    /// Add an attachment chip, rejecting attachments beyond [`MAX_ATTACHMENTS`] or oversized images.
    pub fn push_attachment(&mut self, attachment: Attachment) -> Result<(), String> {
        if self.attachments.len() >= MAX_ATTACHMENTS {
            return Err(format!("at most {MAX_ATTACHMENTS} attachments per prompt"));
        }
        if let AttachmentKind::Image { data, .. } = &attachment.kind
            && data.len() as u64 > MAX_IMAGE_BYTES
        {
            return Err(format!(
                "image exceeds maximum size ({})",
                format_bytes(MAX_IMAGE_BYTES)
            ));
        }
        self.attachments.push(attachment);
        Ok(())
    }

    #[cfg(feature = "attachments")]
    /// Remove and return the last attachment chip, if any.
    pub fn remove_last_attachment(&mut self) -> Option<Attachment> {
        self.attachments.pop()
    }

    #[cfg(feature = "attachments")]
    /// Take all attachments out of the editor.
    pub fn take_attachments(&mut self) -> Vec<Attachment> {
        std::mem::take(&mut self.attachments)
    }

    #[cfg(feature = "attachments")]
    /// Clear all attachments.
    pub fn clear_attachments(&mut self) {
        self.attachments.clear();
    }
}
