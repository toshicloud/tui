use std::fs;
use toshi_tui_composer::history::*;
#[test]
fn secret_filter_blocks_tokens_keys_and_urls_but_allows_normal_prompts() {
    assert!(looks_like_secret("use sk-1234567890abcdef1234"));
    assert!(looks_like_secret("ghp_1234567890abcdef1234567890"));
    assert!(looks_like_secret(
        "Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.payload"
    ));
    assert!(looks_like_secret("api_key=supersecretvalue123"));
    let url_with_cred = format!("https://alice:secret{}host.invalid/repo", '@');
    assert!(looks_like_secret(&url_with_cred));
    assert!(looks_like_secret("-----BEGIN RSA PRIVATE KEY-----\nabc"));

    // Harmless twins: normal prompts are allowed.
    assert!(!looks_like_secret("explain how API keys work in this repo"));
    assert!(!looks_like_secret("fix auth in src/app.rs"));
    assert!(!looks_like_secret("api_key=$OPENAI_API_KEY"));
}
#[test]
fn history_up_down_stashes_and_restores_draft() {
    let mut h = History::new();
    h.push("first prompt");
    h.push("second prompt");
    h.push("second prompt"); // consecutive duplicate ignored
    assert_eq!(h.entries().len(), 2);

    assert_eq!(h.older("in progress"), Some("second prompt"));
    assert_eq!(h.older("second prompt"), Some("first prompt"));
    assert_eq!(h.older("first prompt"), Some("first prompt"));
    assert_eq!(h.newer(), Some("second prompt"));
    assert_eq!(h.newer(), Some("in progress"));
    assert!(!h.is_browsing());
    assert_eq!(h.newer(), None);
}
#[test]
fn reverse_search_filters_and_cycles_matches() {
    let mut h = History::new();
    h.push("refactor editor tests");
    h.push("fix layout wrapping");
    h.push("refactor completion popup");

    let mut s = HistorySearch::open(&h, "draft".into());
    assert_eq!(s.selected_text(), Some("refactor completion popup"));
    s.push('r', &h);
    s.push('e', &h);
    s.push('f', &h);
    assert_eq!(s.matches.len(), 2);
    assert_eq!(s.selected_text(), Some("refactor completion popup"));
    s.older();
    assert_eq!(s.selected_text(), Some("refactor editor tests"));
    s.newer();
    assert_eq!(s.selected_text(), Some("refactor completion popup"));
}
#[test]
fn history_file_roundtrip_and_secret_exclusion() {
    let path = std::env::temp_dir().join(format!("toshi-hist-test-{}.jsonl", std::process::id()));
    let _ = fs::remove_file(&path);
    let mut h = History::new();
    h.push("hello world");
    h.push("sk-1234567890abcdef123456"); // skipped
    h.push("second line\nwith newline");
    h.save_file(&path).unwrap();

    let loaded = History::load_file(&path);
    assert_eq!(
        loaded.entries(),
        &["hello world", "second line\nwith newline"]
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        // Verify saved file has mode 0600 even when replacing a permissive 0644 file.
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        h.save_file(&path).unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "history file must be 0600");

        // Symlink is refused for both save_file and load_file.
        let link =
            std::env::temp_dir().join(format!("toshi-hist-link-{}.jsonl", std::process::id()));
        let _ = fs::remove_file(&link);
        symlink(&path, &link).unwrap();
        assert!(h.save_file(&link).is_err());
        assert!(History::load_file(&link).entries().is_empty());
        let _ = fs::remove_file(&link);
    }

    let _ = fs::remove_file(&path);
}
#[test]
fn looks_like_secret_catches_aws_second_bearer_basic_json_yaml_and_pgp() {
    assert!(looks_like_secret(
        "export AWS_SECRET_ACCESS_KEY=wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY"
    ));
    assert!(looks_like_secret(
        "Bearer short then Bearer realtoken1234567890abcdef"
    ));
    assert!(looks_like_secret(
        "Authorization: Basic dXNlcjpzZWNyZXRwYXNz"
    ));
    assert!(looks_like_secret(
        r#"{"client_secret": "supersecretvalue123"}"#
    ));
    assert!(looks_like_secret("password: myrealpassword123"));
    assert!(looks_like_secret(
        "-----BEGIN PGP PRIVATE KEY BLOCK-----\nabc\n-----END PGP PRIVATE KEY BLOCK-----"
    ));
    assert!(!looks_like_secret("use Bearer $TOKEN for auth"));
    assert!(!looks_like_secret("basic usage of the cli"));
}
#[test]
fn looks_like_secret_allows_english_basic_phrases_and_catches_real_basic_credentials() {
    // Harmless English prose must never be dropped from history.
    for harmless in [
        "explain basic authentication in HTTP",
        "write a basic configuration file for nginx",
        "help me with basic setup",
        "Basic Authentication overview",
        "implement basic functionality for the parser",
        "basic architecture of this workspace",
        "write a basic getUserProfile helper",
        "Authorization: Basic <base64>",
        "Authorization: Basic $BASIC_TOKEN",
        "Authorization: Basic authentication",
    ] {
        assert!(
            !looks_like_secret(harmless),
            "harmless prompt falsely flagged as secret: {harmless:?}"
        );
    }

    // Genuine HTTP Basic auth credentials must still be blocked.
    for secret in [
        "Authorization: Basic dXNlcjpzZWNyZXRwYXNz",
        "authorization: basic dXNlcjpzZWNyZXRwYXNz",
        "Proxy-Authorization: Basic YWRtaW46cGFzc3dvcmQ=",
        "curl -H 'Authorization: Basic YWxpY2U6aHVudGVyMg==' https://example.test",
        "Basic dXNlcjpzZWNyZXRwYXNz",
        "basic YWRtaW46cGFzc3dvcmQ=",
        "Basic Om15LWFwaS1rZXk=",
        "Authorization: Basic abcdef123456",
        "Basic YWJjZGVmZ2hpam==",
    ] {
        assert!(
            looks_like_secret(secret),
            "real Basic auth credential missed: {secret:?}"
        );
    }
}

#[test]
fn quoted_passphrase_is_rejected_by_secret_filter_push_and_save_file() {
    let secret = r#"{"password":"correct horse battery staple"}"#;
    assert!(looks_like_secret(secret));
    assert!(looks_like_secret("password='horse battery staple'"));
    assert!(looks_like_secret(r#"password="a\"b cdefg""#));
    assert!(looks_like_secret("password=\"unclosed secret phrase\nnext"));
    // Placeholders and short quoted values stay allowed.
    assert!(!looks_like_secret(r#"{"password":"$DB_PASSWORD"}"#));
    assert!(!looks_like_secret(r#"{"password":"<secret>"}"#));
    assert!(!looks_like_secret(r#"{"password":"short"}"#));

    let path = std::env::temp_dir().join(format!(
        "toshi-tui-composer-f1-{}.jsonl",
        std::process::id()
    ));
    let _ = fs::remove_file(&path);
    let mut h = History::new();
    h.push("ordinary prompt");
    h.push(secret);
    assert_eq!(h.entries(), ["ordinary prompt"]);
    h.save_file(&path).unwrap();
    let raw = fs::read_to_string(&path).unwrap();
    assert!(!raw.contains("correct horse battery staple"));
    let reloaded = History::load_file(&path);
    assert_eq!(reloaded.entries(), ["ordinary prompt"]);
    let _ = fs::remove_file(&path);
}
