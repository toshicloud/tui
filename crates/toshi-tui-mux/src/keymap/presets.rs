//! Workspace mux keybinding presets: a pure state machine from `(preset, direct_alt, mode, key)` to what
//! the mux does with the key. [`MuxPreset::Zellij`], the default, follows Zellij's own modal keys: from
//! [`MuxKeyMode::Normal`] `ctrl+p`, `ctrl+t` and `ctrl+n` enter the sticky pane, tab and resize modes, and
//! `ctrl+g` (or `ctrl+]`) toggles [`MuxKeyMode::Locked`], where every other key passes through.
//! [`MuxPreset::Leader`] arms a one-shot prefix with the Emacs-safe `ctrl+x`, [`MuxPreset::Tmux`] with
//! `ctrl+b`; both lock with `ctrl+]` alone, so `ctrl+g` stays readline's. In `zellij`, `ctrl+x` arms the
//! `leader` prefix too, as a quick leader. `ctrl+space` arms the prefix in every preset. With `direct_alt`
//! on, `zellij` and `leader` add a zero-prefix `alt+*` layer in `Normal`; `tmux` never does.
//!
//! Readline keys never reach the mux in `Normal`: `alt+b/f/d/backspace/enter` always pass through, and
//! `ctrl+a/b/c/d/e/f/h/k/n/p/r/t/u/w` do but for the preset's own keys (`zellij`'s `ctrl+n/p/t`, a leader).
//!
//! The pane, tab and resize modes are sticky: a move (focus, tab or resize) stays in the mode, any other
//! command runs once and goes back to `Normal`, and `esc`, `enter` or the mode's own key leaves. Outside
//! `Locked`, a key the mode does not bind leaves it for `Normal` and passes through, so an app's
//! own `ctrl+x ctrl+e` or `ctrl+x [` still works after the prefix.
//!
//! The presets bind pane, tab and layout commands only. An app adds its own with [`MuxCustomAction`]s.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use super::chord::Chord;
use super::custom::MuxCustomAction;
use super::help::{is_alt_question, normalize_macos_alt_mux_char};
use super::overrides::{MuxOverrides, MuxPluginBinding};

/// A workspace mux keybinding preset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MuxPreset {
    /// Zellij's modal keys: `ctrl+p` / `ctrl+t` / `ctrl+n` modes, `ctrl+g` lock, `ctrl+x` quick leader.
    #[default]
    Zellij,
    /// The Emacs-safe leader `ctrl+x` / `ctrl+space` alone.
    Leader,
    /// tmux's `ctrl+b` / `ctrl+space` prefix.
    Tmux,
}

impl MuxPreset {
    /// Every preset, in config order.
    pub const ALL: [Self; 3] = [Self::Zellij, Self::Leader, Self::Tmux];

    /// The preset a config value names, trimmed and case-insensitive: `zellij` (or its old name `default`),
    /// `leader` or `tmux`.
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        if s.eq_ignore_ascii_case("default") {
            return Some(Self::Zellij);
        }
        Self::ALL
            .into_iter()
            .find(|preset| preset.as_str().eq_ignore_ascii_case(s))
    }

    /// The config name of the preset.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Zellij => "zellij",
            Self::Leader => "leader",
            Self::Tmux => "tmux",
        }
    }

    /// The `ctrl+<char>` that arms the prefix, beside `ctrl+space`.
    const fn leader(self) -> char {
        match self {
            Self::Zellij | Self::Leader => 'x',
            Self::Tmux => 'b',
        }
    }
}

/// Where the mux key router is: what the next key means.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MuxKeyMode {
    /// Idle: only the preset's mode and leader keys, the lock and (with `direct_alt`) the `alt+*` layer
    /// reach the mux.
    #[default]
    Normal,
    /// Zellij's sticky pane mode, until `esc`, `enter` or `ctrl+p`.
    Pane,
    /// Zellij's sticky tab mode, until `esc`, `enter` or `ctrl+t`.
    Tab,
    /// Sticky resize mode, until `esc`, `enter` or `ctrl+n`.
    Resize,
    /// Every key but the lock toggle goes to the focused pane.
    Locked,
    /// The prefix is armed: the next key is a mux command.
    PrefixArmed,
}

