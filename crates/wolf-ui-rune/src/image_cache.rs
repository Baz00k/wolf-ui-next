//! Persistent icon/cover cache: the raw bytes Wolf's `get-icon` returned, kept across sessions so
//! a reopened Wolf UI draws covers without waiting on the network.
//!
//! Where it lives (first match wins):
//!
//! 1. `WOLF_UI_CACHE_DIR` — an explicit directory (images go in `<dir>/images`).
//! 2. `XDG_CACHE_HOME/wolf-ui`.
//! 3. `/home/retro/.cache/wolf-ui`, Wolf's persistent mount ([`crate::env::persistent_dir`], the
//!    same rule the preferences file follows).
//!
//! `WOLF_UI_IMAGE_CACHE=false` (or `0`/`no`/`off`) turns it off.
//!
//! What is stored: the source bytes, not decoded pixels. Fetching is the slow part (Wolf downloads
//! every `http(s)` icon again on every request) while decoding runs off the UI thread in
//! milliseconds. Bytes also don't depend on the session's resolution, and they are what
//! revalidation compares.
//!
//! File format (one file per icon path, named by the path's BLAKE3 hash):
//! `WUIC` + version byte + 3 zero bytes, the payload's BLAKE3 hash (32 bytes), the icon path's
//! length (u32 LE) and bytes, the payload length (u64 LE), the payload. A file whose header,
//! path, length or hash does not check out is deleted and treated as a miss, so a torn or
//! corrupt file never draws garbage. Writes go to a temp file renamed into place.
//!
//! Size: the whole directory is capped at [`MAX_BYTES`]. A running total of the stored bytes is
//! learned once by scanning the directory, then kept in step on writes and deletes; only when it
//! exceeds the cap is the directory scanned again and the least recently used files (by mtime,
//! bumped on every hit) deleted until it fits. Filling a cold cache is O(1) stats per write, not
//! a full rescan per cover.
//!
//! Every method does blocking file IO: call them from `tokio::task::spawn_blocking`, never from
//! the UI thread.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
#[cfg(test)]
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime};

pub const CACHE_DIR_ENV: &str = "WOLF_UI_CACHE_DIR";
pub const IMAGE_CACHE_ENV: &str = "WOLF_UI_IMAGE_CACHE";
/// Size cap for the whole image directory. A typical cover is 10 KB–2.5 MB.
pub const MAX_BYTES: u64 = 64 * 1024 * 1024;

const MAGIC: &[u8; 8] = b"WUIC\x01\0\0\0";
const HASH_LEN: usize = 32;
const EXT: &str = "img";
const TMP_EXT: &str = "tmp";
/// A temp file this old is from a process that died mid-write.
const STALE_TMP: Duration = Duration::from_secs(60);

pub type Hash = [u8; HASH_LEN];

/// BLAKE3 of an icon's bytes: what revalidation compares.
pub fn content_hash(bytes: &[u8]) -> Hash {
    *blake3::hash(bytes).as_bytes()
}

/// A verified cache entry.
pub struct Cached {
    pub bytes: Arc<[u8]>,
    pub hash: Hash,
}

#[derive(Debug)]
pub struct DiskCache {
    dir: PathBuf,
    max_bytes: u64,
    /// Running total of the `.img` file sizes in `dir`, valid once `scanned` is set.
    total: AtomicU64,
    /// Set when the one initial directory scan has filled `total`.
    scanned: OnceLock<()>,
    /// Directory scans, to prove the cap check stays O(1) per write.
    #[cfg(test)]
    scans: AtomicUsize,
}

impl DiskCache {
    /// The cache configured by the environment, or `None` when it is turned off. No IO.
    pub fn from_env() -> Option<DiskCache> {
        dir_from(|key| std::env::var(key).ok()).map(|dir| DiskCache::new(dir, MAX_BYTES))
    }

