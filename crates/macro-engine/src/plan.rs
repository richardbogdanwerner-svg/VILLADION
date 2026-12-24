//! Compiled macro plans and the compiler for legacy linear macros.
//!
//! The engine executes a `CompiledPlan`: a flat list of instructions with
//! resolved jump targets. Studio workflows compile to the same plan type in
//! the `villadion-macro-compiler` crate. A plan is validated before it runs so
//! a bad or hand-edited plan fails as an explicit error and never panics.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::errors::{MacroError, MacroResult};
use crate::model::{action_label, Action, Branch, KeyMode, Macro, OnFound, OnNotFound, OnTimeout};

pub const PLAN_SCHEMA: &str = "villadion-macro-plan/v1";
pub const MAX_INSTRUCTIONS: usize = 10_000;
pub const MAX_REPEAT_SLOTS: usize = 1_000;
pub const MAX_RECOVERY_RETRIES: u32 = 100;
pub const MAX_RECOVERY_DELAY_MS: u64 = 60_000;

/// Where an instruction came from. `None` for compiler bookkeeping.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceRef {
    /// Studio node id, when the plan was compiled from a workflow graph.
    pub node_id: Option<String>,
    /// Legacy macro action index, when compiled from a linear macro.
    pub action_index: Option<usize>,
    /// Human-readable action label used in logs and timing records.
    pub label: String,
}

/// How a terminal stop instruction ends the run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalStatus {
    Completed,
    Cancelled,
    Failed,
}

/// What a detection condition checks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DetectionTarget {
    Template { template: String },
    Color { profile: String },
}

/// Boolean condition used by studio `Condition` and `Branch` nodes.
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

/// One case of a multi-way branch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BranchCase {
    pub label: String,
    pub condition: ConditionSpec,
    pub target: usize,
}

/// Where a mouse click points.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseAim {
    Cursor,
    LastDetectionCenter,
}

/// One executable operation. Flow targets are instruction indices; a target
/// equal to `instructions.len()` means the end of the cycle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Op {
    Key {
        key: String,
        mode: KeyMode,
        duration_min: f64,
        duration_max: f64,
    },
    MouseClick {
        button: String,
        clicks: u32,
        aim: MouseAim,
    },
    Wait {
        min_seconds: f64,
        max_seconds: f64,
    },
    DetectColor {
        profile: String,
    },
    ImageCondition {
        template: String,
        threshold: f64,
        timeout_seconds: f64,
        on_found_click: bool,
        not_found_target: usize,
        skip_on_not_found: bool,
    },
    WaitColorAppears {
        profile: String,
        timeout_seconds: f64,
        timeout_target: usize,
        skip_on_timeout: bool,
    },
    WaitColorDisappears {
        profile: String,
        timeout_seconds: f64,
        timeout_target: usize,
        skip_on_timeout: bool,
    },
    WaitTrackingId {
        profile: String,
        tracking_id: u64,
        timeout_seconds: f64,
        timeout_target: usize,
        skip_on_timeout: bool,
    },
    CheckDetection {
        target: DetectionTarget,
        min_confidence: f64,
        detected_target: usize,
        not_detected_target: usize,
        skip_on_detected: bool,
        skip_on_not_detected: bool,
    },
    Condition {
        condition: ConditionSpec,
        true_target: usize,
        false_target: usize,
    },
    Branch {
        cases: Vec<BranchCase>,
        default_target: usize,
    },
    /// Polls a template until found or timeout, then branches.
    WaitImage {
        template: String,
        threshold: f64,
        timeout_seconds: f64,
        found_target: usize,
        not_found_target: usize,
    },
    /// Polls a color profile until found or timeout, then branches.
    WaitColor {
        profile: String,
        min_confidence: f64,
        timeout_seconds: f64,
        found_target: usize,
        not_found_target: usize,
    },
    /// Bounded loop node. The VM keeps one counter per slot.
    Repeat {
        count: u32,
        slot: usize,
        body_target: usize,
        done_target: usize,
    },
    /// Sets the bounded recovery policy for the actions that follow.
    Recovery {
        max_retries: u32,
        delay_ms: u64,
    },
    Stop {
        status: TerminalStatus,
        category: Option<String>,
        reason: String,
    },
    /// Explicit runtime error for an action kind with no implementation.
    Unsupported {
        kind: String,
        reason: String,
    },
}

