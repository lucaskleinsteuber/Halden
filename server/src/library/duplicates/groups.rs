//! Duplicates and similar photos as the owner sees them: groups of photos, the one to keep
//! suggested, and what it would take from the others when they are merged.
//!
//! Duplicates are the pairs the background check found, joined into groups. Similar photos are
//! series: photos taken within 90 seconds of each other that show nearly the same (by their search
//! vectors, or their fingerprints without a search model). Time is only used for series, never
//! for duplicates: a copy from a messenger carries another date.

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use sqlx::{Row, SqliteConnection};

use super::look::{self, GRID, Rect};
use crate::db::Db;

/// Photos shown in the lists: not in the trash, not hidden (a hidden photo stays out of sight
/// here too).
macro_rules! shown {
    ($a:literal) => {
        concat!(
            $a,
            ".deleted_at IS NULL AND ",
            $a,
            ".trashed_at IS NULL AND ",
            $a,
            ".hidden_at IS NULL"
        )
    };
}
pub(crate) use shown;

/// Two photos of a series are at most this far apart in time.
pub const SERIES_GAP_MS: i64 = 90_000;
/// How alike two photos of a series must be (search vectors).
pub const SERIES_SCORE: f32 = 0.90;
/// Photos without a known time are a series only when this alike.
pub const SERIES_SCORE_UNTIMED: f32 = 0.95;
/// Without a search model: the most bits the fingerprints of a series may differ in.
pub const SERIES_HASH_DISTANCE: u32 = 10;
/// Photos without a known time compared with each other at most (the newest).
const MOST_UNTIMED: usize = 1000;

/// Which list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Duplicate,
    Similar,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Duplicate => "duplicate",
            Self::Similar => "similar",
        }
    }
}

/// What the lists need to know about a photo.
#[derive(Debug, Clone)]
pub(crate) struct Facts {
    pub id: String,
    /// When it was taken (corrected, if it was), and the time zone offset.
    pub time: i64,
    pub offset: Option<i64>,
    /// How sure that time is: 3 set by hand, 2 from the camera, 1 from the device, 0 the upload.
    pub date_rank: u8,
    /// Where (corrected, if it was): latitude, longitude, altitude, and where it came from.
    pub location: Option<(f64, f64, Option<f64>, &'static str)>,
    /// The owner removed the place: none is taken from a copy either.
    pub location_removed: bool,
    pub title: Option<String>,
    pub description: Option<String>,
    pub favorite: bool,
    /// A screenshot (or a photo found in one).
    pub screenshot: bool,
    /// The file names the camera that took it.
    pub camera: bool,
    pub width: Option<i64>,
    pub height: Option<i64>,
    /// Pixels of the picture itself (without borders, or the photo in a screenshot).
    pub pixels: f64,
    pub mime: Option<String>,
    pub raw: bool,
    pub bytes: i64,
    pub edited: bool,
    pub created_at: i64,
    pub albums: HashSet<String>,
    /// Faces assigned to people by hand.
    pub people: usize,
    /// A part cut out of another photo of its group.
    pub cut: bool,
}

impl Facts {
    /// The file format, for the owner: "HEIC", "JPEG", ...
    pub fn format(&self) -> &'static str {
        if self.raw {
            return "RAW";
        }
        match self.mime.as_deref() {
            Some("image/heic" | "image/heif") => "HEIC",
            Some("image/jpeg") => "JPEG",
            Some("image/png") => "PNG",
            Some("image/webp") => "WebP",
            Some("image/gif") => "GIF",
            Some("image/tiff") => "TIFF",
            Some("image/x-adobe-dng" | "image/dng") => "DNG",
            Some("image/avif") => "AVIF",
            _ => "Other",
        }
    }

    fn format_rank(&self) -> u8 {
        match self.format() {
            "RAW" | "DNG" => 6,
            "HEIC" | "AVIF" => 5,
            "TIFF" => 4,
            "PNG" => 3,
            "JPEG" => 2,
            "WebP" => 1,
            _ => 0,
        }
    }

    /// Where the file comes from, for the owner.
    pub fn origin(&self) -> &'static str {
        if self.screenshot {
            "screenshot"
        } else if self.camera {
            "camera"
        } else {
            "copy"
        }
    }
}

