//! The workspace mux presets: Zellij's sticky modal keys (the default), the `leader` and `tmux` prefixes,
//! the `alt+*` layer, the lock, sticky resize, and the guarantee that readline keys pass through in
//! `Normal`.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use toshi_tui_mux::keymap::{MuxCommand as M, MuxKeyMode, MuxKeyOutcome, MuxKeyRouter, MuxPreset};

use crate::support::app_actions;

fn key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
    KeyEvent::new(code, modifiers)
}

fn ch(c: char) -> KeyEvent {
    let modifiers = if c.is_ascii_uppercase() {
        KeyModifiers::SHIFT
    } else {
        KeyModifiers::NONE
    };
    key(KeyCode::Char(c), modifiers)
}

fn ctrl(c: char) -> KeyEvent {
    key(KeyCode::Char(c), KeyModifiers::CONTROL)
}

fn alt(c: char) -> KeyEvent {
    key(KeyCode::Char(c), KeyModifiers::ALT)
}

fn alt_code(code: KeyCode) -> KeyEvent {
    key(code, KeyModifiers::ALT)
}

fn plain(code: KeyCode) -> KeyEvent {
    key(code, KeyModifiers::NONE)
}

/// Feeds `keys` to a fresh router; the outcomes and the mode it ends in.
fn run(preset: MuxPreset, direct_alt: bool, keys: &[KeyEvent]) -> (Vec<MuxKeyOutcome>, MuxKeyMode) {
    let mut router = MuxKeyRouter::new(preset, direct_alt).with_custom_actions(app_actions());
    let outcomes = keys.iter().map(|k| router.handle(*k)).collect();
    (outcomes, router.mode())
}

/// The outcome of the last key of `keys`, and the mode after it.
fn last(preset: MuxPreset, direct_alt: bool, keys: &[KeyEvent]) -> (MuxKeyOutcome, MuxKeyMode) {
    let (outcomes, mode) = run(preset, direct_alt, keys);
    (outcomes.last().expect("one key at least").clone(), mode)
}

fn cmd(c: M) -> MuxKeyOutcome {
    MuxKeyOutcome::Command(c)
}

/// The app command `id`.
fn app(id: &str) -> M {
    M::Custom(id.to_owned())
}

fn entered(mode: MuxKeyMode) -> (MuxKeyOutcome, MuxKeyMode) {
    (MuxKeyOutcome::ModeChanged(mode), mode)
}

const PASS: MuxKeyOutcome = MuxKeyOutcome::PassThrough;
const NORMAL: MuxKeyMode = MuxKeyMode::Normal;
const Z: MuxPreset = MuxPreset::Zellij;

fn readline_keys() -> Vec<KeyEvent> {
    let mut keys: Vec<KeyEvent> = "abcdefhknprtuw".chars().map(ctrl).collect();
    keys.extend(['b', 'f', 'd'].map(alt));
    keys.push(key(KeyCode::Backspace, KeyModifiers::ALT));
    keys.push(key(KeyCode::Enter, KeyModifiers::ALT));
    keys
}

#[test]
fn readline_keys_never_reach_the_mux_in_normal() {
    for preset in MuxPreset::ALL {
        // The preset's own keys: zellij's mode keys and tmux's leader.
        let claimed: &[KeyEvent] = match preset {
            MuxPreset::Zellij => &[ctrl('p'), ctrl('t'), ctrl('n')],
            MuxPreset::Leader => &[],
            MuxPreset::Tmux => &[ctrl('b')],
        };
        for direct_alt in [true, false] {
            for k in readline_keys() {
                if claimed.contains(&k) {
                    continue;
                }
                assert_eq!(
                    MuxKeyRouter::route(preset, direct_alt, NORMAL, k),
                    (NORMAL, PASS),
                    "{preset:?} direct_alt={direct_alt} {k:?}"
                );
            }
        }
    }
}

