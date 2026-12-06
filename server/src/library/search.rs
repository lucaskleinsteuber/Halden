//! Searching an account's photos: in plain words (what a photo shows, through its search
//! vector), in the text read in it and its title and description, and by filters (people, place,
//! time, kind, favourites). Words and text are searched separately and their rankings merged
//! (reciprocal rank fusion): a receipt with "invoice" printed on it and a photo that looks like
//! an invoice both come first. Words in quotes are looked for in the text only.
//!
//! An account's vectors are kept in memory while it searches (50,000 photos with SigLIP 2 take
//! about 150 MB) and let go of after half an hour without a search; new vectors are read in at
//! the next search.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use sqlx::Row;

use crate::db::Db;

/// The most results a search gives.
pub const MAX_RESULTS: usize = 1000;
/// The most people one search can ask for.
pub const MAX_PEOPLE: usize = 10;
/// The longest search, in characters.
pub const MAX_QUERY: usize = 500;
/// Rankings are merged with this constant (the usual one for reciprocal rank fusion).
const FUSION_K: f32 = 60.0;
/// Each kind of search contributes at most this many candidates.
const CANDIDATES: usize = 2000;

/// What to look for. Everything given must hold; a search with only filters lists the photos
/// that pass them, newest first.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    /// Plain words ("dog on the beach"); words in "quotes" only in the text of the photos.
    #[serde(default)]
    pub q: String,
    /// People who must all be in the photo (ids).
    #[serde(default)]
    pub people: Vec<String>,
    /// Taken within this circle.
    pub place: Option<Place>,
    /// Taken at or after (ms since 1970).
    pub from: Option<i64>,
    /// Taken before.
    pub to: Option<i64>,
    /// Any of these kinds (see [`KINDS`]).
    #[serde(default)]
    pub kinds: Vec<String>,
    /// Only favourites.
    #[serde(default)]
    pub favorite: bool,
    /// At most this many results (standard and most: 1000).
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Place {
    pub lat: f64,
    pub lon: f64,
    pub radius_m: f64,
}

/// The kinds a search can be narrowed to.
pub const KINDS: &[&str] = &[
    "photo",
    "video",
    "live",
    "burst",
    "selfie",
    "panorama",
    "screenshot",
    "document",
    "slowmo",
    "timelapse",
    "cinematic",
    "spatial",
    "screen_recording",
];

impl Query {
    /// What is wrong with it, for the device.
    pub fn check(&self) -> Result<(), String> {
        if self.q.chars().count() > MAX_QUERY {
            return Err(format!("search for at most {MAX_QUERY} characters"));
        }
        if self.people.len() > MAX_PEOPLE {
            return Err(format!("search for at most {MAX_PEOPLE} people at once"));
        }
        if let Some(place) = self.place
            && (!(-90.0..=90.0).contains(&place.lat)
                || !(-180.0..=180.0).contains(&place.lon)
                || !(1.0..=20_000_000.0).contains(&place.radius_m))
        {
            return Err("the place is not on Earth".into());
        }
        if let Some(kind) = self.kinds.iter().find(|k| !KINDS.contains(&k.as_str())) {
            return Err(format!("unknown kind {kind:?}"));
        }
        if self.limit == Some(0) {
            return Err("ask for at least one result".into());
        }
        Ok(())
    }

    /// The plain words (outside quotes), if any.
    pub fn words(&self) -> Option<String> {
        let words = split(&self.q).0;
        (!words.trim().is_empty()).then_some(words)
    }
}

/// The query's words outside quotes, and the quoted phrases.
fn split(q: &str) -> (String, Vec<String>) {
    let mut words = String::new();
    let mut quoted = Vec::new();
    for (i, part) in q.split('"').enumerate() {
        if i % 2 == 1 {
            if !part.trim().is_empty() {
                quoted.push(part.trim().to_owned());
            }
        } else {
            words.push_str(part);
            words.push(' ');
        }
    }
    (
        words.split_whitespace().collect::<Vec<_>>().join(" "),
        quoted,
    )
}

/// One photo found.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub id: String,
    /// The line of text in it that matched, if the text did.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// An account's vectors of one model, as one block of numbers.
struct Vectors {
    ids: Vec<String>,
    positions: HashMap<String, usize>,
    values: Vec<f32>,
    dims: usize,
    /// The newest row read.
    last_row: i64,
    used: Instant,
}

type ByAccount = HashMap<(String, String), Arc<Mutex<Vectors>>>;