/// Facts of these photos of the account that are shown (others are left out).
pub(crate) async fn facts(
    conn: &mut SqliteConnection,
    user_id: &str,
    ids: &[String],
) -> Result<Vec<Facts>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let ids_json = serde_json::to_string(ids).unwrap_or_else(|_| "[]".into());
    let rows = sqlx::query(concat!(
        "SELECT a.id, a.taken_at, a.tz_offset_min, a.taken_at_source, a.edit_taken_at, \
                a.edit_tz_offset_min, a.latitude, a.longitude, a.altitude, a.edit_latitude, \
                a.edit_longitude, a.edit_altitude, a.edit_location_source, a.location_hidden, \
                a.title, a.description, a.favorite_at IS NOT NULL, a.capture_mode, \
                a.camera_make IS NOT NULL OR a.camera_model IS NOT NULL, \
                coalesce(a.width, f.width), coalesce(a.height, f.height), \
                a.created_at, a.edit_json IS NOT NULL, f.mime, coalesce(f.size, 0), \
                EXISTS (SELECT 1 FROM asset_files r WHERE r.asset_id = a.id AND r.role = 'raw'), \
                coalesce(l.rect_width * l.rect_height, 1.0), coalesce(l.region, 0) \
         FROM assets a \
         LEFT JOIN asset_files f ON f.asset_id = a.id AND f.role = 'original' \
         LEFT JOIN asset_looks l ON l.asset_id = a.id \
         WHERE a.user_id = ? AND a.id IN (SELECT value FROM json_each(?)) AND ",
        shown!("a")
    ))
    .bind(user_id)
    .bind(&ids_json)
    .fetch_all(&mut *conn)
    .await?;
    let mut albums: HashMap<String, HashSet<String>> = HashMap::new();
    for row in sqlx::query(
        "SELECT aa.asset_id, aa.album_id FROM album_assets aa JOIN albums al ON al.id = aa.album_id \
         WHERE al.deleted_at IS NULL AND aa.asset_id IN (SELECT value FROM json_each(?))",
    )
    .bind(&ids_json)
    .fetch_all(&mut *conn)
    .await?
    {
        albums
            .entry(row.get(0))
            .or_default()
            .insert(row.get::<String, _>(1));
    }
    let people: HashMap<String, i64> = sqlx::query_as(
        "SELECT asset_id, count(*) FROM faces WHERE manual = 1 AND person_id IS NOT NULL \
           AND asset_id IN (SELECT value FROM json_each(?)) GROUP BY asset_id",
    )
    .bind(&ids_json)
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .collect();
    Ok(rows
        .into_iter()
        .map(|row| {
            let id: String = row.get(0);
            let edit_taken_at: Option<i64> = row.get(4);
            let source: String = row.get(3);
            let date_rank = if edit_taken_at.is_some() {
                3
            } else {
                match source.as_str() {
                    "exif" => 2,
                    "client" => 1,
                    _ => 0,
                }
            };
            let location_removed: bool = row.get(13);
            let edited_location = match (row.get::<Option<f64>, _>(9), row.get(10)) {
                (Some(lat), Some(lon)) => {
                    let source = match row.get::<Option<String>, _>(12).as_deref() {
                        Some("estimated") => "estimated",
                        Some("device") => "device",
                        _ => "manual",
                    };
                    Some((lat, lon, row.get::<Option<f64>, _>(11), source))
                }
                _ => None,
            };
            let original_location = match (row.get::<Option<f64>, _>(6), row.get(7)) {
                (Some(lat), Some(lon)) => Some((lat, lon, row.get::<Option<f64>, _>(8), "device")),
                _ => None,
            };
            let width: Option<i64> = row.get(19);
            let height: Option<i64> = row.get(20);
            let capture_mode: Option<String> = row.get(17);
            let region: bool = row.get(27);
            let share: f64 = row.get(26);
            let pixels = width.unwrap_or(0) as f64 * height.unwrap_or(0) as f64 * share;
            Facts {
                time: edit_taken_at.unwrap_or(row.get(1)),
                offset: row.get::<Option<i64>, _>(5).or(row.get(2)),
                date_rank,
                location: if location_removed {
                    None
                } else {
                    edited_location.or(original_location)
                },
                location_removed,
                title: row
                    .get::<Option<String>, _>(14)
                    .filter(|t| !t.trim().is_empty()),
                description: row
                    .get::<Option<String>, _>(15)
                    .filter(|t| !t.trim().is_empty()),
                favorite: row.get(16),
                screenshot: capture_mode.as_deref() == Some("screenshot") || region,
                camera: row.get(18),
                width,
                height,
                pixels,
                mime: row.get(23),
                bytes: row.get(24),
                raw: row.get(25),
                edited: row.get(22),
                created_at: row.get(21),
                albums: albums.remove(&id).unwrap_or_default(),
                people: people.get(&id).copied().unwrap_or(0).max(0) as usize,
                cut: false,
                id,
            }
        })
        .collect())
}

