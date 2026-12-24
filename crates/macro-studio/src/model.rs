//! Versioned workflow graph model for Macro Studio 2.0.
//!
//! A workflow is a directed graph of typed nodes connected by typed output
//! ports. The model is UI-independent and serializes to
//! `villadion-workflow/v1` JSON project files.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use villadion_core::utc_now_iso;

pub const WORKFLOW_SCHEMA: &str = "villadion-workflow/v1";
pub const MAX_NODES: usize = 500;
pub const MAX_CONNECTIONS: usize = 1000;
pub const MAX_GROUPS: usize = 100;
pub const NODE_WIDTH: f32 = 200.0;
pub const NODE_HEIGHT: f32 = 80.0;

static ID_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Unique identifier with a readable prefix.
pub fn new_id(prefix: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let seq = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{:x}-{:x}", nanos ^ (seq << 17), seq)
}

/// Position on the editor canvas, in world units.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct Position {
    pub x: f32,
    pub y: f32,
}

impl Position {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn offset(self, dx: f32, dy: f32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyMode {
    Tap,
    Hold,
}

impl KeyMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            KeyMode::Tap => "tap",
            KeyMode::Hold => "hold",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Aim {
    Cursor,
    LastDetectionCenter,
}

impl Aim {
    pub fn as_str(&self) -> &'static str {
        match self {
            Aim::Cursor => "cursor",
            Aim::LastDetectionCenter => "last_detection_center",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DetectionTarget {
    Template { template: String },
    Color { profile: String },
}

impl DetectionTarget {
    pub fn description(&self) -> String {
        match self {
            DetectionTarget::Template { template } => format!("template '{template}'"),
            DetectionTarget::Color { profile } => format!("color '{profile}'"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ConditionSpec {
    Detection {
        target: DetectionTarget,
        min_confidence: f64,
    },
    LastDetection {
        expected: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BranchCase {
    pub label: String,
    pub condition: ConditionSpec,
}

/// Typed output port of a node.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Port {
    Next,
    True,
    False,
    Body,
    Done,
    Found,
    NotFound,
    Default,
    Case(usize),
}

impl Port {
    pub fn label(&self) -> String {
        match self {
            Port::Next => "Next".into(),
            Port::True => "True".into(),
            Port::False => "False".into(),
            Port::Body => "Body".into(),
            Port::Done => "Done".into(),
            Port::Found => "Found".into(),
            Port::NotFound => "Not found".into(),
            Port::Default => "Default".into(),
            Port::Case(index) => format!("Case {}", index + 1),
        }
    }
}

/// The eleven node types of Macro Studio 2.0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NodeType {
    Start,
    Key,
    Mouse,
    Wait,
    Repeat,
    Condition,
    Branch,
    ImageDetection,
    ColorDetection,
    Recovery,
    Stop,
}

impl NodeType {
    pub const ALL: [NodeType; 11] = [
        NodeType::Start,
        NodeType::Key,
        NodeType::Mouse,
        NodeType::Wait,
        NodeType::Repeat,
        NodeType::Condition,
        NodeType::Branch,
        NodeType::ImageDetection,
        NodeType::ColorDetection,
        NodeType::Recovery,
        NodeType::Stop,
    ];

    pub fn title(&self) -> &'static str {
        match self {
            NodeType::Start => "Start",
            NodeType::Key => "Keyboard",
            NodeType::Mouse => "Mouse",
            NodeType::Wait => "Wait",
            NodeType::Repeat => "Repeat",
            NodeType::Condition => "Condition",
            NodeType::Branch => "Branch",
            NodeType::ImageDetection => "Image Detection",
            NodeType::ColorDetection => "Color Detection",
            NodeType::Recovery => "Recovery",
            NodeType::Stop => "Stop",
        }
    }

    pub fn kind_name(&self) -> &'static str {
        match self {
            NodeType::Start => "start",
            NodeType::Key => "key",
            NodeType::Mouse => "mouse",
            NodeType::Wait => "wait",
            NodeType::Repeat => "repeat",
            NodeType::Condition => "condition",
            NodeType::Branch => "branch",
            NodeType::ImageDetection => "image_detection",
            NodeType::ColorDetection => "color_detection",
            NodeType::Recovery => "recovery",
            NodeType::Stop => "stop",
        }
    }

    /// Valid initial parameters for a new node of this type.
    pub fn default_kind(&self) -> NodeKind {
        match self {
            NodeType::Start => NodeKind::Start,
            NodeType::Key => NodeKind::Key {
                key: "1".into(),
                mode: KeyMode::Tap,
                duration_min: 0.0,
                duration_max: 0.0,
            },
            NodeType::Mouse => NodeKind::Mouse {
                button: "left".into(),
                clicks: 1,
                aim: Aim::Cursor,
            },
            NodeType::Wait => NodeKind::Wait {
                min_seconds: 0.5,
                max_seconds: 1.0,
            },
            NodeType::Repeat => NodeKind::Repeat { count: 3 },
            NodeType::Condition => NodeKind::Condition {
                condition: ConditionSpec::Detection {
                    target: DetectionTarget::Color {
                        profile: "Red".into(),
                    },
                    min_confidence: 0.5,
                },
            },
            NodeType::Branch => NodeKind::Branch {
                cases: vec![
                    BranchCase {
                        label: "Image found".into(),
                        condition: ConditionSpec::Detection {
                            target: DetectionTarget::Template {
                                template: "bite_alert.png".into(),
                            },
                            min_confidence: 0.82,
                        },
                    },
                    BranchCase {
                        label: "Last detection".into(),
                        condition: ConditionSpec::LastDetection { expected: true },
                    },
                ],
            },
            NodeType::ImageDetection => NodeKind::ImageDetection {
                template: "bite_alert.png".into(),
                threshold: 0.82,
                timeout_seconds: 5.0,
            },
            NodeType::ColorDetection => NodeKind::ColorDetection {
                profile: "Red".into(),
                min_confidence: 0.5,
                timeout_seconds: 5.0,
            },
            NodeType::Recovery => NodeKind::Recovery {
                max_retries: 2,
                delay_ms: 500,
            },
            NodeType::Stop => NodeKind::Stop {
                reason: "Workflow finished".into(),
            },
        }
    }
}

/// Typed node parameters. Each variant has a real execution meaning.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum NodeKind {
    Start,
    Key {
        key: String,
        mode: KeyMode,
        duration_min: f64,
        duration_max: f64,
    },
    Mouse {
        button: String,
        clicks: u32,
        aim: Aim,
    },
    Wait {
        min_seconds: f64,
        max_seconds: f64,
    },
    Repeat {
        count: u32,
    },
    Condition {
        condition: ConditionSpec,
    },
    Branch {
        cases: Vec<BranchCase>,
    },
    ImageDetection {
        template: String,
        threshold: f64,
        timeout_seconds: f64,
    },
    ColorDetection {
        profile: String,
        min_confidence: f64,
        timeout_seconds: f64,
    },
    Recovery {
        max_retries: u32,
        delay_ms: u64,
    },
    Stop {
        reason: String,
    },
}

impl NodeKind {
    pub fn node_type(&self) -> NodeType {
        match self {
            NodeKind::Start => NodeType::Start,
            NodeKind::Key { .. } => NodeType::Key,
            NodeKind::Mouse { .. } => NodeType::Mouse,
            NodeKind::Wait { .. } => NodeType::Wait,
            NodeKind::Repeat { .. } => NodeType::Repeat,
            NodeKind::Condition { .. } => NodeType::Condition,
            NodeKind::Branch { .. } => NodeType::Branch,
            NodeKind::ImageDetection { .. } => NodeType::ImageDetection,
            NodeKind::ColorDetection { .. } => NodeType::ColorDetection,
            NodeKind::Recovery { .. } => NodeType::Recovery,
            NodeKind::Stop { .. } => NodeType::Stop,
        }
    }

    pub fn title(&self) -> &'static str {
        self.node_type().title()
    }

    /// Output ports in display order. Connections attach to these ports.
    pub fn outputs(&self) -> Vec<Port> {
        match self {
            NodeKind::Start
            | NodeKind::Key { .. }
            | NodeKind::Mouse { .. }
            | NodeKind::Wait { .. }
            | NodeKind::Recovery { .. } => vec![Port::Next],
            NodeKind::Repeat { .. } => vec![Port::Body, Port::Done],
            NodeKind::Condition { .. } => vec![Port::True, Port::False],
            NodeKind::Branch { cases } => {
                let mut ports: Vec<Port> = (0..cases.len()).map(Port::Case).collect();
                ports.push(Port::Default);
                ports
            }
            NodeKind::ImageDetection { .. } | NodeKind::ColorDetection { .. } => {
                vec![Port::Found, Port::NotFound]
            }
            NodeKind::Stop { .. } => Vec::new(),
        }
    }

    /// Short parameter summary for the node header.
    pub fn summary(&self) -> String {
        match self {
            NodeKind::Start => "Entry point".into(),
            NodeKind::Key { key, mode, .. } => format!("{} [{}]", key, mode.as_str()),
            NodeKind::Mouse {
                button,
                clicks,
                aim,
            } => {
                format!("{button} x{clicks} ({})", aim.as_str())
            }
            NodeKind::Wait {
                min_seconds,
                max_seconds,
            } => format!("{min_seconds:.2}-{max_seconds:.2} s"),
            NodeKind::Repeat { count } => format!("{count} time(s)"),
            NodeKind::Condition { condition } => match condition {
                ConditionSpec::Detection {
                    target,
                    min_confidence,
                } => format!("{} >= {min_confidence:.2}", target.description()),
                ConditionSpec::LastDetection { expected } => format!("last detection = {expected}"),
            },
            NodeKind::Branch { cases } => format!("{} case(s)", cases.len()),
            NodeKind::ImageDetection {
                template,
                threshold,
                timeout_seconds,
            } => format!("{template} >= {threshold:.2} in {timeout_seconds:.1} s"),
            NodeKind::ColorDetection {
                profile,
                min_confidence,
                timeout_seconds,
            } => format!("{profile} >= {min_confidence:.2} in {timeout_seconds:.1} s"),
            NodeKind::Recovery {
                max_retries,
                delay_ms,
            } => format!("retry x{max_retries}, {delay_ms} ms"),
            NodeKind::Stop { reason } => reason.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    pub name: String,
    pub kind: NodeKind,
    pub position: Position,
}

impl Node {
    pub fn new(kind: NodeKind, position: Position) -> Self {
        Self {
            id: new_id("node"),
            name: kind.title().to_string(),
            kind,
            position,
        }
    }

    /// Label used in timing records, events and logs.
    pub fn display_label(&self) -> String {
        let title = self.kind.title();
        let name = self.name.trim();
        if name.is_empty() || name == title {
            title.to_string()
        } else {
            format!("{title}: {name}")
        }
    }
}

/// A directed connection from one output port to a target node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Connection {
    pub from: String,
    pub port: Port,
    pub to: String,
}

/// A visual group of nodes. Membership is stored on the group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub node_ids: Vec<String>,
    /// Palette index chosen by the editor (0..=5).
    pub color: u8,
}

/// A versioned Macro Studio project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Workflow {
    pub schema: String,
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: String,
    pub repeat_count: u32,
    pub nodes: Vec<Node>,
    pub connections: Vec<Connection>,
    pub groups: Vec<Group>,
    pub created_at: String,
    pub updated_at: String,
}

impl Workflow {
    /// New project with a valid Start -> Stop skeleton.
    pub fn new(name: &str) -> Self {
        let now = utc_now_iso();
        let start = Node {
            id: new_id("node"),
            name: "Start".into(),
            kind: NodeKind::Start,
            position: Position::new(60.0, 140.0),
        };
        let stop = Node {
            id: new_id("node"),
            name: "Stop".into(),
            kind: NodeKind::Stop {
                reason: "Workflow finished".into(),
            },
            position: Position::new(420.0, 140.0),
        };
        let connection = Connection {
            from: start.id.clone(),
            port: Port::Next,
            to: stop.id.clone(),
        };
        Self {
            schema: WORKFLOW_SCHEMA.into(),
            id: new_id("workflow"),
            name: name.into(),
            description: String::new(),
            version: "1.0.0".into(),
            repeat_count: 1,
            nodes: vec![start, stop],
            connections: vec![connection],
            groups: Vec::new(),
            created_at: now.clone(),
            updated_at: now,
        }
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|node| node.id == id)
    }

    pub fn node_mut(&mut self, id: &str) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|node| node.id == id)
    }

