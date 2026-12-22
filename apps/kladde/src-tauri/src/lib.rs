#[cfg(feature = "native-acceptance")]
#[path = "../../../../tests/native/harness.rs"]
mod acceptance;

#[cfg(all(feature = "native-acceptance", feature = "distribution"))]
compile_error!("Acceptance builds cannot be distributed");
mod ai;
mod attachments;
mod capture;
mod drive;
mod local_ai;
mod notebook;
mod platform;
mod sync;
use notebook::vault::Vault;
use tauri::{AppHandle, Manager, RunEvent};

pub fn start() {
    #[cfg(feature = "browser-extension")]
    if let Some(caller) = capture::browser_extension_host::requested() {
        std::process::exit(capture::browser_extension_host::serve(&caller));
    }

    run()
}

const DEV_SERVER_PORT: u16 = 1420;

fn is_app_address(url: &tauri::Url) -> bool {
    let bundled = url.scheme() == "tauri" && url.host_str() == Some("localhost");
    let dev_server = cfg!(debug_assertions)
        && url.scheme() == "http"
        && url.host_str() == Some("127.0.0.1")
        && url.port() == Some(DEV_SERVER_PORT);

    bundled || dev_server
}

fn local_navigation_only() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri::plugin::Builder::<_, ()>::new("local-navigation")
        .on_navigation(|_, url| is_app_address(url))
        .build()
}

fn with_plugins(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    let builder = builder.plugin(local_navigation_only());

    #[cfg(feature = "native-acceptance")]
    let builder = builder.plugin(acceptance::plugin());

    builder
}

#[cfg(target_os = "macos")]
fn with_app_menu(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    builder
        .menu(platform::app_menu::build)
        .on_menu_event(platform::app_menu::chosen)
}

#[cfg(not(target_os = "macos"))]
fn with_app_menu(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    builder
}

fn with_shared_state(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    builder
        .manage(sync::SyncState::default())
        .manage(sync::live_watch::Watching::default())
        .manage(attachments::uploads::Uploads::default())
        .manage(capture::audio_notes::Recorder::default())
        .manage(notebook::backup::Restores::default())
        .manage(notebook::snapshots::Snapshots::default())
        .manage(ai::Runs::default())
        .manage(local_ai::LocalRuns::default())
        .manage(local_ai::Downloads::default())
        .manage(Vault::default())
}

fn discard_plain_copies(app: &AppHandle) {
    drive::quick_look::sweep(app);
    drive::import::sweep();
    capture::audio_notes::sweep(app);
}

fn start_background_work(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "macos")]
    capture::quick_capture_shortcut::register(app.handle().clone());

    #[cfg(target_os = "macos")]
    platform::navigation_gestures::register(app.handle().clone());

    #[cfg(all(target_os = "macos", feature = "browser-extension"))]
    capture::browser_extension_setup::refresh();
    platform::app_shortcuts::start(app.handle().clone());
    attachments::transfers::attach(app.handle());
    discard_plain_copies(app.handle());
    let handle = app.handle().clone();

    tauri::async_runtime::spawn(async move {
        attachments::uploads::load_pause(&handle);
        attachments::background_uploads::start(&handle);
    });
    tauri::async_runtime::spawn(attachments::part_migration::move_to_disk(
        app.handle().clone(),
    ));
    tauri::async_runtime::spawn(attachments::search_index::index_files(app.handle().clone()));
    tauri::async_runtime::spawn(attachments::downloads::run(app.handle().clone()));
    tauri::async_runtime::spawn(drive::versions::run(app.handle().clone()));
    tauri::async_runtime::spawn(local_ai::semantic::index(app.handle().clone()));
    platform::app_lifecycle::start(app.handle().clone());
    capture::audio_notes::start(app.handle().clone());

    #[cfg(target_os = "ios")]
    attachments::downloads_folder::discard_shared(app.handle());
    sync::icloud::sweep();
    sync::icloud::listen(app.handle());
    sync::live_watch::start(app.handle().clone());
    sync::drive_sync::start(app.handle().clone());

    if sync::icloud::offered() {
        sync::icloud_watch::start(app.handle().clone());
    }

    platform::menu_bar::start(app.handle().clone());
    drive::finder::start(app.handle().clone());
    notebook::snapshots::start(app.handle().clone());

    Ok(())
}