/// One compiled instruction. `next` is the target of linear operations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Instruction {
    pub source: Option<SourceRef>,
    pub op: Op,
    pub next: usize,
}

impl Instruction {
    /// True when this instruction represents a user-visible action.
    pub fn is_action(&self) -> bool {
        self.source.is_some()
    }
}

/// A fully resolved, validated program for the macro engine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompiledPlan {
    pub schema: String,
    pub macro_id: String,
    pub macro_name: String,
    pub repeat_count: u32,
    pub entry: usize,
    pub repeat_slots: usize,
    pub instructions: Vec<Instruction>,
}

impl CompiledPlan {
    /// Check every bound so the VM can never index out of range.
    pub fn validate(&self) -> MacroResult<()> {
        let fail = |message: String| -> MacroResult<()> { Err(MacroError::Plan(message)) };
        if self.schema != PLAN_SCHEMA {
            return fail(format!(
                "unsupported plan schema '{}'; expected {PLAN_SCHEMA}",
                self.schema
            ));
        }
        if self.macro_name.trim().is_empty() {
            return fail("plan needs a macro name".into());
        }
        let len = self.instructions.len();
        if len == 0 {
            return fail("plan has no instructions".into());
        }
        if len > MAX_INSTRUCTIONS {
            return fail(format!(
                "plan has {len} instructions; the limit is {MAX_INSTRUCTIONS}"
            ));
        }
        if self.repeat_count > 100_000 {
            return fail("plan repeat count is out of range".into());
        }
        if self.repeat_slots > MAX_REPEAT_SLOTS {
            return fail("plan has too many repeat counters".into());
        }
        if self.entry >= len {
            return fail(format!(
                "plan entry {} is outside {} instructions",
                self.entry, len
            ));
        }
        let check_target = |name: &str, target: usize, index: usize| -> MacroResult<()> {
            if target > len {
                return Err(MacroError::Plan(format!(
                    "instruction {index}: {name} target {target} is outside 0..={len}"
                )));
            }
            Ok(())
        };
        for (index, instruction) in self.instructions.iter().enumerate() {
            check_target("next", instruction.next, index)?;
            if let Some(source) = &instruction.source {
                if source.label.trim().is_empty() {
                    return fail(format!("instruction {index}: empty action label"));
                }
            }
            match &instruction.op {
                Op::Key {
                    key,
                    mode,
                    duration_min,
                    duration_max,
                } => {
                    if key.is_empty() || key.len() > 24 {
                        return fail(format!("instruction {index}: invalid key name"));
                    }
                    if !key
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-'))
                    {
                        return fail(format!("instruction {index}: invalid key name"));
                    }
                    if *mode == KeyMode::Hold
                        && (!valid_seconds(*duration_min)
                            || !valid_seconds(*duration_max)
                            || duration_min > duration_max)
                    {
                        return fail(format!("instruction {index}: invalid hold duration"));
                    }
                }
                Op::MouseClick { button, clicks, .. } => {
                    if !["left", "right", "middle"].contains(&button.as_str()) {
                        return fail(format!("instruction {index}: invalid mouse button"));
                    }
                    if !(1..=5).contains(clicks) {
                        return fail(format!("instruction {index}: invalid click count"));
                    }
                }
                Op::Wait {
                    min_seconds,
                    max_seconds,
                } => {
                    if !valid_seconds(*min_seconds)
                        || !valid_seconds(*max_seconds)
                        || min_seconds > max_seconds
                    {
                        return fail(format!("instruction {index}: invalid wait duration"));
                    }
                }
                Op::DetectColor { profile } => {
                    validate_profile(profile, index)?;
                }
                Op::ImageCondition {
                    template,
                    threshold,
                    timeout_seconds,
                    not_found_target,
                    ..
                } => {
                    validate_template(template, index)?;
                    validate_threshold(*threshold, index)?;
                    validate_timeout(*timeout_seconds, index)?;
                    check_target("not_found", *not_found_target, index)?;
                }
                Op::WaitColorAppears {
                    profile,
                    timeout_seconds,
                    timeout_target,
                    ..
                }
                | Op::WaitColorDisappears {
                    profile,
                    timeout_seconds,
                    timeout_target,
                    ..
                } => {
                    validate_profile(profile, index)?;
                    validate_timeout(*timeout_seconds, index)?;
                    check_target("timeout", *timeout_target, index)?;
                }
                Op::WaitTrackingId {
                    profile,
                    tracking_id,
                    timeout_seconds,
                    timeout_target,
                    ..
                } => {
                    validate_profile(profile, index)?;
                    if *tracking_id == 0 {
                        return fail(format!("instruction {index}: tracking id must be positive"));
                    }
                    validate_timeout(*timeout_seconds, index)?;
                    check_target("timeout", *timeout_target, index)?;
                }
                Op::CheckDetection {
                    target,
                    min_confidence,
                    detected_target,
                    not_detected_target,
                    ..
                } => {
                    validate_target(target, index)?;
                    validate_confidence(*min_confidence, index)?;
                    check_target("detected", *detected_target, index)?;
                    check_target("not_detected", *not_detected_target, index)?;
                }
                Op::Condition {
                    condition,
                    true_target,
                    false_target,
                } => {
                    validate_condition(condition, index)?;
                    check_target("true", *true_target, index)?;
                    check_target("false", *false_target, index)?;
                }
                Op::Branch {
                    cases,
                    default_target,
                } => {
                    if cases.len() > 64 {
                        return fail(format!("instruction {index}: too many branch cases"));
                    }
                    for case in cases {
                        validate_condition(&case.condition, index)?;
                        check_target("case", case.target, index)?;
                    }
                    check_target("default", *default_target, index)?;
                }
                Op::WaitImage {
                    template,
                    threshold,
                    timeout_seconds,
                    found_target,
                    not_found_target,
                } => {
                    validate_template(template, index)?;
                    validate_threshold(*threshold, index)?;
                    validate_timeout(*timeout_seconds, index)?;
                    check_target("found", *found_target, index)?;
                    check_target("not_found", *not_found_target, index)?;
                }
                Op::WaitColor {
                    profile,
                    min_confidence,
                    timeout_seconds,
                    found_target,
                    not_found_target,
                } => {
                    validate_profile(profile, index)?;
                    validate_confidence(*min_confidence, index)?;
                    validate_timeout(*timeout_seconds, index)?;
                    check_target("found", *found_target, index)?;
                    check_target("not_found", *not_found_target, index)?;
                }
                Op::Repeat {
                    count,
                    slot,
                    body_target,
                    done_target,
                } => {
                    if !(1..=10_000).contains(count) {
                        return fail(format!("instruction {index}: repeat count is out of range"));
                    }
                    if *slot >= self.repeat_slots {
                        return fail(format!(
                            "instruction {index}: repeat slot {slot} has no counter"
                        ));
                    }
                    check_target("body", *body_target, index)?;
                    check_target("done", *done_target, index)?;
                }
                Op::Recovery {
                    max_retries,
                    delay_ms,
                } => {
                    if *max_retries > MAX_RECOVERY_RETRIES {
                        return fail(format!(
                            "instruction {index}: recovery retries exceed {MAX_RECOVERY_RETRIES}"
                        ));
                    }
                    if *delay_ms > MAX_RECOVERY_DELAY_MS {
                        return fail(format!(
                            "instruction {index}: recovery delay exceeds {MAX_RECOVERY_DELAY_MS} ms"
                        ));
                    }
                }
                Op::Stop { reason, .. } => {
                    if reason.len() > 500 {
                        return fail(format!("instruction {index}: stop reason is too long"));
                    }
                }
                Op::Unsupported { kind, .. } => {
                    if kind.trim().is_empty() {
                        return fail(format!(
                            "instruction {index}: unsupported action has no kind"
                        ));
                    }
                }
            }
        }
        Ok(())
    }
}

