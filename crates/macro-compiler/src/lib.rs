//! Compiles a Macro Studio workflow graph into a validated engine plan.
//!
//! The workflow is validated first; error-level issues are returned and no
//! plan is produced. Warnings do not block compilation. Every jump target is
//! resolved here so the VM only sees checked instruction indices.

use std::collections::HashMap;
use std::fmt;

use macro_engine::{
    BranchCase as PlanBranchCase, CompiledPlan, ConditionSpec as PlanConditionSpec,
    DetectionTarget as PlanDetectionTarget, Instruction, KeyMode as PlanKeyMode, MouseAim, Op,
    SourceRef, TerminalStatus, PLAN_SCHEMA,
};
use macro_studio::model::{BranchCase, Connection, Node, NodeKind, Port, Workflow};
use macro_studio::validation::{Severity, ValidationIssue};

/// Compilation failure. Validation errors are kept so the UI can show them.
#[derive(Debug, Clone, PartialEq)]
pub enum CompileError {
    /// The workflow has error-level validation issues.
    Validation(Vec<ValidationIssue>),
    /// The graph could not be lowered to a plan.
    Invalid(String),
    /// The produced plan failed engine validation.
    Plan(String),
}

impl CompileError {
    pub fn issues(&self) -> &[ValidationIssue] {
        match self {
            CompileError::Validation(issues) => issues,
            CompileError::Invalid(_) | CompileError::Plan(_) => &[],
        }
    }
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CompileError::Validation(issues) => {
                write!(f, "workflow has {} validation error(s)", issues.len())?;
                if let Some(first) = issues.first() {
                    write!(f, ": {}", first.message)?;
                }
                Ok(())
            }
            CompileError::Invalid(message) => write!(f, "workflow cannot be compiled: {message}"),
            CompileError::Plan(message) => write!(f, "compiled plan is invalid: {message}"),
        }
    }
}

impl std::error::Error for CompileError {}

impl From<macro_engine::MacroError> for CompileError {
    fn from(err: macro_engine::MacroError) -> Self {
        CompileError::Plan(err.to_string())
    }
}