/// How close a photo's vector must be to the words' for a match. A photo near the best match
/// is kept a little under `min`: "dog on a leash" scores a dog without a leash lower than "dog"
/// would, yet it is the photo meant. Never under `floor`, so a search for something the library
/// doesn't have finds nothing rather than whatever comes closest.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Threshold {
    pub min: f32,
    pub floor: f32,
}

impl Threshold {
    /// Share of the best score a photo near it needs.
    pub const NEAR_BEST: f32 = 0.8;

    /// The lowest score kept when the best photo scored `best`.
    pub fn cutoff(self, best: f32) -> f32 {
        self.min.min(self.floor.max(best * Self::NEAR_BEST))
    }
}

/// Search vectors in memory, per account and model; and how fast photos become searchable.
#[derive(Clone, Default)]
pub struct Index {
    vectors: Arc<Mutex<ByAccount>>,
    /// Seconds one photo takes to become searchable, smoothed (`None`: not measured yet).
    pace: Arc<Mutex<Option<f64>>>,
}

impl Index {
    /// Notes that `photos` became searchable in `took`.
    pub fn note_pace(&self, photos: usize, took: Duration) {
        if photos == 0 {
            return;
        }
        let each = took.as_secs_f64() / photos as f64;
        if let Ok(mut pace) = self.pace.lock() {
            *pace = Some(pace.map_or(each, |old| old * 0.8 + each * 0.2));
        }
    }

    /// Seconds one photo takes, if measured.
    pub fn pace(&self) -> Option<f64> {
        self.pace.lock().ok().and_then(|pace| *pace)
    }

    /// Lets go of accounts that haven't searched for `idle`.
    pub fn close_idle(&self, idle: Duration) {
        let Ok(mut all) = self.vectors.lock() else {
            return;
        };
        all.retain(|_, vectors| {
            vectors
                .lock()
                .map(|v| v.used.elapsed() < idle)
                .unwrap_or(false)
        });
    }

    /// The account's vectors of `model`, brought up to date: only rows newer than the last read
    /// are fetched (a vector made again gets a new row).
    async fn refreshed(
        &self,
        db: &Db,
        user_id: &str,
        model: &str,
    ) -> Result<Arc<Mutex<Vectors>>, sqlx::Error> {
        let entry = {
            let mut all = self.vectors.lock().expect("search index poisoned");
            all.entry((user_id.to_owned(), model.to_owned()))
                .or_insert_with(|| {
                    Arc::new(Mutex::new(Vectors {
                        ids: Vec::new(),
                        positions: HashMap::new(),
                        values: Vec::new(),
                        dims: 0,
                        last_row: 0,
                        used: Instant::now(),
                    }))
                })
                .clone()
        };
        let last_row = entry.lock().expect("poisoned").last_row;
        let rows = sqlx::query(
            "SELECT id, asset_id, embedding FROM asset_vectors \
             WHERE user_id = ? AND model = ? AND kind = 'photo' AND id > ? ORDER BY id",
        )
        .bind(user_id)
        .bind(model)
        .bind(last_row)
        .fetch_all(db.read())
        .await?;
        if rows.is_empty() {
            return Ok(entry);
        }
        let target = entry.clone();
        tokio::task::spawn_blocking(move || {
            let mut vectors = target.lock().expect("poisoned");
            for row in rows {
                let row_id: i64 = row.get(0);
                let asset: String = row.get(1);
                let blob: Vec<u8> = row.get(2);
                let vector = crate::ai::embed::from_blob(&blob);
                vectors.last_row = vectors.last_row.max(row_id);
                if vectors.dims == 0 {
                    vectors.dims = vector.len();
                }
                if vector.len() != vectors.dims || vector.is_empty() {
                    continue;
                }
                let dims = vectors.dims;
                match vectors.positions.get(&asset).copied() {
                    Some(at) => vectors.values[at * dims..(at + 1) * dims].copy_from_slice(&vector),
                    None => {
                        let at = vectors.ids.len();
                        vectors.ids.push(asset.clone());
                        vectors.positions.insert(asset, at);
                        vectors.values.extend_from_slice(&vector);
                    }
                }
            }
        })
        .await
        .map_err(|_| sqlx::Error::PoolClosed)?;
        Ok(entry)
    }