#[test]
fn preset_names_parse_case_insensitively_and_default_is_zellij() {
    assert_eq!(MuxPreset::ALL, [Z, MuxPreset::Leader, MuxPreset::Tmux]);
    for preset in MuxPreset::ALL {
        assert_eq!(MuxPreset::parse(preset.as_str()), Some(preset));
    }
    assert_eq!(
        MuxPreset::ALL.map(MuxPreset::as_str),
        ["zellij", "leader", "tmux"]
    );
    assert_eq!(MuxPreset::parse("  Zellij "), Some(Z));
    assert_eq!(MuxPreset::parse("default"), Some(Z), "the old name");
    assert_eq!(MuxPreset::parse(" DEFAULT"), Some(Z));
    assert_eq!(MuxPreset::parse("Leader"), Some(MuxPreset::Leader));
    assert_eq!(MuxPreset::parse("TMUX"), Some(MuxPreset::Tmux));
    assert_eq!(MuxPreset::parse("screen"), None);
    assert_eq!(MuxPreset::default(), Z);
    assert_eq!(MuxKeyMode::default(), NORMAL);
    let labels = [
        (NORMAL, "NORMAL"),
        (MuxKeyMode::Pane, "PANE"),
        (MuxKeyMode::Tab, "TAB"),
        (MuxKeyMode::Resize, "RESIZE"),
        (MuxKeyMode::Locked, "LOCKED"),
        (MuxKeyMode::PrefixArmed, "PREFIX"),
    ];
    for (mode, label) in labels {
        assert_eq!(mode.label(), label);
    }
}

#[test]
fn each_leader_and_ctrl_space_arm_the_prefix() {
    let spaces = [
        ctrl(' '),
        plain(KeyCode::Null),
        key(KeyCode::Null, KeyModifiers::CONTROL),
    ];
    let armed = MuxKeyMode::PrefixArmed;
    for (preset, leader) in [(Z, 'x'), (MuxPreset::Leader, 'x'), (MuxPreset::Tmux, 'b')] {
        for k in spaces.iter().copied().chain([ctrl(leader)]) {
            assert_eq!(last(preset, true, &[k]), entered(armed), "{preset:?} {k:?}");
        }
        // A doubled leader sends the leader itself to the pane.
        assert_eq!(
            last(preset, true, &[ctrl(leader), ctrl(leader)]),
            (cmd(M::SendLiteral(ctrl(leader))), NORMAL)
        );
    }
    assert_eq!(last(MuxPreset::Leader, true, &[ctrl('b')]), (PASS, NORMAL));
    assert_eq!(last(MuxPreset::Tmux, true, &[ctrl('x')]), (PASS, NORMAL));
}

#[test]
fn zellij_mode_keys_enter_their_mode_only_in_zellij() {
    for (k, mode) in [
        (ctrl('p'), MuxKeyMode::Pane),
        (ctrl('t'), MuxKeyMode::Tab),
        (ctrl('n'), MuxKeyMode::Resize),
    ] {
        for direct_alt in [true, false] {
            assert_eq!(last(Z, direct_alt, &[k]), entered(mode), "{k:?}");
        }
        for preset in [MuxPreset::Leader, MuxPreset::Tmux] {
            assert_eq!(last(preset, true, &[k]), (PASS, NORMAL), "{preset:?} {k:?}");
        }
    }
    // Pane and tab modes are zellij's own: another preset routes them as `Normal`.
    for mode in [MuxKeyMode::Pane, MuxKeyMode::Tab] {
        for preset in [MuxPreset::Leader, MuxPreset::Tmux] {
            assert_eq!(
                MuxKeyRouter::route(preset, false, mode, ch('h')),
                (NORMAL, PASS),
                "{preset:?} {mode:?}"
            );
        }
    }
}

#[test]
fn leader_prefix_commands_run_once_and_return_to_normal_in_leader_and_zellij() {
    let table = [
        (ch('|'), M::SplitRight),
        (ch('v'), M::SplitRight),
        (ch('-'), M::SplitDown),
        (ch('s'), M::SplitDown),
        (ch('_'), M::SplitTop),
        (ch('^'), M::SplitTop),
        (ch('\\'), M::SplitLeft),
        (ch('h'), M::FocusLeft),
        (plain(KeyCode::Down), M::FocusDown),
        (ch('k'), M::FocusUp),
        (ch('l'), M::FocusRight),
        (ch('H'), M::ResizeLeft),
        (ch('J'), M::ResizeDown),
        (ch('K'), M::ResizeUp),
        (ch('L'), M::ResizeRight),
        (ch('z'), M::ZoomPane),
        (ch('x'), M::ClosePane),
        (ch('c'), M::NewTab),
        (ch('1'), M::SwitchTab(0)),
        (ch('9'), M::SwitchTab(8)),
        (ch('n'), M::NextTab),
        (ch('p'), M::PrevTab),
        (ch(']'), M::CycleStackNext),
        (ch('}'), M::CycleStackNext),
        (ch('{'), M::CycleStackPrev),
        (ch('<'), M::CycleStackPrev),
        (ch('i'), app("toggle_inbox")),
        (ch('S'), app("toggle_share_mode")),
        (ch('o'), app("toggle_observe")),
        (ch('e'), app("focus_files")),
        (ch(' '), app("focus_chat")),
        (ch('?'), M::OpenKeymapHelp),
    ];
    for preset in [Z, MuxPreset::Leader] {
        for (k, c) in table.clone() {
            assert_eq!(
                last(preset, false, &[ctrl('x'), k]),
                (cmd(c.clone()), NORMAL),
                "{preset:?} {k:?}"
            );
        }
        assert_eq!(
            last(preset, false, &[ctrl('x'), plain(KeyCode::Esc)]),
            entered(NORMAL)
        );
        assert_eq!(
            last(preset, false, &[ctrl('x'), ch('r')]),
            entered(MuxKeyMode::Resize)
        );
    }
}

