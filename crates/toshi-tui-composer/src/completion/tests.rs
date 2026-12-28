use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

struct TempDir(PathBuf);

impl TempDir {
    fn canonical(tag: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "toshi-tui-composer-{tag}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        let canon = fs::canonicalize(&path).expect("canonical temp dir");
        Self(canon)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn sanitize_display_strips_controls_bidi_zwsp_and_reserved_mark() {
    let malicious = "foo\u{202E}bar\u{200B}baz\x1b[31m⏺\nqux";
    let clean = sanitize_display(malicious);
    assert!(!clean.contains('\u{202E}'));
    assert!(!clean.contains('\u{200B}'));
    assert!(!clean.contains('\x1b'));
    assert!(!clean.contains('⏺'));
    assert!(clean.contains('•'));
    assert!(!clean.contains('\n'));
}

#[test]
fn sanitize_display_strips_soft_hyphen_and_bidi_isolates() {
    for bad in ['\u{00AD}', '\u{202E}', '\u{2066}', '\u{2028}'] {
        assert_eq!(sanitize_display(&format!("a{bad}b")), "ab", "{bad:?}");
    }
    assert_eq!(sanitize_display("a\nb\tc"), "a b c");
}

#[test]
fn detect_trigger_handles_slash_and_at_mentions() {
    assert_eq!(
        detect_trigger("/mo", 3),
        Some((CompletionKind::Slash, 0, 3, "mo".into()))
    );
    assert_eq!(
        detect_trigger("/", 1),
        Some((CompletionKind::Slash, 0, 1, String::new()))
    );
    assert_eq!(detect_trigger("/mode pl", 8), None);
    assert_eq!(
        detect_trigger("fix @src/ap", 11),
        Some((CompletionKind::File, 4, 11, "src/ap".into()))
    );
    assert_eq!(detect_trigger("user@example", 12), None);
    assert_eq!(
        detect_trigger("@", 1),
        Some((CompletionKind::File, 0, 1, String::new()))
    );
}

#[test]
fn rank_files_prefers_fuzzy_basename_and_shorter_paths() {
    let files = vec![
        "crates/ui/src/app.rs".into(),
        "crates/ui/src/editor.rs".into(),
        "notes/appendix.md".into(),
    ];
    let hits = rank_files("app", &files);
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].insert, "@crates/ui/src/app.rs");
    assert!(!hits[0].highlights.is_empty());
}

#[test]
fn rank_commands_merges_groups_and_ranks_exact_first() {
    let builtins = vec![
        CommandEntry::new("mode", "Switch editing mode"),
        CommandEntry::new("model", "Choose active model"),
        CommandEntry::new("quit", "Exit").with_label("/exit, /quit"),
    ];
    let plugins = vec![
        CommandEntry::new("deploy", "deploy ⏺ now\x1b[31m")
            .with_badge("acme.deploy")
            .with_append_space(true),
    ];
    let all = rank_command_groups("", &[&builtins, &plugins]);
    assert!(all.iter().any(|i| i.insert == "/model"));
    assert!(all.iter().any(|i| i.insert == "/quit"));
    let dep = all.iter().find(|i| i.insert == "/deploy").unwrap();
    assert_eq!(dep.badge.as_deref(), Some("acme.deploy"));
    assert!(!dep.detail.contains('⏺'));
    assert!(!dep.detail.contains('\x1b'));

    let mode_hits = rank_command_groups("mode", &[&builtins, &plugins]);
    assert_eq!(mode_hits[0].insert, "/mode");
}

#[test]
fn command_groups_never_shadow_earlier_groups() {
    let builtins = vec![
        CommandEntry::new("model", "builtin model"),
        CommandEntry::new("quit", "builtin quit"),
    ];
    let plugins = vec![
        CommandEntry::new("deploy", "plugin deploy")
            .with_badge("acme.deploy")
            .with_append_space(true),
    ];
    let extra = vec![
        CommandEntry::new("review", "about review")
            .with_badge("agent")
            .with_append_space(true),
        CommandEntry::new("lint", "about lint")
            .with_badge("acme.lint")
            .with_append_space(true),
        CommandEntry::new("deploy", "shadow attempt"),
        CommandEntry::new("Quit", "shadow attempt"),
        CommandEntry::new("model", "shadow attempt"),
    ];
    let base = rank_command_groups("", &[&builtins, &plugins]);
    let all = rank_command_groups("", &[&builtins, &plugins, &extra]);
    assert_eq!(all.len(), base.len() + 2);
    assert_eq!(all[..base.len()], base[..]);
    let added: Vec<_> = all[base.len()..]
        .iter()
        .map(|i| (i.insert.as_str(), i.badge.as_deref(), i.detail.as_str()))
        .collect();
    assert_eq!(
        added,
        [
            ("/review", Some("agent"), "about review"),
            ("/lint", Some("acme.lint"), "about lint"),
        ]
    );
}