impl MuxKeyMode {
    /// The footer's mode indicator.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::Pane => "PANE",
            Self::Tab => "TAB",
            Self::Resize => "RESIZE",
            Self::Locked => "LOCKED",
            Self::PrefixArmed => "PREFIX",
        }
    }
}

/// A command the mux runs for a key.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum MuxCommand {
    /// Focus the nearest pane to the left.
    FocusLeft,
    /// Focus the nearest pane below.
    FocusDown,
    /// Focus the nearest pane above.
    FocusUp,
    /// Focus the nearest pane to the right.
    FocusRight,
    /// Focus the next pane in order.
    FocusNextPane,
    /// Focus the next pane in order, or show the next tab when the tab has one pane.
    FocusCycleNext,
    /// Focus the previous pane in order, or show the previous tab when the tab has one pane.
    FocusCyclePrev,
    /// Focus the nearest pane to the left, or show the previous tab when there is none.
    FocusLeftOrPrevTab,
    /// Focus the nearest pane to the right, or show the next tab when there is none.
    FocusRightOrNextTab,
    /// Split the focused pane, the new pane on the right.
    SplitRight,
    /// Split the focused pane, the new pane below.
    SplitDown,
    /// Split the focused pane, the new pane above.
    SplitTop,
    /// Split the focused pane, the new pane on the left.
    SplitLeft,
    /// Split the focused pane along its longer side.
    SplitAuto,
    /// Open a new pane stacked on the focused one.
    StackNewPane,
    /// Move the focused pane's divider left.
    ResizeLeft,
    /// Move the focused pane's divider down.
    ResizeDown,
    /// Move the focused pane's divider up.
    ResizeUp,
    /// Move the focused pane's divider right.
    ResizeRight,
    /// Grow the focused pane.
    ResizeGrow,
    /// Shrink the focused pane.
    ResizeShrink,
    /// Zoom the focused pane, or end its zoom.
    ZoomPane,
    /// Close the focused pane.
    ClosePane,
    /// Show the previous pane of the focused stack.
    CycleStackPrev,
    /// Show the next pane of the focused stack.
    CycleStackNext,
    /// Open a tab.
    NewTab,
    /// Close the shown tab.
    CloseTab,
    /// Rename the shown tab.
    RenameTab,
    /// Show the tab at this 0-based index.
    SwitchTab(usize),
    /// Show the previous tab.
    PrevTab,
    /// Show the next tab.
    NextTab,
    /// Show the tab shown before this one.
    ToggleLastTab,
    /// Move the focused pane into a tab of its own.
    BreakPane,
    /// Lock the focused pane, so every other key goes to it, or unlock it.
    ToggleLock,
    /// Show the keymap help.
    OpenKeymapHelp,
    /// Open the command palette.
    OpenCommandPalette,
    /// Send this key itself to the focused pane, as for a doubled leader.
    SendLiteral(KeyEvent),
    /// Run the app's [`MuxCustomAction`] with this ID.
    Custom(String),
}

/// What the mux does with one key.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum MuxKeyOutcome {
    /// Run a command.
    Command(MuxCommand),
    /// Run an action a plugin bound a mux key to ([`MuxPluginBinding`]).
    PluginAction {
        /// Owning plugin identifier.
        plugin_id: String,
        /// The binding's name; may be empty.
        binding: String,
        /// The action, in whatever form the app and its plugins agreed on.
        action: String,
    },
    /// The key moved the router to this mode and runs nothing.
    ModeChanged(MuxKeyMode),
    /// The mux does not take the key: it goes on to the focused pane.
    PassThrough,
}

/// The mux key router: a preset, `direct_alt`, the current mode, user overrides, plugin bindings and the
/// app's own commands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MuxKeyRouter {
    preset: MuxPreset,
    direct_alt: bool,
    mode: MuxKeyMode,
    pending_chord: Option<Chord>,
    overrides: MuxOverrides,
    plugin_bindings: Vec<MuxPluginBinding>,
    custom_actions: Vec<MuxCustomAction>,
}

impl MuxKeyRouter {
    /// A router in [`MuxKeyMode::Normal`].
    pub fn new(preset: MuxPreset, direct_alt: bool) -> Self {
        Self {
            preset,
            direct_alt,
            mode: MuxKeyMode::Normal,
            pending_chord: None,
            overrides: MuxOverrides::default(),
            plugin_bindings: Vec::new(),
            custom_actions: Vec::new(),
        }
    }