#[test]
fn leader_prefix_leaves_ctrl_x_ctrl_e_and_ctrl_x_bracket_to_the_keymap() {
    for preset in [Z, MuxPreset::Leader] {
        for k in [ctrl('e'), ch('['), ch('q'), alt('x')] {
            assert_eq!(
                last(preset, true, &[ctrl('x'), k]),
                (PASS, NORMAL),
                "{preset:?} {k:?}"
            );
        }
    }
}
#[test]
fn zellij_locks_with_ctrl_g_or_ctrl_bracket_from_any_mode() {
    let lock = (cmd(M::ToggleLock), MuxKeyMode::Locked);
    let unlock = (cmd(M::ToggleLock), NORMAL);
    let modes = [
        vec![],
        vec![ctrl('p')],
        vec![ctrl('t')],
        vec![ctrl('n')],
        vec![ctrl('x')],
    ];
    for toggle in [ctrl('g'), ctrl(']'), ctrl('5')] {
        for before in &modes {
            let mut keys = before.clone();
            keys.push(toggle);
            assert_eq!(last(Z, true, &keys), lock, "{keys:?}");
        }
        // Locked, every other key goes to the pane, the mode keys and the alt layer too.
        let mut keys = vec![toggle];
        for k in [
            ctrl('p'),
            ctrl('t'),
            ctrl('n'),
            ctrl('x'),
            alt('h'),
            ch('q'),
            plain(KeyCode::Esc),
        ] {
            keys.push(k);
            assert_eq!(last(Z, true, &keys), (PASS, MuxKeyMode::Locked), "{k:?}");
        }
        for unlock_key in [ctrl('g'), ctrl(']')] {
            let mut again = keys.clone();
            again.push(unlock_key);
            assert_eq!(
                last(Z, true, &again),
                unlock,
                "{toggle:?} then {unlock_key:?}"
            );
        }
    }
}

#[test]
fn leader_and_tmux_lock_with_ctrl_bracket_alone_and_leave_ctrl_g_to_readline() {
    for preset in [MuxPreset::Leader, MuxPreset::Tmux] {
        let prefix = if preset == MuxPreset::Tmux { 'b' } else { 'x' };
        assert_eq!(
            last(preset, true, &[ctrl('g')]),
            (PASS, NORMAL),
            "{preset:?}"
        );
        assert_eq!(
            last(preset, true, &[ctrl(']')]),
            (cmd(M::ToggleLock), MuxKeyMode::Locked)
        );
        assert_eq!(
            last(preset, true, &[ctrl(prefix), ctrl(']')]),
            (cmd(M::ToggleLock), MuxKeyMode::Locked),
            "{preset:?} after the prefix"
        );
        assert_eq!(
            last(preset, true, &[ctrl(']'), ctrl('g')]),
            (PASS, MuxKeyMode::Locked),
            "{preset:?}: ctrl+g does not unlock"
        );
        assert_eq!(
            last(preset, true, &[ctrl(']'), ctrl(prefix)]),
            (PASS, MuxKeyMode::Locked)
        );
        assert_eq!(
            last(preset, true, &[ctrl(']'), ctrl(']')]),
            (cmd(M::ToggleLock), NORMAL)
        );
    }
}

