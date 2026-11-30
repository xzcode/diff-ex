use diff_ex_core::{
    archives, assets, batch, binary_edit, database, directories, documents, files, git_compare,
    large_text, launch, remote, structured, sync, text, workbooks,
};
use std::{
    collections::HashMap,
    fs,
    io::Write,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tauri::{Emitter, Manager, State};

#[derive(Default)]
struct AppState {
    jobs: Mutex<HashMap<String, Arc<AtomicBool>>>,
    plans: Mutex<HashMap<String, sync::PreparedSyncPlan>>,
    workspace_lock: Mutex<()>,
    open_requests: Mutex<Vec<Vec<String>>>,
    disk_results: Mutex<HashMap<String, Arc<database::disk::DiskResult>>>,
    line_results: Mutex<HashMap<String, Arc<large_text::ResultIndex>>>,
    shutting_down: AtomicBool,
    sqlite_plans: Mutex<HashMap<String, database::sync_copy::Plan>>,
    remote_plans: Mutex<HashMap<String, remote::copy::Plan>>,
}
impl AppState {
    fn start(&self, id: &str) -> Result<Arc<AtomicBool>, String> {
        let mut jobs = self.jobs.lock().map_err(|e| e.to_string())?;
        if self.shutting_down.load(Ordering::Acquire) {
            return Err("Application is closing.".into());
        }
        if jobs.contains_key(id) {
            return Err("A job with this identifier is already running".into());
        }
        let flag = Arc::new(AtomicBool::new(false));
        jobs.insert(id.into(), flag.clone());
        Ok(flag)
    }
    fn close_indexes(&self) {
        self.shutting_down.store(true, Ordering::Release);
        if let Ok(jobs) = self.jobs.lock() {
            for flag in jobs.values() {
                flag.store(true, Ordering::Relaxed);
            }
        }
        if let Ok(mut plans) = self.sqlite_plans.lock() {
            plans.clear();
        }
        if let Ok(mut plans) = self.remote_plans.lock() {
            plans.clear();
        }
        if let Ok(mut results) = self.disk_results.lock() {
            results.clear();
        }
        if let Ok(mut results) = self.line_results.lock() {
            results.clear();
        }
    }
    fn finish(&self, id: &str) {
        if let Ok(mut jobs) = self.jobs.lock() {
            jobs.remove(id);
        }
    }
}

// The disk index remains owned by the native process. Only bounded result pages
// travel over IPC. A caller's result identifier is never interpreted as a path.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct DiskDatabaseResponse {
    result_id: String,
    summary: database::disk::DiskSummary,
}
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct LargeTextResponse {
    result_id: String,
    summary: large_text::Summary,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SqliteCopyPreview {
    plan_id: String,
    preview: database::sync_copy::Preview,
}
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct RemoteCopyPreview {
    plan_id: String,
    preview: remote::copy::Preview,
}
#[tauri::command]
async fn preview_sqlite_copy(
    state: State<'_, AppState>,
    result_id: String,
    direction: String,
    job_id: String,
) -> Result<SqliteCopyPreview, String> {
    let comparison = state
        .disk_results
        .lock()
        .map_err(|e| e.to_string())?
        .get(&result_id)
        .cloned()
        .ok_or("Database comparison expired. Compare again.")?;
    let flag = state.start(&job_id)?;
    let f = flag.clone();
    let built = tauri::async_runtime::spawn_blocking(move || {
        database::sync_copy::prepare(comparison, &direction, &f)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    let response = (|| {
        let plan = built?;
        let mut plans = state.sqlite_plans.lock().map_err(|e| e.to_string())?;
        if flag.load(Ordering::Relaxed) || state.shutting_down.load(Ordering::Acquire) {
            return Err("Cancelled.".into());
        }
        let preview = plan.preview.clone();
        plans.insert(job_id.clone(), plan);
        Ok(SqliteCopyPreview {
            plan_id: job_id.clone(),
            preview,
        })
    })();
    state.finish(&job_id);
    response
}
#[tauri::command]
fn discard_sqlite_copy(state: State<'_, AppState>, plan_id: String) -> Result<(), String> {
    state
        .sqlite_plans
        .lock()
        .map_err(|e| e.to_string())?
        .remove(&plan_id);
    Ok(())
}
#[tauri::command]
async fn execute_sqlite_copy(
    state: State<'_, AppState>,
    plan_id: String,
    destination: String,
    job_id: String,
) -> Result<database::sync_copy::Preview, String> {
    let plan = state
        .sqlite_plans
        .lock()
        .map_err(|e| e.to_string())?
        .remove(&plan_id)
        .ok_or("Synchronization preview expired. Create a new preview.")?;
    let flag = state.start(&job_id)?;
    let response = tauri::async_runtime::spawn_blocking(move || {
        database::sync_copy::execute(plan, &destination, &flag)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    state.finish(&job_id);
    response
}
#[tauri::command]
async fn preview_remote_copy(
    state: State<'_, AppState>,
    source: remote::RemoteRequest,
    target: remote::RemoteRequest,
    relative: String,
    fingerprint: String,
    job_id: String,
) -> Result<RemoteCopyPreview, String> {
    let flag = state.start(&job_id)?;
    let f = flag.clone();
    let built = tauri::async_runtime::spawn_blocking(move || {
        remote::copy::prepare(source, target, &relative, &fingerprint, &f)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    let response = (|| {
        let plan = built?;
        let mut plans = state.remote_plans.lock().map_err(|e| e.to_string())?;
        if flag.load(Ordering::Relaxed) || state.shutting_down.load(Ordering::Acquire) {
            return Err("Cancelled.".into());
        }
        let preview = plan.preview.clone();
        plans.insert(job_id.clone(), plan);
        Ok(RemoteCopyPreview {
            plan_id: job_id.clone(),
            preview,
        })
    })();
    state.finish(&job_id);
    response
}
#[tauri::command]
fn discard_remote_copy(state: State<'_, AppState>, plan_id: String) -> Result<(), String> {
    state
        .remote_plans
        .lock()
        .map_err(|e| e.to_string())?
        .remove(&plan_id);
    Ok(())
}
#[tauri::command]
async fn execute_remote_copy(
    state: State<'_, AppState>,
    plan_id: String,
    source_secret: Option<String>,
    target_secret: Option<String>,
    job_id: String,
) -> Result<remote::copy::Preview, String> {
    let plan = state
        .remote_plans
        .lock()
        .map_err(|e| e.to_string())?
        .remove(&plan_id)
        .ok_or("Copy preview expired. Create a new preview.")?;
    let flag = state.start(&job_id)?;
    let response = tauri::async_runtime::spawn_blocking(move || {
        remote::copy::execute(plan, source_secret, target_secret, &flag)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    state.finish(&job_id);
    response
}

fn build_version() -> &'static str {
    option_env!("DIFF_EX_RELEASE_TAG").unwrap_or(env!("CARGO_PKG_VERSION"))
}
#[tauri::command]
fn current_build_version() -> String {
    build_version().into()
}
#[tauri::command]
async fn check_release(
    include_preview: bool,
) -> Result<diff_ex_core::releases::UpdateInfo, String> {
    // Explicit user action only: fixed HTTPS endpoint, no credentials,
    // workspace contents, identifiers or telemetry; never install binaries.
    let client = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(20))
        .user_agent("Diff-EX-release-check")
        .build()
        .map_err(|e| e.to_string())?;
    let response = client
        .get("https://api.github.com/repos/xzcode/diff-ex/releases?per_page=30")
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;
    // Bound only this untrusted metadata response, not comparison files.
    let mut response = response;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        if bytes.len().saturating_add(chunk.len()) > 8 * 1024 * 1024 {
            return Err("Release metadata response too large.".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    let body = std::str::from_utf8(&bytes).map_err(|e| e.to_string())?;
    diff_ex_core::releases::select(body, build_version(), include_preview)
}
#[tauri::command]
fn open_release_page() -> Result<(), String> {
    const URL: &str = "https://github.com/xzcode/diff-ex/releases";
    #[cfg(target_os = "windows")]
    let result = std::process::Command::new("explorer.exe").arg(URL).spawn();
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("/usr/bin/open").arg(URL).spawn();
    #[cfg(target_os = "linux")]
    let result = std::process::Command::new("xdg-open").arg(URL).spawn();
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    return Err("Open the GitHub release page manually.".into());
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    result.map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command]
async fn compare_database_disk(
    state: State<'_, AppState>,
    left: database::DbRequest,
    right: database::DbRequest,
    options: database::DbOptions,
    job_id: String,
) -> Result<DiskDatabaseResponse, String> {
    let flag = state.start(&job_id)?;
    let worker_flag = flag.clone();
    let built = tauri::async_runtime::spawn_blocking(move || {
        database::disk::compare_disk(left, right, options, &worker_flag)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    let result = (|| {
        let built = built?;
        if flag.load(Ordering::Relaxed) {
            return Err("Comparison cancelled.".into());
        }
        let summary = built.summary.clone();
        let result_id = job_id.clone();
        let mut results = state.disk_results.lock().map_err(|e| e.to_string())?;
        if state.shutting_down.load(Ordering::Acquire) || flag.load(Ordering::Relaxed) {
            return Err("Comparison cancelled.".into());
        }
        results.insert(result_id.clone(), Arc::new(built));
        Ok(DiskDatabaseResponse { result_id, summary })
    })();
    state.finish(&job_id);
    result
}
#[tauri::command]
async fn database_disk_page(
    state: State<'_, AppState>,
    result_id: String,
    offset: u64,
    limit: u32,
    status: String,
    query: String,
) -> Result<database::disk::DiskPage, String> {
    let result = state
        .disk_results
        .lock()
        .map_err(|e| e.to_string())?
        .get(&result_id)
        .cloned()
        .ok_or("Database comparison expired. Compare again.")?;
    tauri::async_runtime::spawn_blocking(move || result.page(offset, limit, &status, &query))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn database_disk_detail(
    state: State<'_, AppState>,
    result_id: String,
    seq: u64,
) -> Result<database::DbRowDifference, String> {
    let result = state
        .disk_results
        .lock()
        .map_err(|e| e.to_string())?
        .get(&result_id)
        .cloned()
        .ok_or("Database comparison expired. Compare again.")?;
    tauri::async_runtime::spawn_blocking(move || result.detail(seq))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
fn discard_database_result(state: State<'_, AppState>, result_id: String) -> Result<(), String> {
    state
        .disk_results
        .lock()
        .map_err(|e| e.to_string())?
        .remove(&result_id);
    Ok(())
}
#[tauri::command]
async fn export_database_disk(
    state: State<'_, AppState>,
    result_id: String,
    path: String,
    format: String,
    job_id: String,
) -> Result<(), String> {
    let result = state
        .disk_results
        .lock()
        .map_err(|e| e.to_string())?
        .get(&result_id)
        .cloned()
        .ok_or("Database comparison expired. Compare again.")?;
    let flag = state.start(&job_id)?;
    let result = tauri::async_runtime::spawn_blocking(move || result.export(&path, &format, &flag))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r);
    state.finish(&job_id);
    result
}
#[tauri::command]
async fn compare_large_text(
    state: State<'_, AppState>,
    left: assets::AssetRef,
    right: assets::AssetRef,
    job_id: String,
) -> Result<LargeTextResponse, String> {
    let flag = state.start(&job_id)?;
    let worker_flag = flag.clone();
    let built = tauri::async_runtime::spawn_blocking(move || {
        large_text::compare(&left, &right, &worker_flag)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    let result = (|| {
        let built = built?;
        if flag.load(Ordering::Relaxed) {
            return Err("Comparison cancelled.".into());
        }
        let summary = built.summary.clone();
        let result_id = job_id.clone();
        let mut results = state.line_results.lock().map_err(|e| e.to_string())?;
        if state.shutting_down.load(Ordering::Acquire) || flag.load(Ordering::Relaxed) {
            return Err("Comparison cancelled.".into());
        }
        results.insert(result_id.clone(), Arc::new(built));
        Ok(LargeTextResponse { result_id, summary })
    })();
    state.finish(&job_id);
    result
}
#[tauri::command]
async fn large_text_page(
    state: State<'_, AppState>,
    result_id: String,
    offset: u64,
    limit: u32,
    filter: String,
) -> Result<large_text::Page, String> {
    let result = state
        .line_results
        .lock()
        .map_err(|e| e.to_string())?
        .get(&result_id)
        .cloned()
        .ok_or("Large text comparison expired. Compare again.")?;
    tauri::async_runtime::spawn_blocking(move || result.page(offset, limit, &filter))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn large_text_line(
    state: State<'_, AppState>,
    result_id: String,
    number: u64,
) -> Result<large_text::LinePair, String> {
    let result = state
        .line_results
        .lock()
        .map_err(|e| e.to_string())?
        .get(&result_id)
        .cloned()
        .ok_or("Large text comparison expired. Compare again.")?;
    tauri::async_runtime::spawn_blocking(move || result.line(number))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
fn discard_large_text_result(state: State<'_, AppState>, result_id: String) -> Result<(), String> {
    state
        .line_results
        .lock()
        .map_err(|e| e.to_string())?
        .remove(&result_id);
    Ok(())
}
#[tauri::command]
async fn export_large_text(
    state: State<'_, AppState>,
    result_id: String,
    path: String,
    job_id: String,
) -> Result<(), String> {
    let result = state
        .line_results
        .lock()
        .map_err(|e| e.to_string())?
        .get(&result_id)
        .cloned()
        .ok_or("Large text comparison expired. Compare again.")?;
    let flag = state.start(&job_id)?;
    let result = tauri::async_runtime::spawn_blocking(move || result.export(&path, &flag))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r);
    state.finish(&job_id);
    result
}

#[tauri::command]
async fn fingerprint_binary_asset(
    state: State<'_, AppState>,
    asset: assets::AssetRef,
    job_id: String,
) -> Result<String, String> {
    let flag = state.start(&job_id)?;
    let result =
        tauri::async_runtime::spawn_blocking(move || binary_edit::fingerprint(&asset, &flag))
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r);
    state.finish(&job_id);
    result
}
#[tauri::command]
async fn export_binary_copy(
    state: State<'_, AppState>,
    asset: assets::AssetRef,
    fingerprint: String,
    patches: Vec<binary_edit::BytePatch>,
    destination: String,
    job_id: String,
) -> Result<binary_edit::ExportedBinary, String> {
    let flag = state.start(&job_id)?;
    let result = tauri::async_runtime::spawn_blocking(move || {
        binary_edit::export(&asset, &fingerprint, &patches, &destination, &flag)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    state.finish(&job_id);
    result
}
#[tauri::command]
async fn run_batch_task(
    state: State<'_, AppState>,
    task: batch::BatchTask,
    job_id: String,
) -> Result<batch::TaskResult, String> {
    let flag = state.start(&job_id)?;
    let result = tauri::async_runtime::spawn_blocking(move || batch::run_task(&task, &flag))
        .await
        .map_err(|e| e.to_string());
    state.finish(&job_id);
    result
}
#[tauri::command]
async fn database_catalog(request: database::DbRequest) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || database::catalog(&request))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn compare_database(
    state: State<'_, AppState>,
    left: database::DbRequest,
    right: database::DbRequest,
    options: database::DbOptions,
    job_id: String,
) -> Result<database::DbResult, String> {
    let flag = state.start(&job_id)?;
    let result = tauri::async_runtime::spawn_blocking(move || {
        database::compare(left, right, options, &flag)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    state.finish(&job_id);
    result
}
#[tauri::command]
async fn git_refs(repository: String) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || git_compare::refs(&repository))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn compare_git(
    state: State<'_, AppState>,
    left: git_compare::GitSelection,
    right: git_compare::GitSelection,
    job_id: String,
) -> Result<git_compare::GitResult, String> {
    let flag = state.start(&job_id)?;
    let result =
        tauri::async_runtime::spawn_blocking(move || git_compare::compare(left, right, &flag))
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r);
    state.finish(&job_id);
    result
}
#[tauri::command]
async fn read_git(
    selection: git_compare::GitSelection,
    path: String,
    fingerprint: String,
    encoding: Option<String>,
) -> Result<files::TextDocument, String> {
    tauri::async_runtime::spawn_blocking(move || {
        git_compare::read(selection, &path, &fingerprint, encoding.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn probe_ssh(profile: remote::SshProfile) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || remote::probe(&profile))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn compare_remote(
    state: State<'_, AppState>,
    left: remote::RemoteRequest,
    right: remote::RemoteRequest,
    job_id: String,
) -> Result<remote::RemoteResult, String> {
    let flag = state.start(&job_id)?;
    let result = tauri::async_runtime::spawn_blocking(move || remote::compare(left, right, &flag))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r);
    state.finish(&job_id);
    result
}
#[tauri::command]
async fn read_remote(
    request: remote::RemoteRequest,
    path: String,
    fingerprint: String,
    encoding: Option<String>,
) -> Result<files::TextDocument, String> {
    tauri::async_runtime::spawn_blocking(move || {
        remote::read(request, &path, &fingerprint, encoding.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn read_document(
    state: State<'_, AppState>,
    asset: assets::AssetRef,
    job_id: String,
) -> Result<documents::DocumentData, String> {
    let flag = state.start(&job_id)?;
    let result = tauri::async_runtime::spawn_blocking(move || documents::load(&asset, &flag))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r);
    state.finish(&job_id);
    result
}
#[tauri::command]
async fn render_pdf_page(
    state: State<'_, AppState>,
    asset: assets::AssetRef,
    page: u32,
    dpi: u32,
    job_id: String,
) -> Result<tauri::ipc::Response, String> {
    let flag = state.start(&job_id)?;
    let result = tauri::async_runtime::spawn_blocking(move || {
        documents::render_pdf(&asset, page, dpi, &flag)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    state.finish(&job_id);
    Ok(tauri::ipc::Response::new(result?))
}
#[tauri::command]
async fn compare_archive_assets(
    state: State<'_, AppState>,
    left: assets::AssetRef,
    right: assets::AssetRef,
    job_id: String,
) -> Result<archives::ArchiveResult, String> {
    let cancel = state.start(&job_id)?;
    let result = tauri::async_runtime::spawn_blocking(move || {
        archives::compare_archives(&left, &right, &cancel)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    state.finish(&job_id);
    result
}
#[tauri::command]
async fn inspect_asset(path: String) -> Result<assets::AssetRef, String> {
    tauri::async_runtime::spawn_blocking(move || assets::inspect_asset(&path))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn read_asset_chunk(
    asset: assets::AssetRef,
    offset: u64,
    length: usize,
) -> Result<tauri::ipc::Response, String> {
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        assets::read_asset_chunk(&asset, offset, length)
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(tauri::ipc::Response::new(bytes))
}
#[tauri::command]
async fn compare_binary_assets(
    state: State<'_, AppState>,
    left: assets::AssetRef,
    right: assets::AssetRef,
    job_id: String,
) -> Result<assets::BinaryStats, String> {
    let cancel = state.start(&job_id)?;
    let result = tauri::async_runtime::spawn_blocking(move || {
        assets::compare_binary(&left, &right, &cancel)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    state.finish(&job_id);
    result
}
#[tauri::command]
async fn workbook_sheets(asset: assets::AssetRef) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || workbooks::sheet_names(&asset))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn workbook_sheet(
    asset: assets::AssetRef,
    sheet: String,
) -> Result<workbooks::TableSheet, String> {
    tauri::async_runtime::spawn_blocking(move || workbooks::read_sheet(&asset, &sheet))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn read_text_file(
    path: String,
    encoding: Option<String>,
) -> Result<files::TextDocument, String> {
    tauri::async_runtime::spawn_blocking(move || files::read_text(&path, encoding.as_deref()))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn inspect_save_target(path: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || files::inspect_save_target(&path))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn save_merge_result(
    request: files::SaveTextRequest,
    sources: Vec<String>,
) -> Result<files::TextDocument, String> {
    tauri::async_runtime::spawn_blocking(move || files::save_merge_result(request, &sources))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn save_text_file(request: files::SaveTextRequest) -> Result<files::TextDocument, String> {
    tauri::async_runtime::spawn_blocking(move || files::save_text(request))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn compare_texts(
    left: String,
    right: String,
    options: text::TextOptions,
) -> Result<text::TextDiffResult, String> {
    tauri::async_runtime::spawn_blocking(move || text::compare_text(&left, &right, &options))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn compare_structures(
    left: String,
    right: String,
    options: structured::StructuredOptions,
) -> Result<structured::StructuredResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        structured::compare_structured(&left, &right, &options)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn compare_folders(
    state: State<'_, AppState>,
    left_root: String,
    right_root: String,
    options: directories::DirectoryOptions,
    job_id: String,
) -> Result<directories::DirectoryResult, String> {
    let cancel = state.start(&job_id)?;
    let result = tauri::async_runtime::spawn_blocking(move || {
        directories::compare_directories(&left_root, &right_root, &options, &cancel)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    state.finish(&job_id);
    result
}
#[tauri::command]
async fn preview_sync(
    state: State<'_, AppState>,
    left_root: String,
    right_root: String,
    options: directories::DirectoryOptions,
    mode: sync::SyncMode,
    job_id: String,
) -> Result<sync::SyncPlan, String> {
    let cancel = state.start(&job_id)?;
    let result = tauri::async_runtime::spawn_blocking(move || {
        sync::plan_sync(&left_root, &right_root, &options, mode, &cancel)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    state.finish(&job_id);
    let prepared = result?;
    let preview = prepared.preview.clone();
    state
        .plans
        .lock()
        .map_err(|e| e.to_string())?
        .insert(preview.id.clone(), prepared);
    Ok(preview)
}
#[tauri::command]
async fn execute_sync(
    state: State<'_, AppState>,
    plan_id: String,
    job_id: String,
) -> Result<sync::SyncResult, String> {
    let cancel = state.start(&job_id)?;
    let prepared = state
        .plans
        .lock()
        .map_err(|e| e.to_string())?
        .remove(&plan_id);
    let Some(prepared) = prepared else {
        state.finish(&job_id);
        return Err("This preview has expired. Preview synchronization again.".into());
    };
    let result =
        tauri::async_runtime::spawn_blocking(move || sync::execute_sync(prepared, &cancel))
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r);
    state.finish(&job_id);
    result
}
#[tauri::command]
fn discard_sync(state: State<'_, AppState>, plan_id: String) -> Result<(), String> {
    state
        .plans
        .lock()
        .map_err(|e| e.to_string())?
        .remove(&plan_id);
    Ok(())
}
#[tauri::command]
fn cancel_job(state: State<'_, AppState>, job_id: String) -> Result<bool, String> {
    let jobs = state.jobs.lock().map_err(|e| e.to_string())?;
    if let Some(flag) = jobs.get(&job_id) {
        flag.store(true, Ordering::Relaxed);
        Ok(true)
    } else {
        Ok(false)
    }
}
#[tauri::command]
async fn load_workspace(
    app: tauri::AppHandle,
    previous: Option<bool>,
) -> Result<Option<String>, String> {
    let file = if previous.unwrap_or(false) {
        "workspace.previous.json"
    } else {
        "workspace.json"
    };
    let path = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join(file);
    tauri::async_runtime::spawn_blocking(move || match fs::read_to_string(&path) {
        Ok(value) => {
            serde_json::from_str::<serde_json::Value>(&value)
                .map_err(|e| format!("Cannot read workspace: {e}"))?;
            Ok(Some(value))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Cannot read workspace: {e}")),
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn archive_workspace(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let _guard = state.workspace_lock.lock().map_err(|e| e.to_string())?;
        let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        for name in ["workspace.json", "workspace.previous.json"] {
            let source = dir.join(name);
            if source.exists() {
                let target = dir.join(format!("recovery-{timestamp}-{name}"));
                fs::copy(source, target)
                    .map_err(|e| format!("Could not archive workspace: {e}"))?;
            }
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn save_workspace(app: tauri::AppHandle, data: String) -> Result<(), String> {
    serde_json::from_str::<serde_json::Value>(&data).map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let _guard = state.workspace_lock.lock().map_err(|e| e.to_string())?;
        let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join("workspace.json");
        let mut temp = tempfile::NamedTempFile::new_in(&dir).map_err(|e| e.to_string())?;
        temp.write_all(data.as_bytes()).map_err(|e| e.to_string())?;
        temp.as_file().sync_all().map_err(|e| e.to_string())?;
        if path.exists() {
            fs::copy(&path, dir.join("workspace.previous.json")).map_err(|e| e.to_string())?;
        }
        temp.persist(&path).map_err(|e| e.error.to_string())?;
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

fn queue_open(app: &tauri::AppHandle, paths: Vec<String>) {
    if paths.is_empty() {
        return;
    }
    if let Some(state) = app.try_state::<AppState>() {
        if let Ok(mut requests) = state.open_requests.lock() {
            requests.push(paths)
        }
        let _ = app.emit("diff-ex-open-paths", ());
    }
}
#[tauri::command]
async fn load_batch_manifest(path: String) -> Result<batch::BatchManifest, String> {
    tauri::async_runtime::spawn_blocking(move || batch::read_manifest(&path))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
fn take_open_requests(state: State<'_, AppState>) -> Result<Vec<Vec<String>>, String> {
    let mut requests = state.open_requests.lock().map_err(|e| e.to_string())?;
    Ok(std::mem::take(&mut *requests))
}
#[tauri::command]
async fn classify_open_path(path: String) -> Result<launch::OpenTarget, String> {
    tauri::async_runtime::spawn_blocking(move || launch::classify(&path))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let state = AppState::default();
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    {
        let cwd = std::env::current_dir().unwrap_or_default();
        let paths = launch::arguments(&std::env::args().skip(1).collect::<Vec<_>>(), &cwd);
        if !paths.is_empty() {
            if let Ok(mut requests) = state.open_requests.lock() {
                requests.push(paths)
            }
        }
    }
    let builder = tauri::Builder::default().manage(state);
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
        queue_open(
            app,
            launch::arguments(
                &args.into_iter().skip(1).collect::<Vec<_>>(),
                std::path::Path::new(&cwd),
            ),
        );
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.show();
            let _ = window.unminimize();
            let _ = window.set_focus();
        }
    }));
    builder
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            load_batch_manifest,
            take_open_requests,
            classify_open_path,
            preview_sqlite_copy,
            discard_sqlite_copy,
            execute_sqlite_copy,
            preview_remote_copy,
            discard_remote_copy,
            execute_remote_copy,
            current_build_version,
            check_release,
            open_release_page,
            compare_database_disk,
            database_disk_page,
            database_disk_detail,
            discard_database_result,
            export_database_disk,
            compare_large_text,
            large_text_page,
            large_text_line,
            discard_large_text_result,
            export_large_text,
            fingerprint_binary_asset,
            export_binary_copy,
            run_batch_task,
            database_catalog,
            compare_database,
            git_refs,
            compare_git,
            read_git,
            probe_ssh,
            compare_remote,
            read_remote,
            read_document,
            render_pdf_page,
            compare_archive_assets,
            inspect_asset,
            read_asset_chunk,
            compare_binary_assets,
            workbook_sheets,
            workbook_sheet,
            read_text_file,
            inspect_save_target,
            save_text_file,
            save_merge_result,
            compare_texts,
            compare_structures,
            compare_folders,
            preview_sync,
            execute_sync,
            discard_sync,
            cancel_job,
            load_workspace,
            archive_workspace,
            save_workspace
        ])
        .build(tauri::generate_context!())
        .expect("Unable to start Diff EX")
        .run(|app, event| {
            if matches!(&event, tauri::RunEvent::Exit) {
                if let Some(state) = app.try_state::<AppState>() {
                    state.close_indexes();
                }
            }
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls, .. } = event {
                let paths = urls
                    .into_iter()
                    .filter_map(|url| url.to_file_path().ok())
                    .filter_map(|p| p.to_str().map(str::to_owned))
                    .collect();
                queue_open(app, paths);
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (app, event);
        });
}
