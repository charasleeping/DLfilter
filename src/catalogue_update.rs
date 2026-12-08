use crate::{
    assets,
    config::Config,
    engine::{self, Engine},
};
use anyhow::{Context, Result, ensure};
use chrono::{FixedOffset, NaiveDate, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

const SOURCES: &[&str] = &["maniax", "books", "pro", "soft"];
const ASSETS: &[&str] = &[
    "genre_table.json",
    "workformat.json",
    "genre_vectors.json",
    "genre_vectors.f32",
];

#[derive(Clone, Deserialize, Serialize)]
pub struct Range {
    pub source: String,
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub inferred: bool,
    #[serde(default)]
    pub covered_through: Option<NaiveDate>,
}

#[derive(Clone, Default, Deserialize)]
pub struct Options {
    pub start: Option<NaiveDate>,
    pub end: Option<NaiveDate>,
    #[serde(default)]
    pub sources: Vec<String>,
}

#[derive(Clone, Default, Serialize)]
pub struct Progress {
    pub state: String,
    pub phase: String,
    pub ranges: Vec<Range>,
    pub done: u64,
    pub total: u64,
    pub added: u64,
    pub refreshed: u64,
    pub message: String,
    pub can_discard: bool,
}

#[derive(Default)]
pub struct Updater {
    pub progress: Mutex<Progress>,
    pub stop: AtomicBool,
}

#[derive(Deserialize, Serialize)]
struct Pending {
    id: String,
    base: String,
    #[serde(default)]
    identity_version: u8,
    ranges: Vec<Range>,
    backfill: bool,
}

#[derive(Deserialize, Serialize)]
struct Active {
    generation: String,
    previous: Option<String>,
}

pub const SEED: &str = "catalogue-coverage.json";

fn store(cfg: &Config) -> PathBuf {
    std::env::var_os("DLFILTER_CATALOGUE_STORE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| cfg.data.join(".dlfilter"))
}

fn pointer(cfg: &Config) -> Result<Option<Active>> {
    let root = store(cfg);
    let read = |name| -> Result<Active> {
        let pointer: Active = serde_json::from_slice(&fs::read(root.join(name))?)?;
        generation(cfg, &pointer.generation)?;
        if let Some(id) = &pointer.previous {
            generation(cfg, id)?;
        }
        Ok(pointer)
    };
    match read("active.json") {
        Ok(active) => Ok(Some(active)),
        Err(error) if !root.join("active.json").exists() => {
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            {
                Ok(None)
            } else {
                Err(error)
            }
        }
        Err(error) => {
            eprintln!("Recovering catalogue selector: {error:#}");
            Ok(read("active.previous.json").ok())
        }
    }
}

fn generation(cfg: &Config, id: &str) -> Result<Config> {
    ensure!(
        id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid catalogue generation"
    );
    let mut next = cfg.clone();
    next.data = store(cfg).join("generations").join(id);
    Ok(next)
}

pub fn active(cfg: &Config) -> Result<Config> {
    let Some(active) = pointer(cfg)? else {
        return Ok(cfg.clone());
    };
    let candidate = generation(cfg, &active.generation)?;
    if candidate.database().is_file() {
        return Ok(candidate);
    }
    match active.previous {
        Some(id) => generation(cfg, &id),
        None => Ok(cfg.clone()),
    }
}

fn repair_selector(cfg: &Config, engine: &Engine) -> Result<()> {
    if engine.cfg.data == cfg.data {
        if store(cfg).join("active.json").exists() {
            fs::remove_file(store(cfg).join("active.json"))?;
        }
    } else {
        let id = engine
            .cfg
            .data
            .file_name()
            .and_then(|n| n.to_str())
            .context("Missing generation ID")?;
        assets::atomic(
            &store(cfg).join("active.json"),
            &serde_json::to_vec(&Active {
                generation: id.into(),
                previous: None,
            })?,
        )?;
    }
    Ok(())
}

pub fn load(cfg: &Config, force: bool) -> Result<Engine> {
    let selected = pointer(cfg)?;
    let candidate = active(cfg)?;
    match Engine::load(candidate, force) {
        Ok(engine) => {
            if let Some(state) = selected
                && generation(cfg, &state.generation)?.data != engine.cfg.data
            {
                repair_selector(cfg, &engine)?;
            }
            Ok(engine)
        }
        Err(error) => {
            let Some(state) = selected else {
                return Err(error);
            };
            let fallback = match state.previous {
                Some(id) => generation(cfg, &id)?,
                None => cfg.clone(),
            };
            let engine = Engine::load(fallback, force).context(error)?;
            repair_selector(cfg, &engine)?;
            Ok(engine)
        }
    }
}

pub fn plan(cfg: &Config, options: &Options) -> Result<Vec<Range>> {
    let cutoff = Utc::now()
        .with_timezone(&FixedOffset::east_opt(9 * 3600).unwrap())
        .date_naive()
        .pred_opt()
        .unwrap();
    let db = engine::readonly(&cfg.database())?;
    let mut horizons: BTreeMap<String, NaiveDate> = fs::read(cfg.data.join(SEED))
        .ok()
        .map(|bytes| serde_json::from_slice(&bytes))
        .transpose()?
        .unwrap_or_default();
    if db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='catalogue_horizon')",
        [],
        |r| r.get::<_, bool>(0),
    )? {
        let mut stmt = db.prepare("SELECT source,day FROM catalogue_horizon")?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (source, day) = row?;
            horizons.insert(source, day.parse()?);
        }
    }
    let columns = engine::columns(&db)?;
    let originals = if columns.iter().any(|column| column == "originalWorkno") {
        "WHERE originalWorkno IS NULL"
    } else {
        ""
    };
    let latest: Option<String> = db.query_row(
        &format!("SELECT max(substr(registDate,1,10)) FROM maniax {originals}"),
        [],
        |r| r.get(0),
    )?;
    let latest = latest
        .and_then(|date| date.parse::<NaiveDate>().ok())
        .map(|date| date.min(cutoff));
    let sources = if options.sources.is_empty() {
        SOURCES.iter().map(|s| s.to_string()).collect()
    } else {
        options.sources.clone()
    };
    let unique: BTreeSet<_> = sources.iter().collect();
    ensure!(
        unique.len() == sources.len() && sources.iter().all(|s| SOURCES.contains(&s.as_str())),
        "Invalid catalogue sources"
    );
    let mut ranges = Vec::new();
    for source in sources {
        let known = horizons.get(&source).copied();
        if let (Some(start), Some(end)) = (options.start, options.end) {
            ensure!(
                start <= end
                    && end <= cutoff
                    && start >= NaiveDate::from_ymd_opt(2000, 1, 1).unwrap(),
                "Choose a date range through yesterday in Japan"
            );
            ranges.push(Range {
                source,
                start,
                end,
                inferred: false,
                covered_through: known,
            });
        } else {
            ensure!(
                options.start.is_none() && options.end.is_none(),
                "Choose both backfill dates"
            );
            if known.is_some_and(|day| day >= cutoff) {
                continue;
            }
            let start = known
                .or(latest)
                .context("Choose an explicit backfill start date for this catalogue")?
                - chrono::Days::new(6);
            ranges.push(Range {
                source,
                start: start.max(NaiveDate::from_ymd_opt(2000, 1, 1).unwrap()),
                end: cutoff,
                inferred: known.is_none(),
                covered_through: known.or(latest),
            });
        }
    }
    Ok(ranges)
}

