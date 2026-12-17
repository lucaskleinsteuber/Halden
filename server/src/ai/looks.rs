//! Finding duplicates in the background, next to making photos searchable (see `analysis`). A
//! photo's look is worked out from its working picture; then it is compared with the account's
//! photos that may show the same picture: close fingerprints, or close search vectors (the photo
//! inside a screenshot has a vector of its own). Each pair is checked once, when the second of
//! the two is looked at. This needs no models: without a search model only the fingerprints
//! find the photos to compare.

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
};

use anyhow::{Context, Result};
use image::{GrayImage, RgbImage};
use sqlx::Row;

use super::tasks::Runner;
use crate::library::{
    duplicates::{
        look::{self, Look, Rect, matching_picture},
        matching::{self, Limits, Side},
        points, store,
    },
    search::Threshold,
};

/// Photos compared with one new photo at most (the closest first).
const MOST_CANDIDATES: usize = 48;
/// Fingerprints that differ in at most this many bits may show the same picture.
pub const HASH_DISTANCE: u32 = 12;
/// Search vectors at least this alike may show the same picture.
pub const VECTOR_SCORE: f32 = 0.85;
/// ... or this alike when a screenshot is one of them.
pub const VECTOR_SCORE_SCREENSHOT: f32 = 0.80;
/// Pictures of photos compared lately kept in memory (a series is compared photo by photo).
const PICTURES_KEPT: usize = 16;

/// What a photo was checked with: the look's version and the search model.
pub fn look_key(search_model: Option<&str>) -> String {
    format!("{}:{}", look::VERSION, search_model.unwrap_or(""))
}

/// The part of `rgb` at `rect` (fractions).
pub fn crop(rgb: &RgbImage, rect: Rect) -> RgbImage {
    let (w, h) = (f64::from(rgb.width()), f64::from(rgb.height()));
    let x = (rect.x * w).round().clamp(0.0, w - 1.0) as u32;
    let y = (rect.y * h).round().clamp(0.0, h - 1.0) as u32;
    let cw = ((rect.width * w).round() as u32).clamp(1, rgb.width() - x);
    let ch = ((rect.height * h).round() as u32).clamp(1, rgb.height() - y);
    image::imageops::crop_imm(rgb, x, y, cw, ch).to_image()
}

/// The accounts' fingerprints in memory (filled once per account, then as photos are looked
/// at), and the pictures compared lately.
#[derive(Default)]
pub struct LookCache {
    fingerprints: Mutex<HashMap<String, Vec<(String, u64)>>>,
    pictures: Mutex<VecDeque<(String, Arc<GrayImage>)>>,
    points: Mutex<HashMap<String, points::Index>>,
}

impl LookCache {
    /// Lets go of everything (when idle, or after the looks were made again).
    pub fn clear(&self) {
        if let Ok(mut all) = self.fingerprints.lock() {
            all.clear();
        }
        if let Ok(mut pictures) = self.pictures.lock() {
            pictures.clear();
        }
        if let Ok(mut points) = self.points.lock() {
            points.clear();
        }
    }

    /// The account's photos that share points with `points`, with how many.
    async fn sharing(
        &self,
        db: &crate::db::Db,
        user_id: &str,
        points: &[points::Point],
    ) -> Result<Vec<(String, u32)>, sqlx::Error> {
        let loaded = self
            .points
            .lock()
            .map(|all| all.contains_key(user_id))
            .unwrap_or(false);
        if !loaded {
            let rows: Vec<(String, Vec<u8>)> =
                sqlx::query_as("SELECT asset_id, points FROM asset_looks WHERE user_id = ?")
                    .bind(user_id)
                    .fetch_all(db.read())
                    .await?;
            let mut index = points::Index::default();
            for (id, blob) in rows {
                index.add(&id, &points::from_blob(&blob));
            }
            if let Ok(mut all) = self.points.lock() {
                all.insert(user_id.to_owned(), index);
            }
        }
        let all = self.points.lock().map_err(|_| sqlx::Error::PoolClosed)?;
        Ok(all
            .get(user_id)
            .map(|index| index.near(points))
            .unwrap_or_default())
    }

