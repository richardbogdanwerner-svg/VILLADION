//! Editor state: selection, clipboard, groups, search, undo/redo and view.

use std::collections::{BTreeSet, HashMap, VecDeque};

use villadion_core::utc_now_iso;

use crate::model::{
    new_id, Connection, Group, Node, NodeKind, Port, Position, Workflow, MAX_CONNECTIONS,
    MAX_GROUPS, MAX_NODES,
};
use crate::validation::{validate, ValidationIssue};

pub const MAX_UNDO: usize = 100;
pub const MIN_ZOOM: f32 = 0.25;
pub const MAX_ZOOM: f32 = 2.5;

/// Nodes and internal connections captured by copy/paste.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Clipboard {
    pub nodes: Vec<Node>,
    pub connections: Vec<Connection>,
}

impl Clipboard {
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

/// Mutable editing session for one workflow.
#[derive(Debug, Clone)]
pub struct EditorState {
    workflow: Workflow,
    undo: VecDeque<Workflow>,
    redo: VecDeque<Workflow>,
    clipboard: Option<Clipboard>,
    selection: BTreeSet<String>,
    selected_group: Option<String>,
    search_query: String,
    dirty: bool,
    max_undo: usize,
    pan: Position,
    zoom: f32,
    drag_snapshot: Option<Workflow>,
}

impl EditorState {
    pub fn new(workflow: Workflow) -> Self {
        Self {
            workflow,
            undo: VecDeque::new(),
            redo: VecDeque::new(),
            clipboard: None,
            selection: BTreeSet::new(),
            selected_group: None,
            search_query: String::new(),
            dirty: false,
            max_undo: MAX_UNDO,
            pan: Position::default(),
            zoom: 1.0,
            drag_snapshot: None,
        }
    }

    /// Editor with a custom undo depth (at least 1).
    pub fn with_undo_limit(workflow: Workflow, max_undo: usize) -> Self {
        let mut editor = Self::new(workflow);
        editor.max_undo = max_undo.max(1);
        editor
    }

    pub fn workflow(&self) -> &Workflow {
        &self.workflow
    }

    /// Rename the project. The name must be 1..=80 characters.
    pub fn rename_workflow(&mut self, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Workflow name is required".into());
        }
        if name.chars().count() > 80 {
            return Err("Workflow name must be 80 characters or fewer".into());
        }
        if self.workflow.name == name {
            return Ok(());
        }
        let name = name.to_string();
        self.mutate(|workflow| {
            workflow.name = name;
            Ok(())
        })
    }

    /// Set the project description (at most 400 characters).
    pub fn set_description(&mut self, description: &str) -> Result<(), String> {
        if description.chars().count() > 400 {
            return Err("Workflow description must be 400 characters or fewer".into());
        }
        if self.workflow.description == description {
            return Ok(());
        }
        let description = description.to_string();
        self.mutate(|workflow| {
            workflow.description = description;
            Ok(())
        })
    }

    /// Set how many times the whole workflow runs (0 = unlimited, max 100000).
    pub fn set_repeat_count(&mut self, repeat_count: u32) -> Result<(), String> {
        if repeat_count > 100_000 {
            return Err("Repeat count must be between 0 and 100000".into());
        }
        if self.workflow.repeat_count == repeat_count {
            return Ok(());
        }
        self.mutate(|workflow| {
            workflow.repeat_count = repeat_count;
            Ok(())
        })
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn mark_saved(&mut self) {
        self.dirty = false;
    }

    /// Replace the whole workflow and reset editing history.
    pub fn set_workflow(&mut self, workflow: Workflow) {
        self.workflow = workflow;
        self.undo.clear();
        self.redo.clear();
        self.selection.clear();
        self.selected_group = None;
        self.search_query.clear();
        self.dirty = false;
        self.pan = Position::default();
        self.zoom = 1.0;
        self.drag_snapshot = None;
    }

    fn record_undo(&mut self, before: Workflow) {
        if self.undo.len() >= self.max_undo {
            self.undo.pop_front();
        }
        self.undo.push_back(before);
        self.redo.clear();
        self.workflow.updated_at = utc_now_iso();
        self.dirty = true;
    }

    fn mutate<T, F>(&mut self, change: F) -> Result<T, String>
    where
        F: FnOnce(&mut Workflow) -> Result<T, String>,
    {
        let before = self.workflow.clone();
        match change(&mut self.workflow) {
            Ok(value) => {
                self.record_undo(before);
                Ok(value)
            }
            Err(err) => {
                self.workflow = before;
                Err(err)
            }
        }
    }

    fn retain_valid_selection(&mut self) {
        let workflow = &self.workflow;
        self.selection.retain(|id| workflow.node(id).is_some());
        if let Some(group) = &self.selected_group {
            if !workflow.groups.iter().any(|g| &g.id == group) {
                self.selected_group = None;
            }
        }
    }

    // ------------------------------------------------------------------ undo

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop_back() else {
            return false;
        };
        let current = std::mem::replace(&mut self.workflow, previous);
        self.redo.push_back(current);
        self.retain_valid_selection();
        self.dirty = true;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop_back() else {
            return false;
        };
        let current = std::mem::replace(&mut self.workflow, next);
        if self.undo.len() >= self.max_undo {
            self.undo.pop_front();
        }
        self.undo.push_back(current);
        self.retain_valid_selection();
        self.dirty = true;
        true
    }