fn pending(cfg: &Config) -> Result<Option<Pending>> {
    match fs::read(store(cfg).join("pending.json")) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub fn discard(cfg: &Config) -> Result<()> {
    let root = store(cfg);
    let _guard = update_lock(&root)?;
    let Some(job) = pending(cfg)? else {
        return Ok(());
    };
    let active = pointer(cfg)?;
    if !active.is_some_and(|active| {
        active.generation == job.id || active.previous.as_deref() == Some(&job.id)
    }) {
        let stage = generation(cfg, &job.id)?;
        if stage.data.is_dir() {
            fs::remove_dir_all(stage.data)?;
        }
        let indexes = cfg.cache.join("search-generations").join(&job.id);
        if indexes.is_dir() {
            fs::remove_dir_all(indexes)?;
        }
    }
    fs::remove_file(root.join("pending.json"))?;
    Ok(())
}

fn update_lock(root: &Path) -> Result<fs::File> {
    fs::create_dir_all(root.join("generations")).context(
        "Catalogue storage is read-only. Configure a writable DLFILTER_CATALOGUE_STORE_DIR",
    )?;
    let guard = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join("update.lock"))?;
    fs2::FileExt::try_lock_exclusive(&guard).context("A catalogue update is already active")?;
    Ok(guard)
}

