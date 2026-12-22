use super::super::{LivePage, LiveState};
use super::*;
use crate::rune_backup_live::test_support::signed_out_state;
use rune::{Env, Runtime};
use std::cell::Cell;

fn classify_from_names(path: &Path) -> DropPathKind {
    match path.file_name().and_then(|name| name.to_str()) {
        Some("folder") => DropPathKind::Directory,
        Some("photo.jpg" | "PHOTO.JPG" | "clip.MP4" | "sidecar.xmp" | "notes.txt") => {
            DropPathKind::File
        }
        _ => DropPathKind::Other,
    }
}

#[test]
fn direct_files_and_recursive_results_use_the_shared_photo_filter() {
    let paths = [
        "photo.jpg",
        "PHOTO.JPG",
        "clip.MP4",
        "sidecar.xmp",
        "notes.txt",
        "folder",
    ]
    .map(PathBuf::from);
    let files = filter_drop_paths(
        &paths,
        classify_from_names,
        |_| {
            [
                PathBuf::from("folder/nested.heic"),
                PathBuf::from("folder/movie.webm"),
                PathBuf::from("folder/sidecar.xmp"),
                PathBuf::from("folder/readme.txt"),
            ]
            .to_vec()
        },
    );
    assert_eq!(
        files,
        [
            PathBuf::from("photo.jpg"),
            PathBuf::from("PHOTO.JPG"),
            PathBuf::from("folder/nested.heic"),
        ]
    );
}

#[test]
fn restored_one_time_queues_are_restricted_to_supported_photos() {
    assert_eq!(
        supported_images(
            ["photo.JPG", "clip.MP4", "sidecar.xmp", "notes.txt"]
                .map(PathBuf::from)
                .to_vec()
        ),
        [PathBuf::from("photo.JPG")]
    );
}

#[test]
fn empty_or_unsupported_drops_are_rejected_without_scanning() {
    for paths in [vec![], vec![PathBuf::from("notes.txt")]] {
        let result = collect_after_guards(
            &paths,
            false,
            true,
            false,
            classify_from_names,
            |_| panic!("a file-only/empty drop must not scan a directory"),
        );
        assert_eq!(result, Err(DropError::Empty));
    }
}

#[test]
fn busy_and_session_guards_precede_any_directory_scan() {
    let paths = [PathBuf::from("folder")];
    let scans = Cell::new(0);
    for (busy, logged_in, invalid, expected) in [
        (true, true, false, DropError::Busy),
        (false, false, false, DropError::SignedOut),
        (false, true, true, DropError::SignedOut),
    ] {
        let result = collect_after_guards(
            &paths,
            busy,
            logged_in,
            invalid,
            classify_from_names,
            |_| {
                scans.set(scans.get() + 1);
                Vec::new()
            },
        );
        assert_eq!(result, Err(expected));
    }
    assert_eq!(scans.get(), 0);
}

#[test]
fn restored_queue_resume_requires_background_sync_session_idle_and_unpaused() {
    assert!(can_resume(false, true, false, true, false));
    for guards in [
        (true, true, false, true, false),
        (false, false, false, true, false),
        (false, true, true, true, false),
        (false, true, false, false, false),
        (false, true, false, true, true),
    ] {
        assert!(!can_resume(guards.0, guards.1, guards.2, guards.3, guards.4));
    }
}

#[test]
fn one_time_plan_publishes_queue_and_keeps_shared_dedup_options() {
    let mut plan = OneTimePlan::from_files(
        [PathBuf::from("first.jpg"), PathBuf::from("second.png")].to_vec(),
        true,
        ConflictResolution::Replace,
        |path| Some(if path.extension().and_then(|ext| ext.to_str()) == Some("png") {
            20
        } else {
            10
        }),
    );
    let shared = Arc::new(Mutex::new(UploadShared::default()));
    publish_state(&mut plan, &shared, false);
    let state = shared.lock().unwrap();
    assert!(state.active);
    assert_eq!(state.total, 2);
    assert_eq!(state.bytes_total, 30);
    assert_eq!(state.folder_total.get(&ONE_TIME_IDX), Some(&2));
    assert_eq!(state.queue.len(), 2);
    assert!(state.queue.iter().all(|entry| entry.folder == ONE_TIME_IDX));
    drop(state);
    assert_eq!(
        plan.folder_opts.get(&ONE_TIME_IDX),
        Some(&(true, ConflictResolution::Replace))
    );
}