/// Which file of a duplicate group is best to keep, best first: the whole picture before a part
/// cut out of it, the camera's own file, not a screenshot, more pixels of the picture, a better format, more bytes per pixel, edited, then
/// the one that came first.
pub(crate) fn rank_files(photos: &mut [Facts]) {
    // Within 2 % of the biggest counts as the biggest (one copy cut a sliver off).
    let biggest = photos.iter().map(|f| f.pixels).fold(0.0, f64::max);
    let size = |f: &Facts| {
        if f.pixels >= biggest * 0.98 {
            i64::MAX
        } else {
            f.pixels as i64
        }
    };
    let density = |f: &Facts| {
        let pixels = f.width.unwrap_or(0) as f64 * f.height.unwrap_or(0) as f64;
        if pixels > 0.0 {
            f.bytes as f64 / pixels
        } else {
            0.0
        }
    };
    photos.sort_by(|x, y| {
        let camera = |f: &Facts| f.camera && !f.screenshot;
        x.cut
            .cmp(&y.cut)
            .then(camera(y).cmp(&camera(x)))
            .then((!y.screenshot).cmp(&!x.screenshot))
            .then(size(y).cmp(&size(x)))
            .then(y.format_rank().cmp(&x.format_rank()))
            .then(density(y).total_cmp(&density(x)))
            .then(y.edited.cmp(&x.edited))
            .then(x.created_at.cmp(&y.created_at))
            .then(x.id.cmp(&y.id))
    });
}

/// The time `keep` should take from the others, if theirs is surer: one set by hand or by the
/// camera beats one the device or the upload gave; between times equally unsure, the earliest
/// (a copy is never older than its picture).
pub(crate) fn better_time(keep: &Facts, others: &[&Facts]) -> Option<(i64, Option<i64>)> {
    let better = |o: &&&Facts| {
        if o.date_rank != keep.date_rank {
            o.date_rank > keep.date_rank
        } else {
            keep.date_rank <= 1 && o.time + 1000 < keep.time
        }
    };
    others
        .iter()
        .filter(better)
        .max_by(|x, y| x.date_rank.cmp(&y.date_rank).then(y.time.cmp(&x.time)))
        .map(|o| (o.time, o.offset))
}

/// What `keep` takes from the others when they are merged into it.
pub(crate) fn takes(keep: &Facts, others: &[&Facts], kind: Kind) -> Vec<&'static str> {
    let mut takes = Vec::new();
    if kind == Kind::Duplicate {
        if better_time(keep, others).is_some() {
            takes.push("date");
        }
        if keep.location.is_none()
            && !keep.location_removed
            && others.iter().any(|o| o.location.is_some())
        {
            takes.push("place");
        }
        if keep.title.is_none() && others.iter().any(|o| o.title.is_some()) {
            takes.push("title");
        }
        if keep.description.is_none() && others.iter().any(|o| o.description.is_some()) {
            takes.push("description");
        }
    }
    if !keep.favorite && others.iter().any(|o| o.favorite) {
        takes.push("favorite");
    }
    if others
        .iter()
        .any(|o| o.albums.iter().any(|a| !keep.albums.contains(a)))
    {
        takes.push("albums");
    }
    if kind == Kind::Duplicate && others.iter().any(|o| o.people > 0) {
        takes.push("people");
    }
    takes
}