fn valid_seconds(value: f64) -> bool {
    value.is_finite() && (0.0..=3600.0).contains(&value)
}

fn validate_timeout(value: f64, index: usize) -> MacroResult<()> {
    if !value.is_finite() || !(0.0..=600.0).contains(&value) {
        return Err(MacroError::Plan(format!(
            "instruction {index}: timeout is out of range"
        )));
    }
    Ok(())
}

fn validate_threshold(value: f64, index: usize) -> MacroResult<()> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(MacroError::Plan(format!(
            "instruction {index}: template threshold must be between 0 and 1"
        )));
    }
    Ok(())
}

fn validate_confidence(value: f64, index: usize) -> MacroResult<()> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(MacroError::Plan(format!(
            "instruction {index}: confidence threshold must be between 0 and 1"
        )));
    }
    Ok(())
}

fn validate_profile(profile: &str, index: usize) -> MacroResult<()> {
    if profile.trim().is_empty() || profile.chars().count() > 64 {
        return Err(MacroError::Plan(format!(
            "instruction {index}: color profile name is invalid"
        )));
    }
    Ok(())
}

fn validate_template(template: &str, index: usize) -> MacroResult<()> {
    if template.is_empty()
        || template.chars().count() > 120
        || template.contains('/')
        || template.contains('\\')
        || template.contains("..")
        || template.contains(':')
    {
        return Err(MacroError::Plan(format!(
            "instruction {index}: template name is invalid"
        )));
    }
    Ok(())
}

