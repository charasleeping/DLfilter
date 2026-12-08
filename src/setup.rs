use crate::{api, assets, catalogue_update, config::Config, reviewer, titles};
use anyhow::{Context, Result, bail, ensure};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Multipart, Request, State},
    http::{HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
use tower::ServiceExt;
const MANIFEST: &str =
    "https://github.com/charasleeping/DLfilter/releases/download/v2.0/serving-catalogue.json";
const MAX_BYTES: u64 = 16 * 1024 * 1024 * 1024;
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
#[derive(Clone, Serialize, Default)]
pub struct Job {
    state: String,
    phase: String,
    done: u64,
    total: u64,
    added: u64,
    message: String,
}
pub struct Setup {
    cfg: Config,
    token: String,
    app: RwLock<Option<Arc<api::App>>>,
    install: Mutex<Job>,
    title_job: Mutex<Job>,
    review_job: reviewer::Collector,
    catalogue_job: catalogue_update::Updater,
    catalogue_revision: AtomicU64,
    collection_control: Mutex<()>,
    cancel: AtomicBool,
    title_stop: AtomicBool,
    child: Mutex<Option<std::process::Child>>,
    preferences: Mutex<titles::Preferences>,
}
impl Setup {
    fn app(&self) -> Option<Arc<api::App>> {
        self.app.read().unwrap().clone()
    }
    fn pref_path(&self) -> PathBuf {
        self.cfg.cache.join("catalogue-settings.json")
    }
    fn update_install(&self, state: &str, phase: &str, message: &str) {
        let mut j = lock(&self.install);
        j.state = state.into();
        j.phase = phase.into();
        j.message = message.into();
    }
}
pub fn router(cfg: Config) -> (Router, Arc<Setup>) {
    let recovery = recover_install(&cfg);
    let recovered = recovery.is_ok();
    let token = format!("{:032x}", rand::random::<u128>());
    let saved_preferences = fs::read(cfg.cache.join("catalogue-settings.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let state = Arc::new(Setup {
        cfg,
        token,
        app: RwLock::new(None),
        install: Mutex::new(Job::default()),
        title_job: Mutex::new(Job::default()),
        review_job: reviewer::Collector::default(),
        catalogue_job: catalogue_update::Updater::default(),
        catalogue_revision: AtomicU64::new(0),
        collection_control: Mutex::new(()),
        cancel: AtomicBool::new(false),
        title_stop: AtomicBool::new(false),
        child: Mutex::new(None),
        preferences: Mutex::new(saved_preferences),
    });
    if let Err(e) = recovery {
        state.update_install("error", "recover", &e.to_string());
    }
    if recovered && catalogue_update::active(&state.cfg).is_ok_and(|cfg| cfg.database().exists()) {
        state.update_install("running", "prepare", "");
        let s = state.clone();
        std::thread::spawn(move || load_engine(&s));
    }
    let router = Router::new()
        .route(
            "/setup",
            get(|| async { axum::response::Redirect::temporary("/?catalogue=1") }),
        )
        .nest_service(
            "/static",
            tower_http::services::ServeDir::new(state.cfg.root.join("static")),
        )
        .route("/api/setup/status", get(status))
        .route("/api/setup/download", post(download))
        .route(
            "/api/setup/import",
            post(import).layer(DefaultBodyLimit::max(MAX_BYTES as usize)),
        )
        .route("/api/setup/cancel", post(cancel))
        .route(
            "/api/setup/catalogue-update/check",
            post(check_catalogue_update),
        )
        .route(
            "/api/setup/catalogue-update/start",
            post(start_catalogue_update),
        )
        .route(
            "/api/setup/catalogue-update/pause",
            post(pause_catalogue_update),
        )
        .route(
            "/api/setup/catalogue-update/discard",
            post(discard_catalogue_update),
        )
        .route("/api/setup/reviewer-tags/start", post(start_reviewer_tags))
        .route("/api/setup/reviewer-tags/pause", post(pause_reviewer_tags))
        .route("/api/setup/titles", post(preferences))
        .route("/api/setup/titles/pause", post(pause_titles))
        .route("/api/setup/titles/terminate", post(terminate_titles))
        .fallback(forward)
        .layer(DefaultBodyLimit::max(65536))
        .layer(middleware::from_fn_with_state(state.clone(), protect))
        .with_state(state.clone());
    (router, state)
}
pub fn shutdown(state: &Setup) {
    state.cancel.store(true, Ordering::SeqCst);
    state.review_job.stop.store(true, Ordering::SeqCst);
    state.catalogue_job.stop.store(true, Ordering::SeqCst);
    stop_titles(state);
}
async fn protect(State(s): State<Arc<Setup>>, req: Request, next: Next) -> Response {
    if req.uri().path().starts_with("/api/setup/") {
        let host = req
            .headers()
            .get("host")
            .and_then(|h| h.to_str().ok())
            .unwrap_or("");
        let expected = format!("http://{host}");
        let origin = req.headers().get("origin").and_then(|h| h.to_str().ok());
        if origin.is_some_and(|o| o != expected)
            || req
                .headers()
                .get("sec-fetch-site")
                .is_some_and(|v| v == "cross-site")
        {
            return api::error(
                403,
                "origin",
                "Open settings from the running DLFilter window.",
            );
        }
        // Disallow DNS rebinding on the default local listener.
        if ["127.0.0.1", "localhost", "::1"].contains(&s.cfg.host.as_str())
            && ![
                format!("127.0.0.1:{}", s.cfg.port),
                format!("localhost:{}", s.cfg.port),
                format!("[::1]:{}", s.cfg.port),
            ]
            .contains(&host.to_owned())
        {
            return api::error(403, "host", "Invalid local host.");
        }
        if req.method() != axum::http::Method::GET
            && req
                .headers()
                .get("x-dlfilter-token")
                .and_then(|v| v.to_str().ok())
                != Some(s.token.as_str())
        {
            return api::error(403, "token", "Reload catalogue settings and try again.");
        }
    }
    next.run(req).await
}
async fn status(State(s): State<Arc<Setup>>) -> Json<serde_json::Value> {
    Json(
        json!({"ready":s.app().is_some(),"token":s.token,"installation":lock(&s.install).clone(),"reviewer_tags":lock(&s.review_job.progress).clone(),"catalogue_update":lock(&s.catalogue_job.progress).clone(),"catalogue_revision":s.catalogue_revision.load(Ordering::SeqCst),"titles":lock(&s.title_job).clone(),"preferences":lock(&s.preferences).clone(),"destination":s.cfg.data,"source":std::env::var("DLFILTER_DB_MANIFEST_URL").unwrap_or(MANIFEST.into())}),
    )
}
async fn forward(State(s): State<Arc<Setup>>, req: Request) -> Response {
    if let Some(app) = s.app() {
        return api::router_shared(app).oneshot(req).await.unwrap();
    }
    if req.uri().path() == "/" {
        return api::search_page(&s.cfg.root, false).unwrap_or_else(|error| {
            eprintln!(
                "Could not load search interface from {}: {error:#}",
                s.cfg.root.display()
            );
            api::error(
                500,
                "interface",
                "Could not load search interface. Check the launcher for details.",
            )
        });
    }
    api::error(503, "setup_required", "Complete catalogue setup first.")
}
fn begin(s: &Setup) -> Result<()> {
    let _control = lock(&s.collection_control);
    ensure!(
        s.app().is_none(),
        "A catalogue is already active. Stop DLFilter before replacing it."
    );
    let mut j = lock(&s.install);
    ensure!(j.state != "running", "An installation is already running.");
    *j = Job {
        state: "running".into(),
        phase: "download".into(),
        ..Job::default()
    };
    s.cancel.store(false, Ordering::SeqCst);
    Ok(())
}
fn load_engine(s: &Arc<Setup>) {
    match catalogue_update::load(&s.cfg, false) {
        Ok(engine) => {
            let _control = lock(&s.collection_control);
            let checkpoint = s.cfg.cache.join("titles.sqlite");
            if !lock(&s.preferences).enabled && checkpoint.is_file() {
                let paused=crate::engine::readonly(&checkpoint).and_then(|db| Ok(db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM current_collection) OR EXISTS(SELECT 1 FROM collection_session)",[],|r|r.get::<_,bool>(0))?));
                match paused {
                    Ok(true) => lock(&s.title_job).state = "paused".into(),
                    Ok(false) => (),
                    Err(e) => {
                        s.update_install("error", "prepare", &e.to_string());
                        return;
                    }
                }
            }
            if let Err(error) = s.review_job.restore(&s.cfg.cache, &engine) {
                lock(&s.review_job.progress).message = format!("{error:#}");
            }
            if let Err(error) = s.catalogue_job.restore(&s.cfg) {
                lock(&s.catalogue_job.progress).message = format!("{error:#}");
            }
            *s.app.write().unwrap() = Some(api::new_app(engine));
            s.update_install("complete", "ready", "");
            if lock(&s.preferences).enabled {
                start_titles(s.clone());
            }
        }
        Err(e) => s.update_install("error", "prepare", &format!("{e:#}")),
    }
}
fn cancelled(s: &Setup) -> Result<()> {
    ensure!(!s.cancel.load(Ordering::SeqCst), "Installation cancelled.");
    Ok(())
}
#[derive(Deserialize)]
struct Bundle {
    version: u32,
    url: String,
    sha256: String,
    size: u64,
}
async fn fetch_bundle(s: Arc<Setup>) -> Result<()> {
    let url = std::env::var("DLFILTER_DB_MANIFEST_URL").unwrap_or(MANIFEST.into());
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .read_timeout(std::time::Duration::from_secs(60))
        .build()?;
    let mut response = client
        .get(url)
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .await?
        .error_for_status()?;
    let mut metadata = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        metadata.extend_from_slice(&chunk);
        ensure!(metadata.len() <= 65536, "Catalogue manifest too large");
    }
    let manifest: Bundle = serde_json::from_slice(&metadata)?;
    ensure!(
        manifest.version == 1
            && manifest.size > 0
            && manifest.size <= MAX_BYTES
            && manifest.sha256.len() == 64,
        "Invalid catalogue manifest"
    );
    ensure!(
        manifest.url.starts_with("https://")
            || std::env::var_os("DLFILTER_DB_MANIFEST_URL").is_some(),
        "Catalogue URL must use HTTPS"
    );
    cancelled(&s)?;
    let mut response = client.get(&manifest.url).send().await?.error_for_status()?;
    let mut file = tempfile::NamedTempFile::new()?;
    lock(&s.install).total = manifest.size;
    let mut total = 0;
    loop {
        cancelled(&s)?;
        tokio::select! {
            chunk=response.chunk()=>{
                let Some(chunk)=chunk? else {break;};
                total+=chunk.len() as u64;ensure!(total<=manifest.size,"Download exceeds declared size");
                file.write_all(&chunk)?;lock(&s.install).done=total;
            },
            _=tokio::time::sleep(std::time::Duration::from_millis(200))=>{}
        }
    }
    cancelled(&s)?;
    tokio::task::spawn_blocking(move || {
        ensure!(
            total == manifest.size && assets::file_digest(file.path())? == manifest.sha256,
            "Catalogue checksum mismatch. Retry the download."
        );
        install(&s, file.path())
    })
    .await??;
    Ok(())
}
async fn download(State(s): State<Arc<Setup>>) -> Response {
    if let Err(e) = begin(&s) {
        return api::error(409, "busy", &e.to_string());
    }
    tokio::spawn(async move {
        if let Err(e) = fetch_bundle(s.clone()).await {
            s.update_install(
                if s.cancel.load(Ordering::SeqCst) {
                    "cancelled"
                } else {
                    "error"
                },
                "download",
                &format!("{e:#}"),
            );
        }
    });
    (StatusCode::ACCEPTED, Json(json!({"state":"started"}))).into_response()
}
async fn import(
    State(s): State<Arc<Setup>>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Response {
    let _ = headers;
    if let Err(e) = begin(&s) {
        return api::error(409, "busy", &e.to_string());
    }
    lock(&s.install).phase = "import".into();
    let result = async {
        let mut file = tempfile::NamedTempFile::new()?;
        let mut field = multipart
            .next_field()
            .await?
            .context("Choose a catalogue ZIP")?;
        let mut total = 0;
        while let Some(chunk) = field.chunk().await? {
            cancelled(&s)?;
            total += chunk.len() as u64;
            ensure!(total <= MAX_BYTES, "Archive too large");
            file.write_all(&chunk)?;
            lock(&s.install).done = total;
        }
        Ok::<_, anyhow::Error>(file)
    }
    .await;
    match result {
        Ok(file) => {
            std::thread::spawn(move || {
                if let Err(e) = install(&s, file.path()) {
                    s.update_install(
                        if s.cancel.load(Ordering::SeqCst) {
                            "cancelled"
                        } else {
                            "error"
                        },
                        "import",
                        &format!("{e:#}"),
                    );
                }
            });
            (StatusCode::ACCEPTED, Json(json!({"state":"started"}))).into_response()
        }
        Err(e) => {
            s.update_install(
                if s.cancel.load(Ordering::SeqCst) {
                    "cancelled"
                } else {
                    "error"
                },
                "import",
                &e.to_string(),
            );
            api::error(422, "import_failed", &e.to_string())
        }
    }
}
fn install(s: &Arc<Setup>, archive: &Path) -> Result<()> {
    s.update_install("running", "extract", "");
    let parent = s.cfg.data.parent().context("Invalid data directory")?;
    fs::create_dir_all(parent)
        .context("The app folder is not writable. Move the extracted app to a writable folder.")?;
    let staging = tempfile::tempdir_in(parent)?;
    let mut zip = zip::ZipArchive::new(fs::File::open(archive)?)?;
    let names = [
        "works.sqlite",
        "genre_table.json",
        "workformat.json",
        "genre_vectors.json",
        "genre_vectors.f32",
    ];
    let mut found = std::collections::HashSet::new();
    let mut expanded = 0u64;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let safe = entry.enclosed_name().context("Unsafe archive path")?;
        ensure!(
            entry.unix_mode().is_none_or(|m| m & 0o170000 != 0o120000),
            "Archive symlinks are not allowed"
        );
        let name = safe.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if (!names.contains(&name) && name != catalogue_update::SEED) || entry.is_dir() {
            continue;
        }
        ensure!(found.insert(name.to_owned()), "Duplicate catalogue file");
        expanded = expanded
            .checked_add(entry.size())
            .context("Archive too large")?;
        ensure!(expanded <= MAX_BYTES, "Expanded archive too large");
        ensure!(
            fs2::available_space(parent)? > entry.size() + 64 * 1024 * 1024,
            "Not enough free disk space"
        );
        let mut out = fs::File::create(staging.path().join(name))?;
        let mut buffer = [0u8; 65536];
        let expected = entry.size();
        let mut written = 0u64;
        loop {
            cancelled(s)?;
            let n = entry.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            written += n as u64;
            ensure!(
                written <= expected,
                "Archive size does not match its directory"
            );
            out.write_all(&buffer[..n])?;
        }
        out.sync_all()?;
    }
    ensure!(
        names.iter().all(|n| found.contains(*n)),
        "This ZIP lacks portable serving files. Choose a serving catalogue ZIP; legacy bundles require conversion (see docs/installation.md)."
    );
    let mut cfg = s.cfg.clone();
    cfg.data = staging.path().to_owned();
    let db = crate::engine::readonly(&cfg.database())?;
    assets::required_database(&db)?;
    let integrity: String = db.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    ensure!(integrity == "ok", "Invalid SQLite catalogue");
    drop(db);
    assets::vectors(&cfg.data)?;
    assets::json(&cfg.data.join("genre_table.json"))?;
    assets::json(&cfg.data.join("workformat.json"))?;
    cancelled(s)?;
    let backup = s.cfg.data.with_file_name(format!(
        "{}.before-setup",
        s.cfg.data.file_name().unwrap_or_default().to_string_lossy()
    ));
    ensure!(
        !backup.exists(),
        "A setup backup already exists at {}. Keep or move it before retrying.",
        backup.display()
    );
    let existed = s.cfg.data.exists();
    // Write-ahead marker makes an interrupted two-rename promotion recoverable at next launch.
    let marker = parent.join(".dlfilter-install.json");
    let stage = staging.keep();
    assets::atomic(
        &marker,
        &serde_json::to_vec(&json!({"stage":stage,"destination":s.cfg.data,"backup":backup}))?,
    )?;
    if existed {
        fs::rename(&s.cfg.data, &backup)?;
    }
    if let Err(e) = fs::rename(&stage, &s.cfg.data) {
        if existed {
            let _ = fs::rename(&backup, &s.cfg.data);
        }
        return Err(e.into());
    }
    fs::remove_file(marker)?;
    s.update_install("running", "prepare", "");
    load_engine(s);
    Ok(())
}
async fn cancel(State(s): State<Arc<Setup>>) -> Json<serde_json::Value> {
    s.cancel.store(true, Ordering::SeqCst);
    Json(json!({"state":"cancelling"}))
}
async fn check_catalogue_update(
    State(s): State<Arc<Setup>>,
    Json(options): Json<catalogue_update::Options>,
) -> Response {
    let Some(app) = s.app() else {
        return api::error(409, "unavailable", "Catalogue is not ready.");
    };
    match tokio::task::spawn_blocking(move || catalogue_update::plan(&app.engine.cfg, &options))
        .await
    {
        Ok(Ok(ranges)) => Json(json!({"ranges":ranges})).into_response(),
        Ok(Err(error)) => api::error(422, "update_plan", &error.to_string()),
        Err(error) => api::error(500, "update_plan", &error.to_string()),
    }
}

async fn start_catalogue_update(
    State(s): State<Arc<Setup>>,
    Json(options): Json<catalogue_update::Options>,
) -> Response {
    let _control = lock(&s.collection_control);
    let Some(app) = s.app() else {
        return api::error(409, "unavailable", "Catalogue is not ready.");
    };
    if lock(&s.title_job).state == "running" || lock(&s.review_job.progress).state == "running" {
        return api::error(409, "collection_busy", "Pause the active collection first.");
    }
    let mut job = lock(&s.catalogue_job.progress);
    if job.state == "running" {
        return api::error(409, "update_busy", "A catalogue update is already running.");
    }
    job.state = "running".into();
    job.message.clear();
    drop(job);
    s.catalogue_job.stop.store(false, Ordering::SeqCst);
    let state = s.clone();
    let runtime = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let result = runtime.block_on(catalogue_update::run(
            &state.cfg,
            &app.engine.cfg,
            &options,
            &state.catalogue_job,
        ));
        match result {
            Ok(Some(engine)) => {
                let _control = lock(&state.collection_control);
                if let Err(error) = state.review_job.restore(&state.cfg.cache, &engine) {
                    lock(&state.review_job.progress).message = format!("{error:#}");
                }
                *state.app.write().unwrap() = Some(api::new_app(engine));
                state.catalogue_revision.fetch_add(1, Ordering::SeqCst);
                lock(&state.catalogue_job.progress).state = "complete".into();
            }
            Ok(None) if state.catalogue_job.stop.load(Ordering::SeqCst) => {
                lock(&state.catalogue_job.progress).state = "paused".into();
            }
            Ok(None) => (),
            Err(error) => {
                let mut job = lock(&state.catalogue_job.progress);
                job.state = "error".into();
                job.message = format!("{error:#}");
            }
        }
    });
    Json(json!({"state":"running"})).into_response()
}