/// One photo of a group.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupPhoto {
    pub id: String,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub bytes: i64,
    pub format: &'static str,
    /// `camera`, `screenshot` or `copy` (a file without the camera's data).
    pub origin: &'static str,
    /// What it would take from the others if it were kept: `date`, `place`, `title`,
    /// `description`, `favorite`, `albums`, `people`.
    pub takes: Vec<&'static str>,
    /// How good the photo is, for series (sharpness, exposure, faces): higher is better.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality: Option<f32>,
}

/// A group of duplicates or a series.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    /// Stable while the group stays the same: its smallest photo id.
    pub id: String,
    /// The photos suggested to keep (one).
    pub keep: Vec<String>,
    /// One of the photos is a part cut out of another: better looked at than merged in one go.
    pub cropped: bool,
    /// Duplicates: the one to keep first, then the rest, best first. Series: in time order.
    pub photos: Vec<GroupPhoto>,
}

/// Joins pairs into groups (connected parts), each sorted, at least two photos.
fn join(pairs: &[(String, String)]) -> Vec<Vec<String>> {
    let mut index: HashMap<&str, usize> = HashMap::new();
    let mut names: Vec<&str> = Vec::new();
    for (a, b) in pairs {
        for id in [a, b] {
            index.entry(id).or_insert_with(|| {
                names.push(id);
                names.len() - 1
            });
        }
    }
    let mut parent: Vec<usize> = (0..names.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    for (a, b) in pairs {
        let (ra, rb) = (
            root(&mut parent, index[a.as_str()]),
            root(&mut parent, index[b.as_str()]),
        );
        if ra != rb {
            parent[ra.max(rb)] = ra.min(rb);
        }
    }
    let mut groups: HashMap<usize, Vec<String>> = HashMap::new();
    for (i, name) in names.iter().enumerate() {
        let r = root(&mut parent, i);
        groups.entry(r).or_default().push((*name).to_owned());
    }
    let mut groups: Vec<Vec<String>> = groups
        .into_values()
        .filter(|g| g.len() >= 2)
        .map(|mut g| {
            g.sort();
            g
        })
        .collect();
    groups.sort();
    groups
}

/// The account's duplicate pairs among shown photos, without those the owner dismissed.
async fn duplicate_pairs(db: &Db, user_id: &str) -> Result<Vec<(String, String)>, sqlx::Error> {
    sqlx::query_as(concat!(
        "SELECT p.a, p.b FROM duplicate_pairs p \
         JOIN assets x ON x.id = p.a JOIN assets y ON y.id = p.b \
         WHERE p.user_id = ? AND ",
        shown!("x"),
        " AND ",
        shown!("y"),
        " AND NOT EXISTS (SELECT 1 FROM duplicate_dismissals d \
                          WHERE d.a = p.a AND d.b = p.b AND d.kind = 'duplicate')"
    ))
    .bind(user_id)
    .fetch_all(db.read())
    .await
}

/// The account's groups of duplicates, newest first.
pub async fn duplicates(db: &Db, user_id: &str) -> Result<Vec<Group>, sqlx::Error> {
    // In a pair where one is a part of the other, the part is the one that covers less of the
    // other (`sx · sy`: how much of b a lies on).
    let cut: HashSet<String> = sqlx::query_as::<_, (String,)>(
        "SELECT CASE WHEN sx * sy < 1 THEN a ELSE b END FROM duplicate_pairs \
         WHERE user_id = ? AND cropped = 1",
    )
    .bind(user_id)
    .fetch_all(db.read())
    .await?
    .into_iter()
    .map(|(id,)| id)
    .collect();
    let groups = join(&duplicate_pairs(db, user_id).await?);
    let ids: Vec<String> = groups.iter().flatten().cloned().collect();
    let mut conn = db.read().acquire().await?;
    let mut facts: HashMap<String, Facts> = facts(&mut conn, user_id, &ids)
        .await?
        .into_iter()
        .map(|f| (f.id.clone(), f))
        .collect();
    let mut out: Vec<(i64, Group)> = Vec::new();
    for members in groups {
        let mut photos: Vec<Facts> = members.iter().filter_map(|id| facts.remove(id)).collect();
        if photos.len() < 2 {
            continue;
        }
        for photo in &mut photos {
            photo.cut = cut.contains(&photo.id);
        }
        rank_files(&mut photos);
        let newest = photos.iter().map(|p| p.time).max().unwrap_or(0);
        out.push((newest, group_of(&photos, Kind::Duplicate, None)));
    }
    out.sort_by(|x, y| y.0.cmp(&x.0).then(x.1.id.cmp(&y.1.id)));
    Ok(out.into_iter().map(|(_, g)| g).collect())
}

/// A group from its photos (in the order given; the first is suggested).
fn group_of(photos: &[Facts], kind: Kind, quality: Option<&HashMap<String, f32>>) -> Group {
    let keep = match quality {
        Some(quality) => photos
            .iter()
            .max_by(|x, y| {
                let q = |f: &Facts| quality.get(&f.id).copied().unwrap_or(f32::MIN);
                q(x).total_cmp(&q(y)).then(y.id.cmp(&x.id))
            })
            .map(|f| f.id.clone()),
        None => photos.first().map(|f| f.id.clone()),
    };
    Group {
        id: photos
            .iter()
            .map(|p| p.id.clone())
            .min()
            .unwrap_or_default(),
        keep: keep.into_iter().collect(),
        cropped: photos.iter().any(|p| p.cut),
        photos: photos
            .iter()
            .map(|photo| {
                let others: Vec<&Facts> = photos.iter().filter(|o| o.id != photo.id).collect();
                GroupPhoto {
                    id: photo.id.clone(),
                    width: photo.width,
                    height: photo.height,
                    bytes: photo.bytes,
                    format: photo.format(),
                    origin: photo.origin(),
                    takes: takes(photo, &others, kind),
                    quality: quality.and_then(|q| q.get(&photo.id).copied()),
                }
            })
            .collect(),
    }
}

/// A photo that may belong to a series.
struct SeriesPhoto {
    id: String,
    time: i64,
    timed: bool,
    burst: Option<String>,
    phash: u64,
}

/// Scores how alike two photos are (by their search vectors; `None`: one has none).
type Alike<'a> = &'a dyn Fn(&str, &str) -> Option<f32>;

/// Pairs of photos of a series, by time and how alike they are. `alike` scores two photos
/// (`None`: no vectors, use their fingerprints).
fn series_pairs(
    photos: &[SeriesPhoto],
    alike: Option<Alike>,
    skip: &HashSet<(String, String)>,
) -> Vec<(String, String)> {
    let ordered = |a: &str, b: &str| {
        if a < b {
            (a.to_owned(), b.to_owned())
        } else {
            (b.to_owned(), a.to_owned())
        }
    };
    let same_burst = |x: &SeriesPhoto, y: &SeriesPhoto| x.burst.is_some() && x.burst == y.burst;
    let mut pairs = Vec::new();
    let timed: Vec<&SeriesPhoto> = photos.iter().filter(|p| p.timed).collect();
    for (i, x) in timed.iter().enumerate() {
        for y in &timed[i + 1..] {
            if y.time - x.time > SERIES_GAP_MS {
                break;
            }
            if same_burst(x, y) {
                continue;
            }
            let close = match alike {
                Some(alike) => alike(&x.id, &y.id).is_some_and(|s| s >= SERIES_SCORE),
                None => look::distance(x.phash, y.phash) <= SERIES_HASH_DISTANCE,
            };
            let pair = ordered(&x.id, &y.id);
            if close && !skip.contains(&pair) {
                pairs.push(pair);
            }
        }
    }
    // Without a time only very alike photos, and only with vectors.
    if let Some(alike) = alike {
        let mut untimed: Vec<&SeriesPhoto> = photos.iter().filter(|p| !p.timed).collect();
        untimed.sort_by_key(|x| std::cmp::Reverse(x.time));
        untimed.truncate(MOST_UNTIMED);
        for (i, x) in untimed.iter().enumerate() {
            for y in &untimed[i + 1..] {
                if same_burst(x, y) {
                    continue;
                }
                let pair = ordered(&x.id, &y.id);
                if alike(&x.id, &y.id).is_some_and(|s| s >= SERIES_SCORE_UNTIMED)
                    && !skip.contains(&pair)
                {
                    pairs.push(pair);
                }
            }
        }
    }
    pairs
}

/// How good a photo of a series is: sharp where the faces are (or in its sharpest parts),
/// not too dark or too bright, with faces found (someone turned away loses theirs).
pub fn quality(grid: &[u8], dark: f32, bright: f32, faces: &[(Rect, f32)]) -> f32 {
    let sharp = if faces.is_empty() {
        // The sharpest tenth of the picture: the subject, wherever it is.
        let mut cells: Vec<u8> = grid.to_vec();
        cells.sort_unstable();
        cells
            .get(cells.len().saturating_sub(GRID * GRID / 10 + 1))
            .copied()
            .map_or(0.0, f32::from)
    } else {
        faces
            .iter()
            .map(|(rect, _)| look::sharpness_in(grid, *rect))
            .fold(0.0, f32::max)
    };
    let clipped = (dark - 0.05).max(0.0) + (bright - 0.05).max(0.0);
    let found = faces.iter().filter(|(_, score)| *score >= 0.8).count() as f32;
    sharp - 60.0 * clipped + 6.0 * found
}

/// The account's series of similar photos, newest first. With `model`, photos are compared by
/// their search vectors; without, by their fingerprints.
pub async fn similar(
    db: &Db,
    index: &crate::library::search::Index,
    user_id: &str,
    model: Option<&str>,
) -> Result<Vec<Group>, sqlx::Error> {
    let rows = sqlx::query(concat!(
        "SELECT a.id, coalesce(a.edit_taken_at, a.taken_at), \
                a.edit_taken_at IS NOT NULL OR a.taken_at_source != 'upload', a.burst_id, l.phash \
         FROM assets a JOIN asset_looks l ON l.asset_id = a.id \
         WHERE a.user_id = ? AND a.kind = 'photo' AND l.region = 0 \
           AND coalesce(a.capture_mode, '') != 'screenshot' AND ",
        shown!("a"),
        " ORDER BY 2, 1"
    ))
    .bind(user_id)
    .fetch_all(db.read())
    .await?;
    let photos: Vec<SeriesPhoto> = rows
        .into_iter()
        .map(|row| SeriesPhoto {
            id: row.get(0),
            time: row.get(1),
            timed: row.get(2),
            burst: row.get(3),
            phash: row.get::<i64, _>(4) as u64,
        })
        .collect();
    if photos.len() < 2 {
        return Ok(Vec::new());
    }
    // Pairs that are duplicates or that the owner set apart are no series.
    let skip: HashSet<(String, String)> = sqlx::query_as(
        "SELECT a, b FROM duplicate_pairs WHERE user_id = ? \
         UNION SELECT a, b FROM duplicate_dismissals WHERE user_id = ? AND kind = 'similar'",
    )
    .bind(user_id)
    .bind(user_id)
    .fetch_all(db.read())
    .await?
    .into_iter()
    .collect();
    let pairs = match model {
        Some(model) => {
            index
                .with_vectors(db, user_id, model, move |vectors| {
                    let alike = |a: &str, b: &str| {
                        let (x, y) = (vectors.get(a)?, vectors.get(b)?);
                        Some(x.iter().zip(y).map(|(p, q)| p * q).sum::<f32>())
                    };
                    series_pairs(&photos, Some(&alike), &skip)
                })
                .await?
        }
        None => tokio::task::spawn_blocking(move || series_pairs(&photos, None, &skip))
            .await
            .map_err(|_| sqlx::Error::PoolClosed)?,
    };
    let groups = join(&pairs);
    let ids: Vec<String> = groups.iter().flatten().cloned().collect();
    let mut conn = db.read().acquire().await?;
    let mut facts: HashMap<String, Facts> = facts(&mut conn, user_id, &ids)
        .await?
        .into_iter()
        .map(|f| (f.id.clone(), f))
        .collect();
    let quality = qualities(&mut conn, &ids).await?;
    let mut out: Vec<(i64, Group)> = Vec::new();
    for members in groups {
        let mut photos: Vec<Facts> = members.iter().filter_map(|id| facts.remove(id)).collect();
        if photos.len() < 2 {
            continue;
        }
        photos.sort_by(|x, y| x.time.cmp(&y.time).then(x.id.cmp(&y.id)));
        let newest = photos.last().map_or(0, |p| p.time);
        out.push((newest, group_of(&photos, Kind::Similar, Some(&quality))));
    }
    out.sort_by(|x, y| y.0.cmp(&x.0).then(x.1.id.cmp(&y.1.id)));
    Ok(out.into_iter().map(|(_, g)| g).collect())
}

/// How good each photo is (see `quality`).
async fn qualities(
    conn: &mut SqliteConnection,
    ids: &[String],
) -> Result<HashMap<String, f32>, sqlx::Error> {
    let ids_json = serde_json::to_string(ids).unwrap_or_else(|_| "[]".into());
    let mut faces: HashMap<String, Vec<(Rect, f32)>> = HashMap::new();
    for row in sqlx::query(
        "SELECT asset_id, x, y, width, height, score FROM faces \
         WHERE asset_id IN (SELECT value FROM json_each(?))",
    )
    .bind(&ids_json)
    .fetch_all(&mut *conn)
    .await?
    {
        faces.entry(row.get(0)).or_default().push((
            Rect {
                x: row.get(1),
                y: row.get(2),
                width: row.get(3),
                height: row.get(4),
            },
            row.get::<f64, _>(5) as f32,
        ));
    }
    let rows = sqlx::query(
        "SELECT asset_id, sharpness_grid, dark, bright FROM asset_looks \
         WHERE asset_id IN (SELECT value FROM json_each(?))",
    )
    .bind(&ids_json)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let id: String = row.get(0);
            let grid: Vec<u8> = row.get(1);
            let score = quality(
                &grid,
                row.get::<f64, _>(2) as f32,
                row.get::<f64, _>(3) as f32,
                faces.get(&id).map_or(&[][..], Vec::as_slice),
            );
            (id, score)
        })
        .collect())
}

