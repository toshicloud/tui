use super::*;

#[test]
fn save_file_caps_serialized_bytes_within_4mib_so_load_file_never_wipes() {
    let path = std::env::temp_dir().join(format!("toshi-hist-cap-{}.jsonl", std::process::id()));
    let _ = fs::remove_file(&path);
    let mut h = History::new();
    // 350 entries * ~15 KiB = > 5 MiB raw, exceeding MAX_HISTORY_FILE_BYTES (4 MiB).
    for i in 0..350 {
        h.push(&format!("entry-{i:04} {}", "a".repeat(15_000)));
    }
    h.save_file(&path).unwrap();
    let meta = fs::metadata(&path).unwrap();
    assert!(
        meta.len() <= MAX_HISTORY_FILE_BYTES,
        "saved history {} bytes must be <= 4 MiB",
        meta.len()
    );
    let reloaded = History::load_file(&path);
    assert!(
        !reloaded.entries().is_empty(),
        "reloaded history must keep newest entries rather than wiping"
    );
    assert!(reloaded.entries().last().unwrap().starts_with("entry-0349"));
    let _ = fs::remove_file(&path);
}