    /// The account's photos whose fingerprints are close to `phash`, with the bits they differ in.
    async fn near(
        &self,
        db: &crate::db::Db,
        user_id: &str,
        phash: u64,
    ) -> Result<Vec<(String, u32)>, sqlx::Error> {
        let loaded = self
            .fingerprints
            .lock()
            .map(|all| all.contains_key(user_id))
            .unwrap_or(false);
        if !loaded {
            let rows: Vec<(String, i64)> =
                sqlx::query_as("SELECT asset_id, phash FROM asset_looks WHERE user_id = ?")
                    .bind(user_id)
                    .fetch_all(db.read())
                    .await?;
            if let Ok(mut all) = self.fingerprints.lock() {
                all.insert(
                    user_id.to_owned(),
                    rows.into_iter().map(|(id, h)| (id, h as u64)).collect(),
                );
            }
        }
        let all = self
            .fingerprints
            .lock()
            .map_err(|_| sqlx::Error::PoolClosed)?;
        let mut near: Vec<(String, u32)> = all
            .get(user_id)
            .into_iter()
            .flatten()
            .filter_map(|(id, hash)| {
                let distance = look::distance(*hash, phash);
                (distance <= HASH_DISTANCE).then(|| (id.clone(), distance))
            })
            .collect();
        near.sort_by(|x, y| x.1.cmp(&y.1).then(x.0.cmp(&y.0)));
        near.dedup_by(|x, y| x.0 == y.0);
        Ok(near)
    }

    /// Notes a photo's fingerprint and points (if its account is in memory).
    fn remember(&self, user_id: &str, asset_id: &str, phash: u64, points: &[points::Point]) {
        if let Ok(mut all) = self.points.lock()
            && let Some(index) = all.get_mut(user_id)
        {
            index.add(asset_id, points);
        }
        if let Ok(mut all) = self.fingerprints.lock()
            && let Some(list) = all.get_mut(user_id)
        {
            list.retain(|(id, _)| id != asset_id);
            list.push((asset_id.to_owned(), phash));
        }
    }

    fn picture(&self, asset_id: &str) -> Option<Arc<GrayImage>> {
        let pictures = self.pictures.lock().ok()?;
        pictures
            .iter()
            .find(|(id, _)| id == asset_id)
            .map(|(_, p)| p.clone())
    }

    fn keep_picture(&self, asset_id: &str, picture: Arc<GrayImage>) {
        if let Ok(mut pictures) = self.pictures.lock() {
            pictures.retain(|(id, _)| id != asset_id);
            pictures.push_back((asset_id.to_owned(), picture));
            while pictures.len() > PICTURES_KEPT {
                pictures.pop_front();
            }
        }
    }
}

/// A photo just looked at, to check for duplicates.
pub(super) struct Check<'a> {
    pub user_id: &'a str,
    pub asset_id: &'a str,
    pub look: &'a Look,
    /// The picture to compare; `None`: made only if there is something to compare with.
    pub gray: Option<GrayImage>,
    pub screenshot: bool,
    pub burst: Option<&'a str>,
    pub camera_time: Option<i64>,
    pub search_model: Option<&'a str>,
    pub region_vector: Option<&'a [f32]>,
    /// Noted on the photo when done (`None`: a later search, the look stays).
    pub key: Option<&'a str>,
}

/// Why a photo is compared: how close its fingerprint and its vector are.
#[derive(Default, Clone, Copy)]
struct Closeness {
    distance: Option<u32>,
    score: Option<f32>,
    /// Points it shares.
    shared: u32,
    /// Its vector is that of a photo inside a screenshot.
    region: bool,
}