    pub fn node_index(&self, id: &str) -> Option<usize> {
        self.nodes.iter().position(|node| node.id == id)
    }

    /// Connection leaving `from` through `port`, if any.
    pub fn connection_from(&self, from: &str, port: &Port) -> Option<&Connection> {
        self.connections
            .iter()
            .find(|connection| connection.from == from && &connection.port == port)
    }

    pub fn start_node(&self) -> Option<&Node> {
        self.nodes
            .iter()
            .find(|node| matches!(node.kind, NodeKind::Start))
    }

    pub fn to_value(&self) -> Result<serde_json::Value, String> {
        serde_json::to_value(self).map_err(|err| format!("could not encode workflow: {err}"))
    }

    pub fn from_value(value: serde_json::Value) -> Result<Self, String> {
        let workflow: Workflow =
            serde_json::from_value(value).map_err(|err| format!("invalid workflow JSON: {err}"))?;
        workflow.validate_shape()?;
        Ok(workflow)
    }

    pub fn to_json_pretty(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self)
            .map_err(|err| format!("could not encode workflow: {err}"))
    }

    pub fn from_json(text: &str) -> Result<Self, String> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let workflow: Workflow =
            serde_json::from_str(text).map_err(|err| format!("invalid workflow JSON: {err}"))?;
        workflow.validate_shape()?;
        Ok(workflow)
    }

    /// Check schema and size limits for a loaded or saved workflow.
    pub fn validate_shape(&self) -> Result<(), String> {
        if self.schema != WORKFLOW_SCHEMA {
            return Err(format!(
                "unsupported workflow schema '{}'; expected {WORKFLOW_SCHEMA}",
                self.schema
            ));
        }
        if self.nodes.len() > MAX_NODES {
            return Err(format!(
                "workflow has {} nodes; the limit is {MAX_NODES}",
                self.nodes.len()
            ));
        }
        if self.connections.len() > MAX_CONNECTIONS {
            return Err(format!(
                "workflow has {} connections; the limit is {MAX_CONNECTIONS}",
                self.connections.len()
            ));
        }
        if self.groups.len() > MAX_GROUPS {
            return Err(format!(
                "workflow has {} groups; the limit is {MAX_GROUPS}",
                self.groups.len()
            ));
        }
        Ok(())
    }
}
