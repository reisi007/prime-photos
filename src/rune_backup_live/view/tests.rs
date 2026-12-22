use super::super::test_support::{a11y_contains_text, find_a11y_node, signed_out_state};
use super::*;
use crate::folders::{BackupFolder, ConflictResolution, ContentFilter, FolderStatus};
use crate::upload::QueueEntry;
use rune::{Env, Runtime};
use std::path::PathBuf;

fn production_runtime(state: LiveState) -> Runtime<LiveState> {
    let mut runtime = Runtime::new(state, live_view, (1180.0, 1400.0), Env::new(false, 1.0));
    runtime.frame(0.0);
    runtime
}

fn state_with_in_flight(uploads_in_flight: usize) -> LiveState {
    let state = signed_out_state();
    let mut upload = state.upload.lock().unwrap();
    upload.active = true;
    upload.uploads_in_flight = uploads_in_flight;
    drop(upload);
    state
}

fn geometry_runtime(state: LiveState) -> Runtime<LiveState> {
    let mut runtime = Runtime::new(state, live_view, (1400.0, 1800.0), Env::new(false, 1.0));
    runtime.frame(0.0);
    runtime
}

fn drawn_rect(runtime: &Runtime<LiveState>, key: &str) -> [f32; 4] {
    runtime
        .presented(key)
        .unwrap_or_else(|| panic!("{key} is drawn"))
        .0
}

/// Measure the real production layout: `presented` boxes of consecutive
/// sections must be separated by the 8 pt `tok::space::S2` rhythm.
fn assert_eight_point_gap(runtime: &Runtime<LiveState>, upper_key: &str, lower_key: &str) {
    let upper = drawn_rect(runtime, upper_key);
    let lower = drawn_rect(runtime, lower_key);
    let gap = lower[1] - (upper[1] + upper[3]);
    assert!(
        (gap - 8.0).abs() <= 1.0,
        "expected 8 pt between {upper_key} (bottom {:.2}) and {lower_key} (top {:.2}), got {gap:.2}",
        upper[1] + upper[3],
        lower[1]
    );
}

fn signed_in_state() -> LiveState {
    let mut state = signed_out_state();
    state.config.session_id = "synthetic-session".to_owned();
    state.config.cookie_x_acb = "synthetic-cookie".to_owned();
    state
}

fn one_time_state() -> LiveState {
    let mut state = signed_out_state();
    state.one_time = Some(BackupFolder {
        path: PathBuf::from("/synthetic/photos"),
        name: "Einmalige Sicherung".to_owned(),
        enabled: true,
        dedup: true,
        conflict_resolution: ConflictResolution::Ignore,
        content_filter: ContentFilter::Photos,
        total_files: 2,
        uploaded_files: 0,
        last_updated: String::new(),
        status: FolderStatus::Idle,
    });
    state
}

#[test]
fn queue_render_order_sorts_by_status_and_keeps_insertion_order_within_a_status() {
    use FileState::*;
    let states = [
        Waiting, Done, Uploading, Skipped, Failed, Waiting, Uploading, Done,
    ];
    assert_eq!(queue_render_order(&states), [2, 6, 4, 0, 5, 1, 7, 3]);
}

#[test]
fn retry_folder_index_resolves_the_store_row_not_the_queue_position() {
    use crate::folders::BackupFolder;
    use std::collections::HashMap;
    use std::path::PathBuf;

    let folders = [
        BackupFolder::new(PathBuf::from("/synthetic/b")),
        BackupFolder::new(PathBuf::from("/synthetic/a")),
    ];
    let folder_paths = HashMap::from([
        (0, PathBuf::from("/synthetic/a")),
        (1, PathBuf::from("/synthetic/b")),
    ]);
    assert_eq!(retry_folder_index(1, &folder_paths, &folders), Some(0));
    assert_eq!(retry_folder_index(0, &folder_paths, &folders), Some(1));
    assert_eq!(retry_folder_index(9, &folder_paths, &folders), None);
}

