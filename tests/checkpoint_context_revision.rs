use literust_browser::{
    storage::Tab,
    task_checkpoint::{CheckpointSource, TaskCheckpoints},
    workspaces::TabSession,
};
#[test]
fn runtime_revision_is_not_serialized_and_covers_successful_mutations_recovery_and_aba() {
    let mut s = TaskCheckpoints::default();
    let empty = serde_json::to_vec(&s).unwrap();
    assert_eq!(empty, b"{\"high_water\":0,\"entries\":[]}");
    let start = s.copy_revision().unwrap();
    assert_eq!(s.clone().copy_revision(), Some(start));
    let session = TabSession {
        tabs: vec![Tab::web("https://paper.invalid/read")],
        ..Default::default()
    };
    let id = s
        .save(
            CheckpointSource::from(&session).in_workspace(4),
            "why",
            "notes",
            10,
        )
        .unwrap();
    let a = s.copy_revision().unwrap();
    assert!(a > start);
    assert!(s.observe(id, 0, "https://paper.invalid/wrong", 11).is_err());
    assert_eq!(s.copy_revision(), Some(a));
    s.observe(id, 0, "https://paper.invalid/read", 11).unwrap();
    let b = s.copy_revision().unwrap();
    assert!(b > a);
    let bytes = serde_json::to_vec(&s).unwrap();
    s.observe(id, 0, "https://paper.invalid/read", 11).unwrap();
    assert_eq!(serde_json::to_vec(&s).unwrap(), bytes);
    let c = s.copy_revision().unwrap();
    assert!(c > b);
    assert!(s.remove(id));
    assert!(s.copy_revision().unwrap() > c);
    let recovered: TaskCheckpoints = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(serde_json::to_vec(&recovered).unwrap(), bytes);
    assert!(recovered.copy_revision().unwrap() > s.copy_revision().unwrap());
}