    /// The photos whose vectors score at least `min` against `query`, best first.
    pub async fn nearest(
        &self,
        db: &Db,
        user_id: &str,
        model: &str,
        query: &[f32],
        threshold: Threshold,
        limit: usize,
    ) -> Result<Vec<(String, f32)>, sqlx::Error> {
        let entry = self.refreshed(db, user_id, model).await?;
        let query = query.to_vec();
        let result = tokio::task::spawn_blocking(move || {
            let mut vectors = entry.lock().expect("poisoned");
            vectors.used = Instant::now();
            if query.len() != vectors.dims {
                return Vec::new();
            }
            let mut scored: Vec<(f32, usize)> = vectors
                .values
                .chunks_exact(vectors.dims)
                .enumerate()
                .filter_map(|(at, row)| {
                    let score: f32 = row.iter().zip(&query).map(|(a, b)| a * b).sum();
                    (score >= threshold.floor).then_some((score, at))
                })
                .collect();
            scored.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
            if let Some(&(best, _)) = scored.first() {
                let cutoff = threshold.cutoff(best);
                scored.retain(|(score, _)| *score >= cutoff);
            }
            scored.truncate(limit);
            scored
                .into_iter()
                .map(|(score, at)| (vectors.ids[at].clone(), score))
                .collect()
        })
        .await
        .unwrap_or_default();
        Ok(result)
    }

    /// Runs `work` with the account's vectors of `model` at hand (on a blocking thread, without
    /// copying them): e.g. to find series of similar photos.
    pub async fn with_vectors<T, F>(
        &self,
        db: &Db,
        user_id: &str,
        model: &str,
        work: F,
    ) -> Result<T, sqlx::Error>
    where
        T: Send + 'static,
        F: FnOnce(&VectorView) -> T + Send + 'static,
    {
        let entry = self.refreshed(db, user_id, model).await?;
        tokio::task::spawn_blocking(move || {
            let mut vectors = entry.lock().expect("poisoned");
            vectors.used = Instant::now();
            work(&VectorView { vectors: &vectors })
        })
        .await
        .map_err(|_| sqlx::Error::PoolClosed)
    }
}

/// The vectors of one account and model, to look up by photo.
pub struct VectorView<'a> {
    vectors: &'a Vectors,
}

impl VectorView<'_> {
    /// The photo's vector, if it has one.
    pub fn get(&self, asset_id: &str) -> Option<&[f32]> {
        let at = *self.vectors.positions.get(asset_id)?;
        let dims = self.vectors.dims;
        self.vectors.values.get(at * dims..(at + 1) * dims)
    }
}

/// The terms the text search looks for: quoted phrases whole, the other words one by one.
/// The text index works on three letters at a time, so shorter words are left out.
fn text_terms(words: &str, quoted: &[String]) -> Vec<String> {
    let mut terms: Vec<String> = quoted
        .iter()
        .filter(|p| p.chars().count() >= 3)
        .cloned()
        .collect();
    terms.extend(
        words
            .split(|c: char| c.is_whitespace() || (c.is_ascii_punctuation() && c != '-'))
            .filter(|w| w.chars().count() >= 3)
            .map(str::to_owned),
    );
    terms.dedup();
    terms
}

/// An FTS5 query that wants all terms (each as a phrase, so nothing in it is an operator).
fn match_expression(terms: &[String]) -> String {
    terms
        .iter()
        .map(|t| format!("\"{}\"", t.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" AND ")
}

/// Lower case without accents, for finding the line that matched.
fn folded(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            other => other,
        })
        .collect()
}

/// The line holding the most terms.
fn matching_line(text: &str, terms: &[String]) -> Option<String> {
    let terms: Vec<String> = terms.iter().map(|t| folded(t)).collect();
    text.lines()
        .map(|line| {
            let line_folded = folded(line);
            let count = terms
                .iter()
                .filter(|t| line_folded.contains(t.as_str()))
                .count();
            (count, line)
        })
        .filter(|(count, _)| *count > 0)
        .max_by_key(|(count, _)| *count)
        .map(|(_, line)| line.trim().to_owned())
}