#[test]
fn upload_in_flight_counter_appears_only_while_uploads_are_running() {
    let runtime = production_runtime(state_with_in_flight(3));
    assert!(runtime.find("upload-in-flight").is_some());
    let accessibility = runtime.accessibility_json();
    assert!(a11y_contains_text(&accessibility, "3 Uploads laufen gerade"), "{accessibility}");
    let node = find_a11y_node(&accessibility, "upload-in-flight")
        .expect("in-flight counter is accessible");
    assert_eq!(node["role"], "status");

    let runtime = production_runtime(state_with_in_flight(0));
    assert!(runtime.find("upload-in-flight").is_none());
    let accessibility = runtime.accessibility_json();
    assert!(!a11y_contains_text(&accessibility, "0 Uploads laufen gerade"), "{accessibility}");

    let runtime = production_runtime(state_with_in_flight(1));
    assert!(runtime.find("upload-in-flight").is_some());
    let accessibility = runtime.accessibility_json();
    assert!(a11y_contains_text(&accessibility, "1 Upload läuft gerade"), "{accessibility}");
}

/// Collect the AccessKit names in tree order, reduced to the unique file names
/// that the queue rows prefix onto their "name · folder" label.
fn queue_names_in_tree(node: &serde_json::Value, names: &[&str]) -> Vec<String> {
    let mut rendered = Vec::new();
    let mut stack = vec![node];
    while let Some(node) = stack.pop() {
        if let Some(label) = node["name"].as_str() {
            if let Some(name) = names.iter().find(|name| label.starts_with(**name)) {
                rendered.push((*name).to_owned());
            }
        }
        if let Some(children) = node["children"].as_array() {
            stack.extend(children.iter().rev());
        }
    }
    rendered
}

#[test]
fn queue_rows_render_in_status_order_but_the_queue_keeps_insertion_order() {
    use FileState::*;
    let entries = [
        ("wait-delta.jpg", Waiting),
        ("done-zeta.jpg", Done),
        ("upload-alpha.jpg", Uploading),
        ("skip-eta.jpg", Skipped),
        ("fail-gamma.jpg", Failed),
        ("wait-epsilon.jpg", Waiting),
        ("upload-beta.jpg", Uploading),
    ];
    let names = entries.map(|(name, _)| name);

    let mut state = signed_out_state();
    state.store.folders = vec![
        crate::folders::BackupFolder::new(std::path::PathBuf::from("/synthetic/b")),
        crate::folders::BackupFolder::new(std::path::PathBuf::from("/synthetic/a")),
    ];
    {
        let mut upload = state.upload.lock().unwrap();
        upload.active = true;
        upload.total = entries.len();
        upload.done = entries.iter().filter(|(_, state)| *state == Done).count();
        upload.folder_paths = std::collections::HashMap::from([
            (0, std::path::PathBuf::from("/synthetic/a")),
            (1, std::path::PathBuf::from("/synthetic/b")),
        ]);
        upload.queue = entries
            .iter()
            .map(|(name, state)| QueueEntry {
                folder: 1,
                name: (*name).to_owned(),
                state: *state,
                size: 0,
                bytes_sent: 0,
            })
            .collect();
    }

    let runtime = production_runtime(state);
    let accessibility = runtime.accessibility_json();
    assert_eq!(
        queue_names_in_tree(&accessibility, &names),
        [
            "upload-alpha.jpg",
            "upload-beta.jpg",
            "fail-gamma.jpg",
            "wait-delta.jpg",
            "wait-epsilon.jpg",
            "done-zeta.jpg",
            "skip-eta.jpg",
        ],
        "queue rows render in status order with a stable insertion order per status: {accessibility}"
    );
    for (index, (_, state)) in entries.iter().enumerate() {
        assert!(runtime.find(&format!("queue-item-{index}")).is_some());
        assert_eq!(
            runtime.find(&format!("queue-retry-{index}")).is_some(),
            *state == Failed,
            "retry action belongs only to the failed queue row {index}"
        );
    }

    let upload = runtime.state.upload.lock().unwrap();
    assert_eq!(
        upload.queue.iter().map(|item| item.name.as_str()).collect::<Vec<_>>(),
        names,
        "rendering must not reorder the worker-indexed queue"
    );
}

