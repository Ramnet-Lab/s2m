//! Small JSON files: read with a fallback, written atomically (tmp + rename),
//! as monitor.py does, so the Python and Rust dashboards can share them.

use serde::Serialize;
use serde::de::DeserializeOwned;
use std::path::Path;

/// The file's contents, or `T::default()` if it is missing or unreadable.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> T {
    std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Write pretty JSON (indent 2, like the Python side) via a temporary file.
pub fn save<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(value).map_err(std::io::Error::other)?)?;
    std::fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_fallback() {
        let dir = std::env::temp_dir().join(format!("s2m-store-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("x.json");
        assert_eq!(load::<Vec<u32>>(&p), Vec::<u32>::new());
        save(&p, &vec![1u32, 2, 3]).unwrap();
        assert_eq!(load::<Vec<u32>>(&p), vec![1, 2, 3]);
        std::fs::write(&p, "not json").unwrap();
        assert_eq!(load::<Vec<u32>>(&p), Vec::<u32>::new());
        std::fs::remove_dir_all(dir).ok();
    }
}