/// Photos whose text, title or description holds all terms, best first, with the line that
/// matched.
async fn text_matches(
    db: &Db,
    user_id: &str,
    terms: &[String],
) -> Result<Vec<(String, Option<String>)>, sqlx::Error> {
    if terms.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query(
        "SELECT t.asset_id, t.text FROM asset_text_index \
         JOIN asset_text t ON t.id = asset_text_index.rowid \
         WHERE asset_text_index MATCH ?1 AND t.user_id = ?2 \
         ORDER BY bm25(asset_text_index) LIMIT ?3",
    )
    .bind(match_expression(terms))
    .bind(user_id)
    .bind(CANDIDATES as i64)
    .fetch_all(db.read())
    .await?;
    let mut found: Vec<(String, Option<String>)> = rows
        .into_iter()
        .map(|row| {
            let text: String = row.get(1);
            (row.get(0), matching_line(&text, terms))
        })
        .collect();
    // Titles and descriptions (few per account; a scan is quick).
    let mut sql = String::from(
        "SELECT id, coalesce(title, '') || char(10) || coalesce(description, '') FROM assets \
         WHERE user_id = ? AND deleted_at IS NULL AND (title IS NOT NULL OR description IS NOT NULL)",
    );
    for _ in terms {
        sql.push_str(
            " AND (coalesce(title, '') || ' ' || coalesce(description, '')) LIKE ? ESCAPE '\\'",
        );
    }
    sql.push_str(" ORDER BY taken_at DESC LIMIT ?");
    // Audited: only fixed pieces are joined; every value is bound.
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql.as_str())).bind(user_id);
    for term in terms {
        let escaped = term
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        query = query.bind(format!("%{escaped}%"));
    }
    let seen: HashSet<String> = found.iter().map(|(id, _)| id.clone()).collect();
    for row in query.bind(CANDIDATES as i64).fetch_all(db.read()).await? {
        let id: String = row.get(0);
        if !seen.contains(&id) {
            let text: String = row.get(1);
            found.push((id, matching_line(&text, terms)));
        }
    }
    Ok(found)
}

/// The SQL condition for one kind.
fn kind_condition(kind: &str) -> &'static str {
    match kind {
        "photo" => "a.kind = 'photo'",
        "video" => "a.kind = 'video'",
        "live" => {
            "EXISTS (SELECT 1 FROM asset_files f WHERE f.asset_id = a.id AND f.role = 'paired_video')"
        }
        "burst" => "(a.kind = 'photo' AND a.burst_id IS NOT NULL)",
        "selfie" => "a.capture_mode = 'selfie'",
        "panorama" => "a.capture_mode = 'panorama'",
        "screenshot" => "a.capture_mode = 'screenshot'",
        "document" => "a.capture_mode = 'document'",
        "slowmo" => "a.capture_mode = 'slowmo'",
        "timelapse" => "a.capture_mode = 'timelapse'",
        "cinematic" => "a.capture_mode = 'cinematic'",
        "spatial" => "a.capture_mode = 'spatial'",
        "screen_recording" => "a.capture_mode = 'screen_recording'",
        _ => "0",
    }
}

