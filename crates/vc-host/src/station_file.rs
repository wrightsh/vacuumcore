//! The station file, `station.json`: what a station chooses about where
//! its files are (Goal 15, D158). Today that is the recipe folder alone.
//!
//! It sits with the tool's station data, beside the behaviors directory,
//! so every application that runs the tool reads the same choice.
//!
//! ```json
//! { "format": 1, "recipes_dir": "/srv/recipes" }
//! ```

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

/// The station file's name, beside the behaviors directory.
pub const STATION_FILE: &str = "station.json";

/// What `station.json` holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StationFile {
    /// The recipe folder chosen for this station; `None` for the
    /// default. `--recipes` comes first.
    pub recipes_dir: Option<PathBuf>,
}

impl StationFile {
    /// Read `path`. A missing file is a station that has chosen nothing.
    /// A file that cannot be read, another format, or an unknown key is
    /// refused, naming the file.
    pub fn load(path: &Path) -> Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
        };
        Self::parse(&text).with_context(|| format!("in {}", path.display()))
    }

    fn parse(text: &str) -> Result<Self> {
        let root: serde_json::Value = serde_json::from_str(text)?;
        let Some(map) = root.as_object() else {
            bail!("the station file is not an object");
        };
        let mut file = Self::default();
        let mut format = None;
        for (key, value) in map {
            match key.as_str() {
                "format" => format = value.as_u64(),
                "recipes_dir" => {
                    file.recipes_dir = match value {
                        serde_json::Value::Null => None,
                        serde_json::Value::String(dir) if !dir.trim().is_empty() => {
                            Some(PathBuf::from(dir))
                        }
                        _ => bail!("`recipes_dir` is not the name of a folder"),
                    }
                }
                other => bail!("unknown key `{other}`"),
            }
        }
        match format {
            Some(1) => Ok(file),
            Some(n) => bail!("format {n} is not known here; this version reads format 1"),
            None => bail!("no `format`"),
        }
    }

    /// Write `path` through a temporary file, making its folder.
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("making {}", dir.display()))?;
        }
        let mut map = serde_json::Map::new();
        map.insert("format".to_owned(), 1.into());
        if let Some(dir) = &self.recipes_dir {
            map.insert(
                "recipes_dir".to_owned(),
                dir.to_string_lossy().into_owned().into(),
            );
        }
        let text = format!("{:#}\n", serde_json::Value::Object(map));
        let temporary = path.with_extension("json.tmp");
        std::fs::write(&temporary, text)
            .with_context(|| format!("writing {}", temporary.display()))?;
        std::fs::rename(&temporary, path).with_context(|| format!("writing {}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_station_file_round_trips_and_a_missing_one_chooses_nothing() {
        let dir = std::env::temp_dir().join(format!("vc-station-file-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("nested").join(STATION_FILE);
        assert_eq!(StationFile::load(&path).unwrap(), StationFile::default());
        let file = StationFile {
            recipes_dir: Some("/srv/recipes".into()),
        };
        file.save(&path).unwrap();
        assert_eq!(StationFile::load(&path).unwrap(), file);
        // Back to the default: the file stays, with no folder in it.
        StationFile::default().save(&path).unwrap();
        assert_eq!(StationFile::load(&path).unwrap(), StationFile::default());
        assert!(path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn each_refusal_names_what_is_wrong() {
        for (text, said) in [
            ("[]", "not an object"),
            ("{}", "no `format`"),
            (r#"{ "format": 2 }"#, "format 2"),
            (r#"{ "format": 1, "recipe_dir": "/r" }"#, "`recipe_dir`"),
            (r#"{ "format": 1, "recipes_dir": 3 }"#, "`recipes_dir`"),
            (r#"{ "format": 1, "recipes_dir": " " }"#, "`recipes_dir`"),
        ] {
            let e = StationFile::parse(text).unwrap_err().to_string();
            assert!(e.contains(said), "{text}: {e}");
        }
        assert_eq!(
            StationFile::parse(r#"{ "format": 1, "recipes_dir": null }"#).unwrap(),
            StationFile::default()
        );
    }
}