#[test]
fn zellij_pane_mode_is_sticky_for_moves_and_one_shot_for_actions() {
    let pane = MuxKeyMode::Pane;
    let moves = [
        (ch('h'), M::FocusLeft),
        (plain(KeyCode::Left), M::FocusLeft),
        (ch('j'), M::FocusDown),
        (plain(KeyCode::Down), M::FocusDown),
        (ch('k'), M::FocusUp),
        (plain(KeyCode::Up), M::FocusUp),
        (ch('l'), M::FocusRight),
        (plain(KeyCode::Right), M::FocusRight),
        (ch('p'), M::FocusNextPane),
    ];
    for (k, c) in moves {
        assert_eq!(
            last(Z, true, &[ctrl('p'), k]),
            (cmd(c.clone()), pane),
            "{k:?}"
        );
    }
    let (outcomes, mode) = run(Z, true, &[ctrl('p'), ch('l'), ch('j'), ch('p'), ch('h')]);
    assert_eq!(mode, pane, "{outcomes:?}");
    let actions = [
        (ch('n'), M::SplitAuto),
        (ch('r'), M::SplitRight),
        (ch('d'), M::SplitDown),
        (ch('u'), M::SplitTop),
        (ch('L'), M::SplitLeft),
        (ch('s'), M::StackNewPane),
        (ch('x'), M::ClosePane),
        (ch('f'), M::ZoomPane),
        (ch('e'), app("focus_files")),
        (ch('c'), app("focus_chat")),
        (ch('S'), app("toggle_share_mode")),
        (ch('o'), app("toggle_observe")),
        (ch('?'), M::OpenKeymapHelp),
    ];
    for (k, c) in actions {
        assert_eq!(
            last(Z, true, &[ctrl('p'), ch('l'), k]),
            (cmd(c.clone()), NORMAL),
            "{k:?}"
        );
    }
    for k in [plain(KeyCode::Esc), plain(KeyCode::Enter), ctrl('p')] {
        assert_eq!(
            last(Z, true, &[ctrl('p'), ch('h'), k]),
            entered(NORMAL),
            "{k:?}"
        );
    }
    for k in [ch('q'), ctrl('e'), alt('h'), ch('['), plain(KeyCode::Tab)] {
        assert_eq!(last(Z, true, &[ctrl('p'), k]), (PASS, NORMAL), "{k:?}");
    }
}

#[test]
fn zellij_tab_mode_is_sticky_for_moves_and_one_shot_for_actions() {
    let tab = MuxKeyMode::Tab;
    let moves = [
        (ch('h'), M::PrevTab),
        (ch('k'), M::PrevTab),
        (plain(KeyCode::Left), M::PrevTab),
        (plain(KeyCode::Up), M::PrevTab),
        (ch('l'), M::NextTab),
        (ch('j'), M::NextTab),
        (plain(KeyCode::Right), M::NextTab),
        (plain(KeyCode::Down), M::NextTab),
        (plain(KeyCode::Tab), M::ToggleLastTab),
    ];
    for (k, c) in moves {
        assert_eq!(
            last(Z, true, &[ctrl('t'), k]),
            (cmd(c.clone()), tab),
            "{k:?}"
        );
    }
    let (_, mode) = run(Z, true, &[ctrl('t'), ch('l'), ch('l'), plain(KeyCode::Tab)]);
    assert_eq!(mode, tab);
    let actions = [
        (ch('n'), M::NewTab),
        (ch('x'), M::CloseTab),
        (ch('b'), M::BreakPane),
        (ch('1'), M::SwitchTab(0)),
        (ch('9'), M::SwitchTab(8)),
        (ch('?'), M::OpenKeymapHelp),
    ];
    for (k, c) in actions {
        assert_eq!(
            last(Z, true, &[ctrl('t'), ch('h'), k]),
            (cmd(c.clone()), NORMAL),
            "{k:?}"
        );
    }
    for k in [plain(KeyCode::Esc), plain(KeyCode::Enter), ctrl('t')] {
        assert_eq!(
            last(Z, true, &[ctrl('t'), ch('l'), k]),
            entered(NORMAL),
            "{k:?}"
        );
    }
    for k in [ch('0'), ch('q'), ctrl('a'), alt('l')] {
        assert_eq!(last(Z, true, &[ctrl('t'), k]), (PASS, NORMAL), "{k:?}");
    }
}