/// How many groups and photos each list has, and how many photos are still to be checked.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    /// Duplicates are looked for at all (`[library] find_duplicates`).
    pub enabled: bool,
    pub duplicate_groups: usize,
    pub duplicate_photos: usize,
    pub similar_groups: usize,
    pub similar_photos: usize,
    /// Photos not checked yet (the first check of a big library takes a night).
    pub checking: i64,
}

pub async fn summary(
    db: &Db,
    index: &crate::library::search::Index,
    user_id: &str,
    model: Option<&str>,
    enabled: bool,
) -> Result<Summary, sqlx::Error> {
    if !enabled {
        return Ok(Summary {
            enabled,
            duplicate_groups: 0,
            duplicate_photos: 0,
            similar_groups: 0,
            similar_photos: 0,
            checking: 0,
        });
    }
    let duplicates = duplicates(db, user_id).await?;
    let similar = similar(db, index, user_id, model).await?;
    let (checking,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM assets \
         WHERE user_id = ? AND kind = 'photo' AND deleted_at IS NULL AND look_key IS NULL",
    )
    .bind(user_id)
    .fetch_one(db.read())
    .await?;
    Ok(Summary {
        enabled,
        duplicate_groups: duplicates.len(),
        duplicate_photos: duplicates.iter().map(|g| g.photos.len()).sum(),
        similar_groups: similar.len(),
        similar_photos: similar.iter().map(|g| g.photos.len()).sum(),
        checking,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(id: &str) -> Facts {
        Facts {
            id: id.into(),
            time: 1_000_000,
            offset: None,
            date_rank: 1,
            location: None,
            location_removed: false,
            title: None,
            description: None,
            favorite: false,
            screenshot: false,
            camera: false,
            width: Some(1000),
            height: Some(750),
            pixels: 750_000.0,
            mime: Some("image/jpeg".into()),
            raw: false,
            bytes: 200_000,
            edited: false,
            created_at: 1,
            albums: HashSet::new(),
            people: 0,
            cut: false,
        }
    }

    #[test]
    fn the_camera_file_is_kept_before_a_bigger_copy() {
        let camera = Facts {
            camera: true,
            mime: Some("image/heic".into()),
            ..facts("camera")
        };
        let bigger = Facts {
            width: Some(2000),
            height: Some(1500),
            pixels: 3_000_000.0,
            ..facts("bigger")
        };
        let screenshot = Facts {
            screenshot: true,
            camera: true,
            pixels: 4_000_000.0,
            ..facts("screen")
        };
        let mut photos = vec![screenshot, bigger, camera];
        rank_files(&mut photos);
        let order: Vec<&str> = photos.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(order, ["camera", "bigger", "screen"]);
    }

    #[test]
    fn between_copies_size_then_format_then_bytes_decide() {
        let small = Facts {
            pixels: 500_000.0,
            ..facts("small")
        };
        let png = Facts {
            mime: Some("image/png".into()),
            ..facts("png")
        };
        let dense = Facts {
            bytes: 400_000,
            ..facts("dense")
        };
        // Within 2 %: the same size.
        let sliver = Facts {
            pixels: 740_000.0,
            bytes: 900_000,
            ..facts("sliver")
        };
        let mut photos = vec![small, dense, png, sliver];
        rank_files(&mut photos);
        let order: Vec<&str> = photos.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(order, ["png", "sliver", "dense", "small"]);
    }

    #[test]
    fn the_kept_photo_takes_only_what_it_lacks() {
        let keep = Facts {
            date_rank: 2,
            ..facts("keep")
        };
        let mut copy = Facts {
            time: 5,
            location: Some((48.1, 11.5, None, "device")),
            title: Some("Lake".into()),
            favorite: true,
            people: 1,
            ..facts("copy")
        };
        copy.albums.insert("al1".into());
        assert_eq!(
            takes(&keep, &[&copy], Kind::Duplicate),
            ["place", "title", "favorite", "albums", "people"],
            "the camera's date stays"
        );
        assert_eq!(
            takes(&keep, &[&copy], Kind::Similar),
            ["favorite", "albums"]
        );
        // A device date: the earlier one of an equally sure copy wins.
        let device = facts("device");
        assert_eq!(better_time(&device, &[&copy]), Some((5, None)));
        // A place the owner removed is not brought back.
        let removed = Facts {
            location_removed: true,
            ..facts("removed")
        };
        assert!(!takes(&removed, &[&copy], Kind::Duplicate).contains(&"place"));
        // The camera's date beats the device's.
        let camera_copy = Facts {
            date_rank: 2,
            time: 9_000_000,
            ..facts("camera-copy")
        };
        assert_eq!(
            better_time(&device, &[&camera_copy]),
            Some((9_000_000, None))
        );
    }

    #[test]
    fn pairs_join_into_groups() {
        let pairs = [("a", "b"), ("c", "d"), ("b", "e")]
            .map(|(a, b)| (a.to_owned(), b.to_owned()))
            .to_vec();
        assert_eq!(join(&pairs), [vec!["a", "b", "e"], vec!["c", "d"]]);
    }

    #[test]
    fn a_series_is_close_in_time_and_alike_but_never_one_burst() {
        let photo = |id: &str, time: i64, burst: Option<&str>| SeriesPhoto {
            id: id.into(),
            time,
            timed: true,
            burst: burst.map(Into::into),
            phash: 0,
        };
        let photos = [
            photo("a", 0, None),
            photo("b", 60_000, None),
            photo("c", 200_000, None),
            photo("d", 210_000, Some("x")),
            photo("e", 220_000, Some("x")),
            photo("f", 225_000, None),
        ];
        let alike = |a: &str, b: &str| Some(if a == "f" || b == "f" { 0.5 } else { 0.95 });
        let pairs = series_pairs(&photos, Some(&alike), &HashSet::new());
        assert_eq!(
            pairs,
            [("a", "b"), ("c", "d"), ("c", "e")].map(|(a, b)| (a.to_owned(), b.to_owned()))
        );
        let skip: HashSet<_> = [("a".to_owned(), "b".to_owned())].into();
        assert_eq!(series_pairs(&photos, Some(&alike), &skip).len(), 2);
    }

    #[test]
    fn the_sharp_well_exposed_photo_is_best() {
        let mut sharp = vec![40u8; GRID * GRID];
        sharp[0] = 200;
        sharp[1] = 200;
        let soft = vec![40u8; GRID * GRID];
        let face = (
            Rect {
                x: 0.0,
                y: 0.0,
                width: 0.1,
                height: 0.1,
            },
            0.9,
        );
        assert!(quality(&sharp, 0.0, 0.0, &[face]) > quality(&soft, 0.0, 0.0, &[face]));
        assert!(quality(&sharp, 0.0, 0.0, &[face]) > quality(&sharp, 0.0, 0.6, &[face]));
    }
}