impl Updater {
    pub fn restore(&self, cfg: &Config) -> Result<()> {
        if let Some(job) = pending(cfg)? {
            if pointer(cfg)?.is_some_and(|state| state.generation == job.id) {
                fs::remove_file(store(cfg).join("pending.json"))?;
                return Ok(());
            }
            let stage = generation(cfg, &job.id)?;
            let mut progress = self.progress.lock().unwrap();
            progress.state = "paused".into();
            progress.can_discard = true;
            progress.ranges = job.ranges;
            progress.total = days(&progress.ranges);
            if stage.database().exists() {
                let db = engine::readonly(&stage.database())?;
                if let Ok((done, added, refreshed)) = counts(&db) {
                    progress.done = done;
                    progress.added = added;
                    progress.refreshed = refreshed;
                }
            }
        }
        Ok(())
    }
}

fn days(ranges: &[Range]) -> u64 {
    ranges
        .iter()
        .map(|r| (r.end - r.start).num_days() as u64 + 1)
        .sum()
}

fn counts(db: &Connection) -> rusqlite::Result<(u64, u64, u64)> {
    db.query_row(
        "SELECT count(*),coalesce(sum(added),0),coalesce(sum(refreshed),0) FROM update_days",
        [],
        |r| {
            Ok((
                r.get::<_, u32>(0)? as u64,
                r.get::<_, u32>(1)? as u64,
                r.get::<_, u32>(2)? as u64,
            ))
        },
    )
}

fn schema(db: &Connection) -> Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS catalogue_horizon(source TEXT PRIMARY KEY,day TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS update_days(source TEXT,day TEXT,added INTEGER,refreshed INTEGER,PRIMARY KEY(source,day));
        CREATE TABLE IF NOT EXISTS catalogue_days(source TEXT,day TEXT,PRIMARY KEY(source,day));")?;
    let present = engine::columns(db)?;
    for (column, kind) in [
        ("inservice", "INTEGER"),
        ("imageUrl", "TEXT"),
        ("makerId", "TEXT"),
        ("price", "INTEGER"),
        ("sexCategory", "INTEGER"),
    ] {
        if !present.iter().any(|name| name == column) {
            db.execute(
                &format!("ALTER TABLE maniax ADD COLUMN {column} {kind}"),
                [],
            )?;
        }
    }
    let indexed = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_index_list('maniax') l
          JOIN pragma_index_info(l.name) i WHERE l.partial=0 AND i.seqno=0 AND i.name='index')",
        [],
        |r| r.get::<_, bool>(0),
    )?;
    if !indexed {
        db.execute("CREATE INDEX dlfilter_update_id ON maniax([index])", [])?;
    }
    Ok(())
}

fn text(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| value.as_i64().map(|n| n.to_string()))
}

fn number(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|s| s.parse().ok()))
}

fn tokens(values: &Value, tags: bool) -> Option<String> {
    let list: Vec<String> = if let Some(array) = values.as_array() {
        let mut tokens = BTreeSet::new();
        for value in array {
            let Some(token) = text(if tags { &value["id"] } else { value }) else {
                continue;
            };
            let token = if tags { format!("{token:0>3}") } else { token };
            if token.len() <= 24
                && token
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_')
            {
                tokens.insert(token);
            }
        }
        tokens.into_iter().collect()
    } else if !tags {
        values
            .as_str()?
            .split('#')
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect()
    } else {
        return None;
    };
    Some(format!("#{}#", list.join("#")))
}