    // ------------------------------------------------------------------ nodes

    pub fn add_node(&mut self, kind: NodeKind, position: Position) -> Result<String, String> {
        self.mutate(|workflow| {
            if workflow.nodes.len() >= MAX_NODES {
                return Err(format!("Workflow cannot hold more than {MAX_NODES} nodes"));
            }
            let node = Node::new(kind, position);
            let id = node.id.clone();
            workflow.nodes.push(node);
            Ok(id)
        })
    }

    pub fn remove_nodes(&mut self, ids: &[String]) -> usize {
        let targets: BTreeSet<&str> = ids.iter().map(String::as_str).collect();
        if targets.is_empty() {
            return 0;
        }
        let before = self.workflow.clone();
        let old_len = self.workflow.nodes.len();
        self.workflow
            .nodes
            .retain(|node| !targets.contains(node.id.as_str()));
        let removed = old_len - self.workflow.nodes.len();
        if removed == 0 {
            return 0;
        }
        self.workflow
            .connections
            .retain(|c| !targets.contains(c.from.as_str()) && !targets.contains(c.to.as_str()));
        for group in &mut self.workflow.groups {
            group.node_ids.retain(|id| !targets.contains(id.as_str()));
        }
        self.selection.retain(|id| !targets.contains(id.as_str()));
        self.record_undo(before);
        removed
    }

    pub fn delete_selected(&mut self) -> usize {
        let ids = self.selected_nodes();
        self.remove_nodes(&ids)
    }

    pub fn update_node(&mut self, node: Node) -> Result<(), String> {
        self.mutate(|workflow| {
            let target = workflow
                .node_mut(&node.id)
                .ok_or_else(|| format!("Node '{}' no longer exists", node.id))?;
            *target = node;
            Ok(())
        })
    }

    /// Move nodes without recording undo. Used during an active drag.
    pub fn translate_nodes(&mut self, ids: &[String], dx: f32, dy: f32) -> usize {
        if !dx.is_finite() || !dy.is_finite() {
            return 0;
        }
        let mut moved = 0;
        for node in &mut self.workflow.nodes {
            if ids.iter().any(|id| id == &node.id) {
                node.position = node.position.offset(dx, dy);
                moved += 1;
            }
        }
        moved
    }

    /// Move nodes with a single undo step.
    pub fn move_nodes(&mut self, ids: &[String], dx: f32, dy: f32) -> Result<usize, String> {
        if !dx.is_finite() || !dy.is_finite() {
            return Err("Node offset must be finite".into());
        }
        let before = self.workflow.clone();
        let moved = self.translate_nodes(ids, dx, dy);
        if moved > 0 {
            self.record_undo(before);
        }
        Ok(moved)
    }

    /// Capture the workflow before a live drag.
    pub fn begin_drag(&mut self) {
        self.drag_snapshot = Some(self.workflow.clone());
    }

    /// Finish a live drag and record one undo step if anything moved.
    pub fn end_drag(&mut self) {
        if let Some(before) = self.drag_snapshot.take() {
            if before != self.workflow {
                self.record_undo(before);
            }
        }
    }

    // ------------------------------------------------------------ connections