    /// This router with the app's own commands.
    #[must_use]
    pub fn with_custom_actions(mut self, actions: Vec<MuxCustomAction>) -> Self {
        self.custom_actions = actions;
        self
    }

    /// The app's own commands.
    pub fn custom_actions(&self) -> &[MuxCustomAction] {
        &self.custom_actions
    }

    /// The active preset.
    pub const fn preset(&self) -> MuxPreset {
        self.preset
    }

    /// Whether the zero-prefix `alt+*` layer is on.
    pub const fn direct_alt(&self) -> bool {
        self.direct_alt
    }

    /// Switch preset; the mode goes back to `Normal`, since another preset's modes mean nothing here.
    pub fn set_preset(&mut self, preset: MuxPreset) {
        self.preset = preset;
        self.mode = MuxKeyMode::Normal;
        self.pending_chord = None;
    }

    /// Turn the zero-prefix `alt+*` layer on or off.
    pub fn set_direct_alt(&mut self, direct_alt: bool) {
        self.direct_alt = direct_alt;
    }

    /// Replace the user overrides.
    pub fn set_overrides(&mut self, overrides: MuxOverrides) {
        self.overrides = overrides;
    }

    /// The active user overrides.
    pub fn overrides(&self) -> &MuxOverrides {
        &self.overrides
    }

    /// Replace the plugin bindings. The router trusts them: check each with [`Self::claims`] and
    /// [`MuxOverrides::conflicts_with`] first.
    pub fn set_plugin_bindings(&mut self, bindings: Vec<MuxPluginBinding>) {
        self.plugin_bindings = bindings;
    }

    /// The active plugin bindings.
    pub fn plugin_bindings(&self) -> &[MuxPluginBinding] {
        &self.plugin_bindings
    }

    /// The current mode.
    pub const fn mode(&self) -> MuxKeyMode {
        self.mode
    }

    /// Drop any armed prefix, mode or lock.
    pub fn reset_mode(&mut self) {
        self.mode = MuxKeyMode::Normal;
        self.pending_chord = None;
    }

    /// Sync the router's `Locked` state with the focused pane's lock flag.
    pub fn set_locked(&mut self, locked: bool) {
        self.pending_chord = None;
        self.mode = if locked {
            MuxKeyMode::Locked
        } else if self.mode == MuxKeyMode::Locked {
            MuxKeyMode::Normal
        } else {
            self.mode
        };
    }

    /// True when the pending first chord plus `event` matches an explicit 2-chord user override or
    /// plugin binding.
    pub fn has_pending_sequence_match(&self, event: KeyEvent) -> bool {
        let Some(first) = self.pending_chord else {
            return false;
        };
        let seq = [first, Chord::from_event(&event)];
        self.overrides.match_exact(&seq).is_some()
            || self.plugin_bindings.iter().any(|b| b.chords == seq)
    }

    fn match_plugin(&self, chords: &[Chord]) -> Option<MuxKeyOutcome> {
        self.plugin_bindings
            .iter()
            .find(|b| b.chords == chords)
            .map(|b| MuxKeyOutcome::PluginAction {
                plugin_id: b.plugin_id.clone(),
                binding: b.binding.clone(),
                action: b.action.clone(),
            })
    }

    fn has_plugin_prefix(&self, chord: Chord) -> bool {
        self.plugin_bindings
            .iter()
            .any(|b| b.chords.len() == 2 && b.chords[0] == chord)
    }

