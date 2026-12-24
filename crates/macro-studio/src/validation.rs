//! Workflow validation. Every issue names the node when possible.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::model::{
    BranchCase, ConditionSpec, Connection, DetectionTarget, KeyMode, Node, NodeKind, Port,
    Workflow, MAX_GROUPS, MAX_NODES, WORKFLOW_SCHEMA,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationIssue {
    pub severity: Severity,
    pub node_id: Option<String>,
    pub message: String,
}

impl ValidationIssue {
    pub fn error(node_id: Option<&str>, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Error,
            node_id: node_id.map(str::to_string),
            message: message.into(),
        }
    }

    pub fn warning(node_id: Option<&str>, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Warning,
            node_id: node_id.map(str::to_string),
            message: message.into(),
        }
    }

    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}

/// True when the workflow has no error-level issues.
pub fn is_valid(workflow: &Workflow) -> bool {
    validate(workflow).iter().all(|issue| !issue.is_error())
}

/// Return all errors and warnings for a workflow.
pub fn validate(workflow: &Workflow) -> Vec<ValidationIssue> {
    let mut issues = Vec::new();

    if workflow.schema != WORKFLOW_SCHEMA {
        issues.push(ValidationIssue::error(
            None,
            format!(
                "unsupported workflow schema '{}'; expected {WORKFLOW_SCHEMA}",
                workflow.schema
            ),
        ));
    }
    if workflow.name.trim().is_empty() {
        issues.push(ValidationIssue::error(None, "Workflow name is required"));
    } else if workflow.name.chars().count() > 80 {
        issues.push(ValidationIssue::error(
            None,
            "Workflow name must be 80 characters or fewer",
        ));
    }
    if workflow.description.chars().count() > 400 {
        issues.push(ValidationIssue::error(
            None,
            "Workflow description must be 400 characters or fewer",
        ));
    }
    if workflow.version.trim().is_empty() {
        issues.push(ValidationIssue::error(None, "Workflow version is required"));
    }
    if workflow.repeat_count > 100_000 {
        issues.push(ValidationIssue::error(
            None,
            "Repeat count must be between 0 and 100000",
        ));
    }
    if workflow.nodes.is_empty() {
        issues.push(ValidationIssue::error(
            None,
            "Workflow needs at least one node",
        ));
    }
    if workflow.nodes.len() > MAX_NODES {
        issues.push(ValidationIssue::error(
            None,
            format!("Workflow has more than {MAX_NODES} nodes"),
        ));
    }
    if workflow.connections.len() > crate::model::MAX_CONNECTIONS {
        issues.push(ValidationIssue::error(
            None,
            "Workflow has too many connections",
        ));
    }

    // Node ids and parameters.
    let mut ids: HashSet<&str> = HashSet::new();
    for node in &workflow.nodes {
        if node.id.trim().is_empty() {
            issues.push(ValidationIssue::error(
                None,
                format!("Node '{}' has an empty id", node.name),
            ));
        } else if !ids.insert(node.id.as_str()) {
            issues.push(ValidationIssue::error(
                Some(&node.id),
                format!("Duplicate node id '{}'", node.id),
            ));
        }
        if node.name.chars().count() > 80 {
            issues.push(ValidationIssue::error(
                Some(&node.id),
                "Node name must be 80 characters or fewer",
            ));
        }
        if !node.position.x.is_finite() || !node.position.y.is_finite() {
            issues.push(ValidationIssue::error(
                Some(&node.id),
                "Node position must be finite",
            ));
        }
        for message in validate_kind(&node.kind) {
            issues.push(ValidationIssue::error(Some(&node.id), message));
        }
    }

    let starts: Vec<&Node> = workflow
        .nodes
        .iter()
        .filter(|node| matches!(node.kind, NodeKind::Start))
        .collect();
    if starts.is_empty() {
        issues.push(ValidationIssue::error(
            None,
            "Workflow needs one Start node",
        ));
    } else if starts.len() > 1 {
        issues.push(ValidationIssue::error(
            None,
            format!(
                "Workflow has {} Start nodes; only one is allowed",
                starts.len()
            ),
        ));
    }

    // Connections.
    let nodes: HashMap<&str, &Node> = workflow
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node))
        .collect();
    let mut used_ports: HashSet<(&str, &Port)> = HashSet::new();
    for connection in &workflow.connections {
        let Some(from) = nodes.get(connection.from.as_str()) else {
            issues.push(ValidationIssue::error(
                None,
                format!("Connection starts at unknown node '{}'", connection.from),
            ));
            continue;
        };
        let outputs = from.kind.outputs();
        if !outputs.contains(&connection.port) {
            issues.push(ValidationIssue::error(
                Some(&from.id),
                format!(
                    "Port '{}' is not an output of {}",
                    connection.port.label(),
                    from.kind.title()
                ),
            ));
        }
        if !used_ports.insert((connection.from.as_str(), &connection.port)) {
            issues.push(ValidationIssue::error(
                Some(&from.id),
                format!(
                    "Output '{}' is connected more than once",
                    connection.port.label()
                ),
            ));
        }
        let Some(to) = nodes.get(connection.to.as_str()) else {
            issues.push(ValidationIssue::error(
                Some(&from.id),
                format!("Connection ends at unknown node '{}'", connection.to),
            ));
            continue;
        };
        if matches!(to.kind, NodeKind::Start) {
            issues.push(ValidationIssue::error(
                Some(&to.id),
                "Start node cannot have incoming connections",
            ));
        }
        if from.id == to.id {
            issues.push(ValidationIssue::error(
                Some(&from.id),
                "A node cannot connect to itself",
            ));
        }
    }

    // Every non-Stop node must connect every output port.
    for node in &workflow.nodes {
        for port in node.kind.outputs() {
            if !workflow
                .connections
                .iter()
                .any(|c| c.from == node.id && c.port == port)
            {
                issues.push(ValidationIssue::error(
                    Some(&node.id),
                    format!("Output '{}' is not connected", port.label()),
                ));
            }
        }
    }

    // Reachability from Start.
    if let Some(start) = starts.first() {
        let reachable = reachable_from(workflow, &start.id);
        for node in &workflow.nodes {
            if !reachable.contains(node.id.as_str()) && node.id != start.id {
                issues.push(ValidationIssue::warning(
                    Some(&node.id),
                    format!(
                        "Node '{}' is not reachable from Start",
                        node.display_label()
                    ),
                ));
            }
        }
        if !reachable.iter().any(|id| {
            nodes
                .get(id.as_str())
                .is_some_and(|n| matches!(n.kind, NodeKind::Stop { .. }))
        }) {
            issues.push(ValidationIssue::error(
                Some(&start.id),
                "Workflow has no Stop node reachable from Start",
            ));
        }
        check_cycles(workflow, &reachable, &mut issues);
    }

    // Groups.
    let mut group_ids: HashSet<&str> = HashSet::new();
    let mut grouped_nodes: HashSet<&str> = HashSet::new();
    if workflow.groups.len() > MAX_GROUPS {
        issues.push(ValidationIssue::error(
            None,
            format!("Workflow has more than {MAX_GROUPS} groups"),
        ));
    }
    for group in &workflow.groups {
        if group.id.trim().is_empty() || !group_ids.insert(group.id.as_str()) {
            issues.push(ValidationIssue::error(
                None,
                format!("Group '{}' has an empty or duplicate id", group.name),
            ));
        }
        if group.name.trim().is_empty() {
            issues.push(ValidationIssue::error(
                None,
                format!("Group '{}' needs a name", group.id),
            ));
        }
        if group.node_ids.len() < 2 {
            issues.push(ValidationIssue::warning(
                None,
                format!("Group '{}' has fewer than two nodes", group.name),
            ));
        }
        for node_id in &group.node_ids {
            if !nodes.contains_key(node_id.as_str()) {
                issues.push(ValidationIssue::error(
                    None,
                    format!("Group '{}' refers to missing node '{node_id}'", group.name),
                ));
            } else if !grouped_nodes.insert(node_id.as_str()) {
                issues.push(ValidationIssue::error(
                    Some(node_id),
                    format!("Node '{node_id}' belongs to more than one group"),
                ));
            }
        }
    }

    issues
}

