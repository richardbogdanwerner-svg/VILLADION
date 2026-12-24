//! File storage for workflow projects: atomic save, load, import/export.

use std::path::{Path, PathBuf};

use villadion_core::io::{atomic_write_json, read_json};

use crate::model::{new_id, Workflow};

/// Project directory with versioned workflow JSON files.
#[derive(Debug, Clone)]
pub struct WorkflowStore {
    dir: PathBuf,
    warnings: Vec<String>,
}

impl WorkflowStore {
    /// Open (and create if needed) a workflow directory.
    pub fn open(dir: impl Into<PathBuf>) -> Result<Self, String> {
        let dir = dir.into();
        std::fs::create_dir_all(&dir).map_err(|err| {
            format!(
                "could not create workflow directory {}: {err}",
                dir.display()
            )
        })?;
        Ok(Self {
            dir,
            warnings: Vec::new(),
        })
    }

    pub fn directory(&self) -> &Path {
        &self.dir
    }

    /// Warnings produced while scanning the directory (corrupt files, etc.).
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    fn path_for(&self, id: &str) -> PathBuf {
        let safe: String = id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            .take(80)
            .collect();
        let safe = if safe.is_empty() {
            "workflow".into()
        } else {
            safe
        };
        self.dir.join(format!("{safe}.json"))
    }