fn validate_target(target: &DetectionTarget, index: usize) -> MacroResult<()> {
    match target {
        DetectionTarget::Template { template } => validate_template(template, index),
        DetectionTarget::Color { profile } => validate_profile(profile, index),
    }
}

fn validate_condition(condition: &ConditionSpec, index: usize) -> MacroResult<()> {
    match condition {
        ConditionSpec::Detection {
            target,
            min_confidence,
        } => {
            validate_target(target, index)?;
            validate_confidence(*min_confidence, index)
        }
        ConditionSpec::LastDetection { .. } => Ok(()),
    }
}

/// Compile a validated legacy `Macro` into an executable plan.
pub fn compile_macro(model: &Macro) -> MacroResult<CompiledPlan> {
    model.validate()?;
    let actions = &model.actions;
    let n = actions.len();

    // Pass A: assign one or two instruction slots per statement and number the
    // Repeat counters.
    let mut starts = vec![0usize; n];
    let mut repeat_slots: HashMap<usize, usize> = HashMap::new();
    let mut ip = 0usize;
    let mut slot_count = 0usize;
    let mut index = 0usize;
    while index < n {
        starts[index] = ip;
        if matches!(actions[index], Action::Repeat { .. }) {
            repeat_slots.insert(index, slot_count);
            slot_count += 1;
            ip += 1;
            // Validation guarantees the repeated action exists.
            starts[index + 1] = ip;
            ip += 1;
            index += 2;
        } else {
            ip += 1;
            index += 1;
        }
    }
    let real_end = ip;

    // Synthetic cancelled terminals for explicit `stop` timeout branches.
    let mut terminals: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut synthetic: Vec<(usize, String)> = Vec::new();
    let mut next_ip = real_end;
    for (i, action) in actions.iter().enumerate() {
        for reason in terminal_reasons(action) {
            terminals[i].push(next_ip);
            synthetic.push((i, reason));
            next_ip += 1;
        }
    }
    let cycle_end = next_ip;

    let skip_target = |i: usize| -> usize {
        // Skip the statement that follows action i.
        let next = i + 1;
        if next >= n {
            return cycle_end;
        }
        if matches!(actions[next], Action::Repeat { .. }) {
            if next + 2 < n {
                starts[next + 2]
            } else {
                cycle_end
            }
        } else if next + 1 < n {
            starts[next + 1]
        } else {
            cycle_end
        }
    };

    let mut instructions: Vec<Instruction> = Vec::with_capacity(cycle_end);
    for i in 0..n {
        let action = &actions[i];
        if let Action::Repeat { count } = action {
            let slot = *repeat_slots.get(&i).unwrap_or(&0);
            let body_target = starts[i + 1];
            let done_target = if i + 2 < n { starts[i + 2] } else { cycle_end };
            debug_assert_eq!(instructions.len(), starts[i]);
            instructions.push(Instruction {
                source: None,
                op: Op::Repeat {
                    count: *count,
                    slot,
                    body_target,
                    done_target,
                },
                next: done_target,
            });
            continue;
        }
        let is_repeat_body = i > 0 && matches!(actions[i - 1], Action::Repeat { .. });
        let fallthrough = if is_repeat_body {
            starts[i - 1]
        } else if i + 1 < n {
            starts[i + 1]
        } else {
            cycle_end
        };
        let skip = skip_target(i);
        let (title, detail) = action_label(action);
        let source = SourceRef {
            node_id: None,
            action_index: Some(i),
            label: format!("{title} - {detail}"),
        };
        let mut terminal_cursor = 0usize;
        let next_terminal = |terminals: &Vec<usize>, cursor: &mut usize| -> usize {
            let target = terminals.get(*cursor).copied().unwrap_or(cycle_end);
            *cursor += 1;
            target
        };
        let arm_timeout =
            |branch: OnTimeout, terminals: &Vec<usize>, cursor: &mut usize| -> (usize, bool) {
                match branch {
                    OnTimeout::Continue => (fallthrough, false),
                    OnTimeout::SkipNext => (skip, true),
                    OnTimeout::Stop => (next_terminal(terminals, cursor), false),
                }
            };
        let arm_branch =
            |branch: Branch, terminals: &Vec<usize>, cursor: &mut usize| -> (usize, bool) {
                match branch {
                    Branch::Continue => (fallthrough, false),
                    Branch::SkipNext => (skip, true),
                    Branch::Stop => (next_terminal(terminals, cursor), false),
                }
            };
        let op = match action {
            Action::Key {
                key,
                mode,
                duration_min,
                duration_max,
            } => Op::Key {
                key: key.clone(),
                mode: *mode,
                duration_min: *duration_min,
                duration_max: *duration_max,
            },
            Action::Wait {
                min_seconds,
                max_seconds,
            } => Op::Wait {
                min_seconds: *min_seconds,
                max_seconds: *max_seconds,
            },
            Action::MouseClick { button, clicks } => Op::MouseClick {
                button: button.clone(),
                clicks: *clicks,
                aim: MouseAim::Cursor,
            },
            Action::ImageCondition {
                template,
                threshold,
                timeout_seconds,
                on_found,
                on_not_found,
            } => {
                let (not_found_target, skip_on_not_found) = match on_not_found {
                    OnNotFound::SkipNext => (skip, true),
                    OnNotFound::Stop => (next_terminal(&terminals[i], &mut terminal_cursor), false),
                };
                Op::ImageCondition {
                    template: template.clone(),
                    threshold: *threshold,
                    timeout_seconds: *timeout_seconds,
                    on_found_click: *on_found == OnFound::Click,
                    not_found_target,
                    skip_on_not_found,
                }
            }
            Action::Stop => Op::Stop {
                status: TerminalStatus::Completed,
                category: None,
                reason: "Macro reached a stop action".into(),
            },
            Action::DetectColor { profile } => Op::DetectColor {
                profile: profile.clone(),
            },
            Action::WaitColorAppears {
                profile,
                timeout_seconds,
                on_timeout,
            } => {
                let (timeout_target, skip_on_timeout) =
                    arm_timeout(*on_timeout, &terminals[i], &mut terminal_cursor);
                Op::WaitColorAppears {
                    profile: profile.clone(),
                    timeout_seconds: *timeout_seconds,
                    timeout_target,
                    skip_on_timeout,
                }
            }
            Action::WaitColorDisappears {
                profile,
                timeout_seconds,
                on_timeout,
            } => {
                let (timeout_target, skip_on_timeout) =
                    arm_timeout(*on_timeout, &terminals[i], &mut terminal_cursor);
                Op::WaitColorDisappears {
                    profile: profile.clone(),
                    timeout_seconds: *timeout_seconds,
                    timeout_target,
                    skip_on_timeout,
                }
            }
            Action::WaitTrackingId {
                profile,
                tracking_id,
                timeout_seconds,
                on_timeout,
            } => {
                let (timeout_target, skip_on_timeout) =
                    arm_timeout(*on_timeout, &terminals[i], &mut terminal_cursor);
                Op::WaitTrackingId {
                    profile: profile.clone(),
                    tracking_id: *tracking_id,
                    timeout_seconds: *timeout_seconds,
                    timeout_target,
                    skip_on_timeout,
                }
            }
            Action::CheckDetectionStatus {
                template,
                profile,
                min_confidence,
                on_detected,
                on_not_detected,
            } => {
                let target = match (template, profile) {
                    (Some(name), _) => DetectionTarget::Template {
                        template: name.clone(),
                    },
                    (None, Some(name)) => DetectionTarget::Color {
                        profile: name.clone(),
                    },
                    (None, None) => DetectionTarget::Template {
                        template: "missing.png".into(),
                    },
                };
                let (detected_target, skip_on_detected) =
                    arm_branch(*on_detected, &terminals[i], &mut terminal_cursor);
                let (not_detected_target, skip_on_not_detected) =
                    arm_branch(*on_not_detected, &terminals[i], &mut terminal_cursor);
                Op::CheckDetection {
                    target,
                    min_confidence: *min_confidence,
                    detected_target,
                    not_detected_target,
                    skip_on_detected,
                    skip_on_not_detected,
                }
            }
            Action::Repeat { .. } => unreachable!("handled above"),
        };
        debug_assert_eq!(instructions.len(), starts[i]);
        instructions.push(Instruction {
            source: Some(source),
            op,
            next: fallthrough,
        });
    }
    debug_assert_eq!(instructions.len(), real_end);
    for (_, reason) in synthetic {
        instructions.push(Instruction {
            source: None,
            op: Op::Stop {
                status: TerminalStatus::Cancelled,
                category: Some("detection_condition_not_met".into()),
                reason,
            },
            next: cycle_end,
        });
    }
    let plan = CompiledPlan {
        schema: PLAN_SCHEMA.to_string(),
        macro_id: model.id.clone(),
        macro_name: model.name.clone(),
        repeat_count: model.repeat_count,
        entry: starts.first().copied().unwrap_or(0),
        repeat_slots: slot_count,
        instructions,
    };
    plan.validate()?;
    Ok(plan)
}

