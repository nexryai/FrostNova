use crate::blocking;
use serde::{Deserialize, Serialize};
use std::{fs, io::Write, path::PathBuf};

#[derive(Clone, Copy, Serialize, Deserialize, Default, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Serialize, Deserialize, Default, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum View {
    #[default]
    Grid,
    List,
}

/// The color of folder icons, the selection and other highlights.
#[derive(Clone, Copy, Serialize, Deserialize, Default, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    Sky,
    Blue,
    Violet,
    Pink,
    Rose,
    Orange,
    Amber,
    Green,
    #[default]
    Teal,
    Slate,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub favorites: Vec<String>,
    pub theme: Theme,
    pub accent: Accent,
    pub show_hidden: bool,
    pub view: View,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            favorites: Vec::new(),
            theme: Theme::System,
            accent: Accent::default(),
            show_hidden: false,
            view: View::Grid,
        }
    }
}

fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("frostnova/settings.json"))
}

#[tauri::command]
pub async fn load_settings() -> Result<Settings, String> {
    blocking(|| {
        Ok(path()
            .and_then(|path| fs::read(path).ok())
            .and_then(|data| serde_json::from_slice::<Settings>(&data).ok())
            .unwrap_or_default())
    })
    .await
}

#[tauri::command]
pub async fn save_settings(settings: Settings) -> Result<Settings, String> {
    let saved = settings.clone();
    blocking(move || {
        let path = path().ok_or("The configuration directory is unavailable")?;
        let directory = path.parent().unwrap();
        fs::create_dir_all(directory).map_err(|error| error.to_string())?;
        let mut file = tempfile::NamedTempFile::new_in(directory).map_err(|e| e.to_string())?;
        serde_json::to_writer_pretty(&mut file, &saved).map_err(|e| e.to_string())?;
        file.write_all(b"\n").map_err(|e| e.to_string())?;
        file.persist(path).map_err(|e| e.to_string())?;
        Ok(())
    })
    .await?;
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_missing_values() {
        let settings: Settings = serde_json::from_str(r#"{"accent": "rose"}"#).unwrap();
        assert_eq!(settings.accent, Accent::Rose);
        assert_eq!(settings.theme, Theme::System);
        // Settings from earlier versions still load.
        let settings: Settings = serde_json::from_str(r#"{"opacity": 0.6}"#).unwrap();
        assert_eq!(settings, Settings::default());
        assert!(serde_json::from_str::<Settings>(r#"{"accent": "neon"}"#).is_err());
    }
}