fn merge(db: &Connection, record: &Value, source: &str, day: NaiveDate) -> Result<bool> {
    let id = text(&record["id"])
        .and_then(|id| engine::product_id(&id))
        .context("Invalid feed product ID")?;
    let rowid: Option<i64> = db
        .query_row(
            "SELECT rowid FROM maniax WHERE [index]=? ORDER BY rowid LIMIT 1",
            [&id],
            |r| r.get(0),
        )
        .optional()?;
    let date = number(&record["registDate"])
        .and_then(|value| chrono::DateTime::from_timestamp(value, 0))
        .map(|date| {
            date.with_timezone(&FixedOffset::east_opt(9 * 3600).unwrap())
                .format("%Y-%m-%d %H:%M:%S")
                .to_string()
        })
        .or_else(|| {
            text(&record["registDate"]).filter(|date| {
                date.get(..10)
                    .is_some_and(|d| d.parse::<NaiveDate>().is_ok())
            })
        });
    let format = text(&record["type"]["id"]).or_else(|| text(&record["type"]));
    let image = text(&record["img"]["resizeUrl"])
        .or_else(|| text(&record["img"]["originalUrl"]))
        .map(|url| {
            if url.starts_with("//") {
                format!("https:{url}")
            } else {
                url
            }
        })
        .filter(|url| url.starts_with("https://"));
    let site = text(&record["siteId"]).filter(|s| {
        [
            "home",
            "maniax",
            "girls",
            "girls-pro",
            "books",
            "pro",
            "soft",
        ]
        .contains(&s.as_str())
    });
    if rowid.is_none() {
        db.execute("INSERT INTO maniax([index],name,description,maker,siteId,type,ageCategory,tags,options,registDate,dlCount,rate,rateCount,reviewCount)
          VALUES (?1,?1,'','',?2,'OTH',3,'','',?3,0,0,0,0)", params![id,source,day.to_string()])?;
    }
    let maker = text(&record["maker"]["name"]).or_else(|| text(&record["maker"]));
    db.execute("UPDATE maniax SET name=coalesce(?2,name),description=coalesce(?3,description),
        maker=coalesce(?4,maker),siteId=coalesce(?5,siteId),type=coalesce(?6,type),ageCategory=coalesce(?7,ageCategory),
        tags=coalesce(?8,tags),options=coalesce(?9,options),registDate=coalesce(?10,registDate),dlCount=coalesce(?11,dlCount),
        rate=coalesce(?12,rate),rateCount=coalesce(?13,rateCount),reviewCount=coalesce(?14,reviewCount),
        inservice=coalesce(?15,inservice),imageUrl=coalesce(?16,imageUrl),makerId=coalesce(?17,makerId),price=coalesce(?18,price),
        sexCategory=coalesce(?19,sexCategory) WHERE rowid=?1",
        params![rowid.unwrap_or_else(|| db.last_insert_rowid()),text(&record["name"]),text(&record["description"]),
          maker,site,format,number(&record["ageCategory"]),tokens(&record["tags"],true),
          tokens(&record["options"],false),date,number(&record["dlCount"]),number(&record["rate"]["averageStar"]),
          number(&record["rate"]["count"]),number(&record["reviewCount"]),number(&record["inservice"]),image,
          text(&record["maker"]["id"]),number(&record["price"]),number(&record["sexCategory"])])?;
    Ok(rowid.is_none())
}

fn feed(raw: Value) -> Result<Vec<Value>> {
    ensure!(
        number(&raw["meta"]["code"]) == Some(200),
        "DLsite did not confirm the catalogue day"
    );
    let products = raw["data"]["products"]
        .as_array()
        .context("Missing DLsite product listing")?;
    let mut seen = BTreeSet::new();
    let mut result = Vec::new();
    for product in products {
        let id = product["id"]
            .as_str()
            .context("Missing DLsite product ID")?;
        ensure!(
            engine::product_id(id).as_deref() == Some(id),
            "Invalid DLsite product ID"
        );
        if seen.insert(id) {
            result.push(product.clone());
        }
    }
    Ok(result)
}

async fn request(
    client: &reqwest::Client,
    db: &Connection,
    url: &str,
    locale: Option<&str>,
    stop: &AtomicBool,
) -> Result<Option<Value>> {
    for attempt in 0..3 {
        let cooldown: u32 = db.query_row(
            "SELECT max(0,retry_at-unixepoch()) FROM update_cooldown WHERE id=1",
            [],
            |r| r.get(0),
        )?;
        ensure!(
            cooldown <= 120,
            "DLsite limited requests. Resume after the cooldown."
        );
        for _ in 0..cooldown {
            if stop.load(Ordering::SeqCst) {
                return Ok(None);
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        if stop.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let request = client.get(url);
        let request = if let Some(locale) = locale {
            request.header("Cookie", format!("locale={locale}"))
        } else {
            request
        };
        match request.send().await {
            Ok(mut response) if response.status().is_success() => {
                let mut body = Vec::new();
                while let Some(chunk) = response.chunk().await? {
                    if stop.load(Ordering::SeqCst) {
                        return Ok(None);
                    }
                    ensure!(
                        body.len() + chunk.len() <= 32 * 1024 * 1024,
                        "Catalogue response is too large"
                    );
                    body.extend_from_slice(&chunk);
                }
                return Ok(Some(serde_json::from_slice(&body)?));
            }
            Ok(response) if matches!(response.status().as_u16(), 403 | 429) => {
                let wait = response
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| {
                        v.parse::<i64>().ok().or_else(|| {
                            chrono::DateTime::parse_from_rfc2822(v)
                                .ok()
                                .map(|date| date.timestamp() - Utc::now().timestamp())
                        })
                    })
                    .unwrap_or(30 << attempt)
                    .clamp(1, 86400);
                db.execute(
                    "UPDATE update_cooldown SET retry_at=unixepoch()+? WHERE id=1",
                    [wait],
                )?;
                if attempt == 2 || wait > 120 {
                    anyhow::bail!("DLsite limited requests. Resume after the cooldown.");
                }
            }
            Ok(response) if !response.status().is_server_error() || attempt == 2 => {
                anyhow::bail!("DLsite catalogue returned HTTP {}", response.status());
            }
            Err(error) if attempt == 2 => return Err(error.into()),
            _ => tokio::time::sleep(Duration::from_secs(2 << attempt)).await,
        }
    }
    unreachable!()
}

fn feed_origin() -> Result<String> {
    let origin = std::env::var("DLFILTER_CATALOGUE_FEED_ORIGIN")
        .unwrap_or_else(|_| "https://www.dlsite.com".into());
    let url = reqwest::Url::parse(&origin)?;
    ensure!(
        url.path() == "/"
            && url.query().is_none()
            && url.fragment().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && ((url.scheme() == "https" && url.host_str() == Some("www.dlsite.com"))
                || (url.scheme() == "http" && url.host_str() == Some("127.0.0.1"))),
        "Invalid catalogue feed origin"
    );
    Ok(origin.trim_end_matches('/').to_owned())
}

fn metadata(
    db: &Connection,
    dir: &Path,
    tracking_complete: bool,
) -> Result<(Value, Value, BTreeSet<String>, BTreeSet<String>)> {
    let mut genres = assets::json(&dir.join("genre_table.json"))?;
    let mut formats = assets::json(&dir.join("workformat.json"))?;
    let mut unseen_genres = BTreeSet::new();
    let mut unseen_formats = BTreeSet::new();
    let mut stmt = db.prepare(if tracking_complete {
        "SELECT DISTINCT m.tags,m.type FROM update_records r CROSS JOIN maniax m ON m.[index]=r.id"
    } else {
        "SELECT DISTINCT tags,type FROM maniax"
    })?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        for id in row
            .get::<_, Option<String>>(0)?
            .unwrap_or_default()
            .split('#')
        {
            if id.len() == 3 && id.bytes().all(|b| b.is_ascii_digit()) && genres.get(id).is_none() {
                unseen_genres.insert(id.to_owned());
                genres[id] =
                    serde_json::json!({"name":{"ja_JP":id},"category":{"ja_JP":"Other"},"count":0});
            }
        }
        if let Some(id) = row
            .get::<_, Option<String>>(1)?
            .filter(|id| !id.is_empty() && formats.get(id).is_none())
        {
            unseen_formats.insert(id.clone());
            formats[&id] = serde_json::json!({"name":{"ja_JP":id},"category":{"ja_JP":"Other"}});
        }
    }
    Ok((genres, formats, unseen_genres, unseen_formats))
}

fn merge_labels(output: &mut Value, groups: &Value, ids: &BTreeSet<String>, locale: &str) {
    let categories: Vec<_> = match groups {
        Value::Array(values) => values.iter().collect(),
        Value::Object(values) => values.values().collect(),
        _ => return,
    };
    for category in categories {
        let Some(values) = category["values"].as_array() else {
            continue;
        };
        for value in values {
            let Some(id) = text(&value["value"]).filter(|id| ids.contains(id)) else {
                continue;
            };
            if let Some(name) = text(&value["name"]) {
                output[&id]["name"][locale] = Value::String(name);
            }
            if let Some(name) = text(&category["category_name"]) {
                output[&id]["category"][locale] = Value::String(name);
            }
        }
    }
}

pub async fn run(
    root: &Config,
    base: &Config,
    options: &Options,
    update: &Updater,
) -> Result<Option<Engine>> {
    let store = store(root);
    let _guard = update_lock(&store)?;
    let fingerprint = assets::catalogue_identity(base)?;
    let (mut job, fresh) = match pending(root)? {
        Some(job) => (job, false),
        None => {
            let ranges = plan(base, options)?;
            if ranges.is_empty() {
                update.progress.lock().unwrap().state = "current".into();
                return Ok(None);
            }
            (
                Pending {
                    id: format!("{:032x}", rand::random::<u128>()),
                    base: fingerprint.clone(),
                    identity_version: 1,
                    ranges,
                    backfill: options.start.is_some(),
                },
                true,
            )
        }
    };
    if job.identity_version == 0 && job.base == assets::fingerprint(base)? {
        job.base = fingerprint.clone();
        job.identity_version = 1;
        assets::atomic(&store.join("pending.json"), &serde_json::to_vec(&job)?)?;
    }
    ensure!(
        job.identity_version == 1 && job.base == fingerprint,
        "The catalogue changed since this update started. Discard the staged update to start again."
    );
    let next = generation(root, &job.id)?;
    {
        let mut progress = update.progress.lock().unwrap();
        progress.ranges = job.ranges.clone();
        progress.total = days(&job.ranges);
        progress.phase = "collecting".into();
        progress.can_discard = !fresh;
    }
    if fresh {
        let staging = tempfile::tempdir_in(store.join("generations"))?;
        engine::readonly(&base.database())?.backup(
            rusqlite::MAIN_DB,
            staging.path().join("works.sqlite"),
            None,
        )?;
        for name in ASSETS {
            fs::copy(base.data.join(name), staging.path().join(name))?;
        }
        if base.data.join(SEED).is_file() {
            fs::copy(base.data.join(SEED), staging.path().join(SEED))?;
        }
        let db = Connection::open(staging.path().join("works.sqlite"))?;
        schema(&db)?;
        db.execute("DELETE FROM update_days", [])?;
        db.execute_batch(
            "DROP TABLE IF EXISTS update_records; DROP TABLE IF EXISTS update_cooldown; DROP TABLE IF EXISTS update_tracking;",
        )?;
        drop(db);
        fs::rename(staging.path(), &next.data)?;
        assets::atomic(&store.join("pending.json"), &serde_json::to_vec(&job)?)?;
    }
    let mut db = Connection::open(next.database())?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS update_cooldown(id INTEGER PRIMARY KEY, retry_at INTEGER NOT NULL);
        INSERT OR IGNORE INTO update_cooldown VALUES (1,0);
        CREATE TABLE IF NOT EXISTS update_records(id TEXT PRIMARY KEY);")?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS update_tracking(id INTEGER PRIMARY KEY, complete INTEGER NOT NULL);
        INSERT OR IGNORE INTO update_tracking
        SELECT 1, NOT EXISTS(SELECT 1 FROM update_days WHERE added+refreshed>0);")?;
    let tracking_complete =
        db.query_row("SELECT complete FROM update_tracking WHERE id=1", [], |r| {
            r.get::<_, bool>(0)
        })?;
    {
        let (done, added, refreshed) = counts(&db)?;
        let mut progress = update.progress.lock().unwrap();
        progress.done = done;
        progress.added = added;
        progress.refreshed = refreshed;
        progress.can_discard = true;
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .user_agent("DLFilter catalogue updater")
        .build()?;
    let origin = feed_origin()?;
    for range in &job.ranges {
        for day in range.start.iter_days().take_while(|day| *day <= range.end) {
            if update.stop.load(Ordering::SeqCst) {
                return Ok(None);
            }
            let date = day.to_string();
            if db.query_row(
                "SELECT EXISTS(SELECT 1 FROM update_days WHERE source=? AND day=?)",
                params![range.source, date],
                |r| r.get::<_, bool>(0),
            )? {
                continue;
            }
            let url = format!("{origin}/{}/new/work/api?date={date}", range.source);
            let Some(raw) = request(&client, &db, &url, None, &update.stop).await? else {
                return Ok(None);
            };
            let rows = feed(raw)?;
            let tx = db.transaction()?;
            let mut added = 0;
            for row in &rows {
                added += usize::from(merge(&tx, row, &range.source, day)?);
                tx.execute(
                    "INSERT OR IGNORE INTO update_records VALUES (?)",
                    [row["id"].as_str().context("Missing product ID")?],
                )?;
            }
            tx.execute(
                "INSERT INTO update_days VALUES(?,?,?,?)",
                params![
                    range.source,
                    date,
                    added as i64,
                    (rows.len() - added) as i64
                ],
            )?;
            tx.execute(
                "INSERT OR IGNORE INTO catalogue_days VALUES (?,?)",
                params![range.source, date],
            )?;
            tx.commit()?;
            {
                let mut progress = update.progress.lock().unwrap();
                progress.done += 1;
                progress.added += added as u64;
                progress.refreshed += (rows.len() - added) as u64;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        if !job.backfill {
            db.execute("INSERT INTO catalogue_horizon VALUES (?,?) ON CONFLICT(source) DO UPDATE SET day=max(day,excluded.day)",
                params![range.source,range.end.to_string()])?;
        }
    }
    if update.stop.load(Ordering::SeqCst) {
        return Ok(None);
    }
    update.progress.lock().unwrap().phase = "preparing".into();
    engine::readonly(&next.database())?
        .query_row("PRAGMA quick_check", [], |row| row.get::<_, String>(0))
        .and_then(|check| {
            if check == "ok" {
                Ok(())
            } else {
                Err(rusqlite::Error::InvalidQuery)
            }
        })
        .context("Invalid staged catalogue")?;
    let (mut genres, mut formats, unseen_genres, unseen_formats) =
        metadata(&db, &next.data, tracking_complete)?;
    if !unseen_genres.is_empty() || !unseen_formats.is_empty() {
        let sources: BTreeSet<_> = job.ranges.iter().map(|r| r.source.as_str()).collect();
        for source in sources {
            for locale in ["ja_JP", "en_US", "zh_CN", "zh_TW"] {
                if update.stop.load(Ordering::SeqCst) {
                    return Ok(None);
                }
                let url = format!("{origin}/{source}/fs/=/api_access/1");
                let value = match request(&client, &db, &url, Some(locale), &update.stop).await {
                    Ok(Some(value)) => value,
                    Ok(None) => return Ok(None),
                    Err(error) => {
                        let limited = db.query_row(
                            "SELECT retry_at>unixepoch() FROM update_cooldown WHERE id=1",
                            [],
                            |row| row.get::<_, bool>(0),
                        )?;
                        if limited {
                            return Err(error);
                        }
                        eprintln!("Catalogue labels unavailable for {source} {locale}: {error:#}");
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        continue;
                    }
                };
                merge_labels(&mut genres, &value["genre_all"], &unseen_genres, locale);
                merge_labels(
                    &mut formats,
                    &value["worktype_all"],
                    &unseen_formats,
                    locale,
                );
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
    }
    assets::atomic(
        &next.data.join("genre_table.json"),
        &serde_json::to_vec(&genres)?,
    )?;
    assets::atomic(
        &next.data.join("workformat.json"),
        &serde_json::to_vec(&formats)?,
    )?;
    drop(db);
    let ready = Engine::load(next, false)?;
    if update.stop.load(Ordering::SeqCst) {
        return Ok(None);
    }
    ensure!(
        assets::catalogue_identity(base)? == job.base,
        "The catalogue changed during the update"
    );
    let old_pointer = pointer(root)?;
    let previous = old_pointer.as_ref().map(|state| state.generation.clone());
    if let Some(prior) = &old_pointer {
        assets::atomic(
            &store.join("active.previous.json"),
            &serde_json::to_vec(&Active {
                generation: prior.generation.clone(),
                previous: None,
            })?,
        )?;
    }
    assets::atomic(
        &store.join("active.json"),
        &serde_json::to_vec(&Active {
            generation: job.id,
            previous,
        })?,
    )?;
    let _ = fs::remove_file(store.join("pending.json"));
    if let Some(obsolete) = old_pointer.and_then(|state| state.previous)
        && let Ok(old) = generation(root, &obsolete)
    {
        let _ = fs::remove_dir_all(old.data);
        let _ = fs::remove_dir_all(root.cache.join("search-generations").join(obsolete));
    }
    Ok(Some(ready))
}