/// Synthetic terminal reasons for stop branches, in the order pass B consumes
/// them.
fn terminal_reasons(action: &Action) -> Vec<String> {
    match action {
        Action::ImageCondition {
            template,
            timeout_seconds,
            on_not_found: OnNotFound::Stop,
            ..
        } => vec![format!(
            "Image condition '{template}' not found within {timeout_seconds} s"
        )],
        Action::WaitColorAppears {
            profile,
            timeout_seconds,
            on_timeout: OnTimeout::Stop,
        } => vec![format!(
            "Color profile '{profile}' did not appear within {timeout_seconds} s"
        )],
        Action::WaitColorDisappears {
            profile,
            timeout_seconds,
            on_timeout: OnTimeout::Stop,
        } => vec![format!(
            "Color profile '{profile}' did not disappear within {timeout_seconds} s"
        )],
        Action::WaitTrackingId {
            profile,
            tracking_id,
            timeout_seconds,
            on_timeout: OnTimeout::Stop,
        } => vec![format!(
            "Tracking id {tracking_id} on '{profile}' was not visible within {timeout_seconds} s"
        )],
        Action::CheckDetectionStatus {
            template,
            profile,
            on_detected,
            on_not_detected,
            ..
        } => {
            let target = template
                .clone()
                .or_else(|| profile.clone())
                .unwrap_or_else(|| "target".into());
            let mut reasons = Vec::new();
            if *on_detected == Branch::Stop {
                reasons.push(format!(
                    "Detection check for '{target}' detected and requested stop"
                ));
            }
            if *on_not_detected == Branch::Stop {
                reasons.push(format!(
                    "Detection check for '{target}' was not detected and requested stop"
                ));
            }
            reasons
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Macro;

    fn base_macro(actions: Vec<Action>) -> Macro {
        Macro::create("Plan test", "", 1, actions).unwrap()
    }

    #[test]
    fn legacy_macro_compiles_to_valid_plan() {
        let model = base_macro(vec![
            Action::Key {
                key: "1".into(),
                mode: KeyMode::Tap,
                duration_min: 0.0,
                duration_max: 0.0,
            },
            Action::Wait {
                min_seconds: 0.01,
                max_seconds: 0.01,
            },
            Action::Stop,
        ]);
        let plan = compile_macro(&model).unwrap();
        assert_eq!(plan.instructions.len(), 3);
        assert_eq!(plan.entry, 0);
        assert!(plan.instructions.iter().all(|i| i.is_action()));
        plan.validate().unwrap();
    }

    #[test]
    fn repeat_compiles_to_loop_with_back_edge() {
        let model = base_macro(vec![
            Action::Repeat { count: 3 },
            Action::Wait {
                min_seconds: 0.01,
                max_seconds: 0.01,
            },
            Action::Stop,
        ]);
        let plan = compile_macro(&model).unwrap();
        // loop instruction + repeated wait + stop
        assert_eq!(plan.instructions.len(), 3);
        assert_eq!(plan.repeat_slots, 1);
        match &plan.instructions[0].op {
            Op::Repeat {
                count,
                slot,
                body_target,
                done_target,
            } => {
                assert_eq!(*count, 3);
                assert_eq!(*slot, 0);
                assert_eq!(*body_target, 1);
                assert_eq!(*done_target, 2);
            }
            other => panic!("unexpected op: {other:?}"),
        }
        // The repeated action loops back to the Repeat instruction.
        assert_eq!(plan.instructions[1].next, 0);
    }

    #[test]
    fn timeout_stop_compiles_to_cancelled_terminal() {
        let model = base_macro(vec![Action::WaitColorAppears {
            profile: "Red".into(),
            timeout_seconds: 0.05,
            on_timeout: OnTimeout::Stop,
        }]);
        let plan = compile_macro(&model).unwrap();
        assert_eq!(plan.instructions.len(), 2);
        match &plan.instructions[0].op {
            Op::WaitColorAppears {
                timeout_target,
                skip_on_timeout,
                ..
            } => {
                assert_eq!(*timeout_target, 1);
                assert!(!skip_on_timeout);
            }
            other => panic!("unexpected op: {other:?}"),
        }
        match &plan.instructions[1].op {
            Op::Stop {
                status,
                category,
                reason,
            } => {
                assert_eq!(*status, TerminalStatus::Cancelled);
                assert_eq!(category.as_deref(), Some("detection_condition_not_met"));
                assert!(reason.contains("did not appear"));
            }
            other => panic!("unexpected op: {other:?}"),
        }
        assert!(plan.instructions[1].source.is_none());
    }

    #[test]
    fn skip_next_targets_statement_after_next_action() {
        let model = base_macro(vec![
            Action::ImageCondition {
                template: "bite.png".into(),
                threshold: 0.8,
                timeout_seconds: 0.05,
                on_found: OnFound::Continue,
                on_not_found: OnNotFound::SkipNext,
            },
            Action::Wait {
                min_seconds: 1.0,
                max_seconds: 1.0,
            },
            Action::Stop,
        ]);
        let plan = compile_macro(&model).unwrap();
        match &plan.instructions[0].op {
            Op::ImageCondition {
                not_found_target,
                skip_on_not_found,
                ..
            } => {
                assert_eq!(*not_found_target, 2);
                assert!(*skip_on_not_found);
            }
            other => panic!("unexpected op: {other:?}"),
        }
    }

    #[test]
    fn invalid_plan_is_rejected() {
        let model = base_macro(vec![Action::Stop]);
        let mut plan = compile_macro(&model).unwrap();
        plan.entry = 99;
        assert!(plan.validate().is_err());
        let mut plan = compile_macro(&model).unwrap();
        plan.instructions[0].next = 99;
        assert!(plan.validate().is_err());
        let mut plan = compile_macro(&model).unwrap();
        plan.schema = "wrong".into();
        assert!(plan.validate().is_err());
    }

    #[test]
    fn unsupported_op_plan_is_allowed_but_explicit() {
        let plan = CompiledPlan {
            schema: PLAN_SCHEMA.into(),
            macro_id: "x".into(),
            macro_name: "Unsupported".into(),
            repeat_count: 1,
            entry: 0,
            repeat_slots: 0,
            instructions: vec![Instruction {
                source: Some(SourceRef {
                    node_id: None,
                    action_index: Some(0),
                    label: "Legacy action".into(),
                }),
                op: Op::Unsupported {
                    kind: "legacy_unknown".into(),
                    reason: "no native implementation".into(),
                },
                next: 1,
            }],
        };
        plan.validate().unwrap();
    }
}