#[test]
fn resize_mode_is_sticky_until_esc_enter_or_ctrl_n() {
    let resize = MuxKeyMode::Resize;
    let entries = [
        (Z, vec![ctrl('n')]),
        (Z, vec![ctrl('x'), ch('r')]),
        (MuxPreset::Leader, vec![ctrl('x'), ch('r')]),
        (MuxPreset::Tmux, vec![ctrl('b'), ch('r')]),
    ];
    let table = [
        (ch('h'), M::ResizeLeft),
        (plain(KeyCode::Left), M::ResizeLeft),
        (ch('j'), M::ResizeDown),
        (plain(KeyCode::Down), M::ResizeDown),
        (ch('k'), M::ResizeUp),
        (plain(KeyCode::Up), M::ResizeUp),
        (ch('l'), M::ResizeRight),
        (plain(KeyCode::Right), M::ResizeRight),
        (ch('H'), M::ResizeShrink),
        (ch('J'), M::ResizeShrink),
        (ch('K'), M::ResizeShrink),
        (ch('L'), M::ResizeShrink),
        (ch('+'), M::ResizeGrow),
        (ch('='), M::ResizeGrow),
        (ch('-'), M::ResizeShrink),
        (ch('_'), M::ResizeShrink),
    ];
    for (preset, enter) in entries {
        assert_eq!(last(preset, true, &enter), entered(resize), "{preset:?}");
        let mut keys = enter.clone();
        for (k, c) in table.clone() {
            keys.push(k);
            assert_eq!(
                last(preset, true, &keys),
                (cmd(c.clone()), resize),
                "{preset:?} {k:?}"
            );
        }
        for k in [plain(KeyCode::Esc), plain(KeyCode::Enter), ctrl('n')] {
            let mut leave = keys.clone();
            leave.push(k);
            assert_eq!(
                last(preset, true, &leave),
                entered(NORMAL),
                "{preset:?} {k:?}"
            );
        }
        keys.push(ch('q'));
        assert_eq!(last(preset, true, &keys), (PASS, NORMAL), "{preset:?}");
    }
}

#[test]
fn direct_alt_layer_only_in_zellij_and_leader_with_the_switch_on() {
    let table = [
        (alt('h'), M::FocusLeftOrPrevTab),
        (alt_code(KeyCode::Left), M::FocusLeftOrPrevTab),
        (alt('l'), M::FocusRightOrNextTab),
        (alt_code(KeyCode::Right), M::FocusRightOrNextTab),
        (alt('j'), M::FocusDown),
        (alt_code(KeyCode::Down), M::FocusDown),
        (alt('k'), M::FocusUp),
        (alt_code(KeyCode::Up), M::FocusUp),
        (alt('n'), M::SplitAuto),
        (alt('|'), M::SplitRight),
        (alt('1'), M::SwitchTab(0)),
        (alt('9'), M::SwitchTab(8)),
        (alt('='), M::ResizeGrow),
        (alt('+'), M::ResizeGrow),
        (alt('-'), M::ResizeShrink),
        (alt('_'), M::ResizeShrink),
        (
            key(KeyCode::Char('+'), KeyModifiers::ALT | KeyModifiers::SHIFT),
            M::ResizeGrow,
        ),
        (alt('['), M::PrevTab),
        (alt(']'), M::NextTab),
        (alt('z'), M::ZoomPane),
    ];
    for (k, c) in table.clone() {
        for preset in [Z, MuxPreset::Leader] {
            assert_eq!(
                MuxKeyRouter::route(preset, true, NORMAL, k),
                (NORMAL, cmd(c.clone())),
                "{preset:?} {k:?}"
            );
            assert_eq!(
                MuxKeyRouter::route(preset, false, NORMAL, k),
                (NORMAL, PASS),
                "{preset:?} {k:?} with the switch off"
            );
        }
        assert_eq!(
            MuxKeyRouter::route(MuxPreset::Tmux, true, NORMAL, k),
            (NORMAL, PASS),
            "tmux {k:?}"
        );
    }
    // Readline's own alt keys and the unbound ones stay the composer's.
    for k in [alt('b'), alt('f'), alt('d'), alt('0'), alt('x')] {
        assert_eq!(
            MuxKeyRouter::route(Z, true, NORMAL, k),
            (NORMAL, PASS),
            "{k:?}"
        );
    }
}
#[test]
fn tmux_prefix_commands_run_once_and_return_to_normal() {
    let table = [
        (ch('%'), M::SplitRight),
        (ch('"'), M::SplitDown),
        (ch('^'), M::SplitTop),
        (ch('\\'), M::SplitLeft),
        (ch('c'), M::NewTab),
        (ch('1'), M::SwitchTab(0)),
        (ch('0'), M::SwitchTab(9)),
        (ch('n'), M::NextTab),
        (ch('p'), M::PrevTab),
        (ch('o'), M::FocusNextPane),
        (ch('j'), M::FocusDown),
        (plain(KeyCode::Left), M::FocusLeft),
        (ch('z'), M::ZoomPane),
        (ch('x'), M::ClosePane),
        (ch('&'), M::CloseTab),
        (ch('i'), app("toggle_inbox")),
        (ch('s'), app("toggle_share_mode")),
        (ch('?'), M::OpenKeymapHelp),
    ];
    for (k, c) in table.clone() {
        assert_eq!(
            last(MuxPreset::Tmux, true, &[ctrl('b'), k]),
            (cmd(c.clone()), NORMAL),
            "{k:?}"
        );
    }
    assert_eq!(
        last(MuxPreset::Tmux, true, &[ctrl('b'), plain(KeyCode::Esc)]),
        entered(NORMAL)
    );
    assert_eq!(
        last(MuxPreset::Tmux, true, &[ctrl('b'), ctrl('e')]),
        (PASS, NORMAL)
    );
}

