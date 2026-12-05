use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

pub(crate) const MAX_STORAGE_BYTES: usize = 128 * 1024;

pub(crate) struct Storage(PathBuf);

impl Storage {
    pub(crate) fn new(directory: PathBuf) -> Self {
        Self(directory)
    }

    pub(crate) fn load(&self) -> io::Result<BTreeMap<String, String>> {
        let file = match File::open(self.path()) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
            Err(error) => return Err(error),
        };
        let mut bytes = Vec::new();
        file.take(MAX_STORAGE_BYTES as u64 + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > MAX_STORAGE_BYTES {
            return Err(io::Error::other("plugin storage limit exceeded"));
        }
        Ok(serde_json::from_slice(&bytes)?)
    }

    pub(crate) fn save(&self, values: &BTreeMap<String, String>) -> io::Result<()> {
        let bytes = serde_json::to_vec(values)?;
        if bytes.len() > MAX_STORAGE_BYTES {
            return Err(io::Error::other("plugin storage limit exceeded"));
        }
        let mut file = tempfile::NamedTempFile::new_in(&self.0)?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        file.persist(self.path())?;
        Ok(())
    }

    fn path(&self) -> PathBuf {
        Path::join(&self.0, "local-storage.json")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_oversize_update_does_not_replace_saved_values() {
        let directory = tempfile::tempdir().unwrap();
        let storage = Storage::new(directory.path().to_owned());
        assert!(storage.load().unwrap().is_empty());
        let initial = BTreeMap::from([("dashboard".into(), "{\"order\":[1,2]}".into())]);
        storage.save(&initial).unwrap();
        let oversized = BTreeMap::from([("large".into(), "x".repeat(MAX_STORAGE_BYTES))]);
        assert!(storage.save(&oversized).is_err());
        assert_eq!(storage.load().unwrap(), initial);
    }
}
