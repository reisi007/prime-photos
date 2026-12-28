use super::super::test_support::find_a11y_node;
use super::tests::{one_time_state, production_runtime};
use super::*;

#[test]
fn one_time_remove_action_is_offered_only_while_the_upload_is_not_running() {
    let runtime = production_runtime(one_time_state());
    assert!(runtime.find("one-time-remove").is_some());

    let running = one_time_state();
    {
        let mut upload = running.upload.lock().unwrap();
        upload.active = true;
        upload.folder_total = std::collections::HashMap::from([(ONE_TIME_IDX, 2)]);
        upload.folder_done = std::collections::HashMap::from([(ONE_TIME_IDX, 1)]);
    }
    let runtime = production_runtime(running);
    assert!(runtime.find("one-time-backup-row").is_some());
    assert!(runtime.find("one-time-remove").is_none());
}

#[test]
fn one_time_resume_action_is_offered_only_while_the_upload_is_not_running() {
    let runtime = production_runtime(one_time_state());
    let accessibility = runtime.accessibility_json();
    let resume = find_a11y_node(&accessibility, "one-time-resume")
        .expect("resume action is accessible");
    assert_eq!(resume["role"], "button");
    assert_eq!(resume["name"], "Fortsetzen");

    let running = one_time_state();
    {
        let mut upload = running.upload.lock().unwrap();
        upload.active = true;
        upload.folder_total = std::collections::HashMap::from([(ONE_TIME_IDX, 2)]);
        upload.folder_done = std::collections::HashMap::from([(ONE_TIME_IDX, 1)]);
    }
    let runtime = production_runtime(running);
    assert!(runtime.find("one-time-backup-row").is_some());
    assert!(runtime.find("one-time-resume").is_none());
    let accessibility = runtime.accessibility_json();
    assert!(find_a11y_node(&accessibility, "one-time-resume").is_none());
}
