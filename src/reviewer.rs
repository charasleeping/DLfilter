use crate::{api::App, engine::Engine};
use anyhow::{Context, Result, bail, ensure};
use roaring::RoaringBitmap;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const MAX_WORKS: usize = 500;
const PRIORITY_RETRIES: usize = 50;
const MAX_REQUESTS: usize = 1000;
const PAGE_SIZE: usize = 50;
const FILTER_VOTES: u32 = 10;
const SUPPORTED_SITES: &[&str] = &["home", "maniax", "girls", "books", "pro", "soft"];
const CACHE_FILE: &str = "review-tags.sqlite";

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Tag {
    pub id: String,
    pub votes: u32,
}

pub struct Profile {
    pub tags: Vec<Tag>,
    pub vector: Vec<(usize, f64)>,
    pub norms: [f64; 4],
    pub share: f64,
}

#[derive(Default)]
pub struct Index {
    pub revision: u64,
    pub filter_revision: u64,
    pub works: HashMap<u32, Profile>,
    pub filters: HashMap<String, RoaringBitmap>,
}

impl Index {
    pub fn load(engine: &Engine) -> Result<Self> {
        let file = engine.cfg.cache.join(CACHE_FILE);
        if !file.exists() {
            return Ok(Self::default());
        }
        let db = open(&file)?;
        let mut stmt =
            db.prepare("SELECT work_id, tags FROM review_works WHERE tags IS NOT NULL")?;
        let mut index = Self::default();
        for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (work, tags) = row?;
            if let Some(&id) = engine.ids.get(&work) {
                index.replace(id, serde_json::from_str(&tags)?, engine);
            }
        }
        Ok(index)
    }

    pub fn replace(&mut self, work: u32, mut votes: BTreeMap<String, u32>, engine: &Engine) {
        votes.retain(|id, count| *count > 0 && engine.genre_json.get(id).is_some());
        let mut tags: Vec<_> = votes
            .into_iter()
            .map(|(id, votes)| Tag { id, votes })
            .collect();
        tags.sort_unstable_by(|a, b| b.votes.cmp(&a.votes).then(a.id.cmp(&b.id)));
        if self.works.get(&work).map_or(&[][..], |p| &p.tags) == tags {
            return;
        }
        let old_filters = self
            .works
            .get(&work)
            .into_iter()
            .flat_map(|p| &p.tags)
            .filter(|tag| tag.votes >= FILTER_VOTES)
            .map(|tag| tag.id.as_str())
            .collect::<std::collections::BTreeSet<_>>();
        let new_filters = tags
            .iter()
            .filter(|tag| tag.votes >= FILTER_VOTES)
            .map(|tag| tag.id.as_str())
            .collect::<std::collections::BTreeSet<_>>();
        if old_filters != new_filters {
            for id in old_filters.difference(&new_filters) {
                if let Some(bitmap) = self.filters.get_mut(*id) {
                    bitmap.remove(work);
                }
            }
            for id in new_filters.difference(&old_filters) {
                self.filters.entry((*id).into()).or_default().insert(work);
            }
            self.filter_revision += 1;
        }
        self.works.remove(&work);
        self.revision += 1;
        if tags.is_empty() {
            return;
        }
        let vector: Vec<_> = tags
            .iter()
            .filter_map(|tag| {
                engine
                    .data
                    .genre_ids
                    .binary_search(&tag.id)
                    .ok()
                    .map(|i| (i, f64::from(tag.votes).ln_1p()))
            })
            .collect();
        let n = engine.data.genre_ids.len();
        let norms = std::array::from_fn(|mode| {
            let weights = &engine.data.weights[mode];
            let mut sum = 0.;
            for &(i, a) in &vector {
                for &(j, b) in &vector {
                    sum += (weights[i] * a) * (weights[j] * b) * engine.data.gram[i * n + j];
                }
            }
            sum.max(0.).sqrt()
        });
        let highest = tags
            .iter()
            .filter(|tag| engine.data.genre_ids.binary_search(&tag.id).is_ok())
            .map(|tag| tag.votes)
            .max()
            .unwrap_or(0);
        let v = f64::from(highest);
        self.works.insert(
            work,
            Profile {
                tags,
                vector,
                norms,
                share: 0.30 * v / (v + 10.),
            },
        );
    }
}