    pub fn connect(&mut self, from: &str, port: Port, to: &str) -> Result<(), String> {
        self.mutate(|workflow| {
            let from_node = workflow
                .node(from)
                .ok_or_else(|| format!("Source node '{from}' does not exist"))?;
            let to_node = workflow
                .node(to)
                .ok_or_else(|| format!("Target node '{to}' does not exist"))?;
            if !from_node.kind.outputs().contains(&port) {
                return Err(format!(
                    "Port '{}' is not an output of {}",
                    port.label(),
                    from_node.kind.title()
                ));
            }
            if matches!(to_node.kind, NodeKind::Start) {
                return Err("Start node cannot have incoming connections".into());
            }
            if from == to {
                return Err("A node cannot connect to itself".into());
            }
            if workflow
                .connections
                .iter()
                .any(|c| c.from == from && c.port == port && c.to == to)
            {
                return Err("That connection already exists".into());
            }
            if workflow.connections.len() >= MAX_CONNECTIONS {
                return Err(format!(
                    "Workflow cannot hold more than {MAX_CONNECTIONS} connections"
                ));
            }
            workflow
                .connections
                .retain(|c| !(c.from == from && c.port == port));
            workflow.connections.push(Connection {
                from: from.to_string(),
                port,
                to: to.to_string(),
            });
            Ok(())
        })
    }

    pub fn disconnect(&mut self, from: &str, port: &Port) -> bool {
        let before = self.workflow.clone();
        let old_len = self.workflow.connections.len();
        self.workflow
            .connections
            .retain(|c| !(c.from == from && &c.port == port));
        if self.workflow.connections.len() == old_len {
            return false;
        }
        self.record_undo(before);
        true
    }

    pub fn remove_connection(&mut self, from: &str, port: &Port, to: &str) -> bool {
        let before = self.workflow.clone();
        let old_len = self.workflow.connections.len();
        self.workflow
            .connections
            .retain(|c| !(c.from == from && &c.port == port && c.to == to));
        if self.workflow.connections.len() == old_len {
            return false;
        }
        self.record_undo(before);
        true
    }

    // -------------------------------------------------------------- selection

    pub fn select_only(&mut self, id: &str) {
        self.selection.clear();
        if self.workflow.node(id).is_some() {
            self.selection.insert(id.to_string());
        }
        self.selected_group = self.node_group(id).map(|group| group.id.clone());
    }

    pub fn toggle_select(&mut self, id: &str) {
        if self.workflow.node(id).is_none() {
            return;
        }
        if !self.selection.remove(id) {
            self.selection.insert(id.to_string());
        }
        self.selected_group = None;
    }

    pub fn select_all(&mut self) {
        self.selection = self
            .workflow
            .nodes
            .iter()
            .map(|node| node.id.clone())
            .collect();
        self.selected_group = None;
    }

    pub fn clear_selection(&mut self) {
        self.selection.clear();
        self.selected_group = None;
    }

    pub fn selected(&self) -> &BTreeSet<String> {
        &self.selection
    }

    pub fn selected_nodes(&self) -> Vec<String> {
        self.workflow
            .nodes
            .iter()
            .filter(|node| self.selection.contains(&node.id))
            .map(|node| node.id.clone())
            .collect()
    }

    pub fn is_selected(&self, id: &str) -> bool {
        self.selection.contains(id)
    }

    pub fn select_group(&mut self, group_id: Option<String>) {
        self.selected_group = group_id;
    }

    pub fn selected_group(&self) -> Option<&str> {
        self.selected_group.as_deref()
    }

    // --------------------------------------------------------------- clipboard

    pub fn clipboard(&self) -> Option<&Clipboard> {
        self.clipboard.as_ref()
    }

    pub fn copy_selected(&mut self) -> usize {
        let selected: BTreeSet<&str> = self.selection.iter().map(String::as_str).collect();
        let nodes: Vec<Node> = self
            .workflow
            .nodes
            .iter()
            .filter(|node| selected.contains(node.id.as_str()))
            .cloned()
            .collect();
        if nodes.is_empty() {
            return 0;
        }
        let connections: Vec<Connection> = self
            .workflow
            .connections
            .iter()
            .filter(|c| selected.contains(c.from.as_str()) && selected.contains(c.to.as_str()))
            .cloned()
            .collect();
        let count = nodes.len();
        self.clipboard = Some(Clipboard { nodes, connections });
        count
    }