    pub fn new(dir: PathBuf, max_bytes: u64) -> DiskCache {
        DiskCache {
            dir,
            max_bytes,
            total: AtomicU64::new(0),
            scanned: OnceLock::new(),
            #[cfg(test)]
            scans: AtomicUsize::new(0),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn file(&self, key: &str) -> PathBuf {
        let name = blake3::hash(key.as_bytes()).to_hex();
        self.dir.join(format!("{}.{EXT}", &name[..32]))
    }

    /// The bytes cached for `key`, if a valid entry exists. Marks the entry recently used.
    /// A corrupt, partial or mismatched file is deleted.
    pub fn read(&self, key: &str) -> Option<Cached> {
        let path = self.file(key);
        // Read+write so the hit can bump the mtime (the LRU clock) on the same descriptor.
        let (mut file, writable) = match OpenOptions::new().read(true).write(true).open(&path) {
            Ok(file) => (file, true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
            Err(_) => (File::open(&path).ok()?, false),
        };
        let mut raw = Vec::new();
        if file.read_to_end(&mut raw).is_err() {
            return None;
        }
        match parse(&raw, key) {
            Some(cached) => {
                if writable {
                    let _ = file.set_modified(SystemTime::now());
                }
                Some(cached)
            }
            None => {
                tracing::warn!(path = %path.display(), "dropping corrupt image cache entry");
                let len = fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
                // Learn the total before the file disappears, so the delete can be accounted for.
                self.learn_total();
                if fs::remove_file(&path).is_ok() {
                    self.subtract_total(len);
                }
                None
            }
        }
    }

    /// Store `bytes` for `key` atomically (temp file + rename), then evict only if the running
    /// total crossed the cap. Payloads larger than the whole cap are not stored.
    pub fn write(&self, key: &str, bytes: &[u8], hash: &Hash) -> io::Result<()> {
        if bytes.len() as u64 > self.max_bytes {
            return Ok(());
        }
        fs::create_dir_all(&self.dir)?;
        self.learn_total();
        let path = self.file(key);
        let stored = entry_len(key, bytes.len());
        let replaced = fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let tmp = path.with_extension(format!(
            "{}.{}.{TMP_EXT}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let result = (|| {
            let mut file = File::create(&tmp)?;
            file.write_all(MAGIC)?;
            file.write_all(hash)?;
            file.write_all(&(key.len() as u32).to_le_bytes())?;
            file.write_all(key.as_bytes())?;
            file.write_all(&(bytes.len() as u64).to_le_bytes())?;
            file.write_all(bytes)?;
            // No fsync: a file torn by a crash fails its hash check on the next read and is
            // dropped, which is cheaper than syncing every cover.
            drop(file);
            fs::rename(&tmp, &path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result?;
        self.add_total(stored);
        self.subtract_total(replaced);
        if self.total.load(Ordering::Relaxed) > self.max_bytes {
            self.evict();
        }
        Ok(())
    }

    /// Forget `key` (Wolf no longer has that icon).
    pub fn remove(&self, key: &str) {
        let path = self.file(key);
        let len = fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        self.learn_total();
        if fs::remove_file(&path).is_ok() {
            self.subtract_total(len);
        }
    }

    /// Fill `total` from one directory scan. Later writes keep it in step, so this is the only
    /// full scan unless the cap is exceeded. Also drops temp files from a process that died
    /// mid-write.
    fn learn_total(&self) {
        if self.scanned.get().is_some() {
            return;
        }
        self.scanned.get_or_init(|| {
            let total: u64 = self.scan().iter().map(|(_, len, _)| *len).sum();
            self.total.store(total, Ordering::Relaxed);
        });
    }

    /// Scan the directory: the `.img` entries with their mtime and size, deleting stale temp
    /// files on the way.
    fn scan(&self) -> Vec<(SystemTime, u64, PathBuf)> {
        #[cfg(test)]
        self.scans.fetch_add(1, Ordering::Relaxed);
        let Ok(dir) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let now = SystemTime::now();
        let mut entries = Vec::new();
        for entry in dir.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            match path.extension().and_then(|e| e.to_str()) {
                Some(EXT) => entries.push((modified, meta.len(), path)),
                Some(TMP_EXT) if now.duration_since(modified).unwrap_or_default() > STALE_TMP => {
                    let _ = fs::remove_file(&path);
                }
                _ => {}
            }
        }
        entries
    }

    /// Delete the least recently used entries until the directory fits the cap. The scan also
    /// corrects `total` if another process changed the directory behind our back.
    fn evict(&self) {
        let mut entries = self.scan();
        let mut total: u64 = entries.iter().map(|(_, len, _)| *len).sum();
        if total <= self.max_bytes {
            self.total.store(total, Ordering::Relaxed);
            return;
        }
        entries.sort_by_key(|(modified, _, _)| *modified);
        for (_, len, path) in entries {
            if total <= self.max_bytes {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                total -= len;
            }
        }
        self.total.store(total, Ordering::Relaxed);
    }

    fn add_total(&self, len: u64) {
        self.total.fetch_add(len, Ordering::Relaxed);
    }

    /// Subtract `len` without ever wrapping below zero (an adjusted total must stay usable).
    fn subtract_total(&self, len: u64) {
        let _ = self
            .total
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |total| {
                Some(total.saturating_sub(len))
            });
    }
}

/// The byte length of the file `write` produces for `key` and `payload` bytes (header included).
fn entry_len(key: &str, payload: usize) -> u64 {
    (MAGIC.len() + HASH_LEN + 4 + key.len() + 8 + payload) as u64
}

/// The image cache directory for an environment, or `None` when the cache is off.
fn dir_from(get: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    if get(IMAGE_CACHE_ENV).and_then(|v| crate::env::parse_flag(&v)) == Some(false) {
        return None;
    }
    let root = get(CACHE_DIR_ENV)
        .filter(|v| !v.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::env::persistent_dir(&get, "XDG_CACHE_HOME", ".cache"));
    Some(root.join("images"))
}

fn parse(raw: &[u8], key: &str) -> Option<Cached> {
    let rest = raw.strip_prefix(MAGIC)?;
    let (hash, rest) = rest.split_first_chunk::<HASH_LEN>()?;
    let (key_len, rest) = rest.split_first_chunk::<4>()?;
    let key_len = u32::from_le_bytes(*key_len) as usize;
    let (stored_key, rest) = rest.split_at_checked(key_len)?;
    if stored_key != key.as_bytes() {
        return None;
    }
    let (len, payload) = rest.split_first_chunk::<8>()?;
    if u64::from_le_bytes(*len) != payload.len() as u64 || payload.is_empty() {
        return None;
    }
    if content_hash(payload) != *hash {
        return None;
    }
    Some(Cached {
        bytes: payload.into(),
        hash: *hash,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "https://example.test/covers/game.png";

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "wolf-ui-image-cache-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn cache(name: &str, max_bytes: u64) -> DiskCache {
        DiskCache::new(temp_dir(name), max_bytes)
    }

    fn put(cache: &DiskCache, key: &str, bytes: &[u8]) {
        cache.write(key, bytes, &content_hash(bytes)).unwrap();
    }

    #[test]
    fn a_written_entry_reads_back_with_its_hash() {
        let cache = cache("hit", MAX_BYTES);
        assert!(cache.read(KEY).is_none(), "a cold cache misses");
        put(&cache, KEY, b"cover bytes");
        let hit = cache.read(KEY).expect("hit");
        assert_eq!(&*hit.bytes, b"cover bytes");
        assert_eq!(hit.hash, content_hash(b"cover bytes"));
        assert!(cache.read("icons/other.png").is_none(), "other keys miss");
        let leftovers: Vec<_> = fs::read_dir(cache.dir())
            .unwrap()
            .flatten()
            .filter(|e| e.path().extension().and_then(|e| e.to_str()) != Some(EXT))
            .collect();
        assert!(leftovers.is_empty(), "no temp files left: {leftovers:?}");
    }

    #[test]
    fn a_rewrite_replaces_the_entry() {
        let cache = cache("rewrite", MAX_BYTES);
        put(&cache, KEY, b"old cover");
        put(&cache, KEY, b"new cover");
        assert_eq!(&*cache.read(KEY).unwrap().bytes, b"new cover");
        assert_eq!(fs::read_dir(cache.dir()).unwrap().count(), 1);
    }

    #[test]
    fn corrupt_truncated_or_foreign_files_are_dropped_as_misses() {
        let cache = cache("corrupt", MAX_BYTES);
        let file = cache.file(KEY);
        let corrupt = |cache: &DiskCache, edit: &dyn Fn(&mut Vec<u8>)| {
            put(cache, KEY, b"cover bytes that will be damaged");
            let mut raw = fs::read(&file).unwrap();
            edit(&mut raw);
            fs::write(&file, raw).unwrap();
            let hit = cache.read(KEY);
            assert!(hit.is_none(), "damaged entry must not be served");
            assert!(!file.exists(), "damaged entry is deleted");
        };
        // A flipped payload byte (bit rot, or a write torn by a crash).
        corrupt(&cache, &|raw| *raw.last_mut().unwrap() ^= 0xff);
        // A partial write.
        corrupt(&cache, &|raw| raw.truncate(raw.len() - 5));
        // An empty file.
        corrupt(&cache, &|raw| raw.clear());
        // Not our format.
        corrupt(&cache, &|raw| raw[0] = b'X');
        // An entry for another path under this name.
        corrupt(&cache, &|raw| raw[MAGIC.len() + HASH_LEN + 4] ^= 1);
    }

    #[test]
    fn the_cap_evicts_the_least_recently_used_entries() {
        let entry = vec![7u8; 1000];
        // Room for two entries (each 1000 bytes plus a small header), not three.
        let cache = cache("cap", 2500);
        put(&cache, "a", &entry);
        put(&cache, "b", &entry);
        let past = SystemTime::now() - Duration::from_secs(60);
        File::options()
            .write(true)
            .open(cache.file("a"))
            .unwrap()
            .set_modified(past - Duration::from_secs(10))
            .unwrap();
        File::options()
            .write(true)
            .open(cache.file("b"))
            .unwrap()
            .set_modified(past)
            .unwrap();
        // Reading "a" makes it the most recently used, so "b" is evicted instead.
        assert!(cache.read("a").is_some());
        put(&cache, "c", &entry);
        assert!(cache.read("a").is_some(), "recently read entry survives");
        assert!(
            cache.read("b").is_none(),
            "least recently used entry evicted"
        );
        assert!(cache.read("c").is_some(), "new entry stored");
        let total: u64 = fs::read_dir(cache.dir())
            .unwrap()
            .flatten()
            .map(|e| e.metadata().unwrap().len())
            .sum();
        assert!(total <= 2500, "directory fits the cap: {total}");
    }

    #[test]
    fn a_payload_bigger_than_the_cap_is_not_stored() {
        let cache = cache("huge", 100);
        put(&cache, KEY, &[1u8; 200]);
        assert!(cache.read(KEY).is_none());
    }

    #[test]
    fn stale_temp_files_are_cleaned_up_on_the_next_write() {
        let cache = cache("tmp", MAX_BYTES);
        fs::create_dir_all(cache.dir()).unwrap();
        let stale = cache.dir().join(format!("deadbeef.1.0.{TMP_EXT}"));
        fs::write(&stale, b"half a cover").unwrap();
        File::options()
            .write(true)
            .open(&stale)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(600))
            .unwrap();
        put(&cache, KEY, b"cover");
        assert!(!stale.exists());
    }

    #[test]
    fn writes_rescan_the_directory_once_not_once_per_file() {
        // Filling a cold cache with N covers must not be O(N²) stat calls: the running total,
        // learned once, is enough until the cap is exceeded.
        let cache = cache("scans", MAX_BYTES);
        const N: usize = 32;
        for i in 0..N {
            put(&cache, &format!("cover-{i}"), &[i as u8; 400]);
        }
        let scans = cache.scans.load(Ordering::Relaxed);
        println!("{N} writes -> {scans} directory scan(s)");
        assert!(
            scans <= 1,
            "expected at most one directory scan for {N} writes, saw {scans}"
        );
    }

    #[test]
    fn the_directory_comes_from_the_environment() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |key: &str| {
                pairs
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, v)| v.to_string())
            }
        };
        assert_eq!(
            dir_from(env(&[])),
            Some(PathBuf::from("/home/retro/.cache/wolf-ui/images")),
            "default: Wolf's persistent app state mount"
        );
        assert_eq!(
            dir_from(env(&[("XDG_CACHE_HOME", "/xdg")])),
            Some(PathBuf::from("/xdg/wolf-ui/images"))
        );
        assert_eq!(
            dir_from(env(&[
                ("XDG_CACHE_HOME", "/xdg"),
                (CACHE_DIR_ENV, "/srv/wolf-ui-cache")
            ])),
            Some(PathBuf::from("/srv/wolf-ui-cache/images"))
        );
        assert_eq!(
            dir_from(env(&[(CACHE_DIR_ENV, "  ")])),
            Some(PathBuf::from("/home/retro/.cache/wolf-ui/images")),
            "an empty override is ignored"
        );
        for off in ["false", "0", "no", "OFF"] {
            let pairs: &'static [(&'static str, &'static str)] = match off {
                "false" => &[(IMAGE_CACHE_ENV, "false"), (CACHE_DIR_ENV, "/x")],
                "0" => &[(IMAGE_CACHE_ENV, "0")],
                "no" => &[(IMAGE_CACHE_ENV, "no")],
                _ => &[(IMAGE_CACHE_ENV, "OFF")],
            };
            assert_eq!(dir_from(env(pairs)), None, "{IMAGE_CACHE_ENV}={off}");
        }
        assert!(dir_from(env(&[(IMAGE_CACHE_ENV, "true")])).is_some());
    }
}