#[test]
fn releases_change_nothing_and_set_preset_resets_the_mode() {
    let mut release = ctrl('p');
    release.kind = KeyEventKind::Release;
    for mode in [MuxKeyMode::PrefixArmed, MuxKeyMode::Pane, NORMAL] {
        assert_eq!(MuxKeyRouter::route(Z, true, mode, release), (mode, PASS));
    }
    let mut router = MuxKeyRouter::new(Z, true);
    router.handle(ctrl('t'));
    assert_eq!(router.mode(), MuxKeyMode::Tab);
    router.set_preset(MuxPreset::Leader);
    assert_eq!(
        (router.preset(), router.mode()),
        (MuxPreset::Leader, NORMAL)
    );
    router.set_direct_alt(false);
    assert!(!router.direct_alt());
    router.handle(ctrl(']'));
    assert_eq!(router.mode(), MuxKeyMode::Locked);
    router.reset_mode();
    assert_eq!(router.mode(), NORMAL);
}

#[test]
fn help_rows_cover_every_preset_its_lock_and_the_alt_layer_only_where_it_applies() {
    for preset in MuxPreset::ALL {
        for direct_alt in [true, false] {
            let rows = MuxKeyRouter::help_rows(preset, direct_alt);
            assert!(!rows.is_empty(), "{preset:?}");
            assert!(rows.iter().any(|(k, _)| k.contains("ctrl+]")));
            assert_eq!(
                rows.iter().any(|(k, _)| k.contains("ctrl+g")),
                preset == Z,
                "{preset:?}: only zellij locks with ctrl+g"
            );
            assert!(
                rows.iter()
                    .any(|&(k, d)| k == "alt+?" && d == "Show the keymap help"),
                "{preset:?} direct_alt={direct_alt}"
            );
            let has_direct_alt = rows
                .iter()
                .any(|(k, _)| k.starts_with("alt+") && *k != "alt+?");
            assert_eq!(
                has_direct_alt,
                direct_alt && preset != MuxPreset::Tmux,
                "{preset:?}"
            );
        }
    }
    let zellij = MuxKeyRouter::help_rows(Z, false);
    for mode_key in ["ctrl+p", "ctrl+t", "ctrl+n", "ctrl+x / ctrl+space"] {
        assert!(zellij.iter().any(|(k, _)| *k == mode_key), "{mode_key}");
    }
}

#[test]
fn mux_key_env_detect_matrix_covers_linux_zellij_macos_and_kitty() {
    use std::ffi::OsStr;
    use toshi_tui_mux::keymap::MuxKeyEnv;

    assert_eq!(
        MuxKeyEnv::default(),
        MuxKeyEnv {
            enhanced_keys: false,
            outer_zellij: false,
            macos_option_unverified: false
        }
    );
    assert!(!MuxKeyEnv::default().alt_shadowed());

    // Plain Linux, no Zellij, no Kitty
    let linux = MuxKeyEnv::detect(false, None, Some(OsStr::new("Alacritty")), false);
    assert!(!linux.enhanced_keys && !linux.outer_zellij && !linux.macos_option_unverified);
    assert!(!linux.alt_shadowed());

    // Empty $ZELLIJ="" does not count as outer Zellij
    let empty_z = MuxKeyEnv::detect(false, Some(OsStr::new("")), None, false);
    assert!(!empty_z.outer_zellij && !empty_z.alt_shadowed());

    // Non-empty $ZELLIJ="0" shadows Alt regardless of Kitty
    let in_z = MuxKeyEnv::detect(true, Some(OsStr::new("0")), None, false);
    assert!(
        in_z.enhanced_keys
            && in_z.outer_zellij
            && !in_z.macos_option_unverified
            && in_z.alt_shadowed()
    );

    // macOS without Kitty -> macos_option_unverified; with Kitty -> cleared
    let mac_no_kitty = MuxKeyEnv::detect(false, None, None, true);
    assert!(mac_no_kitty.macos_option_unverified && mac_no_kitty.alt_shadowed());
    let mac_kitty = MuxKeyEnv::detect(true, None, Some(OsStr::new("iTerm.app")), true);
    assert!(
        mac_kitty.enhanced_keys && !mac_kitty.macos_option_unverified && !mac_kitty.alt_shadowed()
    );

    // macOS TERM_PROGRAM over SSH to Linux without Kitty
    for tp in ["Apple_Terminal", "iTerm.app", "WarpTerminal", "Hyper"] {
        let ssh = MuxKeyEnv::detect(false, None, Some(OsStr::new(tp)), false);
        assert!(ssh.macos_option_unverified && ssh.alt_shadowed(), "{tp}");
    }
}