/// Validate and compile a workflow into an engine plan.
pub fn compile(workflow: &Workflow) -> Result<CompiledPlan, CompileError> {
    let errors: Vec<ValidationIssue> = macro_studio::validate(workflow)
        .into_iter()
        .filter(|issue| issue.severity == Severity::Error)
        .collect();
    if !errors.is_empty() {
        return Err(CompileError::Validation(errors));
    }

    let start = workflow
        .start_node()
        .ok_or_else(|| CompileError::Invalid("workflow has no Start node".into()))?;

    // Instruction indices for all non-Start nodes: executable nodes in
    // workflow order, then Stop nodes, so the terminal nodes come last.
    let mut index_of: HashMap<&str, usize> = HashMap::new();
    let mut nodes: Vec<&Node> = workflow
        .nodes
        .iter()
        .filter(|node| !matches!(node.kind, NodeKind::Start | NodeKind::Stop { .. }))
        .collect();
    nodes.extend(
        workflow
            .nodes
            .iter()
            .filter(|node| matches!(node.kind, NodeKind::Stop { .. })),
    );
    for node in &nodes {
        index_of.insert(
            node.id.as_str(),
            nodes.iter().position(|n| n.id == node.id).unwrap_or(0),
        );
    }
    if nodes.is_empty() {
        return Err(CompileError::Invalid(
            "workflow has no executable nodes".into(),
        ));
    }
    let instruction_count = nodes.len();

    let target_of = |node: &Node, port: &Port| -> Result<usize, CompileError> {
        let connection: &Connection =
            workflow.connection_from(&node.id, port).ok_or_else(|| {
                CompileError::Invalid(format!(
                    "node '{}' has no connection on output '{}'",
                    node.display_label(),
                    port.label()
                ))
            })?;
        index_of
            .get(connection.to.as_str())
            .copied()
            .ok_or_else(|| {
                CompileError::Invalid(format!(
                    "node '{}' output '{}' does not lead to an executable node",
                    node.display_label(),
                    port.label()
                ))
            })
    };

    let entry = target_of(start, &Port::Next)?;
    let mut instructions = Vec::with_capacity(instruction_count);
    let mut repeat_slots = 0usize;

    for (ip, node) in nodes.iter().enumerate() {
        let source = SourceRef {
            node_id: Some(node.id.clone()),
            action_index: None,
            label: node.display_label(),
        };
        let op = match &node.kind {
            NodeKind::Start => {
                return Err(CompileError::Invalid(
                    "Start node cannot be compiled as an instruction".into(),
                ));
            }
            NodeKind::Key {
                key,
                mode,
                duration_min,
                duration_max,
            } => Op::Key {
                key: key.clone(),
                mode: match mode {
                    macro_studio::KeyMode::Tap => PlanKeyMode::Tap,
                    macro_studio::KeyMode::Hold => PlanKeyMode::Hold,
                },
                duration_min: *duration_min,
                duration_max: *duration_max,
            },
            NodeKind::Mouse {
                button,
                clicks,
                aim,
            } => Op::MouseClick {
                button: button.clone(),
                clicks: *clicks,
                aim: match aim {
                    macro_studio::Aim::Cursor => MouseAim::Cursor,
                    macro_studio::Aim::LastDetectionCenter => MouseAim::LastDetectionCenter,
                },
            },
            NodeKind::Wait {
                min_seconds,
                max_seconds,
            } => Op::Wait {
                min_seconds: *min_seconds,
                max_seconds: *max_seconds,
            },
            NodeKind::Repeat { count } => {
                let slot = repeat_slots;
                repeat_slots += 1;
                Op::Repeat {
                    count: *count,
                    slot,
                    body_target: target_of(node, &Port::Body)?,
                    done_target: target_of(node, &Port::Done)?,
                }
            }
            NodeKind::Condition { condition } => Op::Condition {
                condition: map_condition(condition),
                true_target: target_of(node, &Port::True)?,
                false_target: target_of(node, &Port::False)?,
            },
            NodeKind::Branch { cases } => Op::Branch {
                cases: map_branch_cases(node, cases, &target_of)?,
                default_target: target_of(node, &Port::Default)?,
            },
            NodeKind::ImageDetection {
                template,
                threshold,
                timeout_seconds,
            } => Op::WaitImage {
                template: template.clone(),
                threshold: *threshold,
                timeout_seconds: *timeout_seconds,
                found_target: target_of(node, &Port::Found)?,
                not_found_target: target_of(node, &Port::NotFound)?,
            },
            NodeKind::ColorDetection {
                profile,
                min_confidence,
                timeout_seconds,
            } => Op::WaitColor {
                profile: profile.clone(),
                min_confidence: *min_confidence,
                timeout_seconds: *timeout_seconds,
                found_target: target_of(node, &Port::Found)?,
                not_found_target: target_of(node, &Port::NotFound)?,
            },
            NodeKind::Recovery {
                max_retries,
                delay_ms,
            } => Op::Recovery {
                max_retries: *max_retries,
                delay_ms: *delay_ms,
            },
            NodeKind::Stop { reason } => Op::Stop {
                status: TerminalStatus::Completed,
                category: None,
                reason: reason.clone(),
            },
        };
        let next = match &node.kind {
            NodeKind::Start
            | NodeKind::Repeat { .. }
            | NodeKind::Condition { .. }
            | NodeKind::Branch { .. }
            | NodeKind::ImageDetection { .. }
            | NodeKind::ColorDetection { .. }
            | NodeKind::Stop { .. } => ip,
            NodeKind::Key { .. }
            | NodeKind::Mouse { .. }
            | NodeKind::Wait { .. }
            | NodeKind::Recovery { .. } => target_of(node, &Port::Next)?,
        };
        instructions.push(Instruction {
            source: Some(source),
            op,
            next,
        });
    }

    let plan = CompiledPlan {
        schema: PLAN_SCHEMA.to_string(),
        macro_id: workflow.id.clone(),
        macro_name: workflow.name.trim().to_string(),
        repeat_count: workflow.repeat_count,
        entry,
        repeat_slots,
        instructions,
    };
    plan.validate().map_err(CompileError::from)?;
    Ok(plan)
}

fn map_branch_cases(
    node: &Node,
    cases: &[BranchCase],
    target_of: &impl Fn(&Node, &Port) -> Result<usize, CompileError>,
) -> Result<Vec<PlanBranchCase>, CompileError> {
    let mut compiled = Vec::with_capacity(cases.len());
    for (index, case) in cases.iter().enumerate() {
        compiled.push(PlanBranchCase {
            label: case.label.clone(),
            condition: map_condition(&case.condition),
            target: target_of(node, &Port::Case(index))?,
        });
    }
    Ok(compiled)
}