async fn pause_catalogue_update(State(s): State<Arc<Setup>>) -> Json<serde_json::Value> {
    s.catalogue_job.stop.store(true, Ordering::SeqCst);
    Json(json!({"state":"pausing"}))
}

async fn discard_catalogue_update(State(s): State<Arc<Setup>>) -> Response {
    let _control = lock(&s.collection_control);
    let mut job = lock(&s.catalogue_job.progress);
    if job.state == "running" {
        return api::error(
            409,
            "update_busy",
            "Pause the catalogue update before discarding it.",
        );
    }
    match catalogue_update::discard(&s.cfg) {
        Ok(()) => {
            *job = catalogue_update::Progress::default();
            Json(json!({"state":"discarded"})).into_response()
        }
        Err(error) => api::error(500, "discard_failed", &error.to_string()),
    }
}

async fn start_reviewer_tags(State(s): State<Arc<Setup>>) -> Response {
    let _control = lock(&s.collection_control);
    let Some(app) = s.app() else {
        return api::error(409, "unavailable", "Catalogue is not ready.");
    };
    if lock(&s.title_job).state == "running"
        || lock(&s.review_job.progress).state == "running"
        || lock(&s.catalogue_job.progress).state == "running"
    {
        return api::error(409, "collection_busy", "Pause the active collection first.");
    }
    s.review_job.start();
    let state = s.clone();
    let runtime = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let result = runtime.block_on(reviewer::collect(app, &state.review_job));
        let mut progress = lock(&state.review_job.progress);
        progress.pausing = false;
        match result {
            Ok(status) => progress.state = status.into(),
            Err(error) => {
                progress.state = "error".into();
                progress.message = format!("{error:#}");
            }
        }
    });
    Json(json!({"state":"running"})).into_response()
}