fn reachable_from(workflow: &Workflow, start_id: &str) -> HashSet<String> {
    let mut reachable: HashSet<String> = HashSet::new();
    let mut stack: Vec<&str> = vec![start_id];
    while let Some(id) = stack.pop() {
        if !reachable.insert(id.to_string()) {
            continue;
        }
        for connection in &workflow.connections {
            if connection.from == id {
                stack.push(connection.to.as_str());
            }
        }
    }
    reachable
}

/// Reject directed cycles unless the cycle leaves a Repeat node through its
/// Body port, which guarantees that the loop counter makes progress.
fn check_cycles(
    workflow: &Workflow,
    reachable: &HashSet<String>,
    issues: &mut Vec<ValidationIssue>,
) {
    struct Frame<'a> {
        node_id: &'a str,
        /// Port on the parent used to enter this node.
        incoming_port: Option<Port>,
        next_edge: usize,
    }
    let nodes: HashMap<&str, &Node> = workflow
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node))
        .collect();
    let mut reported = false;

    for node in &workflow.nodes {
        if reported {
            return;
        }
        if !reachable.contains(node.id.as_str()) {
            continue;
        }
        let mut path: Vec<Frame<'_>> = vec![Frame {
            node_id: node.id.as_str(),
            incoming_port: None,
            next_edge: 0,
        }];
        while !path.is_empty() {
            let current_id = path.last().expect("path is not empty").node_id;
            let outgoing: Vec<&Connection> = workflow
                .connections
                .iter()
                .filter(|c| c.from == current_id)
                .collect();
            let edge_index = {
                let frame = path.last_mut().expect("path is not empty");
                if frame.next_edge >= outgoing.len() {
                    path.pop();
                    continue;
                }
                let index = frame.next_edge;
                frame.next_edge += 1;
                index
            };
            let connection = outgoing[edge_index];
            let target = connection.to.as_str();
            if !nodes.contains_key(target) || !reachable.contains(target) {
                continue;
            }
            let port = connection.port.clone();
            if let Some(position) = path.iter().position(|frame| frame.node_id == target) {
                // Cycle: frames position..end plus the back edge.
                let mut bounded = repeats_body(&nodes, current_id, &port);
                for index in (position + 1)..path.len() {
                    let parent = path[index - 1].node_id;
                    if let Some(port) = &path[index].incoming_port {
                        bounded |= repeats_body(&nodes, parent, port);
                    }
                }
                if !bounded && !reported {
                    reported = true;
                    issues.push(ValidationIssue::error(
                        Some(current_id),
                        "Unbounded cycle: every cycle needs a Repeat node left through its Body output",
                    ));
                }
            } else {
                path.push(Frame {
                    node_id: target,
                    incoming_port: Some(port),
                    next_edge: 0,
                });
            }
        }
    }
}