    /// Paste the clipboard with a world-space offset. Returns the new node ids.
    pub fn paste(&mut self, offset: Position) -> Result<Vec<String>, String> {
        if !offset.x.is_finite() || !offset.y.is_finite() {
            return Err("Paste offset must be finite".into());
        }
        let pasted = self
            .clipboard
            .clone()
            .filter(|clipboard| !clipboard.is_empty())
            .ok_or_else(|| "Clipboard is empty".to_string())?;
        let new_ids = self.mutate(|workflow| {
            if workflow.nodes.len() + pasted.nodes.len() > MAX_NODES {
                return Err(format!("Workflow cannot hold more than {MAX_NODES} nodes"));
            }
            let mut id_map: HashMap<String, String> = HashMap::new();
            let mut new_ids = Vec::with_capacity(pasted.nodes.len());
            for node in &pasted.nodes {
                let new_node_id = new_id("node");
                id_map.insert(node.id.clone(), new_node_id.clone());
                new_ids.push(new_node_id.clone());
                let mut copy = node.clone();
                copy.id = new_node_id;
                copy.position = copy.position.offset(offset.x, offset.y);
                workflow.nodes.push(copy);
            }
            for connection in &pasted.connections {
                if let (Some(from), Some(to)) =
                    (id_map.get(&connection.from), id_map.get(&connection.to))
                {
                    workflow.connections.push(Connection {
                        from: from.clone(),
                        port: connection.port.clone(),
                        to: to.clone(),
                    });
                }
            }
            Ok(new_ids)
        })?;
        self.selection = new_ids.iter().cloned().collect();
        self.selected_group = None;
        Ok(new_ids)
    }

    /// Duplicate the current selection without replacing the clipboard.
    pub fn duplicate_selected(&mut self, offset: Position) -> Result<Vec<String>, String> {
        let previous = self.clipboard.clone();
        if self.copy_selected() == 0 {
            self.clipboard = previous;
            return Err("Select at least one node to duplicate".into());
        }
        let result = self.paste(offset);
        self.clipboard = previous;
        result
    }

    // ----------------------------------------------------------------- groups

    pub fn groups(&self) -> &[Group] {
        &self.workflow.groups
    }

    pub fn node_group(&self, node_id: &str) -> Option<&Group> {
        self.workflow
            .groups
            .iter()
            .find(|group| group.node_ids.iter().any(|id| id == node_id))
    }