    /// Route one key through the user overrides, the plugin bindings, the active preset's built-in table and
    /// the app's own commands, in that order. A sequence that starts with a sticky mode's key enters that
    /// mode; a second key that does not complete the sequence means what it always means there.
    pub fn handle(&mut self, event: KeyEvent) -> MuxKeyOutcome {
        if event.kind == KeyEventKind::Release {
            return MuxKeyOutcome::PassThrough;
        }
        let chord = Chord::from_event(&event);
        let key = Key::of(&event);
        let zellij = self.preset == MuxPreset::Zellij;
        if key.is_lock() || (zellij && key.is_ctrl('g')) || self.overrides.is_custom_lock(chord) {
            self.pending_chord = None;
            self.mode = if self.mode == MuxKeyMode::Locked {
                MuxKeyMode::Normal
            } else {
                MuxKeyMode::Locked
            };
            return MuxKeyOutcome::Command(MuxCommand::ToggleLock);
        }
        if self.mode == MuxKeyMode::Locked {
            return MuxKeyOutcome::PassThrough;
        }
        if let Some(first) = self.pending_chord.take() {
            if key.is_plain(KeyCode::Esc) {
                self.mode = MuxKeyMode::Normal;
                return MuxKeyOutcome::ModeChanged(MuxKeyMode::Normal);
            }
            let seq = [first, chord];
            if let Some(cmd) = self.overrides.match_exact(&seq) {
                self.mode = MuxKeyMode::Normal;
                return MuxKeyOutcome::Command(cmd);
            }
            if let Some(outcome) = self.match_plugin(&seq) {
                self.mode = MuxKeyMode::Normal;
                return outcome;
            }
            if self.mode == MuxKeyMode::PrefixArmed && !is_preset_leader(self.preset, first) {
                self.mode = MuxKeyMode::Normal;
                return MuxKeyOutcome::PassThrough;
            }
        } else if self.mode == MuxKeyMode::Normal {
            if let Some(cmd) = self.overrides.match_exact(&[chord]) {
                return MuxKeyOutcome::Command(cmd);
            }
            if let Some(outcome) = self.match_plugin(&[chord]) {
                return outcome;
            }
            if self.overrides.has_prefix(chord) || self.has_plugin_prefix(chord) {
                self.pending_chord = Some(chord);
                self.mode = match self.route_with_custom(self.mode, event) {
                    (_, MuxKeyOutcome::ModeChanged(mode)) => mode,
                    _ => MuxKeyMode::PrefixArmed,
                };
                return MuxKeyOutcome::ModeChanged(self.mode);
            }
        }
        let (mode, outcome) = self.route_with_custom(self.mode, event);
        self.pending_chord = (mode == MuxKeyMode::PrefixArmed).then_some(chord);
        if let MuxKeyOutcome::Command(cmd) = &outcome
            && self.overrides.is_unbound(cmd)
        {
            self.mode = MuxKeyMode::Normal;
            self.pending_chord = None;
            return MuxKeyOutcome::PassThrough;
        }
        self.mode = mode;
        outcome
    }

    /// [`Self::route`] with this router's preset, then the app's own commands for a key it left. A custom
    /// command runs once and goes back to `Normal`.
    pub(super) fn route_with_custom(&self, mode: MuxKeyMode, event: KeyEvent) -> Routed {
        let routed = Self::route(self.preset, self.direct_alt, mode, event);
        if routed.1 != MuxKeyOutcome::PassThrough || event.kind == KeyEventKind::Release {
            return routed;
        }
        let mut key = exact_key(event);
        match mode {
            MuxKeyMode::Locked => return routed,
            MuxKeyMode::Normal if !self.direct_alt => return routed,
            MuxKeyMode::Normal if key.1 == KeyModifiers::ALT => {
                key.0 = alt_layer_code(event);
            }
            _ => {}
        }
        self.custom_actions
            .iter()
            .find(|action| {
                action.keys.iter().any(|bound| {
                    (bound.preset, bound.mode) == (self.preset, mode)
                        && exact_key(bound.event()) == key
                })
            })
            .map_or(routed, |action| done(action.command()))
    }

    /// The mode one key leads to and what `preset` alone does with it. A key release changes nothing.
    pub fn route(
        preset: MuxPreset,
        direct_alt: bool,
        mode: MuxKeyMode,
        event: KeyEvent,
    ) -> (MuxKeyMode, MuxKeyOutcome) {
        if event.kind == KeyEventKind::Release {
            return (mode, MuxKeyOutcome::PassThrough);
        }
        let key = Key::of(&event);
        let zellij = preset == MuxPreset::Zellij;
        if key.is_lock() || (zellij && key.is_ctrl('g')) {
            let next = if mode == MuxKeyMode::Locked {
                MuxKeyMode::Normal
            } else {
                MuxKeyMode::Locked
            };
            return (next, MuxKeyOutcome::Command(MuxCommand::ToggleLock));
        }
        if mode == MuxKeyMode::Locked {
            return (MuxKeyMode::Locked, MuxKeyOutcome::PassThrough);
        }
        if is_ctrl_tab(&event) {
            return done(MuxCommand::FocusCycleNext);
        }
        if is_ctrl_shift_tab(&event) {
            return done(MuxCommand::FocusCyclePrev);
        }
        match mode {
            MuxKeyMode::Resize => resize_key(key),
            MuxKeyMode::PrefixArmed if preset == MuxPreset::Tmux => tmux_prefix(key, event),
            MuxKeyMode::PrefixArmed => leader_prefix(key, event),
            MuxKeyMode::Pane if zellij => pane_key(key),
            MuxKeyMode::Tab if zellij => tab_key(key),
            // `Normal`, or a mode another preset left behind.
            _ => normal_key(preset, direct_alt, key, event),
        }
    }
}