fn repeats_body(nodes: &HashMap<&str, &Node>, source: &str, port: &Port) -> bool {
    matches!(
        nodes.get(source).map(|node| &node.kind),
        Some(NodeKind::Repeat { .. })
    ) && *port == Port::Body
}

fn validate_kind(kind: &NodeKind) -> Vec<String> {
    let mut errors = Vec::new();
    match kind {
        NodeKind::Start => {}
        NodeKind::Key {
            key,
            mode,
            duration_min,
            duration_max,
        } => {
            if !valid_key_name(key) {
                errors.push(
                    "Key name is missing or invalid. Use a key such as 1, e, space or enter".into(),
                );
            }
            if *mode == KeyMode::Hold
                && (!valid_seconds(*duration_min)
                    || !valid_seconds(*duration_max)
                    || duration_max < duration_min)
            {
                errors.push("Hold duration must satisfy 0 <= min <= max <= 3600".into());
            }
        }
        NodeKind::Mouse { button, clicks, .. } => {
            if !["left", "right", "middle"].contains(&button.as_str()) {
                errors.push("Mouse button must be left, right or middle".into());
            }
            if !(1..=5).contains(clicks) {
                errors.push("Click count must be between 1 and 5".into());
            }
        }
        NodeKind::Wait {
            min_seconds,
            max_seconds,
        } => {
            if !valid_seconds(*min_seconds)
                || !valid_seconds(*max_seconds)
                || max_seconds < min_seconds
            {
                errors.push("Wait must satisfy 0 <= min <= max <= 3600 seconds".into());
            }
        }
        NodeKind::Repeat { count } => {
            if !(1..=10_000).contains(count) {
                errors.push("Repeat count must be between 1 and 10000".into());
            }
        }
        NodeKind::Condition { condition } => {
            validate_condition(condition, &mut errors);
        }
        NodeKind::Branch { cases } => {
            if cases.is_empty() {
                errors.push("Branch needs at least one case".into());
            }
            if cases.len() > 32 {
                errors.push("Branch can have at most 32 cases".into());
            }
            for (index, case) in cases.iter().enumerate() {
                validate_case(case, index, &mut errors);
            }
        }
        NodeKind::ImageDetection {
            template,
            threshold,
            timeout_seconds,
        } => {
            if !valid_template(template) {
                errors.push(
                    "Template must be a file name from the template library, not a path".into(),
                );
            }
            if !valid_unit(*threshold) {
                errors.push("Image threshold must be between 0 and 1".into());
            }
            if !valid_timeout(*timeout_seconds) {
                errors.push("Timeout must be between 0 and 600 seconds".into());
            }
        }
        NodeKind::ColorDetection {
            profile,
            min_confidence,
            timeout_seconds,
        } => {
            if !valid_profile(profile) {
                errors.push("Color profile name is missing or too long".into());
            }
            if !valid_unit(*min_confidence) {
                errors.push("Confidence threshold must be between 0 and 1".into());
            }
            if !valid_timeout(*timeout_seconds) {
                errors.push("Timeout must be between 0 and 600 seconds".into());
            }
        }
        NodeKind::Recovery {
            max_retries,
            delay_ms,
        } => {
            if *max_retries > 100 {
                errors.push("Recovery retries must be at most 100".into());
            }
            if *delay_ms > 60_000 {
                errors.push("Recovery delay must be at most 60000 ms".into());
            }
        }
        NodeKind::Stop { reason } => {
            if reason.chars().count() > 500 {
                errors.push("Stop reason must be 500 characters or fewer".into());
            }
        }
    }
    errors
}

