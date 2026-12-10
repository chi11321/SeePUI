use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::config::AppConfig;
use crate::error::{CoreError, Result};
use crate::image::RgbaImage;

/// Maximum number of screenshots retained in persistent history before pruning the oldest entries.
pub const MAX_HISTORY_ENTRIES: usize = 50;

/// How a screenshot in history was produced/finalized.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryAction {
    Copy,
    Save,
    Pin,
    Scroll,
}

/// Metadata for a single persisted screenshot history item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: u64,
    /// Unix epoch timestamp in milliseconds when the capture was recorded.
    pub created_at_ms: u64,
    pub width: u32,
    pub height: u32,
    pub action: HistoryAction,
    /// Filename of the cached PNG inside the history directory (e.g. `capture-1700000000000.png`).
    pub file_name: String,
    /// Optional user-chosen save location when recorded from `Save`.
    pub saved_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct HistoryIndexFile {
    next_id: u64,
    entries: Vec<HistoryEntry>,
}

/// Disk-backed screenshot history manager (`index.toml` + PNG snapshots in the app config dir).
#[derive(Debug, Clone, Default)]
pub struct HistoryStore {
    next_id: u64,
    entries: Vec<HistoryEntry>,
}

impl HistoryStore {
    /// Returns the default OS-native directory for storing screenshot history.
    pub fn default_dir() -> PathBuf {
        AppConfig::default_config_dir().join("history")
    }

    pub fn index_path(dir: &Path) -> PathBuf {
        dir.join("index.toml")
    }

    pub fn entry_image_path(dir: &Path, entry: &HistoryEntry) -> PathBuf {
        dir.join(&entry.file_name)
    }

    pub fn entries(&self) -> &[HistoryEntry] {
        &self.entries
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Loads `index.toml` from `dir`, automatically dropping entries whose backing PNG was removed.
    pub fn load_from(dir: impl AsRef<Path>) -> Self {
        let dir = dir.as_ref();
        let path = Self::index_path(dir);
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        let Ok(parsed) = toml::from_str::<HistoryIndexFile>(&raw) else {
            return Self::default();
        };
        let mut entries: Vec<HistoryEntry> = parsed
            .entries
            .into_iter()
            .filter(|e| Self::entry_image_path(dir, e).exists())
            .collect();
        entries.sort_by(|a, b| {
            b.created_at_ms
                .cmp(&a.created_at_ms)
                .then_with(|| b.id.cmp(&a.id))
        });
        let max_id = entries.iter().map(|e| e.id).max().unwrap_or(0);
        Self {
            next_id: parsed.next_id.max(max_id + 1),
            entries,
        }
    }

    /// Persists an already-encoded PNG byte slice into `dir` without re-encoding, prepends a new
    /// [`HistoryEntry`], prunes entries over [`MAX_HISTORY_ENTRIES`], and writes `index.toml`.
    pub fn record_encoded_png(
        &mut self,
        dir: impl AsRef<Path>,
        width: u32,
        height: u32,
        png_bytes: &[u8],
        action: HistoryAction,
        saved_path: Option<PathBuf>,
    ) -> Result<HistoryEntry> {
        let dir = dir.as_ref();
        std::fs::create_dir_all(dir)?;

        let id = self.next_id.max(1);
        self.next_id = id + 1;
        let created_at_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let file_name = format!("capture-{created_at_ms}-{id}.png");
        let img_path = dir.join(&file_name);
        std::fs::write(&img_path, png_bytes)?;

        let entry = HistoryEntry {
            id,
            created_at_ms,
            width,
            height,
            action,
            file_name,
            saved_path,
        };
        self.entries.insert(0, entry.clone());

        while self.entries.len() > MAX_HISTORY_ENTRIES {
            if let Some(removed) = self.entries.pop() {
                let _ = std::fs::remove_file(Self::entry_image_path(dir, &removed));
            }
        }
        self.save_index(dir)?;
        Ok(entry)
    }

    /// Persists a screenshot PNG into `dir`, prepends a new [`HistoryEntry`], prunes entries over
    /// [`MAX_HISTORY_ENTRIES`], and writes `index.toml`.
    pub fn record(
        &mut self,
        dir: impl AsRef<Path>,
        image: &RgbaImage,
        action: HistoryAction,
        saved_path: Option<PathBuf>,
    ) -> Result<HistoryEntry> {
        let png = image.encode_png()?;
        self.record_encoded_png(dir, image.width(), image.height(), &png, action, saved_path)
    }

    /// Deletes a single entry by `id` (including its cached PNG) and updates `index.toml`.
    pub fn delete(&mut self, dir: impl AsRef<Path>, id: u64) -> Result<bool> {
        let dir = dir.as_ref();
        let Some(pos) = self.entries.iter().position(|e| e.id == id) else {
            return Ok(false);
        };
        let removed = self.entries.remove(pos);
        let _ = std::fs::remove_file(Self::entry_image_path(dir, &removed));
        self.save_index(dir)?;
        Ok(true)
    }

    /// Removes all history entries and their cached PNG files from `dir`.
    pub fn clear(&mut self, dir: impl AsRef<Path>) -> Result<()> {
        let dir = dir.as_ref();
        for entry in self.entries.drain(..) {
            let _ = std::fs::remove_file(Self::entry_image_path(dir, &entry));
        }
        self.save_index(dir)
    }

    fn save_index(&self, dir: &Path) -> Result<()> {
        std::fs::create_dir_all(dir)?;
        let file = HistoryIndexFile {
            next_id: self.next_id,
            entries: self.entries.clone(),
        };
        let encoded = toml::to_string_pretty(&file)
            .map_err(|e| CoreError::Config(format!("failed to serialize history TOML: {e}")))?;
        std::fs::write(Self::index_path(dir), encoded)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::RgbaColor;

    #[test]
    fn history_store_record_reload_delete_and_clear() {
        let dir = std::env::temp_dir().join(format!("seepui-history-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let mut store = HistoryStore::load_from(&dir);
        assert!(store.is_empty());

        let img1 = RgbaImage::filled(24, 16, RgbaColor::RED);
        let img2 = RgbaImage::filled(32, 20, RgbaColor::BLUE);

        let e1 = store
            .record(&dir, &img1, HistoryAction::Copy, None)
            .expect("record first");
        let e2 = store
            .record(
                &dir,
                &img2,
                HistoryAction::Save,
                Some(PathBuf::from("/tmp/out.png")),
            )
            .expect("record second");

        assert_eq!(store.len(), 2);
        assert_eq!(store.entries()[0].id, e2.id);
        assert!(HistoryStore::entry_image_path(&dir, &e1).exists());
        assert!(HistoryStore::entry_image_path(&dir, &e2).exists());

        let mut reloaded = HistoryStore::load_from(&dir);
        assert_eq!(reloaded.len(), 2);
        assert_eq!(reloaded.entries()[0].id, e2.id);
        assert_eq!(reloaded.entries()[1].id, e1.id);

        assert!(reloaded.delete(&dir, e1.id).unwrap());
        assert!(!HistoryStore::entry_image_path(&dir, &e1).exists());
        assert_eq!(reloaded.len(), 1);

        reloaded.clear(&dir).unwrap();
        assert!(reloaded.is_empty());
        assert!(!HistoryStore::entry_image_path(&dir, &e2).exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
