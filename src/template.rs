use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

/// Polymorphic storage interface for persisting timer templates.
pub trait TemplateStorage {
    fn load(&self) -> Result<BTreeMap<String, String>, String>;
    fn save(&self, templates: &BTreeMap<String, String>) -> Result<(), String>;
}

/// JSON-backed template store compatible with `template.json`.
#[derive(Debug, Clone)]
pub struct JsonTemplateStore {
    path: PathBuf,
}

impl JsonTemplateStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

impl TemplateStorage for JsonTemplateStore {
    fn load(&self) -> Result<BTreeMap<String, String>, String> {
        if !self.path.exists() {
            return Ok(BTreeMap::new());
        }
        let content = fs::read_to_string(&self.path)
            .map_err(|e| format!("Failed to read {}: {e}", self.path.display()))?;
        if content.trim().is_empty() {
            return Ok(BTreeMap::new());
        }
        serde_json::from_str(&content)
            .map_err(|e| format!("Failed to parse {}: {e}", self.path.display()))
    }

    fn save(&self, templates: &BTreeMap<String, String>) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() && !parent.exists() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create directory {}: {e}", parent.display()))?;
            }
        }
        let json = serde_json::to_string_pretty(templates)
            .map_err(|e| format!("Failed to serialize templates: {e}"))?;
        fs::write(&self.path, json)
            .map_err(|e| format!("Failed to write {}: {e}", self.path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    #[test]
    fn round_trips_templates_to_json() {
        let tmp = env::temp_dir().join("cli_interval_timer_test_templates.json");
        let _ = fs::remove_file(&tmp);

        let store = JsonTemplateStore::new(tmp.clone());
        assert!(store.load().unwrap().is_empty());

        let mut map = BTreeMap::new();
        map.insert("focus".to_string(), "25m'Focus'[bowl]".to_string());
        store.save(&map).unwrap();

        let loaded = store.load().unwrap();
        assert_eq!(loaded, map);

        let _ = fs::remove_file(&tmp);
    }
}