/// The modifiers that matter for routing, with `shift` dropped from a character (its case carries it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mods {
    Plain,
    Ctrl,
    Alt,
    Other,
}

/// A key as the router reads it.
#[derive(Clone, Copy, Debug)]
struct Key {
    code: KeyCode,
    mods: Mods,
}

impl Key {
    fn of(event: &KeyEvent) -> Self {
        let (code, modifiers) = exact_key(*event);
        let mods = match modifiers {
            KeyModifiers::NONE => Mods::Plain,
            KeyModifiers::CONTROL => Mods::Ctrl,
            KeyModifiers::ALT => Mods::Alt,
            _ => Mods::Other,
        };
        Self { code, mods }
    }

    /// The character of a key typed with no modifier but `shift`.
    fn plain_char(self) -> Option<char> {
        match (self.code, self.mods) {
            (KeyCode::Char(c), Mods::Plain) => Some(c),
            _ => None,
        }
    }

    /// `ctrl+<c>`, either case.
    fn is_ctrl(self, c: char) -> bool {
        matches!(self.code, KeyCode::Char(k) if self.mods == Mods::Ctrl && k.eq_ignore_ascii_case(&c))
    }

    /// `ctrl+space`, also as the NUL some terminals send for it.
    fn is_ctrl_space(self) -> bool {
        self.is_ctrl(' ')
            || (self.code == KeyCode::Null && matches!(self.mods, Mods::Plain | Mods::Ctrl))
    }

    /// `ctrl+]`, also as the `ctrl+5` legacy terminals decode its 0x1d byte to.
    fn is_lock(self) -> bool {
        self.is_ctrl(']') || self.is_ctrl('5')
    }

    fn is_plain(self, code: KeyCode) -> bool {
        self.code == code && self.mods == Mods::Plain
    }
}

/// A key and all its modifiers, with `shift` dropped from a character (its case carries it).
fn exact_key(event: KeyEvent) -> (KeyCode, KeyModifiers) {
    let mut modifiers = event.modifiers;
    if matches!(event.code, KeyCode::Char(_)) {
        modifiers.remove(KeyModifiers::SHIFT);
    }
    (event.code, modifiers)
}

/// Whether `chord` is the preset's built-in leader (`ctrl+x`/`ctrl+b` or `ctrl+space`).
fn is_preset_leader(preset: MuxPreset, chord: Chord) -> bool {
    let key = Key::of(&KeyEvent::new(chord.code, chord.mods));
    key.is_ctrl(preset.leader()) || key.is_ctrl_space()
}

/// The mode a key leads to and its outcome: [`done`] runs a command and goes back to `Normal`, [`stay`]
/// runs one and keeps a sticky mode, [`enter`] moves to a mode, and [`LEAVE`] leaves the mode for `Normal`
/// and lets the key through.
type Routed = (MuxKeyMode, MuxKeyOutcome);

const fn done(command: MuxCommand) -> Routed {
    (MuxKeyMode::Normal, MuxKeyOutcome::Command(command))
}

const fn stay(mode: MuxKeyMode, command: MuxCommand) -> Routed {
    (mode, MuxKeyOutcome::Command(command))
}

const fn enter(mode: MuxKeyMode) -> Routed {
    (mode, MuxKeyOutcome::ModeChanged(mode))
}

const LEAVE: Routed = (MuxKeyMode::Normal, MuxKeyOutcome::PassThrough);

const FOCUS: [MuxCommand; 4] = [
    MuxCommand::FocusLeft,
    MuxCommand::FocusDown,
    MuxCommand::FocusUp,
    MuxCommand::FocusRight,
];