fn commands() -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        platform::platform,
        platform::print_page,
        capture::share_extension_inbox::shared_items,
        capture::share_extension_inbox::shared_item,
        capture::share_extension_inbox::finish_shared_item,
        drive::shared_files::shared_drive_items,
        drive::shared_files::drive_import_shared,
        drive::shared_files::finish_shared_drive_item,
        drive::shared_files::contents::shared_text,
        drive::shared_files::contents::shared_clip,
        drive::shared_files::contents::share_import_attachment,
        platform::haptic::haptic,
        platform::ios_navigation_bars::chrome,
        platform::ios_navigation_bars::remember_screen,
        platform::app_shortcuts::app_shortcut_requests,
        platform::app_shortcuts::app_shortcut_reply,
        platform::menu_bar::menu_bar_labels,
        notebook::pages::spaces,
        notebook::pages::opened_space,
        notebook::pages::remember_space,
        notebook::pages::load,
        notebook::pages::load_manifest,
        notebook::pages::load_state,
        notebook::pages::save,
        notebook::pages::search,
        attachments::search_index::search_content,
        attachments::search_index::drive_indexing,
        local_ai::semantic::search::semantic_search,
        local_ai::semantic::controls::semantic_status,
        local_ai::semantic::controls::semantic_set,
        local_ai::semantic::controls::semantic_pause,
        local_ai::semantic::controls::semantic_rebuild,
        attachments::attachment_text::list_attachments,
        attachments::attachment_text::read_attachment,
        attachments::previews::preview_attachment,
        attachments::previews::page_picture,
        attachments::previews::page_region,
        attachments::previews::page_text,
        attachments::previews::find_in_attachment,
        attachments::previews::find_all_in_attachment,
        attachments::previews::attachment_thumbnail,
        attachments::pdf_editing::pdf_pages,
        attachments::pdf_editing::edit_pdf,
        platform::web_links::open_web_source,
        notebook::database_rows::rows,
        notebook::database_rows::rows_changed,
        notebook::pages::backlinks,
        notebook::versions::versions,
        notebook::versions::version,
        notebook::versions::keep_version,
        notebook::versions::label_version,
        notebook::versions::delete_version,
        sync::shared_versions::share_versions,
        sync::shared_versions::shared_version,
        sync::shared_versions::drop_shared_version,
        notebook::pages::forget,
        notebook::pages::forget_notes,
        notebook::pages::erased_notes,
        ai::ai_policy,
        ai::ai_settings,
        ai::ai_key,
        ai::ai_server,
        ai::ai_server_address,
        ai::ai_models,
        ai::ai_start,
        ai::ai_stop,
        ai::ai_turn,
        local_ai::local_ai_status,
        local_ai::local_ai_start,
        local_ai::local_ai_run,
        local_ai::local_ai_tool_result,
        local_ai::local_ai_stop,
        local_ai::models::local_models,
        local_ai::models::local_model_download,
        local_ai::models::local_model_cancel,
        local_ai::models::local_model_delete,
        sync::account_setup::connect_account,
        sync::account_setup::phrase,
        sync::icloud_account::icloud_status,
        sync::icloud_account::icloud_connect,
        sync::document_sync::sync_now,
        sync::document_sync::sync_others,
        sync::workspaces::remote_spaces,
        sync::space_choices::sync_choices,
        sync::space_choices::exclude_space,
        sync::space_choices::remove_space,
        sync::space_choices::delete_space,
        sync::devices::account_info,
        sync::devices::device_action,
        sync::sign_out::sign_out,
        sync::sign_out::sign_out_check,
        sync::document_sync::discard_rescued,
        sync::document_sync::repair_sync,
        sync::live_watch::sync_watch,
        sync::drive_sync::drive_sync_status,
        notebook::backup::export_backup,
        attachments::encrypted_files::add_file,
        attachments::file_reading::read_file,
        attachments::transfers::transfers,
        attachments::uploads::pause_transfers,
        attachments::uploads::resume_transfers,
        attachments::uploads::retry_transfers,
        attachments::downloads::transfer_jobs,
        attachments::downloads::pause_file_transfer,
        attachments::downloads::resume_file_transfer,
        attachments::downloads::retry_file_transfer,
        attachments::downloads::cancel_file_transfer,
        attachments::downloads::cancel_downloads,
        drive::drive_status,
        drive::drive_add_part,
        drive::adopt_drives,
        drive::drive_thumbnail,
        drive::drive_copy_part,
        drive::storage::drive_storage,
        drive::import::drive_pick_files,
        drive::import::drive_import,
        drive::import::drive_discard_picked,
        drive::import::drive_pick_photos,
        drive::import::drive_scan_document,
        drive::import::drive_can_scan,
        attachments::keeping::drive_keep_transferring,
        drive::offline::drive_pins,
        drive::offline::drive_pin,
        drive::offline::drive_evict,
        drive::offline::drive_offline_settings,
        drive::offline::drive_set_offline,
        drive::offline::drive_clear_cache,
        drive::offline::drive_offline_usage,
        drive::folder_export::drive_export_folder,
        drive::file_states::drive_file_states,
        drive::finder::drive_finder_status,
        drive::finder::drive_finder_set,
        drive::finder::drive_finder_reveal,
        drive::finder::drive_finder_open_settings,
        drive::finder::drive_finder_set_eviction,
        drive::finder::requests::drive_finder_requests,
        drive::finder::requests::drive_finder_reply,
        drive::reuse::drive_reuse_part,
        drive::versions::drive_prune_file,
        drive::versions::drive_delete_versions,
        drive::versions::drive_fetch_revision,
        drive::versions::drive_heads,
        drive::links::drive_linked_in,
        drive::quick_look::drive_quick_look,
        drive::quick_look::drive_quick_look_thumbnail,
        drive::search::drive_search,
        drive::switch::drive_switch,
        attachments::downloads_folder::save_download,
        attachments::downloads_folder::export_file,
        capture::audio_notes::audio_start,
        capture::audio_notes::audio_pause,
        capture::audio_notes::audio_resume,
        capture::audio_notes::audio_stop,
        capture::audio_notes::audio_discard,
        capture::audio_notes::audio_save,
        capture::audio_notes::audio_transcribe,
        capture::audio_notes::audio_languages,
        capture::web_clips::clip_page,
        capture::web_clips::clip_image,
        capture::web_clips::clip_inbox,
        capture::web_clips::clip_inbox_item,
        capture::web_clips::clip_inbox_preview,
        capture::web_clips::finish_clip_inbox_item,
        capture::browser_extension_setup::clipper_status,
        capture::browser_extension_setup::clipper_setup,
        capture::browser_extension_setup::clipper_remove,
        capture::browser_extension_setup::clipper_reveal,
        notebook::backup::import_backup,
        notebook::backup::import_backup_start,
        notebook::backup::import_backup_part,
        notebook::backup::import_backup_abort,
        notebook::snapshots::snapshots,
        notebook::snapshots::take_snapshot,
        notebook::snapshots::restore_snapshot,
        notebook::snapshots::resume_storage
    ]
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    attachments::text_and_previews::restrict_image_types();
    with_app_menu(with_shared_state(with_plugins(tauri::Builder::default())))
        .register_asynchronous_uri_scheme_protocol(
            attachments::media_stream::SCHEME,
            attachments::media_stream::serve,
        )
        .setup(start_background_work)
        .on_window_event(close_main_window)
        .invoke_handler(commands())
        .build(tauri::generate_context!())
        .expect("Kladde could not start")
        .run(follow_app_events);
}

