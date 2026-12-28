//! The app's own commands: where their keys work, how users rebind them, and what the help shows.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use serde_json::json;
use toshi_tui_mux::keymap::{
    Chord, MuxCommand, MuxCustomAction, MuxKeyMode, MuxKeyOutcome, MuxKeyRouter,
    MuxOverrideOptions, MuxOverrides, MuxPreset, mux_command_description, mux_command_from_id,
};

use crate::support::app_actions;

const PASS: MuxKeyOutcome = MuxKeyOutcome::PassThrough;

fn key(c: char, modifiers: KeyModifiers) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), modifiers)
}

fn ch(c: char) -> KeyEvent {
    key(c, KeyModifiers::NONE)
}

fn alt(c: char) -> KeyEvent {
    key(c, KeyModifiers::ALT)
}

fn ctrl(c: char) -> KeyEvent {
    key(c, KeyModifiers::CONTROL)
}

fn custom(id: &str) -> MuxKeyOutcome {
    MuxKeyOutcome::Command(MuxCommand::Custom(id.to_owned()))
}

fn router(preset: MuxPreset, direct_alt: bool) -> MuxKeyRouter {
    MuxKeyRouter::new(preset, direct_alt).with_custom_actions(app_actions())
}

#[test]
fn without_app_commands_their_keys_stay_with_the_pane() {
    for preset in MuxPreset::ALL {
        let mut bare = MuxKeyRouter::new(preset, true);
        assert_eq!(bare.handle(alt('i')), PASS, "{preset:?}");
        bare.handle(ctrl(' '));
        assert_eq!(bare.handle(ch('i')), PASS, "{preset:?}");
        assert_eq!(bare.mode(), MuxKeyMode::Normal);
    }
}

#[test]
fn a_normal_key_belongs_to_the_zero_prefix_layer() {
    for (preset, direct_alt, want) in [
        (MuxPreset::Zellij, true, custom("toggle_inbox")),
        (MuxPreset::Leader, true, custom("toggle_inbox")),
        (MuxPreset::Zellij, false, PASS),
        (MuxPreset::Tmux, true, PASS),
    ] {
        for event in [alt('i'), alt('ˆ')] {
            let mut router = router(preset, direct_alt);
            assert_eq!(router.handle(event), want, "{preset:?} {direct_alt}");
            assert_eq!(router.mode(), MuxKeyMode::Normal);
        }
        assert_eq!(router(preset, direct_alt).handle(ch('i')), PASS);
    }
}

#[test]
fn locked_panes_and_releases_never_run_an_app_command() {
    let mut router = router(MuxPreset::Zellij, true);
    router.set_locked(true);
    assert_eq!(router.handle(alt('i')), PASS);
    router.set_locked(false);
    router.handle(ctrl('x'));
    let mut release = ch('i');
    release.kind = KeyEventKind::Release;
    assert_eq!(router.handle(release), PASS);
    assert_eq!(router.handle(ch('i')), custom("toggle_inbox"));
}

#[test]
fn a_built_in_key_wins_over_an_app_command() {
    let action = MuxCustomAction::new("steal", "Steal a key").bind(
        MuxPreset::Zellij,
        MuxKeyMode::PrefixArmed,
        KeyCode::Char('z'),
        KeyModifiers::NONE,
    );
    let mut router = MuxKeyRouter::new(MuxPreset::Zellij, true).with_custom_actions(vec![action]);
    router.handle(ctrl('x'));
    assert_eq!(
        router.handle(ch('z')),
        MuxKeyOutcome::Command(MuxCommand::ZoomPane)
    );
}

#[test]
fn users_rebind_and_unbind_app_commands_by_id() {
    let actions = app_actions();
    let options = MuxOverrideOptions {
        custom_actions: &actions,
        ..MuxOverrideOptions::default()
    };
    let config = json!({ "mux.toggle_inbox": null, "mux.focus_files": ["alt+e"] });
    let overrides = MuxOverrides::from_json(&config, &options);
    assert!(overrides.warnings.is_empty(), "{:?}", overrides.warnings);

    let mut router = router(MuxPreset::Zellij, true);
    router.set_overrides(overrides);
    assert_eq!(router.handle(alt('i')), PASS);
    router.handle(ctrl('x'));
    assert_eq!(router.handle(ch('i')), PASS);
    assert_eq!(router.handle(alt('e')), custom("focus_files"));

    let help = router.active_help_rows();
    let has = |key: &str, description: &str| {
        help.iter()
            .any(|(k, d)| k == key && d.contains(description))
    };
    assert!(has("alt+e", "Focus the files panel (custom)"), "{help:?}");
    assert!(has("(unbound)", "Toggle the inbox"), "{help:?}");
    assert!(!has("alt+i", ""), "{help:?}");

    // Without the app's commands the same IDs are unknown.
    let bare = MuxOverrides::from_json(&config, &MuxOverrideOptions::default());
    assert_eq!(bare.warnings.len(), 2, "{:?}", bare.warnings);
    assert!(bare.warnings[0].ends_with("in keymap.mux"));
}