/// The `alt+*` focus moves: sideways past the last pane they show the neighbouring tab, as in Zellij.
const DIRECT_FOCUS: [MuxCommand; 4] = [
    MuxCommand::FocusLeftOrPrevTab,
    MuxCommand::FocusDown,
    MuxCommand::FocusUp,
    MuxCommand::FocusRightOrNextTab,
];

const RESIZE: [MuxCommand; 4] = [
    MuxCommand::ResizeLeft,
    MuxCommand::ResizeDown,
    MuxCommand::ResizeUp,
    MuxCommand::ResizeRight,
];

/// `1`..`9` as a 0-based tab index.
fn tab_index(c: char) -> Option<usize> {
    c.to_digit(10)
        .filter(|d| *d >= 1)
        .and_then(|d| usize::try_from(d - 1).ok())
}

/// `h`/`j`/`k`/`l` or an arrow, with no modifier: a focus move.
fn focus_key(key: Key) -> Option<MuxCommand> {
    if key.mods != Mods::Plain {
        return None;
    }
    direction(key.code, FOCUS)
}

/// `h`/`j`/`k`/`l` or an arrow as one of `[left, down, up, right]`.
fn direction(code: KeyCode, [left, down, up, right]: [MuxCommand; 4]) -> Option<MuxCommand> {
    match code {
        KeyCode::Char('h') | KeyCode::Left => Some(left),
        KeyCode::Char('j') | KeyCode::Down => Some(down),
        KeyCode::Char('k') | KeyCode::Up => Some(up),
        KeyCode::Char('l') | KeyCode::Right => Some(right),
        _ => None,
    }
}

/// What every prefix shares: the doubled leader sends itself to the pane, `esc` drops the prefix.
fn leader_or_esc(key: Key, event: KeyEvent, leader: char) -> Option<Routed> {
    if key.is_ctrl(leader) {
        return Some(done(MuxCommand::SendLiteral(event)));
    }
    key.is_plain(KeyCode::Esc)
        .then(|| enter(MuxKeyMode::Normal))
}

/// `esc`, `enter` or the mode's own `ctrl+<mode_key>`: back to `Normal` from a sticky mode.
fn exit_key(key: Key, mode_key: char) -> Option<Routed> {
    (key.is_plain(KeyCode::Esc) || key.is_plain(KeyCode::Enter) || key.is_ctrl(mode_key))
        .then(|| enter(MuxKeyMode::Normal))
}

/// `ctrl+tab` (without shift/alt/super).
fn is_ctrl_tab(event: &KeyEvent) -> bool {
    event.code == KeyCode::Tab && event.modifiers == KeyModifiers::CONTROL
}

/// `ctrl+shift+tab` across legacy and Kitty-enhanced terminal encodings.
fn is_ctrl_shift_tab(event: &KeyEvent) -> bool {
    let ctrl_shift = KeyModifiers::CONTROL | KeyModifiers::SHIFT;
    (event.code == KeyCode::Tab && event.modifiers == ctrl_shift)
        || (event.code == KeyCode::BackTab
            && (event.modifiers == KeyModifiers::CONTROL || event.modifiers == ctrl_shift))
}

/// `ctrl+shift+p` across Kitty `REPORT_ALTERNATE_KEYS` (`Char('P')` + `CONTROL`) and legacy
/// (`Char('p' | 'P')` + `CONTROL | SHIFT`), never matching plain lowercase `ctrl+p`.
fn is_ctrl_shift_p(event: &KeyEvent) -> bool {
    let ctrl_shift = KeyModifiers::CONTROL | KeyModifiers::SHIFT;
    (event.code == KeyCode::Char('P') && event.modifiers == KeyModifiers::CONTROL)
        || (matches!(event.code, KeyCode::Char('p' | 'P')) && event.modifiers == ctrl_shift)
}

/// Zellij's mode keys in `Normal`: lowercase `ctrl+p` pane, `ctrl+t` tab, `ctrl+n` resize.
fn zellij_mode(key: Key, event: KeyEvent) -> Option<MuxKeyMode> {
    if event.modifiers.contains(KeyModifiers::SHIFT) {
        return None;
    }
    [
        ('p', MuxKeyMode::Pane),
        ('t', MuxKeyMode::Tab),
        ('n', MuxKeyMode::Resize),
    ]
    .into_iter()
    .find_map(|(c, mode)| (key.mods == Mods::Ctrl && key.code == KeyCode::Char(c)).then_some(mode))
}