    /// Group the selected nodes into a new group.
    pub fn group_selected(&mut self, name: &str) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Group name is required".into());
        }
        if name.chars().count() > 60 {
            return Err("Group name must be 60 characters or fewer".into());
        }
        let selected = self.selected_nodes();
        if selected.len() < 2 {
            return Err("Select at least two nodes to create a group".into());
        }
        let group_name = name.to_string();
        let group_id = self.mutate(|workflow| {
            if workflow.groups.len() >= MAX_GROUPS {
                return Err(format!(
                    "Workflow cannot hold more than {MAX_GROUPS} groups"
                ));
            }
            let selected_set: BTreeSet<&str> = selected.iter().map(String::as_str).collect();
            for group in &mut workflow.groups {
                group
                    .node_ids
                    .retain(|id| !selected_set.contains(id.as_str()));
            }
            workflow.groups.retain(|group| !group.node_ids.is_empty());
            let id = new_id("group");
            let color = (workflow.groups.len() % 6) as u8;
            workflow.groups.push(Group {
                id: id.clone(),
                name: group_name,
                node_ids: selected.clone(),
                color,
            });
            Ok(id)
        })?;
        self.selected_group = Some(group_id.clone());
        Ok(group_id)
    }

    pub fn ungroup(&mut self, group_id: &str) -> bool {
        let before = self.workflow.clone();
        let old_len = self.workflow.groups.len();
        self.workflow.groups.retain(|group| group.id != group_id);
        if self.workflow.groups.len() == old_len {
            return false;
        }
        if self.selected_group.as_deref() == Some(group_id) {
            self.selected_group = None;
        }
        self.record_undo(before);
        true
    }

    pub fn rename_group(&mut self, group_id: &str, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Group name is required".into());
        }
        if name.chars().count() > 60 {
            return Err("Group name must be 60 characters or fewer".into());
        }
        let name = name.to_string();
        self.mutate(|workflow| {
            let group = workflow
                .groups
                .iter_mut()
                .find(|group| group.id == group_id)
                .ok_or_else(|| format!("Group '{group_id}' does not exist"))?;
            group.name = name;
            Ok(())
        })
    }

    // ----------------------------------------------------------------- search

    pub fn set_search_query(&mut self, query: &str) {
        self.search_query = query.to_string();
    }

    pub fn search_query(&self) -> &str {
        &self.search_query
    }

    /// Case-insensitive search over id, name, kind, title and parameters.
    pub fn search(&self, query: &str) -> Vec<String> {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return Vec::new();
        }
        self.workflow
            .nodes
            .iter()
            .filter(|node| {
                let params = serde_json::to_string(&node.kind)
                    .unwrap_or_default()
                    .to_lowercase();
                node.id.to_lowercase().contains(&needle)
                    || node.name.to_lowercase().contains(&needle)
                    || node.kind.title().to_lowercase().contains(&needle)
                    || node.kind.node_type().kind_name().contains(&needle)
                    || params.contains(&needle)
            })
            .map(|node| node.id.clone())
            .collect()
    }

    pub fn search_results(&self) -> Vec<String> {
        self.search(&self.search_query)
    }

    // -------------------------------------------------------------- validation

    pub fn validate(&self) -> Vec<ValidationIssue> {
        validate(&self.workflow)
    }

    pub fn error_count(&self) -> usize {
        self.validate()
            .iter()
            .filter(|issue| issue.is_error())
            .count()
    }

    // ---------------------------------------------------------------- viewport

    pub fn pan(&self) -> Position {
        self.pan
    }

    pub fn set_pan(&mut self, pan: Position) {
        if pan.x.is_finite() && pan.y.is_finite() {
            self.pan = pan;
        }
    }

    pub fn pan_by(&mut self, dx: f32, dy: f32) {
        if dx.is_finite() && dy.is_finite() {
            self.pan = self.pan.offset(dx, dy);
        }
    }

    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    pub fn set_zoom(&mut self, zoom: f32) {
        if zoom.is_finite() {
            self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        }
    }

    pub fn zoom_by(&mut self, factor: f32) {
        if factor.is_finite() && factor > 0.0 {
            self.set_zoom(self.zoom * factor);
        }
    }

    pub fn reset_view(&mut self) {
        self.pan = Position::default();
        self.zoom = 1.0;
    }

    pub fn world_to_screen(&self, world: Position, canvas_min: Position) -> Position {
        Position::new(
            canvas_min.x + world.x * self.zoom + self.pan.x,
            canvas_min.y + world.y * self.zoom + self.pan.y,
        )
    }

    pub fn screen_to_world(&self, screen: Position, canvas_min: Position) -> Position {
        Position::new(
            (screen.x - canvas_min.x - self.pan.x) / self.zoom,
            (screen.y - canvas_min.y - self.pan.y) / self.zoom,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::NodeType;

    fn editor() -> EditorState {
        EditorState::new(Workflow::new("Test workflow"))
    }

    fn ids(workflow: &Workflow) -> (String, String) {
        let start = workflow.start_node().expect("start").id.clone();
        let stop = workflow
            .nodes
            .iter()
            .find(|n| matches!(n.kind, NodeKind::Stop { .. }))
            .expect("stop")
            .id
            .clone();
        (start, stop)
    }

    #[test]
    fn add_connect_and_delete_nodes() {
        let mut editor = editor();
        let (start, stop) = ids(editor.workflow());
        let key = editor
            .add_node(NodeType::Key.default_kind(), Position::new(240.0, 140.0))
            .expect("add node");
        // Start still points at Stop until we reconnect.
        editor.connect(&start, Port::Next, &key).expect("connect");
        editor.connect(&key, Port::Next, &stop).expect("connect");
        let workflow = editor.workflow();
        assert_eq!(workflow.nodes.len(), 3);
        assert_eq!(workflow.connections.len(), 2);
        assert_eq!(
            workflow
                .connection_from(&start, &Port::Next)
                .map(|c| c.to.as_str()),
            Some(key.as_str())
        );
        assert_eq!(
            workflow
                .connection_from(&key, &Port::Next)
                .map(|c| c.to.as_str()),
            Some(stop.as_str())
        );

        assert!(editor.connect(&key, Port::Next, &key).is_err());
        assert!(editor.connect(&key, Port::True, &stop).is_err());
        assert!(editor.connect(&key, Port::Next, &start).is_err());

        let removed = editor.remove_nodes(std::slice::from_ref(&key));
        assert_eq!(removed, 1);
        assert!(editor.workflow().node(&key).is_none());
        assert_eq!(editor.workflow().connections.len(), 0);
    }

    #[test]
    fn undo_and_redo_restore_the_workflow() {
        let mut editor = editor();
        let before = editor.workflow().clone();
        let key = editor
            .add_node(NodeType::Wait.default_kind(), Position::new(200.0, 100.0))
            .expect("add");
        assert!(editor.is_dirty());
        assert!(editor.can_undo());
        assert!(!editor.can_redo());
        assert_eq!(editor.workflow().nodes.len(), 3);

        assert!(editor.undo());
        assert_eq!(editor.workflow().nodes.len(), before.nodes.len());
        assert!(!editor.can_undo());
        assert!(editor.can_redo());

        assert!(editor.redo());
        assert!(editor.workflow().node(&key).is_some());
        assert!(!editor.can_redo());

        // A new edit clears the redo stack.
        editor.undo();
        let _ = editor
            .add_node(NodeType::Key.default_kind(), Position::new(260.0, 100.0))
            .expect("add");
        assert!(!editor.can_redo());
        assert!(!editor.redo());
    }

    #[test]
    fn undo_history_is_bounded() {
        let mut editor = EditorState::with_undo_limit(Workflow::new("Bounded"), 3);
        for _ in 0..6 {
            editor
                .add_node(NodeType::Key.default_kind(), Position::new(0.0, 0.0))
                .expect("add");
        }
        assert_eq!(editor.workflow().nodes.len(), 8);
        assert!(editor.undo());
        assert!(editor.undo());
        assert!(editor.undo());
        assert!(!editor.undo());
        assert_eq!(editor.workflow().nodes.len(), 5);
    }

    #[test]
    fn copy_paste_remaps_ids_and_internal_connections() {
        let mut editor = editor();
        let a = editor
            .add_node(NodeType::Key.default_kind(), Position::new(200.0, 100.0))
            .expect("add a");
        let b = editor
            .add_node(NodeType::Wait.default_kind(), Position::new(420.0, 100.0))
            .expect("add b");
        editor.connect(&a, Port::Next, &b).expect("connect");
        editor.select_only(&a);
        editor.toggle_select(&b);
        assert_eq!(editor.copy_selected(), 2);

        let pasted = editor.paste(Position::new(30.0, 40.0)).expect("paste");
        assert_eq!(pasted.len(), 2);
        assert_ne!(pasted[0], a);
        assert_ne!(pasted[1], b);
        let workflow = editor.workflow();
        assert_eq!(workflow.nodes.len(), 6);
        // Original connection plus the remapped pasted connection.
        let pasted_a = workflow.node(&pasted[0]).expect("pasted a");
        assert_eq!(pasted_a.position, Position::new(230.0, 140.0));
        let connection = workflow
            .connection_from(&pasted[0], &Port::Next)
            .expect("pasted connection");
        assert_eq!(connection.to, pasted[1]);
        assert!(pasted.iter().all(|id| editor.is_selected(id)));
    }

    #[test]
    fn duplicate_keeps_the_clipboard() {
        let mut editor = editor();
        let a = editor
            .add_node(NodeType::Key.default_kind(), Position::new(200.0, 100.0))
            .expect("add a");
        let b = editor
            .add_node(NodeType::Wait.default_kind(), Position::new(420.0, 100.0))
            .expect("add b");
        editor.select_only(&a);
        assert_eq!(editor.copy_selected(), 1);
        let clipboard_before = editor.clipboard().cloned();
        editor.select_only(&b);
        let duplicated = editor
            .duplicate_selected(Position::new(24.0, 24.0))
            .expect("duplicate");
        assert_eq!(duplicated.len(), 1);
        assert_eq!(editor.clipboard(), clipboard_before.as_ref());
        assert_eq!(editor.workflow().nodes.len(), 5);

        editor.clear_selection();
        assert!(editor
            .duplicate_selected(Position::new(24.0, 24.0))
            .is_err());
    }

    #[test]
    fn groups_track_membership_and_ungroup() {
        let mut editor = editor();
        let a = editor
            .add_node(NodeType::Key.default_kind(), Position::new(200.0, 100.0))
            .expect("add a");
        let b = editor
            .add_node(NodeType::Wait.default_kind(), Position::new(420.0, 100.0))
            .expect("add b");
        editor.select_only(&a);
        assert!(editor.group_selected("Only one").is_err());
        editor.toggle_select(&b);
        let group_id = editor.group_selected("Sequence").expect("group");
        assert_eq!(editor.groups().len(), 1);
        assert_eq!(editor.groups()[0].node_ids.len(), 2);
        assert!(editor.node_group(&a).is_some());

        // Grouping a node again moves it into the new group.
        let c = editor
            .add_node(NodeType::Mouse.default_kind(), Position::new(600.0, 100.0))
            .expect("add c");
        editor.select_only(&a);
        editor.toggle_select(&c);
        let second = editor.group_selected("Second").expect("group 2");
        assert_eq!(
            editor.node_group(&a).map(|g| g.id.as_str()),
            Some(second.as_str())
        );
        assert_eq!(editor.groups().len(), 2);
        assert!(editor.rename_group(&second, "Renamed").is_ok());
        assert!(editor.groups().iter().any(|g| g.name == "Renamed"));

        assert!(editor.ungroup(&group_id));
        assert_eq!(editor.groups().len(), 1);
        editor.remove_nodes(&[b]);
        assert_eq!(editor.groups().len(), 1);
        assert!(editor.ungroup(&second));
        assert!(editor.groups().is_empty());
    }

    #[test]
    fn search_matches_name_kind_and_parameters() {
        let mut editor = editor();
        let key = editor
            .add_node(NodeType::Key.default_kind(), Position::new(200.0, 100.0))
            .expect("add");
        let image = editor
            .add_node(
                NodeKind::ImageDetection {
                    template: "rare_fish.png".into(),
                    threshold: 0.9,
                    timeout_seconds: 4.0,
                },
                Position::new(400.0, 100.0),
            )
            .expect("add image");
        let mut image_node = editor.workflow().node(&image).expect("image").clone();
        image_node.name = "Look for rare fish".into();
        editor.update_node(image_node).expect("update");

        assert_eq!(editor.search("keyboard"), vec![key.clone()]);
        assert_eq!(editor.search("RARE_FISH"), vec![image.clone()]);
        assert_eq!(editor.search("look for"), vec![image.clone()]);
        assert_eq!(editor.search("  "), Vec::<String>::new());
        editor.set_search_query("keyboard");
        assert_eq!(editor.search_results(), vec![key]);
    }

    #[test]
    fn drag_groups_moves_into_one_undo_step() {
        let mut editor = editor();
        let a = editor
            .add_node(NodeType::Key.default_kind(), Position::new(100.0, 100.0))
            .expect("add");
        editor.select_only(&a);
        editor.begin_drag();
        editor.translate_nodes(std::slice::from_ref(&a), 10.0, 0.0);
        editor.translate_nodes(std::slice::from_ref(&a), 0.0, 15.0);
        editor.end_drag();
        let node = editor.workflow().node(&a).expect("node");
        assert_eq!(node.position, Position::new(110.0, 115.0));

        assert!(editor.undo());
        let node = editor.workflow().node(&a).expect("node");
        assert_eq!(node.position, Position::new(100.0, 100.0));
    }

    #[test]
    fn viewport_conversions_round_trip() {
        let mut editor = editor();
        editor.set_pan(Position::new(40.0, -20.0));
        editor.set_zoom(1.5);
        let canvas_min = Position::new(100.0, 50.0);
        let world = Position::new(200.0, 120.0);
        let screen = editor.world_to_screen(world, canvas_min);
        let back = editor.screen_to_world(screen, canvas_min);
        assert!((back.x - world.x).abs() < 1e-3);
        assert!((back.y - world.y).abs() < 1e-3);

        editor.set_zoom(100.0);
        assert_eq!(editor.zoom(), MAX_ZOOM);
        editor.set_zoom(0.001);
        assert_eq!(editor.zoom(), MIN_ZOOM);
        editor.reset_view();
        assert_eq!(editor.zoom(), 1.0);
        assert_eq!(editor.pan(), Position::default());
    }

    #[test]
    fn workflow_serialization_round_trips_and_rejects_other_schemas() {
        let mut editor = editor();
        let (start, stop) = ids(editor.workflow());
        let key = editor
            .add_node(NodeType::Key.default_kind(), Position::new(220.0, 120.0))
            .expect("add");
        editor.connect(&start, Port::Next, &key).expect("connect");
        editor.connect(&key, Port::Next, &stop).expect("connect");
        editor.select_only(&key);
        editor.copy_selected();
        let pasted = editor.paste(Position::new(0.0, 120.0)).expect("paste");
        assert_eq!(pasted.len(), 1);
        editor
            .connect(&pasted[0], Port::Next, &stop)
            .expect("connect pasted");

        let json = editor.workflow().to_json_pretty().expect("json");
        let restored = Workflow::from_json(&json).expect("parse");
        assert_eq!(&restored, editor.workflow());
        assert!(crate::validation::validate(&restored)
            .iter()
            .all(|issue| !issue.is_error()));

        let mut value = editor.workflow().to_value().expect("value");
        value["schema"] = serde_json::json!("villadion-workflow/v999");
        assert!(Workflow::from_value(value).is_err());
    }

    #[test]
    fn validation_reports_missing_start_and_dangling_outputs() {
        let workflow = Workflow::new("Broken");
        let mut broken = workflow.clone();
        broken
            .nodes
            .retain(|node| !matches!(node.kind, NodeKind::Start));
        let issues = validate(&broken);
        assert!(issues
            .iter()
            .any(|issue| issue.message.contains("needs one Start node")));

        let mut dangling = Workflow::new("Dangling");
        let key_id = new_id("node");
        dangling.nodes.push(Node {
            id: key_id.clone(),
            name: "Keyboard".into(),
            kind: NodeType::Key.default_kind(),
            position: Position::new(240.0, 140.0),
        });
        let issues = validate(&dangling);
        assert!(issues
            .iter()
            .any(|issue| issue.node_id.as_deref() == Some(key_id.as_str())
                && issue.message.contains("not connected")));
    }

    #[test]
    fn validation_rejects_unbounded_cycles_and_accepts_repeat_body_cycles() {
        // Start -> Key -> Key (back edge) with no Repeat.
        let mut workflow = Workflow::new("Cycle");
        let start = workflow.start_node().expect("start").id.clone();
        let stop_id = workflow
            .nodes
            .iter()
            .find(|n| matches!(n.kind, NodeKind::Stop { .. }))
            .expect("stop")
            .id
            .clone();
        let a = new_id("node");
        let b = new_id("node");
        workflow.nodes.push(Node {
            id: a.clone(),
            name: "Keyboard".into(),
            kind: NodeType::Key.default_kind(),
            position: Position::new(200.0, 100.0),
        });
        workflow.nodes.push(Node {
            id: b.clone(),
            name: "Keyboard".into(),
            kind: NodeType::Key.default_kind(),
            position: Position::new(400.0, 100.0),
        });
        workflow.connections = vec![
            Connection {
                from: start.clone(),
                port: Port::Next,
                to: a.clone(),
            },
            Connection {
                from: a.clone(),
                port: Port::Next,
                to: b.clone(),
            },
            Connection {
                from: b.clone(),
                port: Port::Next,
                to: a.clone(),
            },
        ];
        let issues = validate(&workflow);
        assert!(issues
            .iter()
            .any(|issue| issue.message.contains("Unbounded cycle")));

        // Replace the back edge with a Repeat node whose Body loops back.
        let repeat_id = new_id("node");
        workflow.nodes.push(Node {
            id: repeat_id.clone(),
            name: "Repeat".into(),
            kind: NodeKind::Repeat { count: 3 },
            position: Position::new(600.0, 100.0),
        });
        workflow.connections = vec![
            Connection {
                from: start,
                port: Port::Next,
                to: repeat_id.clone(),
            },
            Connection {
                from: repeat_id.clone(),
                port: Port::Body,
                to: a.clone(),
            },
            Connection {
                from: a.clone(),
                port: Port::Next,
                to: b.clone(),
            },
            Connection {
                from: b.clone(),
                port: Port::Next,
                to: repeat_id.clone(),
            },
            Connection {
                from: repeat_id,
                port: Port::Done,
                to: stop_id,
            },
        ];
        let issues = validate(&workflow);
        assert!(!issues
            .iter()
            .any(|issue| issue.message.contains("Unbounded cycle")));
        assert!(issues.iter().all(|issue| !issue.is_error()));
    }
}
