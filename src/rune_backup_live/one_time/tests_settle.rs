use super::*;
use crate::rune_backup_live::test_support::signed_out_state;

fn one_time_row() -> BackupFolder {
    transient_target(&Config::default(), PathBuf::from("/synthetic/photos"), 2)
}

fn queued_state() -> (DedupIndex, LiveState) {
    let index = DedupIndex::in_memory();
    index.set_one_time_queue(
        Path::new("/synthetic/photos"),
        &[PathBuf::from("/synthetic/photos/a.jpg")],
    );
    let mut state = signed_out_state();
    state.one_time = Some(one_time_row());
    state.one_time_resume = true;
    (index, state)
}

#[test]
fn one_time_settled_reads_only_the_one_time_counters() {
    let totals = HashMap::from([(ONE_TIME_IDX, 2), (3, 4)]);
    let done = HashMap::from([(ONE_TIME_IDX, 2), (3, 1)]);
    let failed = HashMap::from([(3, 1)]);

    assert_eq!(one_time_settled(&totals, &done, &failed), Some(true));
    assert_eq!(one_time_settled(&HashMap::new(), &done, &failed), None);
    assert_eq!(
        one_time_settled(&totals, &HashMap::from([(ONE_TIME_IDX, 1)]), &HashMap::new()),
        Some(false)
    );
    assert_eq!(
        one_time_settled(&totals, &done, &HashMap::from([(ONE_TIME_IDX, 1)])),
        Some(false)
    );
}

#[test]
fn drop_one_time_clears_queue_row_and_resume() {
    let (index, mut state) = queued_state();
    drop_one_time(&index, &mut state);
    assert_eq!(index.one_time_queue(), None);
    assert!(state.one_time.is_none());
    assert!(!state.one_time_resume);
}

#[test]
fn settle_one_time_if_done_only_acts_on_a_complete_one_time_part() {
    let mut state = signed_out_state();
    state.one_time = Some(one_time_row());
    state.one_time_resume = true;
    let totals = HashMap::from([(ONE_TIME_IDX, 2), (3, 4)]);
    let partial = HashMap::from([(ONE_TIME_IDX, 1)]);
    let done = HashMap::from([(ONE_TIME_IDX, 2)]);
    let failed = HashMap::new();

    // Incomplete: no SQLite open, nothing changes.
    assert!(!settle_one_time_if_done(&mut state, &totals, &partial, &failed));
    assert!(state.one_time.is_some());

    // Row already removed: idempotent false even though the counters are complete.
    state.one_time = None;
    assert!(!settle_one_time_if_done(&mut state, &totals, &done, &failed));
}

#[test]
fn resume_one_time_from_keeps_a_waiting_queue_when_the_source_is_missing() {
    let index = DedupIndex::in_memory();
    index.set_one_time_queue(
        Path::new("/synthetic/definitely-missing-source"),
        &[PathBuf::from("/synthetic/definitely-missing-source/a.jpg")],
    );
    let mut state = signed_out_state();
    state.one_time = Some(one_time_row());
    state.one_time_resume = true;

    assert!(!resume_one_time_from(&index, &mut state));
    assert!(index.one_time_queue().is_some());
    assert!(state.one_time.is_some());
    assert!(state.one_time_resume);
}

#[test]
fn remove_one_time_with_clears_queue_row_and_resume() {
    let (index, mut state) = queued_state();
    remove_one_time_with(&index, &mut state);
    assert_eq!(index.one_time_queue(), None);
    assert!(state.one_time.is_none());
    assert!(!state.one_time_resume);
}
