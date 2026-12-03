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

pub const MIN_OPACITY: f64 = 0.3;

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// The opacity of the window background. Compositors such as SwayFX,
    /// Hyprland and MangoWM can blur what shows through.
    pub opacity: f64,
    pub theme: Theme,
    pub show_hidden: bool,
    pub view: View,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            opacity: 1.0,
            theme: Theme::System,
            show_hidden: false,
            view: View::Grid,
        }
    }
}

impl Settings {
    fn sanitized(mut self) -> Self {
        self.opacity = if self.opacity.is_finite() {
            self.opacity.clamp(MIN_OPACITY, 1.0)
        } else {
            1.0
        };
        self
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
            .unwrap_or_default()
            .sanitized())
    })
    .await
}

#[tauri::command]
pub async fn save_settings(settings: Settings) -> Result<Settings, String> {
    let settings = settings.sanitized();
    let saved = settings.clone();
    blocking(move || {
        let path = path().ok_or("The configuration folder is unavailable")?;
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
    fn fills_missing_and_invalid_values() {
        let settings: Settings = serde_json::from_str(r#"{"opacity": 0.01}"#).unwrap();
        assert_eq!(settings.sanitized().opacity, MIN_OPACITY);
        let settings: Settings = serde_json::from_str(r#"{"theme": "dark"}"#).unwrap();
        assert_eq!(settings.theme, Theme::Dark);
        assert_eq!(settings.opacity, 1.0);
        assert!(serde_json::from_str::<Settings>(r#"{"theme": "neon"}"#).is_err());
    }
}