#[test]
fn ctrl_tab_and_ctrl_shift_tab_cycle_outside_locked_without_touching_shift_tab() {
    let ctrl_tab = KeyEvent::new(KeyCode::Tab, KeyModifiers::CONTROL);
    let ctrl_shift_tab_forms = [
        KeyEvent::new(KeyCode::Tab, KeyModifiers::CONTROL | KeyModifiers::SHIFT),
        KeyEvent::new(
            KeyCode::BackTab,
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        ),
        KeyEvent::new(KeyCode::BackTab, KeyModifiers::CONTROL),
    ];
    for preset in MuxPreset::ALL {
        for direct_alt in [true, false] {
            assert_eq!(
                last(preset, direct_alt, &[ctrl_tab]),
                (cmd(M::FocusCycleNext), NORMAL),
                "{preset:?}"
            );
            for back in ctrl_shift_tab_forms {
                assert_eq!(
                    last(preset, direct_alt, &[back]),
                    (cmd(M::FocusCyclePrev), NORMAL),
                    "{preset:?} {back:?}"
                );
            }
            // Plain Tab and Shift+Tab pass through untouched (completion / ToggleMode).
            assert_eq!(
                last(preset, direct_alt, &[plain(KeyCode::Tab)]),
                (PASS, NORMAL)
            );
            assert_eq!(
                last(
                    preset,
                    direct_alt,
                    &[KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT)]
                ),
                (PASS, NORMAL)
            );
            // Locked mode passes Ctrl+Tab / Ctrl+Shift+Tab through.
            assert_eq!(
                last(preset, direct_alt, &[ctrl(']'), ctrl_tab]),
                (PASS, MuxKeyMode::Locked)
            );
            assert_eq!(
                last(preset, direct_alt, &[ctrl(']'), ctrl_shift_tab_forms[0]]),
                (PASS, MuxKeyMode::Locked)
            );
        }
    }
    // Unlocked submodes (Pane, Tab, Resize, PrefixArmed) also handle Ctrl+Tab / Ctrl+Shift+Tab cleanly.
    for entry in [ctrl('p'), ctrl('t'), ctrl('n'), ctrl('x')] {
        assert_eq!(
            last(Z, true, &[entry, ctrl_tab]),
            (cmd(M::FocusCycleNext), NORMAL),
            "{entry:?}"
        );
        assert_eq!(
            last(Z, true, &[entry, ctrl_shift_tab_forms[0]]),
            (cmd(M::FocusCyclePrev), NORMAL),
            "{entry:?}"
        );
    }
    assert_eq!(
        last(MuxPreset::Tmux, false, &[ctrl('b'), ctrl_tab]),
        (cmd(M::FocusCycleNext), NORMAL)
    );
}