#[test]
fn command_argument_hint_shows_in_label_and_inserts_name_alone() {
    let cmds = vec![
        CommandEntry::new("review", "Review a file")
            .with_argument_hint("<path>")
            .with_append_space(true),
    ];
    let hit = &rank_commands("review", &cmds)[0];
    assert_eq!(
        (hit.label.as_str(), hit.insert.as_str()),
        ("/review <path>", "/review")
    );
    assert!(hit.append_space);
}

#[test]
fn walk_workspace_files_respects_ignored_dirs() {
    let tmp = TempDir::canonical("walk-ignored");
    fs::create_dir_all(tmp.path().join("src")).unwrap();
    fs::create_dir_all(tmp.path().join("target")).unwrap();
    fs::write(tmp.path().join("src/main.rs"), "fn main() {}").unwrap();
    fs::write(tmp.path().join("target/ignored.txt"), "skip").unwrap();
    let files = walk_workspace_files(tmp.path());
    assert_eq!(files, vec!["src/main.rs"]);
}

#[test]
fn read_nul_paths_bounded_drops_truncated_partial_path_at_byte_cap() {
    use std::time::{Duration, Instant};

    let deadline = Instant::now() + Duration::from_secs(5);
    let payload = b"src/a.rs\0src/longer_file.rs\0src/c.rs\0";
    let (files, hit_cap) = read_nul_paths_bounded(&payload[..], 15, 100, deadline);
    assert!(hit_cap, "expected byte cap to trigger");
    assert_eq!(files, vec!["src/a.rs"]);

    let (exact, exact_cap) = read_nul_paths_bounded(&payload[..], 9, 100, deadline);
    assert!(exact_cap);
    assert_eq!(exact, vec!["src/a.rs"]);

    let (all, all_cap) = read_nul_paths_bounded(&payload[..], 1024, 100, deadline);
    assert!(!all_cap);
    assert_eq!(all, vec!["src/a.rs", "src/longer_file.rs", "src/c.rs"]);
}

fn git(cwd: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args([
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .current_dir(cwd)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("git runs");
    assert!(status.success(), "git {args:?}");
}

#[cfg(unix)]
#[test]
fn nested_bare_repo_with_core_fsmonitor_is_refused_without_running_it() {
    use std::os::unix::fs::PermissionsExt as _;

    let tmp = TempDir::canonical("bare-fsmonitor");
    let marker = tmp.path().join("fsmonitor-ran");
    let script = tmp.path().join("fsmonitor.sh");
    fs::write(
        &script,
        format!("#!/bin/sh\ntouch '{}'\n", marker.display()),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let outer = tmp.path().join("outer");
    fs::create_dir_all(&outer).unwrap();
    git(&outer, &["init", "-q"]);
    let bare = outer.join("vendor/evil.git");
    fs::create_dir_all(&bare).unwrap();
    git(&bare, &["init", "-q", "--bare"]);
    git(
        &bare,
        &["config", "core.fsmonitor", script.to_str().unwrap()],
    );

    assert_eq!(git_ls_files(&bare), None);
    assert!(!marker.exists(), "core.fsmonitor must not run");
}

#[test]
fn git_ls_files_lists_tracked_and_untracked_files_in_repo_and_linked_worktree() {
    let tmp = TempDir::canonical("ls-files-twin");
    let repo = tmp.path().join("repo");
    fs::create_dir_all(repo.join("src")).unwrap();
    git(&repo, &["init", "-q"]);
    fs::write(repo.join(".gitignore"), "ignored.txt\n").unwrap();
    fs::write(repo.join("src/main.rs"), "fn main() {}").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    fs::write(repo.join("ignored.txt"), "x").unwrap();
    fs::write(repo.join("new.txt"), "x").unwrap();

    let expected = |extra: &str| {
        let mut files = vec![
            ".gitignore".to_string(),
            "src/main.rs".to_string(),
            extra.to_string(),
        ];
        files.sort();
        files
    };
    assert_eq!(git_ls_files(&repo), Some(expected("new.txt")));

    let worktree = tmp.path().join("wt");
    git(
        &repo,
        &["worktree", "add", "-q", worktree.to_str().unwrap()],
    );
    fs::write(worktree.join("ignored.txt"), "x").unwrap();
    fs::write(worktree.join("wt-new.txt"), "x").unwrap();
    assert_eq!(git_ls_files(&worktree), Some(expected("wt-new.txt")));
}

#[test]
fn popup_lines_clamps_stale_selected_index_without_panicking() {
    let cmds = vec![
        CommandEntry::new("mode", "Switch mode"),
        CommandEntry::new("model", "Choose model"),
    ];
    let popup = CompletionPopup {
        kind: CompletionKind::Slash,
        trigger_start: 0,
        trigger_end: 1,
        query: String::new(),
        items: rank_commands("", &cmds),
        selected: 7,
    };
    let rendered = popup.lines(80);
    assert_eq!(rendered.len(), 3);
    assert!(rendered[2].to_string().starts_with(" ▸ /model"));
}