impl Runner {
    /// Compares a photo with those that may show the same picture and keeps the pairs found.
    pub(super) async fn check_duplicates(&self, check: Check<'_>) -> Result<()> {
        let db = &self.jobs.db;
        let mut close: HashMap<String, Closeness> = HashMap::new();
        for (id, distance) in self.looks.near(db, check.user_id, check.look.phash).await? {
            close.entry(id).or_default().distance = Some(distance);
        }
        for (id, shared) in self
            .looks
            .sharing(db, check.user_id, &check.look.points)
            .await?
        {
            close.entry(id).or_default().shared = shared;
        }
        if let Some(model) = check.search_model {
            let own: Option<(Vec<u8>,)> = sqlx::query_as(
                "SELECT embedding FROM asset_vectors \
                 WHERE asset_id = ? AND model = ? AND kind = 'photo'",
            )
            .bind(check.asset_id)
            .bind(model)
            .fetch_optional(db.read())
            .await?;
            let mut vectors: Vec<Vec<f32>> = own
                .map(|(blob,)| super::embed::from_blob(&blob))
                .into_iter()
                .collect();
            vectors.extend(check.region_vector.map(<[f32]>::to_vec));
            let floor = Threshold {
                min: VECTOR_SCORE_SCREENSHOT,
                floor: VECTOR_SCORE_SCREENSHOT,
            };
            for vector in &vectors {
                for (id, score) in self
                    .search_index
                    .nearest(db, check.user_id, model, vector, floor, MOST_CANDIDATES * 2)
                    .await?
                {
                    let entry = close.entry(id).or_default();
                    entry.score = Some(entry.score.map_or(score, |s| s.max(score)));
                }
            }
            // The photos found inside screenshots, by their own vectors.
            if !vectors.is_empty() {
                let rows = sqlx::query(
                    "SELECT asset_id, embedding FROM asset_vectors \
                     WHERE user_id = ? AND model = ? AND kind = 'region' AND asset_id != ?",
                )
                .bind(check.user_id)
                .bind(model)
                .bind(check.asset_id)
                .fetch_all(db.read())
                .await?;
                for row in rows {
                    let theirs = super::embed::from_blob(&row.get::<Vec<u8>, _>(1));
                    let best = vectors
                        .iter()
                        .filter(|v| v.len() == theirs.len())
                        .map(|v| v.iter().zip(&theirs).map(|(a, b)| a * b).sum::<f32>())
                        .fold(f32::MIN, f32::max);
                    if best >= VECTOR_SCORE_SCREENSHOT {
                        let entry = close.entry(row.get(0)).or_default();
                        entry.score = Some(entry.score.map_or(best, |s| s.max(best)));
                        entry.region = true;
                    }
                }
            }
        }
        close.remove(check.asset_id);

        let ids: Vec<String> = close.keys().cloned().collect();
        let mut candidates: Vec<(store::Candidate, Closeness)> =
            store::candidates(db, check.user_id, check.asset_id, &ids)
                .await?
                .into_iter()
                .filter(|c| check.burst.is_none() || c.burst.as_deref() != check.burst)
                .filter(|c| !store::two_shots(check.camera_time, c.camera_time))
                .filter_map(|c| {
                    let closeness = close.get(&c.id).copied()?;
                    let screenshot = check.screenshot || c.screenshot || closeness.region;
                    let least = if screenshot {
                        VECTOR_SCORE_SCREENSHOT
                    } else {
                        VECTOR_SCORE
                    };
                    let by_vector = closeness.score.is_some_and(|s| s >= least);
                    (closeness.distance.is_some() || closeness.shared > 0 || by_vector)
                        .then_some((c, closeness))
                })
                .collect();
        candidates.sort_by(|(x, cx), (y, cy)| {
            cy.shared
                .cmp(&cx.shared)
                .then(
                    cx.distance
                        .unwrap_or(u32::MAX)
                        .cmp(&cy.distance.unwrap_or(u32::MAX)),
                )
                .then(cy.score.unwrap_or(0.0).total_cmp(&cx.score.unwrap_or(0.0)))
                .then(x.id.cmp(&y.id))
        });
        candidates.truncate(MOST_CANDIDATES);

        let own = match check.gray {
            Some(gray) => Some(Arc::new(gray)),
            None if candidates.is_empty() => None,
            None => Some(match self.looks.picture(check.asset_id) {
                Some(picture) => picture,
                None => {
                    let (image, _) = self.working_picture(check.user_id, check.asset_id).await?;
                    self.jobs
                        .background
                        .run(move || Arc::new(matching_picture(&image.to_rgb8())))
                        .await
                        .context("making the picture crashed")?
                }
            }),
        };
        for (candidate, _) in candidates {
            let Some(own) = own.clone() else { break };
            let candidate_id = candidate.id.clone();
            let picture = match self.looks.picture(&candidate.id) {
                Some(picture) => picture,
                None => {
                    let Ok((image, _)) = self.working_picture(check.user_id, &candidate.id).await
                    else {
                        continue;
                    };
                    let Some(picture) = self
                        .jobs
                        .background
                        .run(move || matching_picture(&image.to_rgb8()))
                        .await
                    else {
                        continue;
                    };
                    let picture = Arc::new(picture);
                    self.looks.keep_picture(&candidate.id, picture.clone());
                    picture
                }
            };
            let (a, b) = (own, picture);
            let (own_rect, own_region, own_screenshot) =
                (check.look.rect, check.look.region, check.screenshot);
            let own_points = check.look.points.clone();
            let verdict = self
                .jobs
                .background
                .run(move || {
                    let side = |gray: &GrayImage, rect: Rect, screenshot: bool, region: bool| {
                        let (w, h) = gray.dimensions();
                        (
                            rect.scaled(f64::from(w), f64::from(h)),
                            screenshot || region,
                            region,
                        )
                    };
                    let (ra, sa, ga) = side(&a, own_rect, own_screenshot, own_region);
                    let (rb, sb, gb) =
                        side(&b, candidate.rect, candidate.screenshot, candidate.region);
                    matching::compare(
                        &Side {
                            gray: &a,
                            rect: ra,
                            screenshot: sa,
                            region: ga,
                            points: &own_points,
                        },
                        &Side {
                            gray: &b,
                            rect: rb,
                            screenshot: sb,
                            region: gb,
                            points: &candidate.points,
                        },
                        &Limits::default(),
                    )
                })
                .await;
            let Some(verdict) = verdict else {
                continue;
            };
            if verdict.same {
                store::add_pair(
                    db,
                    check.user_id,
                    check.asset_id,
                    &candidate_id,
                    verdict.ncc,
                    verdict.map,
                    verdict.cropped,
                )
                .await?;
            } else {
                store::add_rejection(db, check.asset_id, &candidate_id).await?;
            }
        }
        if let Some(key) = check.key {
            sqlx::query("UPDATE assets SET look_key = ? WHERE id = ?")
                .bind(key)
                .bind(check.asset_id)
                .execute(db.write())
                .await?;
        }
        self.looks.remember(
            check.user_id,
            check.asset_id,
            check.look.phash,
            &check.look.points,
        );
        if let Some(own) = own {
            self.looks.keep_picture(check.asset_id, own);
        }
        Ok(())
    }