#[derive(Clone, Default, Serialize)]
pub struct Progress {
    pub state: String,
    pub pausing: bool,
    pub done: usize,
    pub total: usize,
    pub requests: usize,
    pub eligible: u64,
    pub checked: u64,
    pub with_tags: u64,
    pub without_tags: u64,
    pub failed: u64,
    pub message: String,
}

#[derive(Default)]
pub struct Collector {
    pub progress: Mutex<Progress>,
    pub stop: AtomicBool,
}

impl Collector {
    pub fn restore(&self, cache: &Path, engine: &Engine) -> Result<()> {
        let file = cache.join(CACHE_FILE);
        let mut db = open(&file)?;
        let identity = engine.cfg.data.to_string_lossy();
        let previous: Option<String> = db
            .query_row("SELECT id FROM reviewer_catalogue", [], |row| row.get(0))
            .optional()?;
        if previous.as_deref() != Some(identity.as_ref()) {
            let tx = db.transaction()?;
            if previous.is_some() {
                tx.execute_batch("DELETE FROM continuous_review_run; DELETE FROM review_queue;")?;
            }
            tx.execute("DELETE FROM reviewer_catalogue", [])?;
            tx.execute(
                "INSERT INTO reviewer_catalogue VALUES (?)",
                [identity.as_ref()],
            )?;
            tx.commit()?;
        }
        let mut progress = self.progress.lock().unwrap();
        let active = read_batch(&db, &mut progress)?;
        progress.state = if active { "paused" } else { "idle" }.into();
        update_coverage(&file, &mut progress, engine)
    }

    pub fn start(&self) {
        let mut progress = self.progress.lock().unwrap();
        progress.state = "running".into();
        progress.pausing = false;
        progress.message.clear();
        self.stop.store(false, Ordering::SeqCst);
    }
}