fn validate_case(case: &BranchCase, index: usize, errors: &mut Vec<String>) {
    if case.label.trim().is_empty() {
        errors.push(format!("Branch case {} needs a label", index + 1));
    }
    if case.label.chars().count() > 60 {
        errors.push(format!(
            "Branch case {} label must be 60 characters or fewer",
            index + 1
        ));
    }
    validate_condition(&case.condition, errors);
}

fn validate_condition(condition: &ConditionSpec, errors: &mut Vec<String>) {
    match condition {
        ConditionSpec::LastDetection { .. } => {}
        ConditionSpec::Detection {
            target,
            min_confidence,
        } => {
            match target {
                DetectionTarget::Template { template } => {
                    if !valid_template(template) {
                        errors.push(
                            "Condition template must be a file name from the template library"
                                .into(),
                        );
                    }
                }
                DetectionTarget::Color { profile } => {
                    if !valid_profile(profile) {
                        errors.push("Condition color profile name is missing or too long".into());
                    }
                }
            }
            if !valid_unit(*min_confidence) {
                errors.push("Condition confidence must be between 0 and 1".into());
            }
        }
    }
}

fn valid_key_name(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 24
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-'))
}

fn valid_seconds(value: f64) -> bool {
    value.is_finite() && (0.0..=3600.0).contains(&value)
}

fn valid_timeout(value: f64) -> bool {
    value.is_finite() && (0.0..=600.0).contains(&value)
}

fn valid_unit(value: f64) -> bool {
    value.is_finite() && (0.0..=1.0).contains(&value)
}

fn valid_template(template: &str) -> bool {
    !template.is_empty()
        && template.chars().count() <= 120
        && !template.contains('/')
        && !template.contains('\\')
        && !template.contains("..")
        && !template.contains(':')
}

fn valid_profile(profile: &str) -> bool {
    !profile.trim().is_empty() && profile.chars().count() <= 64
}