fn map_condition(condition: &macro_studio::ConditionSpec) -> PlanConditionSpec {
    match condition {
        macro_studio::ConditionSpec::Detection {
            target,
            min_confidence,
        } => PlanConditionSpec::Detection {
            target: map_target(target),
            min_confidence: *min_confidence,
        },
        macro_studio::ConditionSpec::LastDetection { expected } => {
            PlanConditionSpec::LastDetection {
                expected: *expected,
            }
        }
    }
}

fn map_target(target: &macro_studio::DetectionTarget) -> PlanDetectionTarget {
    match target {
        macro_studio::DetectionTarget::Template { template } => PlanDetectionTarget::Template {
            template: template.clone(),
        },
        macro_studio::DetectionTarget::Color { profile } => PlanDetectionTarget::Color {
            profile: profile.clone(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use macro_studio::{EditorState, NodeType, Position};

    /// Start -> Key -> Wait -> Stop
    fn linear_workflow() -> (Workflow, Vec<String>) {
        let mut editor = EditorState::new(Workflow::new("Linear"));
        let start = editor.workflow().start_node().expect("start").id.clone();
        let stop = editor
            .workflow()
            .nodes
            .iter()
            .find(|n| matches!(n.kind, NodeKind::Stop { .. }))
            .expect("stop")
            .id
            .clone();
        let key = editor
            .add_node(NodeType::Key.default_kind(), Position::new(240.0, 100.0))
            .expect("key");
        let wait = editor
            .add_node(NodeType::Wait.default_kind(), Position::new(460.0, 100.0))
            .expect("wait");
        editor.connect(&start, Port::Next, &key).expect("connect");
        editor.connect(&key, Port::Next, &wait).expect("connect");
        editor.connect(&wait, Port::Next, &stop).expect("connect");
        (editor.workflow().clone(), vec![key, wait, stop])
    }

    #[test]
    fn linear_workflow_compiles_with_resolved_targets() {
        let (workflow, ids) = linear_workflow();
        let plan = compile(&workflow).expect("compile");
        assert_eq!(plan.schema, PLAN_SCHEMA);
        assert_eq!(plan.macro_id, workflow.id);
        assert_eq!(plan.macro_name, "Linear");
        assert_eq!(plan.entry, 0);
        assert_eq!(plan.repeat_slots, 0);
        assert_eq!(plan.instructions.len(), 3);
        assert_eq!(
            plan.instructions[0]
                .source
                .as_ref()
                .and_then(|s| s.node_id.clone()),
            Some(ids[0].clone())
        );
        assert!(matches!(plan.instructions[0].op, Op::Key { .. }));
        assert_eq!(plan.instructions[0].next, 1);
        assert!(matches!(plan.instructions[1].op, Op::Wait { .. }));
        assert_eq!(plan.instructions[1].next, 2);
        assert!(matches!(
            plan.instructions[2].op,
            Op::Stop {
                status: TerminalStatus::Completed,
                ..
            }
        ));
        plan.validate().expect("plan validates");
    }

    #[test]
    fn validation_errors_block_compilation() {
        let mut workflow = Workflow::new("Broken");
        workflow
            .nodes
            .retain(|node| !matches!(node.kind, NodeKind::Start));
        match compile(&workflow) {
            Err(CompileError::Validation(issues)) => {
                assert!(issues.iter().any(|issue| issue.message.contains("Start")));
            }
            other => panic!("expected validation error, got {other:?}"),
        }

        let mut dangling = Workflow::new("Dangling");
        dangling.nodes.push(Node::new(
            NodeType::Key.default_kind(),
            Position::new(240.0, 100.0),
        ));
        match compile(&dangling) {
            Err(CompileError::Validation(issues)) => {
                assert!(issues
                    .iter()
                    .any(|issue| issue.message.contains("not connected")));
            }
            other => panic!("expected validation error, got {other:?}"),
        }
    }

    #[test]
    fn branch_compiles_all_case_targets_and_default() {
        let mut editor = EditorState::new(Workflow::new("Branching"));
        let start = editor.workflow().start_node().expect("start").id.clone();
        let stop = editor
            .workflow()
            .nodes
            .iter()
            .find(|n| matches!(n.kind, NodeKind::Stop { .. }))
            .expect("stop")
            .id
            .clone();
        let branch = editor
            .add_node(NodeType::Branch.default_kind(), Position::new(240.0, 160.0))
            .expect("branch");
        let key = editor
            .add_node(NodeType::Key.default_kind(), Position::new(480.0, 60.0))
            .expect("key");
        editor
            .connect(&start, Port::Next, &branch)
            .expect("connect");
        editor
            .connect(&branch, Port::Case(0), &key)
            .expect("connect case 0");
        editor
            .connect(&branch, Port::Case(1), &stop)
            .expect("connect case 1");
        editor
            .connect(&branch, Port::Default, &stop)
            .expect("connect default");
        editor
            .connect(&key, Port::Next, &stop)
            .expect("connect key");
        let workflow = editor.workflow().clone();
        let plan = compile(&workflow).expect("compile");
        // Nodes without Start: branch (ip 0), key (ip 1), stop (ip 2).
        let Op::Branch {
            cases,
            default_target,
        } = &plan.instructions[0].op
        else {
            panic!("expected branch op");
        };
        assert_eq!(cases.len(), 2);
        assert_eq!(cases[0].target, 1);
        assert_eq!(cases[1].target, 2);
        assert_eq!(*default_target, 2);
        assert_eq!(plan.entry, 0);
        assert_eq!(plan.instructions[1].next, 2);
    }

    #[test]
    fn repeat_cycle_compiles_and_assigns_slots() {
        let mut editor = EditorState::new(Workflow::new("Loop"));
        let start = editor.workflow().start_node().expect("start").id.clone();
        let stop = editor
            .workflow()
            .nodes
            .iter()
            .find(|n| matches!(n.kind, NodeKind::Stop { .. }))
            .expect("stop")
            .id
            .clone();
        let repeat = editor
            .add_node(NodeType::Repeat.default_kind(), Position::new(220.0, 140.0))
            .expect("repeat");
        let key = editor
            .add_node(NodeType::Key.default_kind(), Position::new(440.0, 140.0))
            .expect("key");
        editor
            .connect(&start, Port::Next, &repeat)
            .expect("connect");
        editor.connect(&repeat, Port::Body, &key).expect("body");
        editor
            .connect(&key, Port::Next, &repeat)
            .expect("loop back");
        editor.connect(&repeat, Port::Done, &stop).expect("done");
        let plan = compile(editor.workflow()).expect("compile");
        // repeat ip 0, key ip 1, stop ip 2.
        assert_eq!(plan.repeat_slots, 1);
        let Op::Repeat {
            count,
            slot,
            body_target,
            done_target,
        } = &plan.instructions[0].op
        else {
            panic!("expected repeat op");
        };
        assert_eq!(*count, 3);
        assert_eq!(*slot, 0);
        assert_eq!(*body_target, 1);
        assert_eq!(*done_target, 2);
        assert_eq!(plan.instructions[1].next, 0);
        assert_eq!(plan.entry, 0);
    }

    #[test]
    fn cycle_through_repeat_done_is_rejected() {
        let mut editor = EditorState::new(Workflow::new("Bad loop"));
        let start = editor.workflow().start_node().expect("start").id.clone();
        let stop = editor
            .workflow()
            .nodes
            .iter()
            .find(|n| matches!(n.kind, NodeKind::Stop { .. }))
            .expect("stop")
            .id
            .clone();
        let repeat = editor
            .add_node(NodeType::Repeat.default_kind(), Position::new(220.0, 140.0))
            .expect("repeat");
        let key = editor
            .add_node(NodeType::Key.default_kind(), Position::new(440.0, 140.0))
            .expect("key");
        editor
            .connect(&start, Port::Next, &repeat)
            .expect("connect");
        editor.connect(&repeat, Port::Body, &stop).expect("body");
        editor
            .connect(&repeat, Port::Done, &key)
            .expect("done -> key");
        editor
            .connect(&key, Port::Next, &repeat)
            .expect("key -> repeat");
        let workflow = editor.workflow().clone();
        let issues = macro_studio::validate(&workflow);
        assert!(issues
            .iter()
            .any(|issue| issue.message.contains("Unbounded cycle")));
        assert!(matches!(
            compile(&workflow),
            Err(CompileError::Validation(_))
        ));
    }

    #[test]
    fn detection_nodes_compile_to_wait_ops_with_branch_targets() {
        let mut editor = EditorState::new(Workflow::new("Vision"));
        let start = editor.workflow().start_node().expect("start").id.clone();
        let stop = editor
            .workflow()
            .nodes
            .iter()
            .find(|n| matches!(n.kind, NodeKind::Stop { .. }))
            .expect("stop")
            .id
            .clone();
        let image = editor
            .add_node(
                NodeType::ImageDetection.default_kind(),
                Position::new(240.0, 80.0),
            )
            .expect("image");
        let color = editor
            .add_node(
                NodeType::ColorDetection.default_kind(),
                Position::new(480.0, 200.0),
            )
            .expect("color");
        let mouse = editor
            .add_node(NodeType::Mouse.default_kind(), Position::new(720.0, 80.0))
            .expect("mouse");
        editor.connect(&start, Port::Next, &image).expect("connect");
        editor.connect(&image, Port::Found, &mouse).expect("found");
        editor
            .connect(&image, Port::NotFound, &color)
            .expect("not found");
        editor.connect(&color, Port::Found, &stop).expect("found");
        editor
            .connect(&color, Port::NotFound, &stop)
            .expect("not found");
        editor
            .connect(&mouse, Port::Next, &stop)
            .expect("connect mouse");
        let plan = compile(editor.workflow()).expect("compile");
        // image ip 0, color ip 1, mouse ip 2, stop ip 3.
        let Op::WaitImage {
            template,
            found_target,
            not_found_target,
            ..
        } = &plan.instructions[0].op
        else {
            panic!("expected wait image op");
        };
        assert_eq!(template, "bite_alert.png");
        assert_eq!(*found_target, 2);
        assert_eq!(*not_found_target, 1);
        assert!(matches!(plan.instructions[1].op, Op::WaitColor { .. }));
        let Op::MouseClick { aim, .. } = &plan.instructions[2].op else {
            panic!("expected mouse op");
        };
        assert_eq!(*aim, MouseAim::Cursor);
    }

    #[test]
    fn mouse_aim_and_condition_map_to_engine_types() {
        let mut workflow = Workflow::new("Map");
        let start = workflow.start_node().expect("start").id.clone();
        let stop = workflow
            .nodes
            .iter()
            .find(|n| matches!(n.kind, NodeKind::Stop { .. }))
            .expect("stop")
            .id
            .clone();
        let condition = Node::new(
            NodeKind::Condition {
                condition: macro_studio::ConditionSpec::Detection {
                    target: macro_studio::DetectionTarget::Template {
                        template: "fish.png".into(),
                    },
                    min_confidence: 0.7,
                },
            },
            Position::new(200.0, 100.0),
        );
        let condition_id = condition.id.clone();
        let mouse = Node::new(
            NodeKind::Mouse {
                button: "right".into(),
                clicks: 2,
                aim: macro_studio::Aim::LastDetectionCenter,
            },
            Position::new(400.0, 100.0),
        );
        let mouse_id = mouse.id.clone();
        workflow.nodes.push(condition);
        workflow.nodes.push(mouse);
        workflow.connections = vec![
            Connection {
                from: start,
                port: Port::Next,
                to: condition_id.clone(),
            },
            Connection {
                from: condition_id.clone(),
                port: Port::True,
                to: mouse_id.clone(),
            },
            Connection {
                from: condition_id,
                port: Port::False,
                to: stop.clone(),
            },
            Connection {
                from: mouse_id,
                port: Port::Next,
                to: stop,
            },
        ];
        let plan = compile(&workflow).expect("compile");
        // condition ip 0, mouse ip 1, stop ip 2.
        let Op::Condition {
            condition: mapped,
            true_target,
            false_target,
        } = &plan.instructions[0].op
        else {
            panic!("expected condition op");
        };
        assert_eq!(*true_target, 1);
        assert_eq!(*false_target, 2);
        assert!(matches!(
            mapped,
            PlanConditionSpec::Detection {
                target: PlanDetectionTarget::Template { template },
                min_confidence,
            } if template == "fish.png" && (*min_confidence - 0.7).abs() < 1e-9
        ));
        let Op::MouseClick {
            button,
            clicks,
            aim,
        } = &plan.instructions[1].op
        else {
            panic!("expected mouse op");
        };
        assert_eq!(button, "right");
        assert_eq!(*clicks, 2);
        assert_eq!(*aim, MouseAim::LastDetectionCenter);
    }
}