async fn pause_reviewer_tags(State(s): State<Arc<Setup>>) -> Response {
    let _control = lock(&s.collection_control);
    let mut progress = lock(&s.review_job.progress);
    if progress.state == "running" {
        s.review_job.stop.store(true, Ordering::SeqCst);
        progress.pausing = true;
    }
    Json(json!({"state":if progress.pausing { "pausing" } else { &progress.state }}))
        .into_response()
}

async fn preferences(
    State(s): State<Arc<Setup>>,
    Json(mut p): Json<titles::Preferences>,
) -> Response {
    let _control = lock(&s.collection_control);
    if p.enabled
        && (lock(&s.review_job.progress).state == "running"
            || lock(&s.catalogue_job.progress).state == "running")
    {
        return api::error(409, "collection_busy", "Pause the active collection first.");
    }
    p.languages.sort();
    p.languages.dedup();
    if p.languages
        .iter()
        .any(|l| !["ENG", "CHI_HANT", "CHI_HANS"].contains(&l.as_str()))
    {
        return api::error(422, "language", "Choose a supported title language.");
    }
    if let Err(e) = fs::create_dir_all(&s.cfg.cache)
        .map_err(anyhow::Error::from)
        .and_then(|_| titles::save_preferences(&s.pref_path(), &p))
    {
        return api::error(500, "save_failed", &e.to_string());
    }
    *lock(&s.preferences) = p.clone();
    if p.enabled {
        start_titles(s.clone());
    } else {
        stop_titles(&s);
    }
    Json(json!({"state":"saved"})).into_response()
}
fn stop_titles(s: &Setup) {
    s.title_stop.store(true, Ordering::SeqCst);
    if let Some(child) = lock(&s.child).as_mut() {
        let _ = child.kill();
    }
}
async fn pause_titles(State(s): State<Arc<Setup>>) -> Response {
    let _control = lock(&s.collection_control);
    let mut p = lock(&s.preferences).clone();
    p.enabled = false;
    if let Err(e) = titles::save_preferences(&s.pref_path(), &p) {
        return api::error(500, "save_failed", &e.to_string());
    }
    *lock(&s.preferences) = p;
    stop_titles(&s);
    Json(json!({"state":"paused"})).into_response()
}
async fn terminate_titles(State(s): State<Arc<Setup>>) -> Response {
    let _control = lock(&s.collection_control);
    if lock(&s.title_job).state != "paused" {
        return api::error(
            409,
            "not_paused",
            "Pause the collection before discarding its new titles.",
        );
    }
    let Some(app) = s.app() else {
        return api::error(409, "unavailable", "Catalogue is not ready.");
    };
    let Ok(_permits) = app.workers.clone().try_acquire_many_owned(2) else {
        return api::error(409, "busy", "Search is busy. Retry shortly.");
    };
    let rollback = || -> Result<()> {
        let db = ConnectionAlias::open(s.cfg.cache.join("titles.sqlite"))?;
        db.execute_batch("BEGIN IMMEDIATE; DELETE FROM collected_titles WHERE seq IN (SELECT seq FROM current_collection); DELETE FROM current_collection; DELETE FROM collection_session; COMMIT;")?;
        app.engine.reload_titles()
    };
    if let Err(e) = rollback() {
        return api::error(500, "rollback_failed", &e.to_string());
    }
    *lock(&s.title_job) = Job::default();
    Json(json!({"state":"removed"})).into_response()
}
fn start_titles(s: Arc<Setup>) {
    if s.app().is_none() {
        return;
    }
    {
        let mut j = lock(&s.title_job);
        if j.state == "running" {
            return;
        }
        *j = Job {
            state: "running".into(),
            phase: "titles".into(),
            ..Job::default()
        };
    }
    s.title_stop.store(false, Ordering::SeqCst);
    std::thread::spawn(move || {
        let mut result = collect_titles(&s);
        let _control = lock(&s.collection_control);
        if result.is_ok() && !s.title_stop.load(Ordering::SeqCst) {
            result = ConnectionAlias::open(s.cfg.cache.join("titles.sqlite")).and_then(|db| db.execute_batch("BEGIN IMMEDIATE; DELETE FROM current_collection; DELETE FROM collection_session; COMMIT")).map_err(Into::into);
        }
        let mut j = lock(&s.title_job);
        j.state = if s.title_stop.load(Ordering::SeqCst) {
            "paused"
        } else if result.is_ok() {
            "complete"
        } else {
            "error"
        }
        .into();
        if let Err(e) = result
            && j.state == "error"
        {
            j.message = format!("{e:#}");
        }
    });
}
fn publish_collected(app: Arc<api::App>, changes: std::sync::mpsc::Receiver<()>) -> Result<()> {
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::{Duration, Instant};
    while changes.recv().is_ok() {
        let deadline = Instant::now() + Duration::from_secs(2);
        for _ in 1..8 {
            match changes.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(()) => (),
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
            }
        }
        let permits = loop {
            if let Ok(p) = app.workers.clone().try_acquire_many_owned(2) {
                break p;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        app.engine.refresh_titles()?;
        drop(permits);
    }
    Ok(())
}
fn collect_titles(s: &Arc<Setup>) -> Result<()> {
    let app = s.app().context("Catalogue is not ready")?;
    let prefs = lock(&s.preferences).clone();
    let db = ConnectionAlias::open(s.cfg.cache.join("titles.sqlite"))?;
    titles::schema(&db)?;
    db.execute("INSERT OR IGNORE INTO collection_session VALUES (1)", [])?;
    if prefs.languages.is_empty() {
        return Ok(());
    }
    let source = crate::engine::readonly(
        &s.app()
            .context("Catalogue is unavailable")?
            .engine
            .cfg
            .database(),
    )?;
    let cols: Vec<String> = source
        .prepare("PRAGMA table_info(maniax)")?
        .query_map([], |r| r.get(1))?
        .collect::<rusqlite::Result<_>>()?;
    let column = |lang: &str| {
        if cols.contains(&format!("name_{lang}")) {
            format!("[name_{lang}]")
        } else {
            "NULL".into()
        }
    };
    source.execute(
        "ATTACH DATABASE ? AS checkpoint",
        [s.cfg
            .cache
            .join("titles.sqlite")
            .to_str()
            .context("Invalid cache path")?],
    )?;
    // Materialize a stable pending queue on disk so collection can commit checkpoints
    // independently while consuming one row at a time.
    source.execute_batch(
        "PRAGMA temp_store=FILE; CREATE TEMP TABLE pending(id,original,site,language);",
    )?;
    let mut selects = Vec::new();
    for lang in ["ENG", "CHI_HANT", "CHI_HANS"] {
        if prefs.languages.iter().any(|l| l == lang) {
            selects.push(format!("SELECT [index] AS id,name,siteId,'{lang}' AS language,registDate,{} AS priority FROM maniax
                WHERE instr('#'||options||'#','#JPN#')>0 AND instr('#'||options||'#','#{lang}#')>0
                  AND COALESCE({},'')='' AND NOT EXISTS
                (SELECT 1 FROM checkpoint.collected_titles c WHERE c.id=maniax.[index] AND c.language='{lang}')",selects.len(),column(lang)));
        }
    }
    let sql = format!(
        "INSERT INTO pending SELECT id,name,siteId,language FROM ({}) ORDER BY registDate DESC,id,priority",
        selects.join(" UNION ALL ")
    );
    source.execute(&sql, [])?;
    let total: i64 = source.query_row("SELECT count(*) FROM pending", [], |row| row.get(0))?;
    lock(&s.title_job).total = total as u64;
    if total == 0 || s.title_stop.load(Ordering::SeqCst) {
        return Ok(());
    }
    let mut statement =
        source.prepare("SELECT id,original,site,language FROM pending ORDER BY rowid")?;
    let tasks=statement.query_map([],|row|{
        let id:String=row.get(0)?;
        let site:Option<String>=row.get(2)?;
        let fallback=if id.starts_with("BJ"){"books"}else if id.starts_with("VJ"){"pro"}else{"maniax"};
        Ok(json!({"id":id,"original":row.get::<_,String>(1)?,"source":site.as_deref().unwrap_or(fallback),"language":row.get::<_,String>(3)?}))
    })?;
    let executable = s.cfg.root.join("bin").join(if cfg!(windows) {
        "dlfilter-titles.exe"
    } else {
        "dlfilter-titles"
    });
    let mut command = if executable.is_file() {
        Command::new(executable)
    } else if let Some(python) = std::env::var_os("DLFILTER_TITLE_PYTHON") {
        let mut c = Command::new(python);
        c.arg(s.cfg.root.join("scripts/title_helper.py"));
        c
    } else {
        bail!(
            "Title helper missing. Install a complete native release; source builds can set DLFILTER_TITLE_PYTHON."
        )
    };
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut input = child.stdin.take().context("Helper input missing")?;
    let mut output = BufReader::new(child.stdout.take().context("Helper output missing")?);
    *lock(&s.child) = Some(child);
    let (changes, rx) = std::sync::mpsc::channel();
    let publisher = std::thread::spawn(move || publish_collected(app, rx));
    let result = (|| -> Result<()> {
        for task in tasks {
            if s.title_stop.load(Ordering::SeqCst) {
                break;
            }
            let task = task?;
            writeln!(input, "{task}")?;
            input.flush()?;
            let mut line = String::new();
            ensure!(
                output.read_line(&mut line)? > 0,
                "Title helper stopped unexpectedly"
            );
            let response: serde_json::Value = serde_json::from_str(&line)?;
            if let Some(error) = response["error"].as_str() {
                bail!("{error}");
            }
            ensure!(
                response.get("title").is_some(),
                "Invalid title helper response"
            );
            let title = response["title"].as_str();
            let tx = db.unchecked_transaction()?;
            let inserted = tx.execute(
                "INSERT OR IGNORE INTO collected_titles(id,language,title) VALUES (?,?,?)",
                rusqlite::params![task["id"].as_str(), task["language"].as_str(), title],
            )?;
            if inserted == 1 {
                tx.execute(
                    "INSERT INTO current_collection VALUES (?)",
                    [tx.last_insert_rowid()],
                )?;
            }
            tx.commit()?;
            {
                let mut j = lock(&s.title_job);
                j.done += 1;
                if title.is_some() {
                    j.added += 1;
                }
            }
            if inserted == 1 && title.is_some() {
                changes.send(())?;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        Ok(())
    })();
    drop(input);
    if let Some(mut child) = lock(&s.child).take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    drop(changes);
    publisher
        .join()
        .map_err(|_| anyhow::anyhow!("Title publisher stopped"))??;
    result
}
use rusqlite::Connection as ConnectionAlias;

fn recover_install(cfg: &Config) -> Result<()> {
    let parent = cfg.data.parent().context("Invalid data directory")?;
    let marker = parent.join(".dlfilter-install.json");
    if !marker.exists() {
        return Ok(());
    }
    let value: serde_json::Value = serde_json::from_slice(&fs::read(&marker)?)?;
    let destination = PathBuf::from(
        value["destination"]
            .as_str()
            .context("Invalid install journal")?,
    );
    let stage = PathBuf::from(value["stage"].as_str().context("Invalid install journal")?);
    let backup = PathBuf::from(
        value["backup"]
            .as_str()
            .context("Invalid install journal")?,
    );
    ensure!(
        destination == cfg.data
            && stage.parent() == Some(parent)
            && backup.parent() == Some(parent),
        "Invalid install journal paths"
    );
    if !destination.exists() {
        if stage.exists() {
            fs::rename(&stage, &destination)?;
        } else if backup.exists() {
            fs::rename(&backup, &destination)?;
        } else {
            bail!("Interrupted installation has no recoverable data. Import the catalogue again.");
        }
    }
    if stage.exists() {
        fs::remove_dir_all(stage)?;
    }
    fs::remove_file(marker)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn config(root: &Path) -> Config {
        Config {
            root: root.into(),
            data: root.join("data"),
            cache: root.join("cache"),
            presets: root.join("presets"),
            host: "127.0.0.1".into(),
            port: 8000,
        }
    }
    #[test]
    fn interrupted_promotion_recovers_without_overwriting_existing_data() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = config(tmp.path());
        let stage = tmp.path().join("staged");
        let backup = tmp.path().join("data.before-setup");
        fs::create_dir(&stage).unwrap();
        fs::write(stage.join("works.sqlite"), b"new").unwrap();
        fs::create_dir(&backup).unwrap();
        fs::write(backup.join("works.sqlite"), b"old").unwrap();
        let marker = tmp.path().join(".dlfilter-install.json");
        assets::atomic(
            &marker,
            &serde_json::to_vec(&json!({"destination":cfg.data,"stage":stage,"backup":backup}))
                .unwrap(),
        )
        .unwrap();
        recover_install(&cfg).unwrap();
        assert_eq!(fs::read(cfg.database()).unwrap(), b"new");
        assert!(backup.exists());
        fs::create_dir(&stage).unwrap();
        fs::write(stage.join("works.sqlite"), b"abandoned").unwrap();
        assets::atomic(
            &marker,
            &serde_json::to_vec(&json!({"destination":cfg.data,"stage":stage,"backup":backup}))
                .unwrap(),
        )
        .unwrap();
        recover_install(&cfg).unwrap();
        assert_eq!(fs::read(cfg.database()).unwrap(), b"new");
        assert!(!stage.exists());
    }
}
