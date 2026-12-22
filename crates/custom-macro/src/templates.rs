//! Custom macro templates.

use crate::action::ActionKind;
use crate::definition::{
    ActionNode, Category, CustomMacro, ErrorConfig, ExecutionConfig, MacroMetadata,
    StatisticsConfig,
};

pub fn category_basic() -> Category {
    Category::new("Basic", "Wait, variables and checkpoints")
}

pub fn category_vision() -> Category {
    Category::new("Vision", "Detection, color and tracking actions")
}

pub fn category_conditional() -> Category {
    Category::new("Conditional", "If/else and decision actions")
}

pub fn category_loop() -> Category {
    Category::new("Loop", "Repeat and while actions")
}

pub fn category_statistics() -> Category {
    Category::new("Statistics", "Record and calculate statistics")
}

pub fn category_execution() -> Category {
    Category::new("Execution", "Session and report actions")
}

pub fn template_basic() -> CustomMacro {
    make_template(
        "basic",
        "Basic Macro",
        "A starter macro with a wait and log action.",
        vec![
            ActionNode::new(ActionKind::LogMessage, json!({"message": "Macro started"})),
            ActionNode::new(
                ActionKind::Wait,
                json!({"min_seconds": 1.0, "max_seconds": 2.0}),
            ),
            ActionNode::new(ActionKind::CreateCheckpoint, json!({"name": "start"})),
            ActionNode::new(ActionKind::LogMessage, json!({"message": "Macro finished"})),
        ],
    )
}

pub fn template_statistics_collection() -> CustomMacro {
    make_template(
        "statistics",
        "Statistics Collection",
        "Collect a statistics snapshot during a macro.",
        vec![
            ActionNode::new(ActionKind::StartSession, json!({})),
            ActionNode::new(ActionKind::InsertStatisticsSnapshot, json!({})),
            ActionNode::new(
                ActionKind::Wait,
                json!({"min_seconds": 1.0, "max_seconds": 2.0}),
            ),
            ActionNode::new(ActionKind::InsertStatisticsSnapshot, json!({})),
            ActionNode::new(ActionKind::EndSession, json!({})),
        ],
    )
}

pub fn template_vision_monitoring() -> CustomMacro {
    make_template(
        "vision",
        "Vision Monitoring",
        "Monitor color detection status.",
        vec![
            ActionNode::new(ActionKind::DetectColor, json!({"profile": "Red bobber"})),
            ActionNode::new(
                ActionKind::CheckDetectionStatus,
                json!({
                    "profile": "Red bobber",
                    "min_confidence": 0.5,
                    "on_detected": "continue",
                    "on_not_detected": "stop"
                }),
            ),
            ActionNode::new(ActionKind::InsertStatisticsSnapshot, json!({})),
        ],
    )
}

pub fn template_color_detection_workflow() -> CustomMacro {
    make_template(
        "color_detection",
        "Color Detection Workflow",
        "Wait for a color profile to appear.",
        vec![
            ActionNode::new(
                ActionKind::WaitForColor,
                json!({
                    "profile": "Red bobber",
                    "timeout_seconds": 5.0,
                    "on_timeout": "stop"
                }),
            ),
            ActionNode::new(
                ActionKind::CreateCheckpoint,
                json!({"name": "color_detected"}),
            ),
        ],
    )
}

pub fn template_execution_reliability_test() -> CustomMacro {
    make_template(
        "reliability",
        "Execution Reliability Test",
        "Run a reliable test loop with checkpoints.",
        vec![
            ActionNode::new(ActionKind::StartSession, json!({})),
            ActionNode::new(ActionKind::RepeatN, json!({"count": 5})),
            ActionNode::new(
                ActionKind::CreateExecutionCheckpoint,
                json!({"name": "cycle"}),
            ),
            ActionNode::new(
                ActionKind::Wait,
                json!({"min_seconds": 1.0, "max_seconds": 2.0}),
            ),
            ActionNode::new(ActionKind::RecordActionResult, json!({"result": "success"})),
            ActionNode::new(ActionKind::EndSession, json!({})),
        ],
    )
}

pub fn template_performance_benchmark() -> CustomMacro {
    make_template(
        "performance",
        "Performance Benchmark",
        "Benchmark a short macro sequence.",
        vec![
            ActionNode::new(ActionKind::StartSession, json!({})),
            ActionNode::new(ActionKind::InsertStatisticsSnapshot, json!({})),
            ActionNode::new(
                ActionKind::Wait,
                json!({"min_seconds": 0.5, "max_seconds": 1.0}),
            ),
            ActionNode::new(ActionKind::InsertStatisticsSnapshot, json!({})),
            ActionNode::new(ActionKind::EndSession, json!({})),
        ],
    )
}

pub fn template_conditional_workflow() -> CustomMacro {
    make_template(
        "conditional",
        "Conditional Workflow",
        "A conditional workflow example.",
        vec![
            ActionNode::new(
                ActionKind::SetVariable,
                json!({
                    "name": "detected",
                    "value": {"bool": true}
                }),
            ),
            ActionNode::new(
                ActionKind::If,
                json!({
                    "condition": {"type": "variable_is_true", "variable": "detected"},
                    "then": [
                        {"type": "log_message", "message": "detected"}
                    ],
                    "else": [
                        {"type": "log_message", "message": "not detected"}
                    ]
                }),
            ),
        ],
    )
}

pub fn template_custom_loop_workflow() -> CustomMacro {
    make_template(
        "loop",
        "Custom Loop Workflow",
        "A loop-based workflow example.",
        vec![
            ActionNode::new(ActionKind::RepeatN, json!({"count": 3})),
            ActionNode::new(ActionKind::LogMessage, json!({"message": "loop step"})),
            ActionNode::new(
                ActionKind::Wait,
                json!({"min_seconds": 0.5, "max_seconds": 1.0}),
            ),
        ],
    )
}

fn make_template(id: &str, name: &str, description: &str, actions: Vec<ActionNode>) -> CustomMacro {
    CustomMacro {
        schema: crate::definition::CUSTOM_MACRO_SCHEMA.to_string(),
        metadata: MacroMetadata::new(
            id.to_string(),
            name.to_string(),
            description.to_string(),
            "1.0.0".to_string(),
        ),
        execution_config: ExecutionConfig::default(),
        statistics_config: StatisticsConfig::default(),
        error_config: ErrorConfig::default(),
        category: None,
        actions,
    }
}

use serde_json::json;