/// Photos of the account that pass the filters: of `among` (in any order), or all of them
/// newest first when `among` is `None`.
async fn passing(
    db: &Db,
    user_id: &str,
    query: &Query,
    among: Option<&[String]>,
    limit: usize,
) -> Result<Vec<String>, sqlx::Error> {
    let mut sql = String::from(
        "SELECT a.id FROM assets a WHERE a.user_id = ? AND a.deleted_at IS NULL \
         AND a.trashed_at IS NULL AND a.hidden_at IS NULL",
    );
    if among.is_some() {
        sql.push_str(" AND a.id IN (SELECT value FROM json_each(?))");
    }
    for _ in &query.people {
        sql.push_str(
            " AND EXISTS (SELECT 1 FROM faces f WHERE f.asset_id = a.id AND f.person_id = ?)",
        );
    }
    if query.from.is_some() {
        sql.push_str(" AND a.taken_at >= ?");
    }
    if query.to.is_some() {
        sql.push_str(" AND a.taken_at < ?");
    }
    if query.favorite {
        sql.push_str(" AND a.favorite_at IS NOT NULL");
    }
    if !query.kinds.is_empty() {
        let any: Vec<&str> = query.kinds.iter().map(|k| kind_condition(k)).collect();
        sql.push_str(&format!(" AND ({})", any.join(" OR ")));
    }
    let bounds = query.place.map(|place| {
        // A box around the circle first (uses the index), then the exact distance below.
        let lat_delta = place.radius_m / 111_320.0;
        let lon_delta = place.radius_m / (111_320.0 * place.lat.to_radians().cos().max(0.01));
        (place, lat_delta, lon_delta)
    });
    if bounds.is_some() {
        sql.push_str(
            " AND a.latitude BETWEEN ? AND ? AND a.longitude BETWEEN ? AND ? \
             AND a.latitude IS NOT NULL",
        );
    }
    sql.push_str(" ORDER BY a.taken_at DESC, a.id");
    if among.is_none() && bounds.is_none() {
        sql.push_str(" LIMIT ?");
    }
    // Audited: only fixed pieces (from `kind_condition`) are joined; every value is bound.
    let mut q = sqlx::query(sqlx::AssertSqlSafe(sql.as_str())).bind(user_id);
    if let Some(among) = among {
        q = q.bind(serde_json::to_string(among).unwrap_or_else(|_| "[]".into()));
    }
    for person in &query.people {
        q = q.bind(person);
    }
    if let Some(from) = query.from {
        q = q.bind(from);
    }
    if let Some(to) = query.to {
        q = q.bind(to);
    }
    if let Some((place, lat_delta, lon_delta)) = bounds {
        q = q
            .bind(place.lat - lat_delta)
            .bind(place.lat + lat_delta)
            .bind(place.lon - lon_delta)
            .bind(place.lon + lon_delta);
    }
    if among.is_none() && bounds.is_none() {
        q = q.bind(limit as i64);
    }
    let rows = q.fetch_all(db.read()).await?;
    if let Some((place, _, _)) = bounds {
        // The exact circle: needs the coordinates.
        let ids: Vec<String> = rows.iter().map(|row| row.get(0)).collect();
        let located: Vec<(String, f64, f64)> = sqlx::query_as(
            "SELECT id, latitude, longitude FROM assets \
             WHERE id IN (SELECT value FROM json_each(?)) ORDER BY taken_at DESC, id",
        )
        .bind(serde_json::to_string(&ids).unwrap_or_else(|_| "[]".into()))
        .fetch_all(db.read())
        .await?;
        return Ok(located
            .into_iter()
            .filter(|(_, lat, lon)| distance_m(place.lat, place.lon, *lat, *lon) <= place.radius_m)
            .map(|(id, _, _)| id)
            .take(if among.is_some() { usize::MAX } else { limit })
            .collect());
    }
    Ok(rows.into_iter().map(|row| row.get(0)).collect())
}

/// Great-circle distance in metres.
fn distance_m(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let dp = (lat2 - lat1).to_radians();
    let dl = (lon2 - lon1).to_radians();
    let a = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    6_371_000.0 * 2.0 * a.sqrt().atan2((1.0 - a).sqrt())
}

/// Merges rankings: each list adds 1 / (k + rank) for the photos in it.
fn fuse(lists: &[Vec<String>]) -> Vec<String> {
    let mut scores: HashMap<&str, f32> = HashMap::new();
    let mut first_seen: HashMap<&str, usize> = HashMap::new();
    let mut order = 0;
    for list in lists {
        for (rank, id) in list.iter().enumerate() {
            *scores.entry(id).or_default() += 1.0 / (FUSION_K + rank as f32 + 1.0);
            first_seen.entry(id).or_insert_with(|| {
                order += 1;
                order
            });
        }
    }
    let mut fused: Vec<&str> = scores.keys().copied().collect();
    fused.sort_by(|a, b| {
        scores[b]
            .total_cmp(&scores[a])
            .then(first_seen[a].cmp(&first_seen[b]))
    });
    fused.into_iter().map(str::to_owned).collect()
}

/// What a search found.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub results: Vec<Hit>,
    /// False when the words could only be looked for in the text (no search model yet).
    pub understood: bool,
}