#[test]
fn signed_in_backup_has_no_phantom_gap_above_the_drop_zone() {
    let runtime = geometry_runtime(signed_in_state());
    assert!(runtime.find("login-status").is_none());
    assert!(runtime.find("route-status").is_none());
    assert!(runtime.find("one-time-backup-row").is_none());

    let header = drawn_rect(&runtime, "rune-backup-header");
    let drop = drawn_rect(&runtime, "one-time-drop-target");
    let top_gap = drop[1] - (header[1] + header[3]);
    assert!(
        (top_gap - 20.0).abs() <= 1.0,
        "drop zone must start at header bottom + 20 pt content padding, got {top_gap:.2}: header={header:?}, drop={drop:?}"
    );
    assert_eight_point_gap(&runtime, "one-time-drop-target", "upload-progress");
    assert_eight_point_gap(&runtime, "upload-progress", "live-targets");
}

#[test]
fn status_and_one_time_row_join_the_eight_point_section_rhythm() {
    let mut state = one_time_state();
    state.status = Some("Syntheticer Hinweis".to_owned());
    let runtime = geometry_runtime(state);
    assert_eight_point_gap(&runtime, "route-status", "one-time-drop-target");
    assert_eight_point_gap(&runtime, "one-time-drop-target", "one-time-backup-row");
    assert_eight_point_gap(&runtime, "one-time-backup-row", "upload-progress");
}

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
fn target_cards_keep_the_eight_point_rhythm() {
    let mut state = signed_out_state();
    state.store.folders = vec![
        BackupFolder::new(PathBuf::from("/synthetic/photos")),
        BackupFolder::new(PathBuf::from("/synthetic/videos")),
    ];
    let runtime = geometry_runtime(state);
    assert_eight_point_gap(&runtime, "target-card-0", "target-card-1");
}

#[test]
fn conditional_sections_keep_their_keys_and_texts() {
    let mut state = signed_out_state();
    state.config_error = Some("config-error-text".to_owned());
    state.store_error = Some("store-error-text".to_owned());
    state.status = Some("status-text".to_owned());
    state.login.error = Some("login-error-text".to_owned());
    let runtime = geometry_runtime(state);
    for key in [
        "login-status",
        "login-session-status",
        "login-error",
        "marketplace-selector",
        "store-load-error",
        "route-status",
        "one-time-drop-target",
        "upload-progress",
        "live-targets",
        "live-queue",
    ] {
        assert!(runtime.find(key).is_some(), "missing section {key}");
    }
    let accessibility = runtime.accessibility_json();
    for text in [
        "Einstellungen konnten nicht geladen oder gespeichert werden.",
        "login-error-text",
        "status-text",
        "Sicherungsziele konnten nicht geladen werden. Änderungen werden nicht gespeichert.",
    ] {
        assert!(
            a11y_contains_text(&accessibility, text),
            "missing text {text}: {accessibility}"
        );
    }

    // Signed in: only the config error keeps the login panel mounted.
    let mut signed_in = signed_in_state();
    signed_in.config_error = Some("signed-in-config-error".to_owned());
    let runtime = geometry_runtime(signed_in);
    assert!(runtime.find("login-status").is_some());
    assert!(runtime.find("login-session-status").is_none());
    assert!(runtime.find("marketplace-selector").is_none());
    let accessibility = runtime.accessibility_json();
    assert!(a11y_contains_text(
        &accessibility,
        "Einstellungen konnten nicht geladen oder gespeichert werden."
    ));
}