#[test]
fn ctrl_shift_p_and_prefix_w_open_command_palette_without_triggering_ctrl_p_pane_mode() {
    let forms = [
        KeyEvent::new(KeyCode::Char('P'), KeyModifiers::CONTROL),
        KeyEvent::new(
            KeyCode::Char('p'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        ),
        KeyEvent::new(
            KeyCode::Char('P'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        ),
    ];
    for preset in MuxPreset::ALL {
        for ev in forms {
            assert_eq!(
                last(preset, true, &[ev]),
                (cmd(M::OpenCommandPalette), NORMAL),
                "{preset:?} {ev:?}"
            );
        }
        // Locked passes Ctrl+Shift+P through.
        assert_eq!(
            last(preset, true, &[ctrl(']'), forms[0]]),
            (PASS, MuxKeyMode::Locked)
        );
    }
    // Prefix + w opens palette across all presets.
    assert_eq!(
        last(Z, true, &[ctrl('x'), ch('w')]),
        (cmd(M::OpenCommandPalette), NORMAL)
    );
    assert_eq!(
        last(MuxPreset::Leader, true, &[ctrl('x'), ch('w')]),
        (cmd(M::OpenCommandPalette), NORMAL)
    );
    assert_eq!(
        last(MuxPreset::Tmux, true, &[ctrl('b'), ch('w')]),
        (cmd(M::OpenCommandPalette), NORMAL)
    );
    // Lowercase Ctrl+p still enters Zellij Pane mode cleanly.
    assert_eq!(
        last(Z, true, &[ctrl('p')]),
        (
            MuxKeyOutcome::ModeChanged(MuxKeyMode::Pane),
            MuxKeyMode::Pane
        )
    );
}

#[test]
fn macos_option_composed_chars_normalize_only_when_alt_is_held() {
    use toshi_tui_mux::keymap::Chord;

    let mux_cases = [
        ('˙', M::FocusLeftOrPrevTab),
        ('∆', M::FocusDown),
        ('˚', M::FocusUp),
        ('¬', M::FocusRightOrNextTab),
        ('˜', M::SplitAuto),
        ('Ω', M::ZoomPane),
        ('“', M::PrevTab),
        ('‘', M::NextTab),
        ('»', M::SplitRight),
        ('≠', M::ResizeGrow),
        ('–', M::ResizeShrink),
        ('ˆ', app("toggle_inbox")),
        ('¡', M::SwitchTab(0)),
        ('™', M::SwitchTab(1)),
        ('ª', M::SwitchTab(8)),
    ];
    for (glyph, want) in mux_cases {
        let with_alt = KeyEvent::new(KeyCode::Char(glyph), KeyModifiers::ALT);
        assert_eq!(
            last(Z, true, &[with_alt]),
            (cmd(want.clone()), NORMAL),
            "alt+{glyph}"
        );
        // Plain typing without ALT passes through untouched.
        assert_eq!(last(Z, true, &[ch(glyph)]), (PASS, NORMAL), "plain {glyph}");
    }
    // Alt+Shift+\ -> SplitRight, Alt+Shift+= -> ResizeGrow.
    assert_eq!(
        last(
            Z,
            true,
            &[KeyEvent::new(
                KeyCode::Char('\\'),
                KeyModifiers::ALT | KeyModifiers::SHIFT
            )]
        ),
        (cmd(M::SplitRight), NORMAL)
    );
    assert_eq!(
        last(
            Z,
            true,
            &[KeyEvent::new(
                KeyCode::Char('='),
                KeyModifiers::ALT | KeyModifiers::SHIFT
            )]
        ),
        (cmd(M::ResizeGrow), NORMAL)
    );

    // Chord::from_event normalizes macOS Option glyphs for composer alt+* bindings ONLY with ALT (not plain or CTRL+ALT).
    for (glyph, base) in [
        ('√', 'v'),
        ('ø', 'o'),
        ('ß', 's'),
        ('˚', 'k'),
        ('∆', 'j'),
        ('ç', 'c'),
    ] {
        let ev = KeyEvent::new(KeyCode::Char(glyph), KeyModifiers::ALT);
        assert_eq!(
            Chord::from_event(&ev),
            Chord::new(KeyCode::Char(base), KeyModifiers::ALT),
            "alt+{glyph}"
        );
        let plain_ev = KeyEvent::new(KeyCode::Char(glyph), KeyModifiers::NONE);
        assert_eq!(
            Chord::from_event(&plain_ev),
            Chord::new(KeyCode::Char(glyph), KeyModifiers::NONE),
            "plain {glyph}"
        );
    }
}

#[test]
fn alt_question_mark_opens_keymap_help_across_presets_and_encodings() {
    let forms = [
        alt('?'),
        key(KeyCode::Char('?'), KeyModifiers::ALT | KeyModifiers::SHIFT),
        key(KeyCode::Char('/'), KeyModifiers::ALT | KeyModifiers::SHIFT),
        alt('¿'),
        key(KeyCode::Char('¿'), KeyModifiers::ALT | KeyModifiers::SHIFT),
    ];
    for preset in MuxPreset::ALL {
        for direct_alt in [true, false] {
            for ev in forms {
                assert_eq!(
                    last(preset, direct_alt, &[ev]),
                    (cmd(M::OpenKeymapHelp), NORMAL),
                    "{preset:?} direct_alt={direct_alt} {ev:?}"
                );
            }
            assert_eq!(
                last(preset, direct_alt, &[ctrl(']'), forms[0]]),
                (PASS, MuxKeyMode::Locked)
            );
        }
    }
    for non_match in [
        ch('¿'),
        alt('/'),
        key(
            KeyCode::Char('?'),
            KeyModifiers::CONTROL | KeyModifiers::ALT,
        ),
    ] {
        assert_eq!(last(Z, true, &[non_match]), (PASS, NORMAL), "{non_match:?}");
    }
}