    /// Looks again for copies of a few photos marked by the daily search. Returns true when it
    /// did (there may be more).
    pub(super) async fn scan(&self, search_model: Option<&str>) -> Result<bool> {
        let db = &self.jobs.db;
        let due = sqlx::query(
            "SELECT a.id, a.user_id, a.capture_mode, f.mime, a.width, a.height, a.burst_id, \
                    CASE WHEN (a.camera_make IS NOT NULL OR a.camera_model IS NOT NULL) \
                          AND a.taken_at_source != 'upload' THEN a.taken_at END, \
                    l.rect_x, l.rect_y, l.rect_width, l.rect_height, l.region, l.phash, l.points \
             FROM assets a \
             LEFT JOIN asset_looks l ON l.asset_id = a.id \
             LEFT JOIN asset_files f ON f.asset_id = a.id AND f.role = 'original' \
             WHERE a.scan_due = 1 ORDER BY a.created_at LIMIT 16",
        )
        .fetch_all(db.read())
        .await?;
        for row in &due {
            let asset_id: String = row.get(0);
            let user_id: String = row.get(1);
            // Unmarked first: a photo that can't be read is not tried over and over.
            sqlx::query("UPDATE assets SET scan_due = 0 WHERE id = ?")
                .bind(&asset_id)
                .execute(db.write())
                .await?;
            let Some(phash) = row.get::<Option<i64>, _>(13) else {
                continue;
            };
            let region: bool = row.get(12);
            let look = Look {
                rect: Rect {
                    x: row.get(8),
                    y: row.get(9),
                    width: row.get(10),
                    height: row.get(11),
                },
                region,
                phash: phash as u64,
                dhash: 0,
                sharpness: 0.0,
                sharpness_grid: Vec::new(),
                dark: 0.0,
                bright: 0.0,
                points: points::from_blob(&row.get::<Vec<u8>, _>(14)),
            };
            let screenshot = store::is_screenshot(
                row.get::<Option<String>, _>(2).as_deref(),
                row.get::<Option<String>, _>(3).as_deref(),
                row.get(4),
                row.get(5),
            );
            let region_vector: Option<(Vec<u8>,)> = sqlx::query_as(
                "SELECT embedding FROM asset_vectors \
                 WHERE asset_id = ? AND model = ? AND kind = 'region'",
            )
            .bind(&asset_id)
            .bind(search_model.unwrap_or(""))
            .fetch_optional(db.read())
            .await?;
            let region_vector = region_vector.map(|(blob,)| super::embed::from_blob(&blob));
            let checked = self
                .check_duplicates(Check {
                    user_id: &user_id,
                    asset_id: &asset_id,
                    look: &look,
                    gray: None,
                    screenshot,
                    burst: row.get::<Option<String>, _>(6).as_deref(),
                    camera_time: row.get(7),
                    search_model,
                    region_vector: region_vector.as_deref(),
                    key: None,
                })
                .await;
            if let Err(error) = checked {
                tracing::debug!(asset = %asset_id, error = %format!("{error:#}"), "no search for copies");
            }
        }
        Ok(!due.is_empty())
    }
}
