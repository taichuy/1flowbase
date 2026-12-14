//! Disk-backed FK membership. Two archive passes, fixed 256 buckets, bounded read cache.
use anyhow::Result;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{Read, Write},
    path::PathBuf,
};

const CACHE_LIMIT: usize = 16 * 1024 * 1024;
pub(super) struct KeyIndex {
    path: PathBuf,
    writers: BTreeMap<u8, File>,
    cache: BTreeMap<u8, Vec<[u8; 32]>>,
    cache_bytes: usize,
}
impl KeyIndex {
    pub fn new() -> Result<Self> {
        let path =
            std::env::temp_dir().join(format!("1flowbase-settings-index-{}", uuid::Uuid::now_v7()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new().mode(0o700).create(&path)?;
        }
        #[cfg(not(unix))]
        std::fs::create_dir(&path)?;
        Ok(Self {
            path,
            writers: BTreeMap::new(),
            cache: BTreeMap::new(),
            cache_bytes: 0,
        })
    }
    fn digest(table: &str, columns: &[String], values: &[&Value]) -> Result<[u8; 32]> {
        Ok(Sha256::digest(serde_json::to_vec(&(table, columns, values))?).into())
    }
    pub fn insert(&mut self, table: &str, columns: &[String], row: &Value) -> Result<()> {
        let null = Value::Null;
        let values = columns
            .iter()
            .map(|c| row.get(c).unwrap_or(&null))
            .collect::<Vec<_>>();
        if values.iter().any(|v| v.is_null()) {
            return Ok(());
        }
        self.insert_hash(Self::digest(table, columns, &values)?)
    }
    pub(super) fn record_identity(&mut self, key: impl serde::Serialize) -> Result<()> {
        self.insert_hash(Sha256::digest(serde_json::to_vec(&key)?).into())
    }
    fn insert_hash(&mut self, digest: [u8; 32]) -> Result<()> {
        let bucket = digest[0];
        if !self.writers.contains_key(&bucket) {
            self.writers
                .insert(bucket, File::create(self.path.join(bucket.to_string()))?);
        }
        self.writers
            .get_mut(&bucket)
            .expect("opened bucket")
            .write_all(&digest)?;
        Ok(())
    }
    pub fn finish(&mut self) -> Result<()> {
        for writer in self.writers.values_mut() {
            writer.flush()?
        }
        self.writers.clear();
        Ok(())
    }

    pub fn contains(
        &mut self,
        table: &str,
        parent_columns: &[String],
        child_columns: &[String],
        row: &Value,
    ) -> Result<bool> {
        let null = Value::Null;
        let values = child_columns
            .iter()
            .map(|c| row.get(c).unwrap_or(&null))
            .collect::<Vec<_>>();
        self.lookup(Self::digest(table, parent_columns, &values)?, false)
    }
    pub(super) fn occurs_once(&mut self, key: impl serde::Serialize) -> Result<bool> {
        self.lookup(Sha256::digest(serde_json::to_vec(&key)?).into(), true)
    }
    fn lookup(&mut self, digest: [u8; 32], unique: bool) -> Result<bool> {
        // Preserve multiplicity: FK lookup needs existence, whereas archive
        // membership cannot allow a second upsert to overwrite the first.
        let matches = |keys: &[[u8; 32]]| {
            let i = keys.partition_point(|key| *key < digest);
            keys.get(i) == Some(&digest) && (!unique || keys.get(i + 1) != Some(&digest))
        };
        let bucket = digest[0];
        if let Some(keys) = self.cache.get(&bucket) {
            return Ok(matches(keys));
        }
        let path = self.path.join(bucket.to_string());
        let mut file = match File::open(path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        let bytes = file.metadata()?.len();
        if bytes > CACHE_LIMIT as u64 {
            let mut key = [0u8; 32];
            let mut found = false;
            loop {
                match file.read_exact(&mut key) {
                    Ok(()) if key == digest => {
                        if !unique || found {
                            return Ok(!unique);
                        }
                        found = true;
                    }
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(found),
                    Err(e) => return Err(e.into()),
                }
            }
        }
        if self.cache_bytes + bytes as usize > CACHE_LIMIT {
            self.cache.clear();
            self.cache_bytes = 0;
        }
        let mut raw = Vec::with_capacity(bytes as usize);
        file.read_to_end(&mut raw)?;
        let mut keys = raw.as_chunks::<32>().0.to_vec();
        keys.sort_unstable();
        let found = matches(&keys);
        self.cache_bytes += keys.len() * 32;
        self.cache.insert(bucket, keys);
        Ok(found)
    }
}
impl Drop for KeyIndex {
    fn drop(&mut self) {
        self.writers.clear();
        let _ = std::fs::remove_dir_all(&self.path);
    }
}