#[test]
fn ids_and_descriptions_resolve_built_ins_before_app_commands() {
    let mut actions = app_actions();
    actions.push(MuxCustomAction::new("new_tab", "Shadowed"));
    assert_eq!(
        mux_command_from_id("mux.new_tab", &actions),
        Some(MuxCommand::NewTab)
    );
    assert_eq!(
        mux_command_from_id(" mux.focus_chat ", &actions),
        Some(MuxCommand::Custom("focus_chat".to_owned()))
    );
    assert_eq!(mux_command_from_id("mux.focus_chat", &[]), None);
    assert_eq!(mux_command_from_id("focus_chat", &actions), None);
    let chat = MuxCommand::Custom("focus_chat".to_owned());
    assert_eq!(mux_command_description(&chat, &actions), "Focus the chat");
    assert_eq!(mux_command_description(&chat, &[]), "Mux command");
    assert_eq!(mux_command_description(&MuxCommand::NewTab, &[]), "New tab");
}

#[test]
fn help_lists_the_app_keys_of_the_active_preset_only() {
    let keys = |preset, direct_alt| -> Vec<String> {
        let shown = router(preset, direct_alt).preset_help_rows();
        let bare = MuxKeyRouter::new(preset, direct_alt).preset_help_rows();
        assert_eq!(shown[..bare.len()], bare, "app rows follow the preset's");
        shown[bare.len()..].iter().map(|(k, _)| k.clone()).collect()
    };
    assert_eq!(keys(MuxPreset::Tmux, true), ["prefix i", "prefix s"]);
    assert_eq!(
        keys(MuxPreset::Leader, false),
        [
            "prefix i",
            "prefix S",
            "prefix o",
            "prefix e",
            "prefix space"
        ]
    );
    let zellij = keys(MuxPreset::Zellij, true);
    for want in ["alt+i", "pane S", "pane o", "pane e", "pane c"] {
        assert!(zellij.iter().any(|k| k == want), "{want} in {zellij:?}");
    }
}

#[test]
fn claims_cover_built_in_and_app_keys() {
    let sequence = |spec: &str| -> Vec<Chord> {
        spec.split(' ')
            .map(|key| Chord::parse(key).expect("a valid spec"))
            .collect()
    };
    let with_app = router(MuxPreset::Zellij, true);
    for spec in [
        "alt+z", "ctrl+g", "ctrl+x z", "alt+i", "ctrl+x i", "ctrl+x S",
    ] {
        assert!(with_app.claims(&sequence(spec)), "{spec}");
    }
    for spec in ["alt+y", "ctrl+x g", "alt+y i"] {
        assert!(!with_app.claims(&sequence(spec)), "{spec}");
    }
    for spec in ["alt+i", "ctrl+x i"] {
        let claimed = MuxKeyRouter::is_builtin_claimed(MuxPreset::Zellij, true, &sequence(spec));
        assert!(!claimed, "{spec} is the app's, not the preset's");
    }
    assert!(!router(MuxPreset::Zellij, false).claims(&sequence("alt+i")));
    assert!(!with_app.claims(&[]));
}

#[test]
fn an_app_key_matches_its_exact_modifiers() {
    let (control, alt, sup) = (
        KeyModifiers::CONTROL,
        KeyModifiers::ALT,
        KeyModifiers::SUPER,
    );
    for mode in [MuxKeyMode::Normal, MuxKeyMode::PrefixArmed] {
        let action = MuxCustomAction::new("notes", "Toggle the notes").bind(
            MuxPreset::Zellij,
            mode,
            KeyCode::Char('i'),
            control | alt,
        );
        for (modifiers, want) in [
            (control | alt, custom("notes")),
            (control | alt | KeyModifiers::SHIFT, custom("notes")),
            (sup, PASS),
            (control | sup, PASS),
            (control | alt | sup, PASS),
            (alt, PASS),
        ] {
            let mut router = MuxKeyRouter::new(MuxPreset::Zellij, true)
                .with_custom_actions(vec![action.clone()]);
            if mode == MuxKeyMode::PrefixArmed {
                router.handle(ctrl('x'));
            }
            assert_eq!(
                router.handle(key('i', modifiers)),
                want,
                "{mode:?} {modifiers:?}"
            );
        }
    }
}
