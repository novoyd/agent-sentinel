use std::path::PathBuf;

use crate::types::SentinelState;

fn state_file_path() -> PathBuf {
    std::env::var("SENTINEL_STATE_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("data/sentinel-state.json"))
}

pub fn load_state() -> Result<Option<SentinelState>, String> {
    let path = state_file_path();
    match std::fs::read_to_string(&path) {
        Ok(contents) => serde_json::from_str(&contents)
            .map(Some)
            .map_err(|error| format!("Failed to parse state file {}: {}", path.display(), error)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("Failed to read state file {}: {}", path.display(), error)),
    }
}

pub fn save_state(state: &SentinelState) -> Result<(), String> {
    let path = state_file_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("Failed to create state dir {}: {}", parent.display(), error))?;
    }

    let json = serde_json::to_string_pretty(state)
        .map_err(|error| format!("Failed to serialize state: {}", error))?;
    std::fs::write(&path, json)
        .map_err(|error| format!("Failed to write state file {}: {}", path.display(), error))
}