/// Runs a search. `vector` is the plain words' search vector (`None`: no search model, the
/// words are looked for in the text only), with its model and the score a match needs.
pub async fn run(
    db: &Db,
    index: &Index,
    user_id: &str,
    query: &Query,
    vector: Option<(&str, &[f32], Threshold)>,
) -> Result<Found, sqlx::Error> {
    let limit = query.limit.unwrap_or(MAX_RESULTS).min(MAX_RESULTS);
    let (words, quoted) = split(&query.q);
    if words.is_empty() && quoted.is_empty() {
        let ids = passing(db, user_id, query, None, limit).await?;
        return Ok(Found {
            results: ids.into_iter().map(|id| Hit { id, text: None }).collect(),
            understood: true,
        });
    }
    let mut lists = Vec::new();
    let mut lines: HashMap<String, String> = HashMap::new();
    let terms = text_terms(&words, &quoted);
    let by_text = text_matches(db, user_id, &terms).await?;
    if !by_text.is_empty() {
        for (id, line) in &by_text {
            if let Some(line) = line {
                lines.insert(id.clone(), line.clone());
            }
        }
        lists.push(by_text.into_iter().map(|(id, _)| id).collect::<Vec<_>>());
    }
    // Quoted phrases only in the text: the words' vector would find look-alikes too.
    let understood = vector.is_some() || words.is_empty();
    if quoted.is_empty()
        && let Some((model, vector, threshold)) = vector
    {
        let near = index
            .nearest(db, user_id, model, vector, threshold, CANDIDATES)
            .await?;
        lists.push(near.into_iter().map(|(id, _)| id).collect());
    }
    let fused = fuse(&lists);
    if fused.is_empty() {
        return Ok(Found {
            results: Vec::new(),
            understood,
        });
    }
    let allowed: HashSet<String> = passing(db, user_id, query, Some(&fused), limit)
        .await?
        .into_iter()
        .collect();
    let results = fused
        .into_iter()
        .filter(|id| allowed.contains(id))
        .take(limit)
        .map(|id| {
            let text = lines.remove(&id);
            Hit { id, text }
        })
        .collect();
    Ok(Found {
        results,
        understood,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_go_to_the_text_only() {
        let (words, quoted) = split(r#"dog "Stromrechnung 2026" beach "#);
        assert_eq!(words, "dog beach");
        assert_eq!(quoted, ["Stromrechnung 2026"]);
        assert_eq!(split("\"unclosed").1, ["unclosed"]);
        assert_eq!(
            text_terms("an invoice, from Köln", &quoted),
            ["Stromrechnung 2026", "invoice", "from", "Köln"]
        );
        assert_eq!(match_expression(&["a\"b".into()]), r#""a""b""#);
    }

    #[test]
    fn rankings_are_merged() {
        let fused = fuse(&[
            vec!["a".into(), "b".into(), "c".into()],
            vec!["c".into(), "d".into()],
        ]);
        // c is in both lists, so it wins; then by rank, a tie going to the first list.
        assert_eq!(fused, ["c", "a", "b", "d"]);
    }

    #[test]
    fn finds_the_line_that_matched() {
        let text = "Stadtwerke Köln\nStromrechnung Dezember\nBetrag 84,50";
        assert_eq!(
            matching_line(text, &["rechnung".into()]).as_deref(),
            Some("Stromrechnung Dezember")
        );
        assert_eq!(
            matching_line(text, &["koln".into()]).as_deref(),
            Some("Stadtwerke Köln")
        );
        assert_eq!(matching_line(text, &["nothing".into()]), None);
    }

    #[test]
    fn queries_are_checked() {
        assert!(Query::default().check().is_ok());
        let long = Query {
            q: "x".repeat(MAX_QUERY + 1),
            ..Query::default()
        };
        assert!(long.check().is_err());
        let kind = Query {
            kinds: vec!["holograms".into()],
            ..Query::default()
        };
        assert!(kind.check().is_err());
        let place = Query {
            place: Some(Place {
                lat: 91.0,
                lon: 0.0,
                radius_m: 100.0,
            }),
            ..Query::default()
        };
        assert!(place.check().is_err());
        assert_eq!(
            Query {
                q: r#""only text""#.into(),
                ..Query::default()
            }
            .words(),
            None
        );
    }

    #[test]
    fn photos_near_the_best_are_kept_a_little_lower() {
        let threshold = Threshold {
            min: 0.075,
            floor: 0.06,
        };
        // A good match: only `min` counts.
        assert_eq!(threshold.cutoff(0.2), 0.075);
        // The best is under `min`: photos near it come too, but never under `floor`.
        assert!((threshold.cutoff(0.07) - 0.06).abs() < 1e-6);
        assert!((threshold.cutoff(0.09) - 0.072).abs() < 1e-6);
        // With `floor` at `min` the rule is off.
        let off = Threshold {
            min: 0.245,
            floor: 0.245,
        };
        assert_eq!(off.cutoff(0.25), 0.245);
        assert_eq!(off.cutoff(0.1), 0.245);
    }

    #[test]
    fn distances_on_earth() {
        // Cologne cathedral to Bonn: about 25 km.
        let d = distance_m(50.9413, 6.9583, 50.7374, 7.0982);
        assert!((d - 24_800.0).abs() < 1000.0, "{d}");
    }
}