fn open(file: &Path) -> Result<Connection> {
    let db = Connection::open(file)?;
    db.execute_batch(
        "PRAGMA busy_timeout=5000;
         CREATE TABLE IF NOT EXISTS review_works (
             work_id TEXT PRIMARY KEY, review_count INTEGER NOT NULL,
             state TEXT NOT NULL, tags TEXT, updated_at INTEGER
         );
         CREATE TABLE IF NOT EXISTS review_batch (id INTEGER PRIMARY KEY CHECK(id=1), requests INTEGER NOT NULL, retry_at INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS continuous_review_run (id INTEGER PRIMARY KEY);
         CREATE TABLE IF NOT EXISTS review_queue (
             position INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE, site TEXT NOT NULL,
             review_count INTEGER NOT NULL, done INTEGER NOT NULL DEFAULT 0
         );
         CREATE INDEX IF NOT EXISTS reviewer_pending_queue ON review_queue(position) WHERE done=0;
         CREATE TABLE IF NOT EXISTS reviewer_catalogue(id TEXT PRIMARY KEY);
         CREATE TABLE IF NOT EXISTS pending_work (id TEXT PRIMARY KEY, page INTEGER NOT NULL, review_count INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS pending_reviews (id TEXT PRIMARY KEY, tags TEXT NOT NULL);",
    )?;
    Ok(db)
}

#[derive(Deserialize)]
struct Response {
    is_success: bool,
    product_id: String,
    review_deny: bool,
    page: usize,
    limit: usize,
    review_list: Reviews,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Reviews {
    List(Vec<Review>),
    Indexed(BTreeMap<String, Review>),
}

#[derive(Deserialize)]
struct Review {
    member_review_id: ReviewId,
    workno: String,
    genre: Option<Genres>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ReviewId {
    Number(u64),
    String(String),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Genres {
    Tags(HashMap<String, serde::de::IgnoredAny>),
    Empty(Vec<serde::de::IgnoredAny>),
}

struct ReviewPage {
    size: usize,
    limit: usize,
    reviews: Vec<(String, Vec<String>)>,
}

// DLsite returns this compact envelope when the review list is unavailable
// or empty. Accept it only before collecting any pages for the work.
fn empty_review_response(raw: &[u8]) -> bool {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct EmptyResponse {
        is_success: bool,
        error_msg: String,
    }
    serde_json::from_slice::<EmptyResponse>(raw)
        .is_ok_and(|response| response.is_success && response.error_msg.is_empty())
}

fn parse_page(raw: &[u8], work: &str, page: usize) -> Result<ReviewPage> {
    let response: Response =
        match serde_json::from_slice(raw).context("Invalid reviewer-tag response") {
            Ok(response) => response,
            Err(_) if page == 1 && empty_review_response(raw) => {
                return Ok(ReviewPage {
                    size: 0,
                    limit: PAGE_SIZE,
                    reviews: Vec::new(),
                });
            }
            Err(error) => return Err(error),
        };
    ensure!(
        response.is_success
            && !response.review_deny
            && response.product_id == work
            && response.page == page
            && (1..=PAGE_SIZE).contains(&response.limit),
        "Could not verify the review page"
    );
    let rows: Vec<_> = match response.review_list {
        Reviews::List(list) => list,
        Reviews::Indexed(map) => map.into_values().collect(),
    };
    ensure!(rows.len() <= response.limit, "Unexpected review page size");
    let size = rows.len();
    let mut reviews = Vec::with_capacity(size);
    for row in rows {
        ensure!(row.workno == work, "Review belongs to another work");
        let id = match row.member_review_id {
            ReviewId::Number(n) => n.to_string(),
            ReviewId::String(s) => s,
        };
        ensure!(
            !id.is_empty() && id.len() <= 32 && id.bytes().all(|b| b.is_ascii_digit()),
            "Unexpected review ID"
        );
        let tags = match row.genre {
            Some(Genres::Tags(tags)) => tags
                .into_keys()
                .filter(|id| id.len() == 3 && id.bytes().all(|b| b.is_ascii_digit()))
                .collect(),
            Some(Genres::Empty(entries)) if entries.is_empty() => Vec::new(),
            None => Vec::new(),
            _ => bail!("Unexpected reviewer genre list"),
        };
        reviews.push((id, tags));
    }
    Ok(ReviewPage {
        size,
        limit: response.limit,
        reviews,
    })
}

fn read_batch(db: &Connection, progress: &mut Progress) -> Result<bool> {
    let requests = db
        .query_row("SELECT requests FROM review_batch", [], |r| {
            r.get::<_, u32>(0)
        })
        .optional()?;
    let (total, done) = db.query_row(
        "SELECT count(*),coalesce(sum(done),0) FROM review_queue",
        [],
        |r| Ok((r.get::<_, u32>(0)?, r.get::<_, u32>(1)?)),
    )?;
    progress.total = total as usize;
    progress.done = done as usize;
    progress.requests = requests.unwrap_or(0) as usize;
    Ok(requests.is_some())
}

fn catalogue_with_reviews(database: &Path, path: &Path) -> Result<Connection> {
    let db = crate::engine::readonly(database)?;
    db.execute(
        "ATTACH DATABASE ? AS reviewer",
        [path.to_str().context("Invalid reviewer cache path")?],
    )?;
    Ok(db)
}

fn eligible_condition(db: &Connection) -> Result<String> {
    let columns = crate::engine::columns(db)?;
    let available = if columns.iter().any(|c| c == "inservice") {
        if columns.iter().any(|c| c == "originalWorkno") {
            " AND (m.originalWorkno IS NOT NULL OR coalesce(m.inservice,1) NOT IN (0,-1))"
        } else {
            " AND coalesce(m.inservice,1) NOT IN (0,-1)"
        }
    } else {
        ""
    };
    let sites = SUPPORTED_SITES
        .iter()
        .map(|site| format!("'{site}'"))
        .collect::<Vec<_>>()
        .join(",");
    Ok(format!(
        "m.reviewCount>0 AND m.siteId IN ({sites}){available}"
    ))
}

fn update_coverage(path: &Path, progress: &mut Progress, engine: &Engine) -> Result<()> {
    let db = catalogue_with_reviews(&engine.cfg.database(), path)?;
    let condition = eligible_condition(&db)?;
    let sql = format!(
        "SELECT m.[index], r.state, r.review_count=m.reviewCount FROM maniax m
         LEFT JOIN reviewer.review_works r ON r.work_id=m.[index] WHERE {condition}"
    );
    let index = engine.reviews.read().unwrap();
    progress.eligible = 0;
    progress.checked = 0;
    progress.with_tags = 0;
    progress.without_tags = 0;
    progress.failed = 0;
    let mut stmt = db.prepare(&sql)?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let work: String = row.get(0)?;
        let Some(id) = engine.ids.get(&work) else {
            continue;
        };
        progress.eligible += 1;
        match row.get::<_, Option<String>>(1)?.as_deref() {
            Some("complete") if row.get::<_, Option<bool>>(2)? == Some(true) => {
                progress.checked += 1;
                if index.works.contains_key(id) {
                    progress.with_tags += 1;
                } else {
                    progress.without_tags += 1;
                }
            }
            Some("failed") => progress.failed += 1,
            _ => {}
        }
    }
    Ok(())
}

#[derive(Debug)]
struct Work {
    id: String,
    site: String,
    review_count: i64,
}

fn target_query(works: &str, review_schema: &str, condition: &str) -> String {
    format!(
        "WITH priority_retries AS (
             SELECT work_id FROM {review_schema}.review_works
             WHERE state='failed'
             ORDER BY coalesce(updated_at,0),work_id
             LIMIT {PRIORITY_RETRIES}
         )
         SELECT m.[index], m.siteId, m.reviewCount
         FROM {works} m LEFT JOIN {review_schema}.review_works r ON r.work_id=m.[index]
         LEFT JOIN {review_schema}.pending_work p ON p.id=m.[index] AND p.review_count=m.reviewCount
         LEFT JOIN priority_retries retry ON retry.work_id=m.[index]
         WHERE {condition}
           AND length(m.[index]) IN (8,10) AND substr(m.[index],1,2) IN ('RJ','BJ','VJ')
           AND substr(m.[index],3) NOT GLOB '*[^0-9]*'
           AND (r.state IS NULL OR r.state='failed' OR r.review_count<>m.reviewCount)
         ORDER BY p.id IS NULL, retry.work_id IS NULL, coalesce(r.state='failed',0),
                  m.registDate DESC, m.[index]"
    )
}

#[cfg(test)]
fn targets(database: &Path, path: &Path) -> Result<Vec<Work>> {
    let db = catalogue_with_reviews(database, path)?;
    let query = target_query("maniax", "reviewer", &eligible_condition(&db)?);
    query_works(&db, &query)
}

fn query_works(db: &Connection, sql: &str) -> Result<Vec<Work>> {
    let mut stmt = db.prepare(sql)?;
    let rows = stmt.query_map([], |r| {
        Ok(Work {
            id: r.get(0)?,
            site: r.get(1)?,
            review_count: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

async fn delay(stop: &AtomicBool, duration: Duration) {
    let end = Instant::now() + duration;
    while !stop.load(Ordering::SeqCst) {
        let remaining = end.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        tokio::time::sleep(remaining.min(Duration::from_millis(200))).await;
    }
}

struct Fetcher<'a> {
    client: reqwest::Client,
    status: &'a Collector,
    next_request: Instant,
    requests: usize,
    interrupted: bool,
}

impl Fetcher<'_> {
    async fn page(
        &mut self,
        db: &Connection,
        work: &Work,
        page: usize,
    ) -> Result<Option<ReviewPage>> {
        let url = format!("https://www.dlsite.com/{}/api/review", work.site);
        for attempt in 0..3 {
            delay(
                &self.status.stop,
                self.next_request.saturating_duration_since(Instant::now()),
            )
            .await;
            if self.status.stop.load(Ordering::SeqCst) {
                return Ok(None);
            }
            db.execute("UPDATE review_batch SET requests=requests+1", [])?;
            self.requests += 1;
            self.interrupted = false;
            self.status.progress.lock().unwrap().requests = self.requests;
            self.next_request = Instant::now() + Duration::from_secs(1);
            let result = self
                .client
                .get(&url)
                .query(&[
                    ("product_id", work.id.as_str()),
                    ("locale", "ja_JP"),
                    ("limit", "50"),
                    ("page", &page.to_string()),
                    ("order", "regist_d"),
                    ("mix_pickup", "false"),
                ])
                .send()
                .await;
            match result {
                Ok(response) if response.status().is_success() => {
                    let mut response = response;
                    let mut body = Vec::new();
                    while let Some(chunk) = response.chunk().await? {
                        ensure!(
                            body.len() + chunk.len() <= 16 * 1024 * 1024,
                            "Review response is too large"
                        );
                        body.extend_from_slice(&chunk);
                    }
                    return parse_page(&body, &work.id, page).map(Some);
                }
                Ok(response) if matches!(response.status().as_u16(), 403 | 429) => {
                    let seconds = response
                        .headers()
                        .get(reqwest::header::RETRY_AFTER)
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.parse::<u64>().ok())
                        .unwrap_or(0);
                    let cooldown = seconds.max(30 << attempt);
                    self.interrupted = true;
                    db.execute(
                        "UPDATE review_batch SET retry_at=unixepoch()+?",
                        [cooldown.min(86400) as i64],
                    )?;
                    if attempt == 2 || cooldown > 120 {
                        bail!("DLsite limited reviewer-tag requests. Try resuming later.");
                    }
                    self.next_request = Instant::now() + Duration::from_secs(cooldown);
                }
                Ok(response) if !response.status().is_server_error() || attempt == 2 => {
                    self.interrupted = response.status().is_server_error();
                    bail!("DLsite review request returned HTTP {}", response.status());
                }
                Err(error) if attempt == 2 => {
                    self.interrupted = true;
                    return Err(error.into());
                }
                _ => {}
            }
        }
        unreachable!()
    }
}

fn position(db: &mut Connection, work: &Work) -> Result<usize> {
    let existing = db
        .query_row(
            "SELECT page FROM pending_work WHERE id=? AND review_count=?",
            params![work.id, work.review_count],
            |r| r.get::<_, u32>(0),
        )
        .optional()?;
    if let Some(page) = existing {
        return Ok(page as usize);
    }
    let tx = db.transaction()?;
    tx.execute_batch("DELETE FROM pending_work; DELETE FROM pending_reviews;")?;
    tx.execute(
        "INSERT INTO pending_work VALUES (?,1,?)",
        params![work.id, work.review_count],
    )?;
    tx.commit()?;
    Ok(1)
}

fn checkpoint(
    db: &mut Connection,
    work: &Work,
    page: usize,
    response: ReviewPage,
) -> Result<Option<BTreeMap<String, u32>>> {
    let tx = db.transaction()?;
    let mut added = 0;
    for (id, tags) in response.reviews {
        added += tx.execute(
            "INSERT OR IGNORE INTO pending_reviews VALUES (?,?)",
            params![
                crate::assets::digest(id.as_bytes()),
                serde_json::to_string(&tags)?
            ],
        )?;
    }
    // Some store routes clamp the page number at the end. Never publish
    // a snapshot when an overlapping page makes completion ambiguous.
    ensure!(
        added > 0 || response.size < response.limit,
        "DLsite repeated a full review page"
    );
    if response.size >= response.limit {
        tx.execute("UPDATE pending_work SET page=page+1 WHERE id=?", [&work.id])?;
        tx.commit()?;
        return Ok(None);
    }
    ensure!(
        page == 1 || added == response.size,
        "DLsite returned an overlapping final page"
    );
    let votes: BTreeMap<String, u32> = {
        let mut stmt = tx.prepare(
            "SELECT j.value,count(*) FROM pending_reviews p,json_each(p.tags) j GROUP BY j.value",
        )?;
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?
    };
    tx.execute(
        "INSERT INTO review_works VALUES (?,?,'complete',?,unixepoch())
         ON CONFLICT(work_id) DO UPDATE SET review_count=excluded.review_count,state=excluded.state,tags=excluded.tags,updated_at=excluded.updated_at",
        params![work.id, work.review_count, serde_json::to_string(&votes)?],
    )?;
    tx.execute("UPDATE review_queue SET done=1 WHERE id=?", [&work.id])?;
    tx.execute_batch("DELETE FROM pending_work; DELETE FROM pending_reviews;")?;
    tx.commit()?;
    Ok(Some(votes))
}

async fn collect_work(
    db: &mut Connection,
    work: &Work,
    fetcher: &mut Fetcher<'_>,
) -> Result<Option<BTreeMap<String, u32>>> {
    let mut page = position(db, work)?;
    loop {
        let Some(data) = fetcher.page(db, work, page).await? else {
            return Ok(None);
        };
        if let Some(votes) = checkpoint(db, work, page, data)? {
            return Ok(Some(votes));
        }
        page += 1;
    }
}

fn fill_queue(db: &mut Connection, engine: &Engine) -> Result<()> {
    let exists = db.query_row("SELECT EXISTS(SELECT 1 FROM review_batch)", [], |r| {
        r.get::<_, bool>(0)
    })?;
    if exists
        && db.query_row(
            "SELECT EXISTS(SELECT 1 FROM continuous_review_run)",
            [],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Ok(());
    }
    let catalogue_path = engine.cfg.database();
    let source = crate::engine::readonly(&catalogue_path)?;
    let condition = eligible_condition(&source)?;
    drop(source);
    let mut catalogue = reqwest::Url::from_file_path(catalogue_path.canonicalize()?)
        .map_err(|()| anyhow::anyhow!("Invalid catalogue path"))?;
    catalogue.set_query(Some("mode=ro"));
    db.execute("ATTACH DATABASE ? AS catalog", [catalogue.as_str()])?;
    let queued = (|| -> Result<()> {
        let tx = db.transaction()?;
        tx.execute("INSERT OR IGNORE INTO review_batch VALUES (1,0,0)", [])?;
        tx.execute("INSERT OR IGNORE INTO continuous_review_run VALUES (1)", [])?;
        let query = target_query("catalog.maniax", "main", &condition);
        tx.execute(
            &format!("INSERT OR IGNORE INTO review_queue(id,site,review_count) {query}"),
            [],
        )?;
        tx.commit()?;
        Ok(())
    })();
    let detached = db.execute("DETACH DATABASE catalog", []);
    queued?;
    detached?;
    Ok(())
}

pub async fn collect(app: Arc<App>, collector: &Collector) -> Result<&'static str> {
    let engine = &app.engine;
    let path = engine.cfg.cache.join(CACHE_FILE);
    let mut db = open(&path)?;
    fill_queue(&mut db, engine)?;
    let requests = {
        let mut progress = collector.progress.lock().unwrap();
        read_batch(&db, &mut progress)?;
        progress.requests
    };
    let cooldown: u32 = db.query_row(
        "SELECT max(0,retry_at-unixepoch()) FROM review_batch",
        [],
        |r| r.get(0),
    )?;
    ensure!(
        cooldown <= 120,
        "DLsite limited reviewer-tag requests. Try resuming later."
    );
    let mut fetcher = Fetcher {
        client: reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(15))
            .user_agent("DLFilter/1.3 reviewer tag collector")
            .build()?,
        status: collector,
        requests,
        interrupted: false,
        next_request: Instant::now() + Duration::from_secs(u64::from(cooldown.max(1))),
    };
    let mut window = std::vec::IntoIter::default();
    let mut window_requests = fetcher.requests;
    loop {
        if collector.stop.load(Ordering::SeqCst) {
            return Ok("paused");
        }
        if window.len() == 0 || fetcher.requests - window_requests >= MAX_REQUESTS {
            let sql = format!(
                "SELECT id,site,review_count FROM review_queue WHERE done=0 ORDER BY position LIMIT {MAX_WORKS}"
            );
            window = query_works(&db, &sql)?.into_iter();
            window_requests = fetcher.requests;
        }
        let Some(work) = window.next() else { break };
        // The saved batch can outlive the installed catalogue.
        let Some(&id) = engine.ids.get(&work.id) else {
            db.execute("UPDATE review_queue SET done=1 WHERE id=?", [&work.id])?;
            collector.progress.lock().unwrap().done += 1;
            continue;
        };
        let previous: Option<String> = db
            .query_row(
                "SELECT state FROM review_works WHERE work_id=?",
                [&work.id],
                |row| row.get(0),
            )
            .optional()?;
        match collect_work(&mut db, &work, &mut fetcher).await {
            Ok(Some(votes)) => {
                let mut index = engine.reviews.write().unwrap();
                index.replace(id, votes, engine);
                let new = index.works.contains_key(&id);
                let mut progress = collector.progress.lock().unwrap();
                if previous.as_deref() == Some("failed") {
                    progress.failed = progress.failed.saturating_sub(1);
                }
                progress.checked += 1;
                if new {
                    progress.with_tags += 1;
                } else {
                    progress.without_tags += 1;
                }
            }
            Ok(None) if collector.stop.load(Ordering::SeqCst) => return Ok("paused"),
            Ok(None) => break,
            Err(error) => {
                // Save the last good counts. Only upstream-wide interruptions
                // keep the in-progress page; otherwise retry this work next batch.
                let tx = db.transaction()?;
                tx.execute(
                    "INSERT INTO review_works(work_id,review_count,state,updated_at) VALUES (?,?,'failed',unixepoch())
                     ON CONFLICT(work_id) DO UPDATE SET state='failed',updated_at=excluded.updated_at",
                    params![work.id, work.review_count],
                )?;
                if !fetcher.interrupted {
                    tx.execute("UPDATE review_queue SET done=1 WHERE id=?", [&work.id])?;
                    tx.execute_batch("DELETE FROM pending_work; DELETE FROM pending_reviews;")?;
                }
                tx.commit()?;
                let mut progress = collector.progress.lock().unwrap();
                if previous.as_deref() != Some("failed") {
                    progress.failed += 1;
                }
                progress.message = format!("{}: {error:#}", work.id);
                if fetcher.interrupted {
                    return Ok("error");
                }
            }
        }
        collector.progress.lock().unwrap().done += 1;
    }
    db.execute_batch("BEGIN; DELETE FROM review_queue; DELETE FROM review_batch; DELETE FROM continuous_review_run; COMMIT;")?;
    Ok(if collector.progress.lock().unwrap().failed == 0 {
        "complete"
    } else {
        "partial"
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn next_work(db: &Connection) -> Result<Option<Work>> {
        Ok(query_works(
            db,
            "SELECT id,site,review_count FROM review_queue WHERE done=0 ORDER BY position LIMIT 1",
        )?
        .pop())
    }

    fn page(number: usize, rows: serde_json::Value) -> Result<ReviewPage> {
        let payload = json!({
            "is_success": true, "product_id": "BJ123456",
            "review_deny": false, "page": number, "limit": 2, "review_list": rows
        });
        parse_page(&serde_json::to_vec(&payload)?, "BJ123456", number)
    }

    #[test]
    fn new_batches_resume_pending_pages_then_prioritize_older_failures() {
        let dir = tempfile::tempdir().unwrap();
        let catalogue = dir.path().join("catalogue.sqlite");
        let cache = dir.path().join(CACHE_FILE);
        let db = Connection::open(&catalogue).unwrap();
        db.execute(
            "CREATE TABLE maniax ([index] TEXT,siteId TEXT,reviewCount INTEGER,registDate TEXT)",
            [],
        )
        .unwrap();
        let sidecar = open(&cache).unwrap();
        for row in 1..=53 {
            let id = format!("RJ{row:06}");
            db.execute(
                "INSERT INTO maniax VALUES (?,'maniax',1,?)",
                params![id, format!("2026-01-{:02}", row % 27 + 1)],
            )
            .unwrap();
            if row <= 51 {
                sidecar
                    .execute(
                        "INSERT INTO review_works VALUES (?,1,'failed',NULL,?)",
                        params![id, row],
                    )
                    .unwrap();
            }
        }
        sidecar
            .execute("INSERT INTO pending_work VALUES ('RJ000052',2,1)", [])
            .unwrap();
        let scheduled = || {
            targets(&catalogue, &cache)
                .unwrap()
                .into_iter()
                .map(|work| work.id)
                .collect::<Vec<_>>()
        };
        let ids = scheduled();
        assert_eq!(ids.len(), 53);
        assert_eq!(ids[0], "RJ000052");
        assert!(ids[1..=50].iter().any(|id| id == "RJ000001"));
        assert_eq!(&ids[51..], ["RJ000053", "RJ000051"]);
        sidecar
            .execute(
                "UPDATE review_works SET updated_at=99 WHERE work_id='RJ000001'",
                [],
            )
            .unwrap();
        assert_eq!(&scheduled()[51..], ["RJ000053", "RJ000001"]);
    }

    #[test]
    fn continuous_targets_include_works_after_the_first_batch() {
        let dir = tempfile::tempdir().unwrap();
        let catalogue = dir.path().join("catalogue.sqlite");
        let cache = dir.path().join(CACHE_FILE);
        let db = Connection::open(&catalogue).unwrap();
        db.execute_batch(
            "CREATE TABLE maniax ([index] TEXT,siteId TEXT,reviewCount INTEGER,registDate TEXT);
             WITH RECURSIVE ids(n) AS (VALUES (1) UNION ALL SELECT n+1 FROM ids WHERE n<501)
             INSERT INTO maniax SELECT printf('RJ%06d',n),'maniax',1,'2026-01-01' FROM ids;",
        )
        .unwrap();
        let sidecar = open(&cache).unwrap();
        sidecar
            .execute(
                "INSERT INTO review_works VALUES ('RJ000001',1,'failed',NULL,0)",
                [],
            )
            .unwrap();
        let all = targets(&catalogue, &cache).unwrap();
        assert_eq!(all.len(), MAX_WORKS + 1);
        assert_eq!(all[0].id, "RJ000001");
        assert_eq!(all[MAX_WORKS].id, "RJ000501");
    }

    #[test]
    fn staged_votes_and_budget_survive_reopening_the_cache() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(CACHE_FILE);
        let work = Work {
            id: "BJ123456".into(),
            site: "books".into(),
            review_count: 3,
        };
        {
            let mut db = open(&file).unwrap();
            db.execute("INSERT INTO review_batch VALUES (1,5,0)", [])
                .unwrap();
            db.execute(
                "INSERT INTO review_queue(id,site,review_count) VALUES ('BJ123456','books',3)",
                [],
            )
            .unwrap();
            assert_eq!(position(&mut db, &work).unwrap(), 1);
            let first = page(1, json!([
                {"workno":"BJ123456","member_review_id":1,"genre":{"001":"tag","056":{"name":"tag"}}},
                {"workno":"BJ123456","member_review_id":"2","genre":null}
            ])).unwrap();
            assert!(checkpoint(&mut db, &work, 1, first).unwrap().is_none());
        }
        let mut db = open(&file).unwrap();
        let mut progress = Progress::default();
        assert!(read_batch(&db, &mut progress).unwrap());
        assert_eq!(
            (progress.total, progress.done, progress.requests),
            (1, 0, 5)
        );
        assert_eq!(position(&mut db, &work).unwrap(), 2);
        let overlapping = page(
            2,
            json!([
                {"workno":"BJ123456","member_review_id":1,"genre":{"999":"unknown"}}
            ]),
        )
        .unwrap();
        assert!(checkpoint(&mut db, &work, 2, overlapping).is_err());
        assert_eq!(position(&mut db, &work).unwrap(), 2);
        let last = page(
            2,
            json!({"0":{
                "workno":"BJ123456","member_review_id":3,"genre":{"001":{"name":"tag"}}
            }}),
        )
        .unwrap();
        let votes = checkpoint(&mut db, &work, 2, last).unwrap().unwrap();
        assert_eq!(
            votes,
            BTreeMap::from([("001".into(), 2), ("056".into(), 1)])
        );
        assert!(next_work(&db).unwrap().is_none());
        assert_eq!(
            db.query_row("SELECT count(*) FROM pending_reviews", [], |r| r
                .get::<_, u32>(0))
                .unwrap(),
            0
        );
    }

    #[test]
    fn compact_empty_response_does_not_finish_a_partial_work() {
        let empty = br#"{"is_success":true,"error_msg":""}"#;
        let page = parse_page(empty, "RJ01725202", 1).unwrap();
        assert_eq!(page.size, 0);
        assert!(page.reviews.is_empty());
        assert!(parse_page(empty, "RJ01725202", 2).is_err());
        for invalid in [
            br#"{"is_success":false,"error_msg":""}"#.as_slice(),
            br#"{"is_success":true,"error_msg":"failure"}"#,
            br#"{"is_success":true,"error_msg":"","product_id":"RJ123456"}"#,
        ] {
            assert!(parse_page(invalid, "RJ01725202", 1).is_err());
        }
    }

    #[test]
    fn unknown_response_shapes_and_foreign_reviews_cannot_complete() {
        assert!(
            page(
                1,
                json!([{"workno":"BJ123456","member_review_id":1,"genre":[]}])
            )
            .is_ok()
        );
        assert!(
            page(
                1,
                json!([{"workno":"RJ123456","member_review_id":1,"genre":{}}])
            )
            .is_err()
        );
        assert!(
            page(
                1,
                json!([{"workno":"BJ123456","member_review_id":"invalid","genre":{}}])
            )
            .is_err()
        );
        assert!(
            page(
                1,
                json!([{"workno":"BJ123456","member_review_id":1,"genre":["unexpected"]}])
            )
            .is_err()
        );
        assert!(page(1, json!({})).unwrap().reviews.is_empty());
    }
}