#[test]
fn transient_one_time_target_uses_the_photo_only_content_filter() {
    let target = transient_target(
        &Config::default(),
        PathBuf::from("/synthetic/photos"),
        1,
    );
    assert_eq!(target.content_filter, ContentFilter::Photos);
}

#[test]
fn production_backup_tree_highlights_and_guards_a_file_drop_without_side_effects() {
    let mut runtime = Runtime::new(
        signed_out_state(),
        super::super::view::live_view,
        (1180.0, 820.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    runtime.frame(0.0);
    let point = runtime
        .find("one-time-drop-target")
        .expect("production Backup has a Rune drop target");
    let photo = PathBuf::from("synthetic-photo.jpg");
    runtime.drag_files(vec![photo.clone()], Some(point));
    runtime.frame(1.0 / 60.0);
    assert!(runtime.state.drop_hovered);
    assert_eq!(runtime.drop_hovered().as_deref(), Some("one-time-drop-target"));

    runtime.drop_files(vec![photo], Some(point));
    runtime.frame(2.0 / 60.0);
    assert!(!runtime.state.drop_hovered);
    assert_eq!(
        runtime.state.status.as_deref(),
        Some(tr("Bitte zuerst anmelden, bevor ein Upload gestartet wird."))
    );
    assert!(runtime.state.one_time.is_none());
    let upload = runtime.state.upload.lock().unwrap();
    assert!(!upload.active);
    assert!(upload.queue.is_empty());
}

#[test]
fn production_backup_tree_renders_the_restored_transient_one_time_row() {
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
    let mut runtime = Runtime::new(
        state,
        super::super::view::live_view,
        (1180.0, 820.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    runtime.frame(0.0);
    assert!(runtime.find("one-time-drop-target").is_some());
    assert!(runtime.find("one-time-backup-row").is_some());
}

#[test]
fn production_backup_surfaces_startup_login_error_and_keeps_retry_available() {
    let mut state = signed_out_state();
    let error = tr("Anmeldeseite konnte nicht geöffnet werden.").to_owned();
    state.login.error = Some(error.clone());
    let runtime = production_runtime(state, (1180.0, 820.0));

    assert!(runtime.find("login-error").is_some());
    assert!(runtime.find("sign-in").is_some());
    let json = runtime.accessibility_json();
    assert!(find_a11y_node(&json, "login-error").is_some(), "login error is accessible");
}

#[test]
fn production_backup_hides_stale_login_error_while_webview_is_running() {
    let mut state = signed_out_state();
    state.login.running = true;
    state.login.error = Some(tr("Anmeldeseite konnte nicht geöffnet werden.").to_owned());
    let runtime = production_runtime(state, (1180.0, 820.0));

    assert!(runtime.find("login-error").is_none());
    assert!(runtime.find("sign-in").is_none());
    assert!(runtime.find("cancel-login").is_some());
    let json = runtime.accessibility_json();
    assert!(find_a11y_node(&json, "login-error").is_none());
    assert!(find_a11y_node(&json, "cancel-login").is_some());
    assert!(runtime.find("production-backup-login-webview-region").is_some());
}

fn find_a11y_node<'a>(node: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    if node["key"] == key {
        return Some(node);
    }
    node["children"]
        .as_array()?
        .iter()
        .find_map(|child| find_a11y_node(child, key))
}

fn count_a11y_role(node: &serde_json::Value, role: &str) -> usize {
    (if node["role"] == role { 1 } else { 0 })
        + node["children"]
            .as_array()
            .map_or(0, |children| children.iter().map(|child| count_a11y_role(child, role)).sum())
}

fn production_runtime(state: LiveState, size: (f32, f32)) -> Runtime<LiveState> {
    let mut runtime = Runtime::new(
        state,
        super::super::view::live_view,
        size,
        Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    runtime
}

#[test]
fn target_form_is_modal_scrollable_and_blocks_backup_controls_at_small_size() {
    let mut state = signed_out_state();
    state.form = Some(super::super::TargetForm {
        path: PathBuf::from("/synthetic/photos"),
        dedup: true,
        conflict: ConflictResolution::Ask,
        content_filter: ContentFilter::Photos,
        edit_path: None,
        error: None,
    });
    let mut runtime = production_runtime(state, (420.0, 300.0));

    assert!(runtime.find("target-form-overlay").is_some());
    assert!(runtime.find("target-form").is_some());
    let json = runtime.accessibility_json();
    assert_eq!(count_a11y_role(&json, "dialog"), 1, "one dialog semantic per modal");
    let dialog = find_a11y_node(&json, "target-form").expect("target form dialog is accessible");
    assert_eq!(dialog["role"], "dialog");
    assert_eq!(dialog["name"], "Neues Sicherungsziel");
    let photo = find_a11y_node(&json, "toggle-photos").expect("photo checkbox is accessible");
    assert_eq!(photo["role"], "check-box");
    assert_eq!(photo["states"].as_array().unwrap().len(), 1);
    assert_eq!(photo["states"][0], "checked");

    let panel = runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("target-form"))
        .expect("target form geometry exists");
    assert!(panel.rect[2] <= 372.0, "dialog width {} exceeds constrained viewport", panel.rect[2]);
    assert!(
        panel.visible[1] >= 0.0 && panel.visible[1] + panel.visible[3] <= 300.0,
        "dialog clips outside the viewport: {:?}",
        panel.visible
    );
    assert!(dialog["scroll"].is_array(), "constrained dialog exposes a scroll viewport");

    let (x, y) = runtime
        .find("sidebar-nav-settings")
        .expect("background navigation remains mounted");
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(1.0 / 60.0);
    assert_eq!(runtime.state.page, LivePage::Backup, "modal must block background actions");
    assert!(runtime.state.form.is_some());

    // Rune applies positive `dy` by moving content down; reveal the lower
    // controls by scrolling the dialog content upward with a negative delta.
    runtime.wheel(210.0, 150.0, -800.0);
    runtime.frame(2.0 / 60.0);
    let cancel = runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("cancel-target-form"))
        .expect("cancel action remains mounted after scrolling");
    assert!(
        cancel.visible[2] > 0.0 && cancel.visible[3] > 0.0,
        "cancel action must have a visible hit area after scrolling: {:?}",
        cancel.visible
    );
    // `find` returns the element's layout center, which may be outside its
    // scroll viewport. Click the center of the actually visible intersection.
    let x = cancel.visible[0] + cancel.visible[2] / 2.0;
    let y = cancel.visible[1] + cancel.visible[3] / 2.0;
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(3.0 / 60.0);
    assert!(runtime.state.form.is_none());
    let mut edit_state = signed_out_state();
    edit_state.form = Some(super::super::TargetForm {
        path: PathBuf::from("/synthetic/photos"),
        dedup: true,
        conflict: ConflictResolution::Ask,
        content_filter: ContentFilter::Photos,
        edit_path: Some(PathBuf::from("/synthetic/photos")),
        error: None,
    });
    // Keep the edit accessibility check independent of the create dialog's
    // scrolled runtime, whose scroll/layout state was used for the cancel hit.
    let edit_runtime = production_runtime(edit_state, (420.0, 300.0));
    let edit_json = edit_runtime.accessibility_json();
    let edit_dialog = find_a11y_node(&edit_json, "target-form")
        .expect("edit target form dialog is accessible");
    assert_eq!(edit_dialog["name"], "Sicherungsoptionen");
}

#[test]
fn pending_conflict_takes_modal_priority_over_target_form() {
    let mut state = signed_out_state();
    state.form = Some(super::super::TargetForm {
        path: PathBuf::from("/synthetic/photos"),
        dedup: true,
        conflict: ConflictResolution::Ask,
        content_filter: ContentFilter::Photos,
        edit_path: None,
        error: None,
    });
    {
        let mut upload = state.upload.lock().unwrap();
        upload.pending_conflict = Some("photo.jpg".to_owned());
    }
    let runtime = production_runtime(state, (420.0, 300.0));

    assert!(runtime.find("conflict-overlay").is_some());
    assert!(runtime.find("conflict-decision").is_some());
    assert!(runtime.find("target-form-overlay").is_none());
    let json = runtime.accessibility_json();
    assert_eq!(count_a11y_role(&json, "dialog"), 1, "conflict owns the only dialog semantic");
    let dialog = find_a11y_node(&json, "conflict-decision").expect("conflict dialog is accessible");
    assert_eq!(dialog["role"], "dialog");
    assert_eq!(dialog["name"], "Dateiname-Konflikt: photo.jpg");
    for key in ["remember-conflict", "conflict-ignore", "conflict-save-new", "conflict-replace"] {
        assert!(runtime.find(key).is_some(), "missing conflict action {key}");
    }
}

fn one_time_row() -> BackupFolder {
    transient_target(&Config::default(), PathBuf::from("/synthetic/photos"), 2)
}

#[test]
fn finished_one_time_part_clears_the_queue_even_while_other_folders_run() {
    // A background-sync failure must not keep the finished one-time queue alive.
    let failure_cases: [HashMap<usize, usize>; 2] =
        [HashMap::new(), HashMap::from([(3, 1)])];
    for failed in failure_cases {
        let index = DedupIndex::in_memory();
        index.set_one_time_queue(
            Path::new("/synthetic/photos"),
            &[PathBuf::from("/synthetic/photos/a.jpg")],
        );
        let mut state = signed_out_state();
        state.one_time = Some(one_time_row());
        state.one_time_resume = true;
        let totals = HashMap::from([(ONE_TIME_IDX, 1), (3, 4)]);
        let done = HashMap::from([(ONE_TIME_IDX, 1), (3, 1)]);

        assert!(finish_if_one_time_with(
            &index, &mut state, &totals, &done, &failed, false
        ));
        assert_eq!(index.one_time_queue(), None);
        assert!(state.one_time.is_none());
        assert!(!state.one_time_resume);
    }
}

#[test]
fn failed_one_time_part_keeps_the_queue_and_marks_the_row_as_error() {
    let index = DedupIndex::in_memory();
    index.set_one_time_queue(
        Path::new("/synthetic/photos"),
        &[PathBuf::from("/synthetic/photos/a.jpg")],
    );
    let mut state = signed_out_state();
    state.one_time = Some(one_time_row());
    let totals = HashMap::from([(ONE_TIME_IDX, 2)]);
    let done = HashMap::from([(ONE_TIME_IDX, 1)]);
    let failed = HashMap::from([(ONE_TIME_IDX, 1)]);

    assert!(finish_if_one_time_with(
        &index, &mut state, &totals, &done, &failed, false
    ));
    assert!(index.one_time_queue().is_some());
    let row = state.one_time.expect("failed row stays visible");
    assert_eq!(row.status, FolderStatus::Error);
    assert_eq!(row.uploaded_files, 1);
    assert_eq!(row.total_files, 2);
}

#[test]
fn cancelled_one_time_run_keeps_queue_and_row_untouched() {
    let index = DedupIndex::in_memory();
    index.set_one_time_queue(
        Path::new("/synthetic/photos"),
        &[PathBuf::from("/synthetic/photos/a.jpg")],
    );
    let mut state = signed_out_state();
    state.one_time = Some(one_time_row());
    state.one_time_resume = true;
    let totals = HashMap::from([(ONE_TIME_IDX, 1)]);
    let done = HashMap::from([(ONE_TIME_IDX, 1)]);
    let failed = HashMap::new();

    assert!(finish_if_one_time_with(
        &index, &mut state, &totals, &done, &failed, true
    ));
    assert!(index.one_time_queue().is_some());
    assert!(state.one_time.is_some());
    assert!(state.one_time_resume);
}