    /// Load every valid workflow in the directory, sorted by name then id.
    pub fn list(&mut self) -> Vec<Workflow> {
        self.warnings.clear();
        let mut workflows = Vec::new();
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(err) => {
                self.warnings.push(format!(
                    "Could not read workflow directory {}: {err}",
                    self.dir.display()
                ));
                return workflows;
            }
        };
        let mut paths: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
            .collect();
        paths.sort();
        for path in paths {
            match read_json::<Workflow>(&path) {
                Ok(workflow) => match workflow.validate_shape() {
                    Ok(()) => workflows.push(workflow),
                    Err(err) => self.quarantine(&path, &err),
                },
                Err(err) => self.quarantine(&path, &err.to_string()),
            }
        }
        workflows.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.id.cmp(&b.id))
        });
        workflows
    }

    fn quarantine(&mut self, path: &Path, reason: &str) {
        let corrupt = path.with_extension("json.corrupt");
        match std::fs::rename(path, &corrupt) {
            Ok(()) => self.warnings.push(format!(
                "Skipped invalid workflow {} and moved it to {}: {reason}",
                path.display(),
                corrupt.display()
            )),
            Err(err) => self.warnings.push(format!(
                "Skipped invalid workflow {}: {reason} (could not move it aside: {err})",
                path.display()
            )),
        }
    }

    /// Save a workflow atomically. The schema and size limits are checked.
    pub fn save(&self, workflow: &Workflow) -> Result<PathBuf, String> {
        workflow.validate_shape()?;
        let path = self.path_for(&workflow.id);
        atomic_write_json(&path, workflow)
            .map_err(|err| format!("could not save workflow to {}: {err}", path.display()))?;
        Ok(path)
    }

    pub fn load(&self, id: &str) -> Result<Workflow, String> {
        let path = self.path_for(id);
        let workflow: Workflow = read_json(&path)
            .map_err(|err| format!("could not load workflow '{}': {err}", path.display()))?;
        workflow.validate_shape()?;
        Ok(workflow)
    }

    /// Delete a stored workflow file. Returns true when a file was removed.
    pub fn delete(&self, id: &str) -> Result<bool, String> {
        let path = self.path_for(id);
        if !path.exists() {
            return Ok(false);
        }
        std::fs::remove_file(&path)
            .map_err(|err| format!("could not delete workflow {}: {err}", path.display()))?;
        Ok(true)
    }

    /// Write a workflow to an arbitrary path (export).
    pub fn export_file(&self, workflow: &Workflow, path: &Path) -> Result<(), String> {
        workflow.validate_shape()?;
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty());
        if let Some(parent) = parent {
            std::fs::create_dir_all(parent).map_err(|err| {
                format!(
                    "could not create export directory {}: {err}",
                    parent.display()
                )
            })?;
        }
        atomic_write_json(path, workflow)
            .map_err(|err| format!("could not export workflow to {}: {err}", path.display()))
    }

    /// Read an external workflow JSON file. The caller assigns a project id
    /// and saves it via [`WorkflowStore::save`].
    pub fn read_external(path: &Path) -> Result<Workflow, String> {
        let workflow: Workflow = read_json(path)
            .map_err(|err| format!("could not read workflow {}: {err}", path.display()))?;
        workflow.validate_shape()?;
        Ok(workflow)
    }

    /// Import a workflow file into this store under a fresh project id.
    pub fn import_file(&mut self, path: &Path) -> Result<Workflow, String> {
        let mut workflow = Self::read_external(path)?;
        if self.path_for(&workflow.id).exists() {
            workflow.id = new_id("workflow");
        }
        self.save(&workflow)?;
        Ok(workflow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{NodeKind, NodeType, Position};

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("villadion-studio-{tag}-{}", new_id("t")));
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn save_list_load_delete_round_trip() {
        let dir = temp_dir("store");
        let store = WorkflowStore::open(&dir).expect("open");
        let mut workflow = Workflow::new("Fishing loop");
        let start = workflow.start_node().expect("start").id.clone();
        let stop = workflow
            .nodes
            .iter()
            .find(|node| matches!(node.kind, NodeKind::Stop { .. }))
            .expect("stop")
            .id
            .clone();
        let new_node =
            crate::model::Node::new(NodeType::Key.default_kind(), Position::new(250.0, 140.0));
        let key = new_node.id.clone();
        workflow.nodes.push(new_node);
        workflow.connections.retain(|c| c.from != start);
        workflow.connections.push(crate::model::Connection {
            from: start,
            port: crate::model::Port::Next,
            to: key.clone(),
        });
        workflow.connections.push(crate::model::Connection {
            from: key,
            port: crate::model::Port::Next,
            to: stop,
        });
        let path = store.save(&workflow).expect("save");
        assert!(path.exists());

        let mut reader = WorkflowStore::open(&dir).expect("open reader");
        let listed = reader.list();
        assert_eq!(listed, vec![workflow.clone()]);
        assert!(reader.warnings().is_empty());

        let loaded = reader.load(&workflow.id).expect("load");
        assert_eq!(loaded, workflow);
        assert!(reader.delete(&workflow.id).expect("delete"));
        assert!(!reader.delete(&workflow.id).expect("delete twice"));
        assert!(reader.list().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn corrupt_file_is_moved_aside_with_a_warning() {
        let dir = temp_dir("corrupt");
        std::fs::write(dir.join("broken.json"), b"{ not json").expect("write");
        let mut store = WorkflowStore::open(&dir).expect("open");
        assert!(store.list().is_empty());
        assert_eq!(store.warnings().len(), 1);
        assert!(dir.join("broken.json.corrupt").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn import_export_and_schema_check() {
        let source_dir = temp_dir("source");
        let target_dir = temp_dir("target");
        let source = WorkflowStore::open(&source_dir).expect("source");
        let mut target = WorkflowStore::open(&target_dir).expect("target");

        let workflow = Workflow::new("Export me");
        let export_path = source_dir.join("exported.json");
        source.export_file(&workflow, &export_path).expect("export");

        let first = target.import_file(&export_path).expect("import");
        assert_eq!(first, workflow);
        let second = target.import_file(&export_path).expect("import again");
        assert_ne!(second.id, first.id, "existing id gets a fresh project id");
        assert_eq!(target.list().len(), 2);

        let mut bad = workflow.clone();
        bad.schema = "villadion-workflow/v0".into();
        let bad_path = source_dir.join("bad.json");
        std::fs::write(
            &bad_path,
            serde_json::to_string_pretty(&bad).expect("encode"),
        )
        .expect("write");
        assert!(WorkflowStore::read_external(&bad_path).is_err());

        let _ = std::fs::remove_dir_all(source_dir);
        let _ = std::fs::remove_dir_all(target_dir);
    }
}
