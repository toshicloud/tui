use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::json;

use toshi_tui_mux::keymap::{
    Chord, MuxCommand, MuxKeyMode, MuxKeyOutcome, MuxKeyRouter, MuxOverrideOptions, MuxOverrides,
    MuxPluginBinding, MuxPreset, parse_sequence,
};

const Z: MuxPreset = MuxPreset::Zellij;
const NORMAL: MuxKeyMode = MuxKeyMode::Normal;
const PASS: MuxKeyOutcome = MuxKeyOutcome::PassThrough;

fn ch(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
}

fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

fn alt(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::ALT)
}

fn overrides(config: &serde_json::Value) -> MuxOverrides {
    MuxOverrides::from_json(config, &MuxOverrideOptions::default())
}

fn cmd(c: MuxCommand) -> MuxKeyOutcome {
    MuxKeyOutcome::Command(c)
}

#[test]
fn mux_overrides_support_single_and_two_chord_bindings_null_unbind_and_help_rows() {
    let overrides = overrides(&json!({
        "mux.split_right": ["alt+v", "ctrl+x q"],
        "mux.new_tab": ["alt+g t"],
        "mux.zoom_pane": null,
        "mux.toggle_lock": ["alt+l"]
    }));
    assert!(overrides.warnings.is_empty(), "{:?}", overrides.warnings);

    let mut router = MuxKeyRouter::new(Z, true);
    router.set_overrides(overrides);

    // Single-chord override works in Normal mode.
    assert_eq!(router.handle(alt('v')), cmd(MuxCommand::SplitRight));

    // 2-chord override on the preset leader works, while other leader keys still work.
    assert_eq!(
        router.handle(ctrl('x')),
        MuxKeyOutcome::ModeChanged(MuxKeyMode::PrefixArmed)
    );
    assert_eq!(router.handle(ch('q')), cmd(MuxCommand::SplitRight));
    assert_eq!(router.mode(), NORMAL);
    assert_eq!(
        router.handle(ctrl('x')),
        MuxKeyOutcome::ModeChanged(MuxKeyMode::PrefixArmed)
    );
    assert_eq!(router.handle(ch('c')), cmd(MuxCommand::NewTab));

    // Non-leader 2-chord override works, Esc cancels cleanly, and unbound second key does NOT fall through to leader_prefix.
    assert_eq!(
        router.handle(alt('g')),
        MuxKeyOutcome::ModeChanged(MuxKeyMode::PrefixArmed)
    );
    assert_eq!(router.handle(ch('t')), cmd(MuxCommand::NewTab));
    assert_eq!(
        router.handle(alt('g')),
        MuxKeyOutcome::ModeChanged(MuxKeyMode::PrefixArmed)
    );
    assert_eq!(
        router.handle(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
        MuxKeyOutcome::ModeChanged(NORMAL)
    );
    assert_eq!(
        router.handle(alt('g')),
        MuxKeyOutcome::ModeChanged(MuxKeyMode::PrefixArmed)
    );
    assert_eq!(
        router.handle(ch('c')),
        PASS,
        "non-leader prefix must not run leader_prefix 'c'"
    );
    assert_eq!(router.mode(), NORMAL);

    // `null` unbinds built-in ZoomPane across direct-alt, prefix, and pane mode.
    assert_eq!(router.handle(alt('z')), PASS);
    assert_eq!(
        router.handle(ctrl('x')),
        MuxKeyOutcome::ModeChanged(MuxKeyMode::PrefixArmed)
    );
    assert_eq!(router.handle(ch('z')), PASS);

    // Custom `mux.toggle_lock` locks AND unlocks symmetrically.
    assert_eq!(router.handle(alt('l')), cmd(MuxCommand::ToggleLock));
    assert_eq!(router.mode(), MuxKeyMode::Locked);
    assert_eq!(
        router.handle(alt('v')),
        PASS,
        "locked passes overrides through"
    );
    assert_eq!(router.handle(alt('l')), cmd(MuxCommand::ToggleLock));
    assert_eq!(router.mode(), NORMAL);

    // active_help_rows includes custom bindings, omits disabled single-command defaults, and notes unbound entries.
    let help = router.active_help_rows();
    assert!(
        help.iter()
            .any(|(k, d)| k == "alt+v" && d.contains("Split right"))
    );
    assert!(
        help.iter()
            .any(|(k, d)| k == "ctrl+x q" && d.contains("Split right"))
    );
    assert!(
        !help.iter().any(|(k, _)| k == "alt+z"),
        "unbound alt+z should be omitted from active help rows: {help:?}"
    );
    assert!(
        help.iter()
            .any(|(k, d)| k == "(unbound)" && d.contains("Zoom"))
    );
}

#[test]
fn mux_overrides_fail_closed_on_f10_last_toggle_lock_and_unmodified_keys() {
    let overrides = overrides(&json!({
        "mux.toggle_lock": null,
        "mux.split_right": ["f10", "y", "f8 tab"],
        "mux.close_pane": ["ctrl+c", "esc", "enter"]
    }));
    assert!(overrides.bindings.is_empty(), "{:?}", overrides.bindings);
    assert!(overrides.unbound.is_empty(), "{:?}", overrides.unbound);
    assert!(
        overrides.warnings.iter().any(|w| w.contains("toggle_lock")),
        "{:?}",
        overrides.warnings
    );
    assert!(
        overrides.warnings.iter().any(|w| w.contains("F10")),
        "{:?}",
        overrides.warnings
    );

    // Built-in lock still works despite `mux.toggle_lock: null`.
    let mut router = MuxKeyRouter::new(Z, true);
    router.set_overrides(overrides);
    assert_eq!(router.handle(ctrl('g')), cmd(MuxCommand::ToggleLock));
    assert_eq!(router.mode(), MuxKeyMode::Locked);
    assert_eq!(router.handle(ctrl('g')), cmd(MuxCommand::ToggleLock));
    assert_eq!(router.mode(), NORMAL);
}

#[test]
fn plugin_bindings_run_after_the_checks_that_keep_them_off_taken_keys() {
    let overrides = overrides(&json!({ "mux.split_right": ["alt+q"] }));
    let keys = |spec: &str| parse_sequence(spec, None).expect("a valid spec");
    let mut free = MuxKeyRouter::new(Z, true);
    free.set_overrides(overrides.clone());
    let allowed = |spec: &str| {
        let chords = keys(spec);
        !free.claims(&chords) && !overrides.conflicts_with(&chords)
    };
    // The lock, a user override, and a built-in key are taken; `ctrl+x g` and `alt+y` are free.
    for taken in ["ctrl+g", "alt+q", "alt+q x", "ctrl+x z"] {
        assert!(!allowed(taken), "{taken}");
    }
    let accepted: Vec<MuxPluginBinding> = [
        ("git_panel", "ctrl+x g", "focus_panel:git_status"),
        ("git_refresh", "alt+y", "refresh"),
    ]
    .into_iter()
    .filter(|(_, spec, _)| allowed(spec))
    .map(|(binding, spec, action)| MuxPluginBinding {
        plugin_id: "acme.git".into(),
        binding: binding.into(),
        chords: keys(spec),
        action: action.into(),
    })
    .collect();
    assert_eq!(accepted.len(), 2, "{accepted:?}");

    let mut router = MuxKeyRouter::new(Z, true);
    router.set_overrides(overrides);
    router.set_plugin_bindings(accepted);

    // `ctrl+x g` dispatches plugin action.
    assert_eq!(
        router.handle(ctrl('x')),
        MuxKeyOutcome::ModeChanged(MuxKeyMode::PrefixArmed)
    );
    assert_eq!(
        router.handle(ch('g')),
        MuxKeyOutcome::PluginAction {
            plugin_id: "acme.git".into(),
            binding: "git_panel".into(),
            action: "focus_panel:git_status".into(),
        }
    );
    // `alt+y` dispatches single-chord plugin action.
    assert_eq!(
        router.handle(alt('y')),
        MuxKeyOutcome::PluginAction {
            plugin_id: "acme.git".into(),
            binding: "git_refresh".into(),
            action: "refresh".into(),
        }
    );
    // `active_help_rows` includes accepted plugin mux bindings.
    let help = router.active_help_rows();
    assert!(
        help.iter()
            .any(|(k, d)| k == "ctrl+x g" && d.contains("acme.git"))
    );
}

#[test]
fn rename_tab_routes_in_all_presets_and_respects_mux_overrides() {
    let mut zellij = MuxKeyRouter::new(Z, true);
    assert_eq!(
        zellij.handle(ctrl('t')),
        MuxKeyOutcome::ModeChanged(MuxKeyMode::Tab)
    );
    assert_eq!(
        zellij.handle(ch('r')),
        MuxKeyOutcome::Command(MuxCommand::RenameTab)
    );
    assert_eq!(zellij.mode(), MuxKeyMode::Normal);

    let mut leader = MuxKeyRouter::new(MuxPreset::Leader, true);
    assert_eq!(
        leader.handle(ctrl('x')),
        MuxKeyOutcome::ModeChanged(MuxKeyMode::PrefixArmed)
    );
    assert_eq!(
        leader.handle(ch(',')),
        MuxKeyOutcome::Command(MuxCommand::RenameTab)
    );

    let mut tmux = MuxKeyRouter::new(MuxPreset::Tmux, false);
    assert_eq!(
        tmux.handle(ctrl('b')),
        MuxKeyOutcome::ModeChanged(MuxKeyMode::PrefixArmed)
    );
    assert_eq!(
        tmux.handle(ch(',')),
        MuxKeyOutcome::Command(MuxCommand::RenameTab)
    );

    assert!(zellij.active_help_rows().iter().any(|(k, _)| k == "tab r"));
    assert!(
        leader
            .active_help_rows()
            .iter()
            .any(|(k, _)| k == "prefix ,")
    );
    assert!(tmux.active_help_rows().iter().any(|(k, _)| k == "prefix ,"));

    let unbind = overrides(&json!({ "mux.rename_tab": null }));
    zellij.set_overrides(unbind);
    assert!(!zellij.active_help_rows().iter().any(|(k, _)| k == "tab r"));
    assert_eq!(
        zellij.handle(ctrl('t')),
        MuxKeyOutcome::ModeChanged(MuxKeyMode::Tab)
    );
    assert_eq!(zellij.handle(ch('r')), MuxKeyOutcome::PassThrough);
}

#[test]
fn unbinding_open_keymap_help_disables_alt_question_and_hides_help_row() {
    let alt_q_forms = [
        alt('?'),
        KeyEvent::new(KeyCode::Char('/'), KeyModifiers::ALT | KeyModifiers::SHIFT),
        alt('¿'),
    ];
    let claimed = Chord::parse("alt+?").expect("alt+?");
    for preset in MuxPreset::ALL {
        for direct_alt in [true, false] {
            assert!(
                MuxKeyRouter::is_builtin_claimed(preset, direct_alt, &[claimed]),
                "{preset:?} direct_alt={direct_alt}"
            );
        }
    }

    let unbind = overrides(&json!({ "mux.open_keymap_help": null }));
    assert!(unbind.warnings.is_empty(), "{:?}", unbind.warnings);

    let mut router = MuxKeyRouter::new(Z, true);
    router.set_overrides(unbind);
    for ev in alt_q_forms {
        assert_eq!(router.handle(ev), PASS, "{ev:?}");
    }
    assert_eq!(
        router.handle(ctrl('x')),
        MuxKeyOutcome::ModeChanged(MuxKeyMode::PrefixArmed)
    );
    assert_eq!(router.handle(ch('?')), PASS);
    let help = router.active_help_rows();
    for hidden in ["alt+?", "prefix ?", "pane ? / tab ?"] {
        assert!(
            !help.iter().any(|(k, _)| k == hidden),
            "{hidden} should be hidden when unbound: {help:?}"
        );
    }
}

#[test]
fn sticky_mode_keys_have_no_free_second_key() {
    let claims = |preset, spec: &str| {
        let chords = parse_sequence(spec, None).expect("a valid spec");
        MuxKeyRouter::new(preset, true).claims(&chords)
    };
    for spec in ["ctrl+p q", "ctrl+t q", "ctrl+n q", "ctrl+g q", "ctrl+] q"] {
        assert!(claims(Z, spec), "{spec}");
    }
    assert!(!claims(Z, "ctrl+x q"), "an armed prefix has free keys");
    for preset in [MuxPreset::Leader, MuxPreset::Tmux] {
        assert!(!claims(preset, "ctrl+p q"), "{preset:?} has no pane mode");
    }
}

#[test]
fn a_sequence_on_a_sticky_mode_key_keeps_the_mode_working() {
    let mut router = MuxKeyRouter::new(Z, true);
    let config = json!({ "mux.new_tab": ["ctrl+p q"], "mux.close_tab": ["ctrl+n q"] });
    router.set_overrides(overrides(&config));

    assert_eq!(
        router.handle(ctrl('p')),
        MuxKeyOutcome::ModeChanged(MuxKeyMode::Pane)
    );
    assert!(router.has_pending_sequence_match(ch('q')));
    assert_eq!(router.handle(ch('q')), cmd(MuxCommand::NewTab));
    assert_eq!(router.mode(), NORMAL);

    router.handle(ctrl('p'));
    assert_eq!(router.handle(ch('r')), cmd(MuxCommand::SplitRight));
    assert_eq!(router.mode(), NORMAL);

    // The mode stays sticky, and only the key right after its own completes the sequence.
    router.handle(ctrl('p'));
    assert_eq!(router.handle(ch('h')), cmd(MuxCommand::FocusLeft));
    assert_eq!(router.mode(), MuxKeyMode::Pane);
    assert_eq!(router.handle(ch('q')), PASS);

    router.handle(ctrl('n'));
    assert_eq!(router.handle(ch('l')), cmd(MuxCommand::ResizeRight));
    assert_eq!(router.mode(), MuxKeyMode::Resize);
    assert_eq!(
        router.handle(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
        MuxKeyOutcome::ModeChanged(NORMAL)
    );
}