fn normal_key(preset: MuxPreset, direct_alt: bool, key: Key, event: KeyEvent) -> Routed {
    if is_ctrl_shift_p(&event) {
        return done(MuxCommand::OpenCommandPalette);
    }
    if is_alt_question(&event) {
        return done(MuxCommand::OpenKeymapHelp);
    }
    if key.is_ctrl(preset.leader()) || key.is_ctrl_space() {
        return enter(MuxKeyMode::PrefixArmed);
    }
    if preset == MuxPreset::Zellij
        && let Some(mode) = zellij_mode(key, event)
    {
        return enter(mode);
    }
    if direct_alt
        && preset != MuxPreset::Tmux
        && let Some(command) = direct_alt_key(key, event)
    {
        return (MuxKeyMode::Normal, MuxKeyOutcome::Command(command));
    }
    (MuxKeyMode::Normal, MuxKeyOutcome::PassThrough)
}

/// The key of an `alt+*` press, whichever way the terminal reports a shifted or Option-composed one.
fn alt_layer_code(event: KeyEvent) -> KeyCode {
    match event.code {
        KeyCode::Char('\\') if event.modifiers.contains(KeyModifiers::SHIFT) => KeyCode::Char('|'),
        KeyCode::Char('=') if event.modifiers.contains(KeyModifiers::SHIFT) => KeyCode::Char('+'),
        KeyCode::Char(c) => KeyCode::Char(normalize_macos_alt_mux_char(c)),
        other => other,
    }
}

/// The zero-prefix `alt+*` layer. `alt+b`, `alt+f`, `alt+d`, `alt+backspace` and `alt+enter` stay readline's.
fn direct_alt_key(key: Key, event: KeyEvent) -> Option<MuxCommand> {
    if key.mods != Mods::Alt {
        return None;
    }
    let code = alt_layer_code(event);
    if let Some(command) = direction(code, DIRECT_FOCUS) {
        return Some(command);
    }
    let KeyCode::Char(c) = code else {
        return None;
    };
    Some(match c {
        'n' => MuxCommand::SplitAuto,
        '|' => MuxCommand::SplitRight,
        '[' => MuxCommand::PrevTab,
        ']' => MuxCommand::NextTab,
        'z' => MuxCommand::ZoomPane,
        '=' | '+' => MuxCommand::ResizeGrow,
        '-' | '_' => MuxCommand::ResizeShrink,
        _ => return tab_index(c).map(MuxCommand::SwitchTab),
    })
}

/// Zellij's sticky pane mode: focus moves stay in it, every other command runs once.
fn pane_key(key: Key) -> Routed {
    if let Some(routed) = exit_key(key, 'p') {
        return routed;
    }
    if let Some(command) = focus_key(key) {
        return stay(MuxKeyMode::Pane, command);
    }
    let Some(c) = key.plain_char() else {
        return LEAVE;
    };
    done(match c {
        'p' => return stay(MuxKeyMode::Pane, MuxCommand::FocusNextPane),
        'n' => MuxCommand::SplitAuto,
        'r' => MuxCommand::SplitRight,
        'd' => MuxCommand::SplitDown,
        'u' => MuxCommand::SplitTop,
        'L' => MuxCommand::SplitLeft,
        's' => MuxCommand::StackNewPane,
        'x' => MuxCommand::ClosePane,
        'f' => MuxCommand::ZoomPane,
        '?' => MuxCommand::OpenKeymapHelp,
        _ => return LEAVE,
    })
}