fn close_main_window(window: &tauri::Window, event: &tauri::WindowEvent) {
    let tauri::WindowEvent::CloseRequested { api, .. } = event else {
        return;
    };

    if window.label() != platform::MAIN_WINDOW {
        return;
    }

    api.prevent_close();

    if !drive::finder::keeps_running() {
        return platform::app_lifecycle::quit(window.app_handle());
    }

    let _ = window.hide();

    platform::menu_bar::window_hidden(window.app_handle());
}

fn follow_app_events(app: &AppHandle, event: RunEvent) {
    match event {
        RunEvent::Exit => {
            drive::finder::closing();
            discard_plain_copies(app);
            let _ = app.state::<Vault>().closed();
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen {
            has_visible_windows: false,
            ..
        } => {
            platform::show_main_window(app);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    fn between<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
        let from = text.find(start).expect(start) + start.len();
        let to = from + text[from..].find(end).expect(end);
        &text[from..to]
    }

    fn handlers() -> BTreeSet<String> {
        between(include_str!("lib.rs"), "generate_handler![", "]")
            .split(',')
            .filter_map(|path| path.trim().rsplit("::").next())
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .collect()
    }

    fn manifest_commands() -> BTreeSet<String> {
        between(include_str!("../build.rs"), "let commands = &[", "];")
            .split(',')
            .map(|name| name.trim().trim_matches('"').to_string())
            .filter(|name| !name.is_empty())
            .collect()
    }

    fn allowed_commands() -> BTreeSet<String> {
        let capability: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/main.json")).unwrap();
        capability["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|permission| permission.as_str()?.strip_prefix("allow-"))
            .map(|name| name.replace('-', "_"))
            .collect()
    }

    #[test]
    fn every_command_is_registered_and_allowed() {
        let handlers = handlers();

        assert_eq!(manifest_commands(), handlers);
        assert_eq!(allowed_commands(), handlers);
    }
}
