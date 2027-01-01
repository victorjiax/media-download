use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XCreatorHistory {
    pub handle: String,
    pub display_name: String,
    pub avatar_url: String,
    pub last_fetched_at: String,
    pub media_count: i64,
    pub subscribed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XMediaItem {
    pub id: String,
    pub creator_handle: String,
    pub tweet_id: String,
    pub media_type: String, // "image" | "video" | "gif"
    pub date: String,       // YYYY-MM-DD
    pub title: String,
    pub thumb_url: String,
    pub media_url: String,
    pub resolution: String,
    pub duration_sec: i64,
    pub size_bytes: i64,
    pub archived: bool,
    pub metadata_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionRecord {
    pub id: String,
    pub platform: String, // "X" | "TG" | "WEB"
    pub source_key: String,
    pub display_name: String,
    pub last_cursor: String,
    pub last_sync_at: String,
    pub archived_count: i64,
    pub extra_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadTaskRecord {
    pub id: String,
    pub platform: String, // "X" | "TG" | "WEB"
    pub engine: String,
    pub title: String,
    pub source_url: String,
    pub output_path: String,
    pub status: String, // "queued" | "running" | "paused" | "done" | "error" | "canceled"
    pub progress: f64,
    pub speed_bps: i64,
    pub size_bytes: i64,
    pub downloaded_bytes: i64,
    pub error_msg: String,
    pub is_livestream: bool,
    pub payload_json: String,
    pub created_at: String,
    pub updated_at: String,
}

pub struct Database {
    conn: Mutex<Connection>,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(|e| format!("open sqlite failed: {}", e))?;
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")
            .map_err(|e| format!("pragma failed: {}", e))?;

        let db = Self {
            conn: Mutex::new(conn),
        };
        db.init_schema()?;
        Ok(db)
    }

    /// Flushes WAL buffers back into the main SQLite file so portable config copies are consistent.
    pub fn checkpoint_wal(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .map_err(|e| format!("SQLite WAL checkpoint failed: {}", e))
    }

    fn init_schema(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS kv_settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS x_creator_history (
                handle TEXT PRIMARY KEY,
                display_name TEXT NOT NULL,
                avatar_url TEXT NOT NULL DEFAULT '',
                last_fetched_at TEXT NOT NULL,
                subscribed INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS x_media_cache (
                id TEXT PRIMARY KEY,
                creator_handle TEXT NOT NULL,
                tweet_id TEXT NOT NULL,
                media_type TEXT NOT NULL,
                date TEXT NOT NULL,
                title TEXT NOT NULL,
                thumb_url TEXT NOT NULL,
                media_url TEXT NOT NULL,
                resolution TEXT NOT NULL DEFAULT '',
                duration_sec INTEGER NOT NULL DEFAULT 0,
                size_bytes INTEGER NOT NULL DEFAULT 0,
                metadata_json TEXT NOT NULL DEFAULT '{}'
            );
            CREATE INDEX IF NOT EXISTS idx_x_media_creator ON x_media_cache(creator_handle);

            CREATE TABLE IF NOT EXISTS subscriptions (
                id TEXT PRIMARY KEY,
                platform TEXT NOT NULL,
                source_key TEXT NOT NULL,
                display_name TEXT NOT NULL,
                last_cursor TEXT NOT NULL DEFAULT '',
                last_sync_at TEXT NOT NULL DEFAULT '',
                archived_count INTEGER NOT NULL DEFAULT 0,
                extra_json TEXT NOT NULL DEFAULT '{}'
            );
            CREATE UNIQUE INDEX IF NOT EXISTS idx_sub_unique ON subscriptions(platform, source_key);

            CREATE TABLE IF NOT EXISTS download_tasks (
                id TEXT PRIMARY KEY,
                platform TEXT NOT NULL,
                engine TEXT NOT NULL,
                title TEXT NOT NULL,
                source_url TEXT NOT NULL,
                output_path TEXT NOT NULL,
                status TEXT NOT NULL,
                progress REAL NOT NULL DEFAULT 0,
                speed_bps INTEGER NOT NULL DEFAULT 0,
                size_bytes INTEGER NOT NULL DEFAULT 0,
                downloaded_bytes INTEGER NOT NULL DEFAULT 0,
                error_msg TEXT NOT NULL DEFAULT '',
                is_livestream INTEGER NOT NULL DEFAULT 0,
                payload_json TEXT NOT NULL DEFAULT '{}',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS media_archive (
                archive_key TEXT PRIMARY KEY,
                platform TEXT NOT NULL,
                source_id TEXT NOT NULL,
                media_id TEXT NOT NULL,
                local_path TEXT NOT NULL,
                archived_at TEXT NOT NULL
            );
            ",
        )
        .map_err(|e| format!("init schema failed: {}", e))?;

        // Any task left in 'running' or 'queued' state from an abrupt shutdown becomes 'paused'
        let _ = conn.execute(
            "UPDATE download_tasks SET status = 'paused', speed_bps = 0 WHERE status IN ('running', 'queued')",
            [],
        );
        Ok(())
    }

    pub fn get_kv(&self, key: &str) -> Result<Option<String>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row("SELECT value FROM kv_settings WHERE key = ?1", params![key], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())
    }

    pub fn set_kv(&self, key: &str, value: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO kv_settings(key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ---- X Creator History & Media Cache ----
    pub fn upsert_x_creator(&self, handle: &str, display_name: &str, avatar_url: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let now = Utc::now().to_rfc3339();
        // Reuse existing case-insensitive handle row to avoid duplicate `@nasa` vs `NASA` entries
        let existing_handle: Option<String> = conn
            .query_row(
                "SELECT handle FROM x_creator_history WHERE lower(handle) = lower(?1) LIMIT 1",
                params![handle],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let target_handle = existing_handle.as_deref().unwrap_or(handle);
        conn.execute(
            "INSERT INTO x_creator_history(handle, display_name, avatar_url, last_fetched_at, subscribed)
             VALUES (?1, ?2, ?3, ?4, 0)
             ON CONFLICT(handle) DO UPDATE SET
               display_name = CASE WHEN excluded.display_name != '' THEN excluded.display_name ELSE x_creator_history.display_name END,
               avatar_url = CASE WHEN excluded.avatar_url != '' THEN excluded.avatar_url ELSE x_creator_history.avatar_url END,
               last_fetched_at = excluded.last_fetched_at",
            params![target_handle, display_name, avatar_url, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_x_creators(&self) -> Result<Vec<XCreatorHistory>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT h.handle, h.display_name, h.avatar_url, h.last_fetched_at,
                        (SELECT COUNT(*) FROM x_media_cache c WHERE lower(c.creator_handle) = lower(h.handle)) as cnt,
                        EXISTS(SELECT 1 FROM subscriptions s WHERE s.platform = 'X' AND lower(s.source_key) = lower(h.handle)) as sub
                 FROM x_creator_history h
                 ORDER BY h.last_fetched_at DESC",
            )
            .map_err(|e| e.to_string())?;

        let rows = stmt
            .query_map([], |r| {
                Ok(XCreatorHistory {
                    handle: r.get(0)?,
                    display_name: r.get(1)?,
                    avatar_url: r.get(2)?,
                    last_fetched_at: r.get(3)?,
                    media_count: r.get(4)?,
                    subscribed: r.get::<_, i64>(5)? != 0,
                })
            })
            .map_err(|e| e.to_string())?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn remove_x_creator(&self, handle: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM x_media_cache WHERE lower(creator_handle) = lower(?1)", params![handle])
            .map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM x_creator_history WHERE lower(handle) = lower(?1)", params![handle])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn clear_all_x_creators(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM x_media_cache", []).map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM x_creator_history", []).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn clear_x_media_cache(&self, handle: Option<&str>) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        match handle {
            Some(h) if !h.is_empty() && h != "ALL" => {
                conn.execute("DELETE FROM x_media_cache WHERE lower(creator_handle) = lower(?1)", params![h])
                    .map_err(|e| e.to_string())?;
            }
            _ => {
                conn.execute("DELETE FROM x_media_cache", []).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    pub fn save_x_media_items(&self, items: &[XMediaItem]) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO x_media_cache(id, creator_handle, tweet_id, media_type, date, title, thumb_url, media_url, resolution, duration_sec, size_bytes, metadata_json)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                     ON CONFLICT(id) DO UPDATE SET
                       creator_handle = CASE WHEN excluded.creator_handle != '' AND excluded.creator_handle != 'unknown' THEN excluded.creator_handle ELSE x_media_cache.creator_handle END,
                       media_type = excluded.media_type,
                       date = CASE WHEN excluded.date != '' THEN excluded.date ELSE x_media_cache.date END,
                       title = CASE WHEN excluded.title != '' THEN excluded.title ELSE x_media_cache.title END,
                       thumb_url = CASE WHEN excluded.thumb_url != '' THEN excluded.thumb_url ELSE x_media_cache.thumb_url END,
                       media_url = excluded.media_url,
                       resolution = CASE WHEN excluded.resolution != '' THEN excluded.resolution ELSE x_media_cache.resolution END,
                       duration_sec = CASE WHEN excluded.duration_sec > 0 THEN excluded.duration_sec ELSE x_media_cache.duration_sec END,
                       metadata_json = excluded.metadata_json",
                )
                .map_err(|e| e.to_string())?;

            for it in items {
                stmt.execute(params![
                    it.id,
                    it.creator_handle,
                    it.tweet_id,
                    it.media_type,
                    it.date,
                    it.title,
                    it.thumb_url,
                    it.media_url,
                    it.resolution,
                    it.duration_sec,
                    it.size_bytes,
                    it.metadata_json
                ])
                .map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_x_media_cache(&self, handle: Option<&str>) -> Result<Vec<XMediaItem>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let query = match handle {
            Some(h) if !h.is_empty() && h != "ALL" => (
                "SELECT c.id, c.creator_handle, c.tweet_id, c.media_type, c.date, c.title, c.thumb_url, c.media_url, c.resolution, c.duration_sec, c.size_bytes,
                        EXISTS(SELECT 1 FROM media_archive a WHERE a.archive_key = 'X:' || c.id) as arch,
                        c.metadata_json
                 FROM x_media_cache c
                 WHERE lower(c.creator_handle) = lower(?1)
                 ORDER BY c.date DESC, c.id DESC",
                Some(h.to_string()),
            ),
            _ => (
                "SELECT c.id, c.creator_handle, c.tweet_id, c.media_type, c.date, c.title, c.thumb_url, c.media_url, c.resolution, c.duration_sec, c.size_bytes,
                        EXISTS(SELECT 1 FROM media_archive a WHERE a.archive_key = 'X:' || c.id) as arch,
                        c.metadata_json
                 FROM x_media_cache c
                 ORDER BY c.date DESC, c.id DESC",
                None,
            ),
        };

        let mut stmt = conn.prepare(query.0).map_err(|e| e.to_string())?;
        let mapper = |r: &rusqlite::Row<'_>| -> rusqlite::Result<XMediaItem> {
            Ok(XMediaItem {
                id: r.get(0)?,
                creator_handle: r.get(1)?,
                tweet_id: r.get(2)?,
                media_type: r.get(3)?,
                date: r.get(4)?,
                title: r.get(5)?,
                thumb_url: r.get(6)?,
                media_url: r.get(7)?,
                resolution: r.get(8)?,
                duration_sec: r.get(9)?,
                size_bytes: r.get(10)?,
                archived: r.get::<_, i64>(11)? != 0,
                metadata_json: r.get(12)?,
            })
        };

        let mut out = Vec::new();
        if let Some(h) = query.1 {
            let rows = stmt.query_map(params![h], mapper).map_err(|e| e.to_string())?;
            for row in rows {
                out.push(row.map_err(|e| e.to_string())?);
            }
        } else {
            let rows = stmt.query_map([], mapper).map_err(|e| e.to_string())?;
            for row in rows {
                out.push(row.map_err(|e| e.to_string())?);
            }
        }
        Ok(out)
    }

    // ---- Subscriptions ----
    pub fn upsert_subscription(&self, sub: &SubscriptionRecord) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO subscriptions(id, platform, source_key, display_name, last_cursor, last_sync_at, archived_count, extra_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(platform, source_key) DO UPDATE SET
               display_name = excluded.display_name,
               last_cursor = CASE WHEN excluded.last_cursor != '' THEN excluded.last_cursor ELSE subscriptions.last_cursor END,
               last_sync_at = CASE WHEN excluded.last_sync_at != '' THEN excluded.last_sync_at ELSE subscriptions.last_sync_at END,
               extra_json = excluded.extra_json",
            params![
                sub.id,
                sub.platform,
                sub.source_key,
                sub.display_name,
                sub.last_cursor,
                sub.last_sync_at,
                sub.archived_count,
                sub.extra_json
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_subscriptions(&self) -> Result<Vec<SubscriptionRecord>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, platform, source_key, display_name, last_cursor, last_sync_at, archived_count, extra_json
                 FROM subscriptions ORDER BY platform, display_name",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok(SubscriptionRecord {
                    id: r.get(0)?,
                    platform: r.get(1)?,
                    source_key: r.get(2)?,
                    display_name: r.get(3)?,
                    last_cursor: r.get(4)?,
                    last_sync_at: r.get(5)?,
                    archived_count: r.get(6)?,
                    extra_json: r.get(7)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn delete_subscription(&self, id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM subscriptions WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn update_subscription_sync(&self, id: &str, cursor: &str, delta_archived: i64) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE subscriptions SET last_cursor = ?2, last_sync_at = ?3, archived_count = archived_count + ?4 WHERE id = ?1",
            params![id, cursor, now, delta_archived],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ---- Download Tasks & Archive ----
    pub fn upsert_task(&self, t: &DownloadTaskRecord) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO download_tasks(id, platform, engine, title, source_url, output_path, status, progress, speed_bps, size_bytes, downloaded_bytes, error_msg, is_livestream, payload_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
             ON CONFLICT(id) DO UPDATE SET
               title = excluded.title,
               source_url = excluded.source_url,
               status = excluded.status,
               output_path = excluded.output_path,
               progress = excluded.progress,
               speed_bps = excluded.speed_bps,
               size_bytes = excluded.size_bytes,
               downloaded_bytes = excluded.downloaded_bytes,
               error_msg = excluded.error_msg,
               updated_at = excluded.updated_at",
            params![
                t.id,
                t.platform,
                t.engine,
                t.title,
                t.source_url,
                t.output_path,
                t.status,
                t.progress,
                t.speed_bps,
                t.size_bytes,
                t.downloaded_bytes,
                t.error_msg,
                if t.is_livestream { 1 } else { 0 },
                t.payload_json,
                t.created_at,
                t.updated_at,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_tasks(&self) -> Result<Vec<DownloadTaskRecord>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, platform, engine, title, source_url, output_path, status, progress, speed_bps, size_bytes, downloaded_bytes, error_msg, is_livestream, payload_json, created_at, updated_at
                 FROM download_tasks ORDER BY created_at DESC LIMIT 300",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok(DownloadTaskRecord {
                    id: r.get(0)?,
                    platform: r.get(1)?,
                    engine: r.get(2)?,
                    title: r.get(3)?,
                    source_url: r.get(4)?,
                    output_path: r.get(5)?,
                    status: r.get(6)?,
                    progress: r.get(7)?,
                    speed_bps: r.get(8)?,
                    size_bytes: r.get(9)?,
                    downloaded_bytes: r.get(10)?,
                    error_msg: r.get(11)?,
                    is_livestream: r.get::<_, i64>(12)? != 0,
                    payload_json: r.get(13)?,
                    created_at: r.get(14)?,
                    updated_at: r.get(15)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn get_task(&self, id: &str) -> Result<Option<DownloadTaskRecord>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id, platform, engine, title, source_url, output_path, status, progress, speed_bps, size_bytes, downloaded_bytes, error_msg, is_livestream, payload_json, created_at, updated_at
             FROM download_tasks WHERE id = ?1",
            params![id],
            |r| {
                Ok(DownloadTaskRecord {
                    id: r.get(0)?,
                    platform: r.get(1)?,
                    engine: r.get(2)?,
                    title: r.get(3)?,
                    source_url: r.get(4)?,
                    output_path: r.get(5)?,
                    status: r.get(6)?,
                    progress: r.get(7)?,
                    speed_bps: r.get(8)?,
                    size_bytes: r.get(9)?,
                    downloaded_bytes: r.get(10)?,
                    error_msg: r.get(11)?,
                    is_livestream: r.get::<_, i64>(12)? != 0,
                    payload_json: r.get(13)?,
                    created_at: r.get(14)?,
                    updated_at: r.get(15)?,
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn clear_completed_tasks(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM download_tasks WHERE status IN ('done', 'canceled')", [])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_task(&self, id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM download_tasks WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn is_archived(&self, archive_key: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let exists: i64 = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM media_archive WHERE archive_key = ?1)",
                params![archive_key],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        Ok(exists != 0)
    }

    pub fn mark_archived(&self, archive_key: &str, platform: &str, source_id: &str, media_id: &str, local_path: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT OR REPLACE INTO media_archive(archive_key, platform, source_id, media_id, local_path, archived_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![archive_key, platform, source_id, media_id, local_path, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn archive_count(&self) -> Result<i64, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row("SELECT COUNT(*) FROM media_archive", [], |r| r.get(0))
            .map_err(|e| e.to_string())
    }

    pub fn list_archived_media(&self, platform: Option<&str>, query: Option<&str>) -> Result<Vec<ArchiveEntry>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let plat_filter = platform.unwrap_or("ALL").trim().to_uppercase();
        let use_plat = !plat_filter.is_empty() && plat_filter != "ALL";
        let q_trimmed = query.unwrap_or("").trim().to_lowercase();
        let q_like = format!("%{}%", q_trimmed);

        let mut stmt = conn
            .prepare(
                "SELECT archive_key, platform, source_id, media_id, local_path, archived_at
                 FROM media_archive
                 WHERE (?1 = '' OR UPPER(platform) = ?1)
                   AND (?2 = '' OR LOWER(source_id) LIKE ?3 OR LOWER(local_path) LIKE ?3 OR LOWER(media_id) LIKE ?3)
                 ORDER BY archived_at DESC LIMIT 500",
            )
            .map_err(|e| e.to_string())?;

        let plat_arg = if use_plat { plat_filter } else { String::new() };
        let rows = stmt
            .query_map(params![plat_arg, q_trimmed, q_like], |r| {
                let local_path: String = r.get(4)?;
                let exists = std::path::Path::new(&local_path).exists();
                Ok(ArchiveEntry {
                    archive_key: r.get(0)?,
                    platform: r.get(1)?,
                    source_id: r.get(2)?,
                    media_id: r.get(3)?,
                    local_path,
                    archived_at: r.get(5)?,
                    exists,
                })
            })
            .map_err(|e| e.to_string())?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    /// Removes all `media_archive` records whose local file no longer exists on disk.
    pub fn prune_missing_archived_media(&self) -> Result<usize, String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let missing_keys: Vec<String> = {
            let mut stmt = conn
                .prepare("SELECT archive_key, local_path FROM media_archive")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
                .map_err(|e| e.to_string())?;
            let mut keys = Vec::new();
            for row in rows {
                let (k, p) = row.map_err(|e| e.to_string())?;
                if !std::path::Path::new(&p).exists() {
                    keys.push(k);
                }
            }
            keys
        };
        if missing_keys.is_empty() {
            return Ok(0);
        }
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        {
            let mut del = tx
                .prepare("DELETE FROM media_archive WHERE archive_key = ?1")
                .map_err(|e| e.to_string())?;
            for key in &missing_keys {
                del.execute(params![key]).map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(missing_keys.len())
    }

    pub fn delete_archived_entry(&self, archive_key: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM media_archive WHERE archive_key = ?1", params![archive_key])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn is_archived_local_path(&self, local_path: &str) -> bool {
        let Ok(conn) = self.conn.lock() else {
            return false;
        };
        conn.query_row(
            "SELECT 1 FROM media_archive WHERE local_path = ?1 LIMIT 1",
            params![local_path],
            |_| Ok(true),
        )
        .unwrap_or(false)
    }

    pub fn has_active_tasks(&self) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let cnt: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM download_tasks WHERE status IN ('queued', 'running')",
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        Ok(cnt > 0)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveEntry {
    pub archive_key: String,
    pub platform: String,
    pub source_id: String,
    pub media_id: String,
    pub local_path: String,
    pub archived_at: String,
    pub exists: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_x_creator_history_and_clearing() {
        let tmp = std::env::temp_dir().join(format!("mv_test_{}.db", uuid::Uuid::new_v4()));
        let db = Database::open(&tmp).expect("open temp db");

        db.upsert_x_creator("NASA", "NASA Official", "").unwrap();
        db.upsert_x_creator("SpaceX", "SpaceX", "").unwrap();
        assert_eq!(db.list_x_creators().unwrap().len(), 2);

        db.save_x_media_items(&[
            XMediaItem {
                id: "100_1".into(),
                creator_handle: "NASA".into(),
                tweet_id: "100".into(),
                media_type: "image".into(),
                date: "2026-12-01".into(),
                title: "Deep space".into(),
                thumb_url: "".into(),
                media_url: "https://example.com/1.jpg".into(),
                resolution: "4096x2730".into(),
                duration_sec: 0,
                size_bytes: 1024,
                archived: false,
                metadata_json: "{}".into(),
            },
            XMediaItem {
                id: "200_1".into(),
                creator_handle: "SpaceX".into(),
                tweet_id: "200".into(),
                media_type: "video".into(),
                date: "2026-12-02".into(),
                title: "Launch".into(),
                thumb_url: "".into(),
                media_url: "https://example.com/2.mp4".into(),
                resolution: "1920x1080".into(),
                duration_sec: 60,
                size_bytes: 2048,
                archived: false,
                metadata_json: "{}".into(),
            },
        ])
        .unwrap();

        assert_eq!(db.list_x_media_cache(Some("NASA")).unwrap().len(), 1);
        assert_eq!(db.list_x_media_cache(None).unwrap().len(), 2);

        // Clear current media list for NASA only; history creator stays
        db.clear_x_media_cache(Some("NASA")).unwrap();
        assert_eq!(db.list_x_media_cache(Some("NASA")).unwrap().len(), 0);
        assert_eq!(db.list_x_creators().unwrap().len(), 2);

        // Remove SpaceX creator completely
        db.remove_x_creator("SpaceX").unwrap();
        assert_eq!(db.list_x_creators().unwrap().len(), 1);
        assert_eq!(db.list_x_media_cache(None).unwrap().len(), 0);

        // Clear all history creators
        db.clear_all_x_creators().unwrap();
        assert_eq!(db.list_x_creators().unwrap().len(), 0);

        // Archive deduplication check
        assert!(!db.is_archived("X:100_1").unwrap());
        db.mark_archived("X:100_1", "X", "NASA", "100_1", "/tmp/nonexistent_mv_1.jpg").unwrap();
        db.mark_archived("TG:200_1", "TG", "TechChan", "200_1", &tmp.to_string_lossy()).unwrap();
        assert!(db.is_archived("X:100_1").unwrap());
        assert_eq!(db.archive_count().unwrap(), 2);

        // SQL-level platform & keyword filtering
        assert_eq!(db.list_archived_media(Some("TG"), None).unwrap().len(), 1);
        assert_eq!(db.list_archived_media(Some("ALL"), Some("nasa")).unwrap().len(), 1);
        assert_eq!(db.list_archived_media(Some("WEB"), Some("nasa")).unwrap().len(), 0);

        // Prune missing files removes nonexistent X entry but preserves existing file
        let pruned = db.prune_missing_archived_media().unwrap();
        assert_eq!(pruned, 1);
        assert_eq!(db.archive_count().unwrap(), 1);
        assert!(!db.is_archived("X:100_1").unwrap());
        assert!(db.is_archived("TG:200_1").unwrap());

        let _ = std::fs::remove_file(PathBuf::from(tmp));
    }
}