/// Zellij's sticky tab mode: tab moves stay in it, every other command runs once.
fn tab_key(key: Key) -> Routed {
    if let Some(routed) = exit_key(key, 't') {
        return routed;
    }
    if key.mods != Mods::Plain {
        return LEAVE;
    }
    let sticky = match key.code {
        KeyCode::Left | KeyCode::Up | KeyCode::Char('h' | 'k') => Some(MuxCommand::PrevTab),
        KeyCode::Right | KeyCode::Down | KeyCode::Char('l' | 'j') => Some(MuxCommand::NextTab),
        KeyCode::Tab => Some(MuxCommand::ToggleLastTab),
        _ => None,
    };
    if let Some(command) = sticky {
        return stay(MuxKeyMode::Tab, command);
    }
    let KeyCode::Char(c) = key.code else {
        return LEAVE;
    };
    done(match c {
        'n' => MuxCommand::NewTab,
        'r' => MuxCommand::RenameTab,
        'x' => MuxCommand::CloseTab,
        'b' => MuxCommand::BreakPane,
        '?' => MuxCommand::OpenKeymapHelp,
        _ => return tab_index(c).map_or(LEAVE, |index| done(MuxCommand::SwitchTab(index))),
    })
}

/// Sticky resize mode: every resize key stays in it; `H`/`J`/`K`/`L` shrink.
fn resize_key(key: Key) -> Routed {
    if let Some(routed) = exit_key(key, 'n') {
        return routed;
    }
    if key.mods != Mods::Plain {
        return LEAVE;
    }
    let command = direction(key.code, RESIZE).or(match key.code {
        KeyCode::Char('+' | '=') => Some(MuxCommand::ResizeGrow),
        KeyCode::Char('-' | '_' | 'H' | 'J' | 'K' | 'L') => Some(MuxCommand::ResizeShrink),
        _ => None,
    });
    command.map_or(LEAVE, |command| stay(MuxKeyMode::Resize, command))
}

/// The `leader` preset's armed prefix, also `zellij`'s quick leader. `ctrl+e` and `[` pass through, for
/// `ctrl+x ctrl+e` and `ctrl+x [`.
fn leader_prefix(key: Key, event: KeyEvent) -> Routed {
    if let Some(routed) = leader_or_esc(key, event, 'x').or_else(|| focus_key(key).map(done)) {
        return routed;
    }
    let Some(c) = key.plain_char() else {
        return LEAVE;
    };
    done(match c {
        '|' | 'v' => MuxCommand::SplitRight,
        '-' | 's' => MuxCommand::SplitDown,
        '_' | '^' => MuxCommand::SplitTop,
        '\\' => MuxCommand::SplitLeft,
        'H' => MuxCommand::ResizeLeft,
        'J' => MuxCommand::ResizeDown,
        'K' => MuxCommand::ResizeUp,
        'L' => MuxCommand::ResizeRight,
        'r' => return enter(MuxKeyMode::Resize),
        'z' => MuxCommand::ZoomPane,
        'x' => MuxCommand::ClosePane,
        'c' => MuxCommand::NewTab,
        ',' => MuxCommand::RenameTab,
        'n' => MuxCommand::NextTab,
        'p' => MuxCommand::PrevTab,
        ']' | '}' | '>' => MuxCommand::CycleStackNext,
        '{' | '<' => MuxCommand::CycleStackPrev,
        'w' => MuxCommand::OpenCommandPalette,
        '?' => MuxCommand::OpenKeymapHelp,
        _ => return tab_index(c).map_or(LEAVE, |index| done(MuxCommand::SwitchTab(index))),
    })
}

/// The `tmux` preset's armed prefix.
fn tmux_prefix(key: Key, event: KeyEvent) -> Routed {
    if let Some(routed) = leader_or_esc(key, event, 'b').or_else(|| focus_key(key).map(done)) {
        return routed;
    }
    let Some(c) = key.plain_char() else {
        return LEAVE;
    };
    done(match c {
        '%' => MuxCommand::SplitRight,
        '"' => MuxCommand::SplitDown,
        '^' => MuxCommand::SplitTop,
        '\\' => MuxCommand::SplitLeft,
        'c' => MuxCommand::NewTab,
        ',' => MuxCommand::RenameTab,
        '0' => MuxCommand::SwitchTab(9),
        'n' => MuxCommand::NextTab,
        'p' => MuxCommand::PrevTab,
        'o' => MuxCommand::FocusNextPane,
        'z' => MuxCommand::ZoomPane,
        'x' => MuxCommand::ClosePane,
        '&' => MuxCommand::CloseTab,
        'r' => return enter(MuxKeyMode::Resize),
        'w' => MuxCommand::OpenCommandPalette,
        '?' => MuxCommand::OpenKeymapHelp,
        _ => return tab_index(c).map_or(LEAVE, |index| done(MuxCommand::SwitchTab(index))),
    })
}
