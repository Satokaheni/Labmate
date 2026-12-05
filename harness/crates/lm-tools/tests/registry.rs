use lm_tools::{BUILTIN_NAMES, Registry};

#[test]
fn every_known_name_builds_and_no_other_does() {
    let all: Vec<String> = BUILTIN_NAMES.iter().map(|s| s.to_string()).collect();
    let reg = Registry::checked(&all).unwrap();
    assert_eq!(reg.names(), all);
    for name in &all {
        assert_eq!(reg.get(name).unwrap().spec().name, *name);
    }
    let err = Registry::checked(&["read-file".into(), "read_file".into(), "nope".into()])
        .err()
        .unwrap();
    assert!(
        err.contains("\"read-file\"") && err.contains("\"nope\""),
        "{err}"
    );
    assert!(!err.contains("\"read_file\""), "{err}");
    assert!(err.contains("known tools: read_file"), "{err}");
}
