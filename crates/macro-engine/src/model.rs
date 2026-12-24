//! Macro and action models with validation and JSON conversion.
//!
//! The JSON schema `villadion-macro/v1` is compatible with the VILLADION
//! example files and the legacy Python macros. New color tracking actions use
//! the same `{type, params}` shape.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use villadion_core::utc_now_iso;

use crate::errors::{invalid, MacroError, MacroResult};

pub const SCHEMA: &str = "villadion-macro/v1";
pub const ACTION_TYPES: [&str; 11] = [
    "key",
    "mouse_click",
    "wait",
    "repeat",
    "image_condition",
    "stop",
    "detect_color",
    "wait_color_appears",
    "wait_color_disappears",
    "check_detection_status",
    "wait_tracking_id",
];
pub const MOUSE_BUTTONS: [&str; 3] = ["left", "right", "middle"];
pub const MAX_ACTIONS: usize = 200;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnFound {
    Continue,
    Click,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnNotFound {
    SkipNext,
    Stop,
}

/// What to do when a condition times out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnTimeout {
    Continue,
    SkipNext,
    Stop,
}

/// Branch target of a detection check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Branch {
    Continue,
    SkipNext,
    Stop,
}

impl Branch {
    fn parse(value: &str, field: &str, prefix: &str) -> MacroResult<Self> {
        match value {
            "continue" => Ok(Branch::Continue),
            "skip_next" => Ok(Branch::SkipNext),
            "stop" => Ok(Branch::Stop),
            other => Err(invalid(format!(
                "{prefix}'{field}' must be 'continue', 'skip_next' or 'stop', not '{other}'"
            ))),
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            Branch::Continue => "continue",
            Branch::SkipNext => "skip_next",
            Branch::Stop => "stop",
        }
    }
}

impl OnTimeout {
    pub fn as_str(&self) -> &'static str {
        match self {
            OnTimeout::Continue => "continue",
            OnTimeout::SkipNext => "skip_next",
            OnTimeout::Stop => "stop",
        }
    }
}

/// One validated macro action.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Key {
        key: String,
        mode: KeyMode,
        duration_min: f64,
        duration_max: f64,
    },
    Wait {
        min_seconds: f64,
        max_seconds: f64,
    },
    MouseClick {
        button: String,
        clicks: u32,
    },
    Repeat {
        count: u32,
    },
    ImageCondition {
        template: String,
        threshold: f64,
        timeout_seconds: f64,
        on_found: OnFound,
        on_not_found: OnNotFound,
    },
    Stop,
    /// Run color tracking once and record the result. Does not stop the macro.
    DetectColor {
        profile: String,
    },
    /// Wait until the profile is detected, or handle the timeout.
    WaitColorAppears {
        profile: String,
        timeout_seconds: f64,
        on_timeout: OnTimeout,
    },
    /// Wait until the profile is no longer detected, or handle the timeout.
    WaitColorDisappears {
        profile: String,
        timeout_seconds: f64,
        on_timeout: OnTimeout,
    },
    /// Check template or color detection and branch on the result.
    CheckDetectionStatus {
        template: Option<String>,
        profile: Option<String>,
        min_confidence: f64,
        on_detected: Branch,
        on_not_detected: Branch,
    },
    /// Wait until a specific tracked object id becomes visible again.
    WaitTrackingId {
        profile: String,
        tracking_id: u64,
        timeout_seconds: f64,
        on_timeout: OnTimeout,
    },
}

impl Action {
    pub fn type_name(&self) -> &'static str {
        match self {
            Action::Key { .. } => "key",
            Action::Wait { .. } => "wait",
            Action::MouseClick { .. } => "mouse_click",
            Action::Repeat { .. } => "repeat",
            Action::ImageCondition { .. } => "image_condition",
            Action::Stop => "stop",
            Action::DetectColor { .. } => "detect_color",
            Action::WaitColorAppears { .. } => "wait_color_appears",
            Action::WaitColorDisappears { .. } => "wait_color_disappears",
            Action::CheckDetectionStatus { .. } => "check_detection_status",
            Action::WaitTrackingId { .. } => "wait_tracking_id",
        }
    }

    /// True when `repeat` is allowed in front of this action.
    pub fn repeatable(&self) -> bool {
        matches!(
            self,
            Action::Key { .. }
                | Action::MouseClick { .. }
                | Action::Wait { .. }
                | Action::Stop
                | Action::DetectColor { .. }
        )
    }

    /// A `skip_next` branch needs an action below it.
    pub fn needs_next_for_skip(&self) -> bool {
        match self {
            Action::ImageCondition { on_not_found, .. } => *on_not_found == OnNotFound::SkipNext,
            Action::WaitColorAppears { on_timeout, .. }
            | Action::WaitColorDisappears { on_timeout, .. }
            | Action::WaitTrackingId { on_timeout, .. } => *on_timeout == OnTimeout::SkipNext,
            Action::CheckDetectionStatus {
                on_detected,
                on_not_detected,
                ..
            } => *on_detected == Branch::SkipNext || *on_not_detected == Branch::SkipNext,
            _ => false,
        }
    }

    pub fn to_value(&self) -> Value {
        match self {
            Action::Key {
                key,
                mode,
                duration_min,
                duration_max,
            } => {
                let mut params = Map::new();
                params.insert("key".into(), json!(key));
                params.insert("mode".into(), json!(mode.as_str()));
                if *mode == KeyMode::Hold {
                    params.insert("duration_min".into(), json!(duration_min));
                    params.insert("duration_max".into(), json!(duration_max));
                }
                json!({"type": "key", "params": params})
            }
            Action::Wait {
                min_seconds,
                max_seconds,
            } => json!({
                "type": "wait",
                "params": {"min_seconds": min_seconds, "max_seconds": max_seconds}
            }),
            Action::MouseClick { button, clicks } => json!({
                "type": "mouse_click",
                "params": {"button": button, "clicks": clicks}
            }),
            Action::Repeat { count } => json!({"type": "repeat", "params": {"count": count}}),
            Action::ImageCondition {
                template,
                threshold,
                timeout_seconds,
                on_found,
                on_not_found,
            } => json!({
                "type": "image_condition",
                "params": {
                    "template": template,
                    "threshold": threshold,
                    "timeout_seconds": timeout_seconds,
                    "on_found": if *on_found == OnFound::Click { "click" } else { "continue" },
                    "on_not_found": if *on_not_found == OnNotFound::SkipNext { "skip_next" } else { "stop" },
                }
            }),
            Action::Stop => json!({"type": "stop", "params": {}}),
            Action::DetectColor { profile } => json!({
                "type": "detect_color",
                "params": {"profile": profile}
            }),
            Action::WaitColorAppears {
                profile,
                timeout_seconds,
                on_timeout,
            } => json!({
                "type": "wait_color_appears",
                "params": {"profile": profile, "timeout_seconds": timeout_seconds, "on_timeout": on_timeout.as_str()}
            }),
            Action::WaitColorDisappears {
                profile,
                timeout_seconds,
                on_timeout,
            } => json!({
                "type": "wait_color_disappears",
                "params": {"profile": profile, "timeout_seconds": timeout_seconds, "on_timeout": on_timeout.as_str()}
            }),
            Action::CheckDetectionStatus {
                template,
                profile,
                min_confidence,
                on_detected,
                on_not_detected,
            } => json!({
                "type": "check_detection_status",
                "params": {
                    "template": template,
                    "profile": profile,
                    "min_confidence": min_confidence,
                    "on_detected": on_detected.as_str(),
                    "on_not_detected": on_not_detected.as_str(),
                }
            }),
            Action::WaitTrackingId {
                profile,
                tracking_id,
                timeout_seconds,
                on_timeout,
            } => json!({
                "type": "wait_tracking_id",
                "params": {
                    "profile": profile,
                    "tracking_id": tracking_id,
                    "timeout_seconds": timeout_seconds,
                    "on_timeout": on_timeout.as_str(),
                }
            }),
        }
    }

    pub fn from_value(data: &Value, is_last: bool, index: Option<usize>) -> MacroResult<Self> {
        let prefix = match index {
            Some(i) => format!("Action {}: ", i + 1),
            None => "Action: ".to_string(),
        };
        let Some(obj) = data.as_object() else {
            return Err(invalid(format!("{prefix}must be a JSON object")));
        };
        let action_type = obj
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let empty = Map::new();
        let raw_params = match obj.get("params") {
            None | Some(Value::Null) => &empty,
            Some(Value::Object(map)) => map,
            Some(_) => return Err(invalid(format!("{prefix}'params' must be an object"))),
        };
        let action = match action_type.as_str() {
            "key" => {
                let key = raw_params
                    .get("key")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if !valid_key_name(&key) {
                    return Err(invalid(format!(
                        "{prefix}key name is missing or invalid. Use a key name such as 1, e, space or enter"
                    )));
                }
                let mode = raw_params
                    .get("mode")
                    .and_then(Value::as_str)
                    .unwrap_or("tap")
                    .trim()
                    .to_ascii_lowercase();
                match mode.as_str() {
                    "tap" => Action::Key {
                        key,
                        mode: KeyMode::Tap,
                        duration_min: 0.0,
                        duration_max: 0.0,
                    },
                    "hold" => {
                        let low = number(raw_params, "duration_min", 0.5, 0.01, 600.0, &prefix)?;
                        let high = number(raw_params, "duration_max", low, 0.01, 600.0, &prefix)?;
                        if low > high {
                            return Err(invalid(format!(
                                "{prefix}hold minimum must not be greater than the maximum"
                            )));
                        }
                        Action::Key {
                            key,
                            mode: KeyMode::Hold,
                            duration_min: low,
                            duration_max: high,
                        }
                    }
                    _ => return Err(invalid(format!("{prefix}key mode must be 'tap' or 'hold'"))),
                }
            }
            "wait" => {
                let low = number(raw_params, "min_seconds", 1.0, 0.0, 3600.0, &prefix)?;
                let high = number(raw_params, "max_seconds", low, 0.0, 3600.0, &prefix)?;
                if low > high {
                    return Err(invalid(format!(
                        "{prefix}wait minimum must not be greater than the maximum"
                    )));
                }
                Action::Wait {
                    min_seconds: low,
                    max_seconds: high,
                }
            }
            "mouse_click" => {
                let button = raw_params
                    .get("button")
                    .and_then(Value::as_str)
                    .unwrap_or("left")
                    .trim()
                    .to_ascii_lowercase();
                if !MOUSE_BUTTONS.contains(&button.as_str()) {
                    return Err(invalid(format!(
                        "{prefix}mouse button must be left, right or middle"
                    )));
                }
                let clicks = integer(raw_params, "clicks", 1, 1, 5, &prefix)? as u32;
                Action::MouseClick { button, clicks }
            }
            "repeat" => {
                if is_last {
                    return Err(invalid(format!(
                        "{prefix}Repeat needs an action below it to repeat"
                    )));
                }
                Action::Repeat {
                    count: integer(raw_params, "count", 2, 1, 10_000, &prefix)? as u32,
                }
            }
            "image_condition" => {
                let template = template_name(raw_params.get("template"), &prefix)?;
                let threshold = number(raw_params, "threshold", 0.82, 0.30, 0.99, &prefix)?;
                let timeout_seconds =
                    number(raw_params, "timeout_seconds", 5.0, 0.0, 600.0, &prefix)?;
                let on_found = match raw_params
                    .get("on_found")
                    .and_then(Value::as_str)
                    .unwrap_or("continue")
                    .trim()
                    .to_ascii_lowercase()
                    .as_str()
                {
                    "continue" => OnFound::Continue,
                    "click" => OnFound::Click,
                    _ => {
                        return Err(invalid(format!(
                            "{prefix}'on_found' must be 'continue' or 'click'"
                        )))
                    }
                };
                let on_not_found = match raw_params
                    .get("on_not_found")
                    .and_then(Value::as_str)
                    .unwrap_or("stop")
                    .trim()
                    .to_ascii_lowercase()
                    .as_str()
                {
                    "skip_next" => {
                        if is_last {
                            return Err(invalid(format!(
                                "{prefix}'skip_next' needs an action below this condition"
                            )));
                        }
                        OnNotFound::SkipNext
                    }
                    "stop" => OnNotFound::Stop,
                    _ => {
                        return Err(invalid(format!(
                            "{prefix}'on_not_found' must be 'skip_next' or 'stop'"
                        )))
                    }
                };
                Action::ImageCondition {
                    template,
                    threshold,
                    timeout_seconds,
                    on_found,
                    on_not_found,
                }
            }
            "stop" => Action::Stop,
            "detect_color" => {
                let profile = profile_name(raw_params.get("profile"), &prefix)?;
                Action::DetectColor { profile }
            }
            "wait_color_appears" | "wait_color_disappears" | "wait_tracking_id" => {
                let profile = profile_name(raw_params.get("profile"), &prefix)?;
                let timeout_seconds =
                    number(raw_params, "timeout_seconds", 5.0, 0.0, 600.0, &prefix)?;
                let on_timeout = timeout_branch(raw_params, is_last, &prefix)?;
                match action_type.as_str() {
                    "wait_color_appears" => Action::WaitColorAppears {
                        profile,
                        timeout_seconds,
                        on_timeout,
                    },
                    "wait_color_disappears" => Action::WaitColorDisappears {
                        profile,
                        timeout_seconds,
                        on_timeout,
                    },
                    _ => {
                        let tracking_id =
                            integer(raw_params, "tracking_id", 1, 1, 1_000_000_000, &prefix)?
                                as u64;
                        Action::WaitTrackingId {
                            profile,
                            tracking_id,
                            timeout_seconds,
                            on_timeout,
                        }
                    }
                }
            }
            "check_detection_status" => {
                let template = match raw_params.get("template") {
                    None | Some(Value::Null) => None,
                    Some(Value::String(s)) if s.trim().is_empty() => None,
                    Some(value) => Some(template_name(Some(value), &prefix)?),
                };
                let profile = match raw_params.get("profile") {
                    None | Some(Value::Null) => None,
                    Some(Value::String(s)) if s.trim().is_empty() => None,
                    Some(value) => Some(profile_name(Some(value), &prefix)?),
                };
                if template.is_none() && profile.is_none() {
                    return Err(invalid(format!(
                        "{prefix}check_detection_status needs a template or a color profile"
                    )));
                }
                let min_confidence = number(raw_params, "min_confidence", 0.0, 0.0, 1.0, &prefix)?;
                let branch = |field: &str, default: &str| -> MacroResult<Branch> {
                    let raw = raw_params
                        .get(field)
                        .and_then(Value::as_str)
                        .unwrap_or(default)
                        .trim()
                        .to_ascii_lowercase();
                    let parsed = Branch::parse(&raw, field, &prefix)?;
                    if parsed == Branch::SkipNext && is_last {
                        return Err(invalid(format!(
                            "{prefix}'skip_next' needs an action below this condition"
                        )));
                    }
                    Ok(parsed)
                };
                let on_detected = branch("on_detected", "continue")?;
                let on_not_detected = branch("on_not_detected", "continue")?;
                Action::CheckDetectionStatus {
                    template,
                    profile,
                    min_confidence,
                    on_detected,
                    on_not_detected,
                }
            }
            other => {
                return Err(invalid(format!(
                    "{prefix}unknown action type '{other}'. Allowed: {}",
                    ACTION_TYPES.join(", ")
                )))
            }
        };
        Ok(action)
    }
}

fn valid_key_name(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 24
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-'))
}

fn template_name(value: Option<&Value>, prefix: &str) -> MacroResult<String> {
    let Some(text) = value.and_then(Value::as_str).map(str::trim) else {
        return Err(invalid(format!("{prefix}choose a template image")));
    };
    if text.is_empty()
        || text.len() > 120
        || text.contains('/')
        || text.contains('\\')
        || text.contains("..")
        || text.contains(':')
    {
        return Err(invalid(format!(
            "{prefix}template must be a file name from the template library, not a path"
        )));
    }
    Ok(text.to_string())
}

fn profile_name(value: Option<&Value>, prefix: &str) -> MacroResult<String> {
    let Some(text) = value.and_then(Value::as_str).map(str::trim) else {
        return Err(invalid(format!("{prefix}choose a color profile")));
    };
    if text.is_empty() || text.len() > 64 {
        return Err(invalid(format!(
            "{prefix}color profile name is missing or too long"
        )));
    }
    Ok(text.to_string())
}

fn timeout_branch(
    params: &Map<String, Value>,
    is_last: bool,
    prefix: &str,
) -> MacroResult<OnTimeout> {
    let raw = params
        .get("on_timeout")
        .and_then(Value::as_str)
        .unwrap_or("continue")
        .trim()
        .to_ascii_lowercase();
    match raw.as_str() {
        "continue" => Ok(OnTimeout::Continue),
        "skip_next" => {
            if is_last {
                return Err(invalid(format!(
                    "{prefix}'skip_next' needs an action below this condition"
                )));
            }
            Ok(OnTimeout::SkipNext)
        }
        "stop" => Ok(OnTimeout::Stop),
        _ => Err(invalid(format!(
            "{prefix}'on_timeout' must be 'continue', 'skip_next' or 'stop'"
        ))),
    }
}

fn number(
    params: &Map<String, Value>,
    key: &str,
    default: f64,
    low: f64,
    high: f64,
    prefix: &str,
) -> MacroResult<f64> {
    let value = match params.get(key) {
        None => default,
        Some(Value::Bool(_)) => return Err(invalid(format!("{prefix}'{key}' must be a number"))),
        Some(Value::Number(n)) => n
            .as_f64()
            .ok_or_else(|| invalid(format!("{prefix}'{key}' must be a number")))?,
        Some(Value::String(s)) => s
            .trim()
            .parse::<f64>()
            .map_err(|_| invalid(format!("{prefix}'{key}' must be a number")))?,
        Some(_) => return Err(invalid(format!("{prefix}'{key}' must be a number"))),
    };
    if !value.is_finite() {
        return Err(invalid(format!("{prefix}'{key}' must be a number")));
    }
    if value < low || value > high {
        return Err(invalid(format!(
            "{prefix}'{key}' must be between {low} and {high}"
        )));
    }
    Ok((value * 1000.0).round() / 1000.0)
}

fn integer(
    params: &Map<String, Value>,
    key: &str,
    default: i64,
    low: i64,
    high: i64,
    prefix: &str,
) -> MacroResult<i64> {
    let value = match params.get(key) {
        None => default,
        Some(Value::Bool(_)) => {
            return Err(invalid(format!("{prefix}'{key}' must be a whole number")))
        }
        Some(Value::Number(n)) => {
            if let Some(i) = n.as_i64() {
                i
            } else if let Some(f) = n.as_f64() {
                if f.is_finite() && f.fract() == 0.0 && f >= i64::MIN as f64 && f <= i64::MAX as f64
                {
                    f as i64
                } else {
                    return Err(invalid(format!("{prefix}'{key}' must be a whole number")));
                }
            } else {
                return Err(invalid(format!("{prefix}'{key}' must be a whole number")));
            }
        }
        Some(Value::String(s)) => s
            .trim()
            .parse::<i64>()
            .map_err(|_| invalid(format!("{prefix}'{key}' must be a whole number")))?,
        Some(_) => return Err(invalid(format!("{prefix}'{key}' must be a whole number"))),
    };
    if value < low || value > high {
        return Err(invalid(format!(
            "{prefix}'{key}' must be between {low} and {high}"
        )));
    }
    Ok(value)
}

/// A named list of validated actions.
#[derive(Debug, Clone, PartialEq)]
pub struct Macro {
    pub id: String,
    pub name: String,
    pub description: String,
    pub repeat_count: u32,
    pub actions: Vec<Action>,
    pub created_at: String,
    pub updated_at: String,
}

impl Macro {
    pub fn create(
        name: &str,
        description: &str,
        repeat_count: u32,
        actions: Vec<Action>,
    ) -> MacroResult<Self> {
        let now = utc_now_iso();
        let macro_model = Self {
            id: new_macro_id(),
            name: name.to_string(),
            description: description.to_string(),
            repeat_count,
            actions,
            created_at: now.clone(),
            updated_at: now,
        };
        macro_model.validate()?;
        Ok(macro_model)
    }

    pub fn is_unlimited(&self) -> bool {
        self.repeat_count == 0
    }

    /// Validate all invariants. Called on create, import and save.
    pub fn validate(&self) -> MacroResult<()> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(invalid("Macro name is required"));
        }
        if name.chars().count() > 80 {
            return Err(invalid("Macro name must be 80 characters or fewer"));
        }
        if self.description.chars().count() > 400 {
            return Err(invalid("Macro description must be 400 characters or fewer"));
        }
        if self.repeat_count > 100_000 {
            return Err(invalid(
                "Repeat count must be between 0 and 100000. Use 0 for unlimited",
            ));
        }
        if self.actions.is_empty() {
            return Err(invalid("A macro needs at least one action"));
        }
        if self.actions.len() > MAX_ACTIONS {
            return Err(invalid(format!(
                "A macro can have at most {MAX_ACTIONS} actions"
            )));
        }
        let last_index = self.actions.len() - 1;
        for (index, action) in self.actions.iter().enumerate() {
            // Re-check every action through the same rules as JSON import so a
            // macro built in code cannot hold an out-of-range parameter.
            Action::from_value(&action.to_value(), index == last_index, Some(index))?;
            if matches!(action, Action::Repeat { .. }) && index == last_index {
                return Err(invalid(format!(
                    "Action {}: Repeat needs an action below it to repeat",
                    index + 1
                )));
            }
            if let Action::Repeat { .. } = action {
                let next = &self.actions[index + 1];
                if !next.repeatable() {
                    return Err(invalid(format!(
                        "Action {}: Repeat must be followed by a keyboard input, mouse click, wait, stop or detect_color action",
                        index + 1
                    )));
                }
            }
            if action.needs_next_for_skip() && index == last_index {
                return Err(invalid(format!(
                    "Action {}: 'skip_next' needs an action below this condition",
                    index + 1
                )));
            }
        }
        Ok(())
    }

    pub fn to_value(&self) -> Value {
        json!({
            "schema": SCHEMA,
            "id": self.id,
            "name": self.name,
            "description": self.description,
            "repeat_count": self.repeat_count,
            "actions": self.actions.iter().map(Action::to_value).collect::<Vec<_>>(),
            "created_at": self.created_at,
            "updated_at": self.updated_at,
        })
    }

    /// Validate a raw JSON value and return a clean macro.
    pub fn from_value(data: Value) -> MacroResult<Self> {
        let Some(obj) = data.as_object() else {
            return Err(invalid("Macro must be a JSON object"));
        };
        if let Some(schema) = obj.get("schema").and_then(Value::as_str) {
            if !schema.trim().is_empty() && schema != SCHEMA {
                return Err(invalid(format!(
                    "unsupported macro schema '{schema}'; expected {SCHEMA}"
                )));
            }
        }
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if name.is_empty() {
            return Err(invalid("Macro name is required"));
        }
        if name.chars().count() > 80 {
            return Err(invalid("Macro name must be 80 characters or fewer"));
        }
        let description = match obj.get("description") {
            None | Some(Value::Null) => "",
            Some(Value::String(s)) => s.trim(),
            Some(_) => return Err(invalid("Macro description must be text")),
        };
        if description.chars().count() > 400 {
            return Err(invalid("Macro description must be 400 characters or fewer"));
        }
        let repeat_count = match obj.get("repeat_count") {
            None => 1u32,
            Some(Value::Bool(_)) => {
                return Err(invalid(
                    "Repeat count must be a whole number (0 = unlimited)",
                ))
            }
            Some(Value::Number(n)) => {
                let value = match n.as_i64() {
                    Some(i) => i,
                    None => match n.as_f64() {
                        Some(f) if f.is_finite() && f.fract() == 0.0 => f as i64,
                        _ => {
                            return Err(invalid(
                                "Repeat count must be a whole number (0 = unlimited)",
                            ))
                        }
                    },
                };
                if !(0..=100_000).contains(&value) {
                    return Err(invalid(
                        "Repeat count must be between 0 and 100000. Use 0 for unlimited",
                    ));
                }
                value as u32
            }
            Some(_) => {
                return Err(invalid(
                    "Repeat count must be a whole number (0 = unlimited)",
                ))
            }
        };
        let Some(raw_actions) = obj.get("actions").and_then(Value::as_array) else {
            return Err(invalid("A macro needs at least one action"));
        };
        if raw_actions.is_empty() {
            return Err(invalid("A macro needs at least one action"));
        }
        if raw_actions.len() > MAX_ACTIONS {
            return Err(invalid(format!(
                "A macro can have at most {MAX_ACTIONS} actions"
            )));
        }
        let mut actions = Vec::with_capacity(raw_actions.len());
        for (index, raw) in raw_actions.iter().enumerate() {
            actions.push(Action::from_value(
                raw,
                index + 1 == raw_actions.len(),
                Some(index),
            )?);
        }
        let now = utc_now_iso();
        let id = match obj.get("id").and_then(Value::as_str).map(str::trim) {
            Some(value) if valid_macro_id(value) => value.to_string(),
            _ => new_macro_id(),
        };
        let created_at = obj
            .get("created_at")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| now.clone());
        let updated_at = obj
            .get("updated_at")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| now.clone());
        let macro_model = Self {
            id,
            name: name.to_string(),
            description: description.to_string(),
            repeat_count,
            actions,
            created_at,
            updated_at,
        };
        macro_model.validate()?;
        Ok(macro_model)
    }

    pub fn from_json(text: &str) -> MacroResult<Self> {
        let value: Value =
            serde_json::from_str(text).map_err(|err| MacroError::Json(err.to_string()))?;
        Self::from_value(value)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&self.to_value()).unwrap_or_default()
    }

    /// Deep copy with a new id and fresh timestamps.
    pub fn copy_with_new_id(&self) -> Self {
        let now = utc_now_iso();
        Self {
            id: new_macro_id(),
            name: self.name.clone(),
            description: self.description.clone(),
            repeat_count: self.repeat_count,
            actions: self.actions.clone(),
            created_at: now.clone(),
            updated_at: now,
        }
    }

    /// Timestamp an edit.
    pub fn touch(&mut self) {
        self.updated_at = utc_now_iso();
    }
}

fn valid_macro_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

pub fn new_macro_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    // 32 hex characters: time bits mixed with a counter, shaped like a UUID.
    let a = nanos ^ (seq << 17);
    let b = nanos.rotate_left(23).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ seq;
    format!("{a:016x}{b:016x}")
}

fn seconds_text(low: f64, high: f64) -> String {
    if (high - low).abs() < 0.0005 {
        format!("{low:.2} s")
    } else {
        format!("{low:.2}-{high:.2} s")
    }
}

/// Return a (title, detail) pair for lists, logs and summaries.
pub fn action_label(action: &Action) -> (String, String) {
    match action {
        Action::Key {
            key,
            mode,
            duration_min,
            duration_max,
        } => match mode {
            KeyMode::Tap => ("Tap key".into(), format!("[{key}]")),
            KeyMode::Hold => (
                "Hold key".into(),
                format!("[{key}] for {}", seconds_text(*duration_min, *duration_max)),
            ),
        },
        Action::Wait {
            min_seconds,
            max_seconds,
        } => ("Wait".into(), seconds_text(*min_seconds, *max_seconds)),
        Action::MouseClick { button, clicks } => (
            "Mouse click".into(),
            format!("{button} button x{clicks} at cursor"),
        ),
        Action::Repeat { count } => ("Repeat next action".into(), format!("x{count}")),
        Action::ImageCondition {
            template,
            threshold,
            timeout_seconds,
            on_found,
            on_not_found,
        } => (
            format!("Image condition - {template}"),
            format!(
                ">= {:.0}% within {timeout_seconds} s -> {}; if missing -> {}",
                threshold * 100.0,
                if *on_found == OnFound::Click {
                    "click match"
                } else {
                    "continue"
                },
                if *on_not_found == OnNotFound::SkipNext {
                    "skip next action"
                } else {
                    "stop macro"
                }
            ),
        ),
        Action::Stop => ("Stop macro".into(), "Ends the run cleanly".into()),
        Action::DetectColor { profile } => ("Detect color".into(), format!("profile {profile}")),
        Action::WaitColorAppears {
            profile,
            timeout_seconds,
            on_timeout,
        } => (
            format!("Wait for color - {profile}"),
            format!(
                "within {timeout_seconds} s -> on timeout: {}",
                on_timeout.as_str()
            ),
        ),
        Action::WaitColorDisappears {
            profile,
            timeout_seconds,
            on_timeout,
        } => (
            format!("Wait for color to disappear - {profile}"),
            format!(
                "within {timeout_seconds} s -> on timeout: {}",
                on_timeout.as_str()
            ),
        ),
        Action::CheckDetectionStatus {
            template,
            profile,
            min_confidence,
            on_detected,
            on_not_detected,
        } => {
            let target = template
                .clone()
                .or_else(|| profile.clone())
                .unwrap_or_else(|| "?".into());
            (
                format!("Check detection - {target}"),
                format!(
                    "min confidence {:.0}% -> detected: {}; not detected: {}",
                    min_confidence * 100.0,
                    on_detected.as_str(),
                    on_not_detected.as_str()
                ),
            )
        }
        Action::WaitTrackingId {
            profile,
            tracking_id,
            timeout_seconds,
            on_timeout,
        } => (
            format!("Wait for tracking id - {profile}"),
            format!(
                "id {tracking_id} within {timeout_seconds} s -> on timeout: {}",
                on_timeout.as_str()
            ),
        ),
    }
}

pub fn format_action_line(index: usize, action: &Action) -> String {
    let (title, detail) = action_label(action);
    if detail.is_empty() {
        format!("{:02}  {title}", index + 1)
    } else {
        format!("{:02}  {title}  -  {detail}", index + 1)
    }
}

/// Starter macros for a new installation.
pub fn default_macros() -> Vec<Macro> {
    let first = Macro::create(
        "VILLADION: Cast & Reel Loop",
        "Starter example. Edit the keys and delays on the Fishing Macro page or in the editor.",
        0,
        vec![
            Action::Key {
                key: "1".into(),
                mode: KeyMode::Tap,
                duration_min: 0.0,
                duration_max: 0.0,
            },
            Action::Wait {
                min_seconds: 1.5,
                max_seconds: 2.5,
            },
            Action::Key {
                key: "1".into(),
                mode: KeyMode::Hold,
                duration_min: 0.8,
                duration_max: 1.5,
            },
            Action::Wait {
                min_seconds: 0.8,
                max_seconds: 1.4,
            },
        ],
    );
    let second = Macro::create(
        "Example: Three Casts",
        "A short finite macro. Runs three cycles and stops by itself.",
        3,
        vec![
            Action::Key {
                key: "1".into(),
                mode: KeyMode::Tap,
                duration_min: 0.0,
                duration_max: 0.0,
            },
            Action::Wait {
                min_seconds: 0.8,
                max_seconds: 1.2,
            },
        ],
    );
    [first, second].into_iter().flatten().collect()
}

/// Parameters for the Fishing Macro page generator.
#[derive(Debug, Clone, PartialEq)]
pub struct FishingRecipe {
    pub cast_key: String,
    pub reel_key: String,
    pub cast_delay_min: f64,
    pub cast_delay_max: f64,
    pub reel_hold_min: f64,
    pub reel_hold_max: f64,
    pub cycle_delay_min: f64,
    pub cycle_delay_max: f64,
    pub repeat_count: u32,
    /// Optional template for the bite alert. When set, the macro waits for it.
    pub bite_template: Option<String>,
    pub bite_threshold: f64,
    pub bite_timeout_seconds: f64,
}

/// Build a fishing macro from the recipe, including the optional bite alert.
pub fn fishing_macro(recipe: &FishingRecipe) -> MacroResult<Macro> {
    let mut actions = vec![
        Action::Key {
            key: recipe.cast_key.clone(),
            mode: KeyMode::Tap,
            duration_min: 0.0,
            duration_max: 0.0,
        },
        Action::Wait {
            min_seconds: recipe.cast_delay_min,
            max_seconds: recipe.cast_delay_max,
        },
    ];
    if let Some(template) = &recipe.bite_template {
        actions.push(Action::ImageCondition {
            template: template.clone(),
            threshold: recipe.bite_threshold,
            timeout_seconds: recipe.bite_timeout_seconds,
            on_found: OnFound::Click,
            on_not_found: OnNotFound::Stop,
        });
    }
    actions.push(Action::Key {
        key: recipe.reel_key.clone(),
        mode: KeyMode::Hold,
        duration_min: recipe.reel_hold_min,
        duration_max: recipe.reel_hold_max,
    });
    actions.push(Action::Wait {
        min_seconds: recipe.cycle_delay_min,
        max_seconds: recipe.cycle_delay_max,
    });
    Macro::create(
        "Fishing Macro",
        "Generated on the Fishing Macro page.",
        recipe.repeat_count,
        actions,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_example_parses_and_round_trips() {
        let text = r#"{
            "schema": "villadion-macro/v1",
            "id": "example-cast-reel",
            "name": "Example: Cast & Reel (Unlimited)",
            "description": "Unlimited example loop.",
            "repeat_count": 0,
            "actions": [
                {"type": "key", "params": {"key": "1", "mode": "tap"}},
                {"type": "wait", "params": {"min_seconds": 1.5, "max_seconds": 2.5}},
                {"type": "key", "params": {"key": "1", "mode": "hold", "duration_min": 0.8, "duration_max": 1.5}},
                {"type": "wait", "params": {"min_seconds": 0.8, "max_seconds": 1.4}}
            ],
            "created_at": "2026-01-01T00:00:00+00:00",
            "updated_at": "2026-01-01T00:00:00+00:00"
        }"#;
        let first = Macro::from_json(text).unwrap();
        assert_eq!(first.id, "example-cast-reel");
        assert_eq!(first.repeat_count, 0);
        assert_eq!(first.actions.len(), 4);
        let second = Macro::from_value(first.to_value()).unwrap();
        assert_eq!(first, second);
        assert!(first.to_value()["actions"][2]["params"]["duration_min"].is_number());
    }

    #[test]
    fn invalid_macros_are_rejected_with_reasons() {
        let not_object = Macro::from_value(json!([1, 2])).unwrap_err();
        assert!(not_object.to_string().contains("JSON object"));

        let no_name =
            Macro::from_value(json!({"name": "  ", "actions": [{"type": "stop"}]})).unwrap_err();
        assert!(no_name.to_string().contains("name"));

        let empty_actions = Macro::from_value(json!({"name": "x", "actions": []})).unwrap_err();
        assert!(empty_actions.to_string().contains("at least one action"));

        let bad_key = Macro::from_value(
            json!({"name": "x", "actions": [{"type": "key", "params": {"key": "bad key!"}}]}),
        )
        .unwrap_err();
        assert!(bad_key.to_string().contains("key name"));

        let repeat_last = Macro::from_value(
            json!({"name": "x", "actions": [{"type": "repeat", "params": {"count": 2}}]}),
        )
        .unwrap_err();
        assert!(repeat_last.to_string().contains("below"));

        let repeat_bad_next = Macro::from_value(json!({"name": "x", "actions": [
            {"type": "repeat", "params": {"count": 2}},
            {"type": "image_condition", "params": {"template": "a.png"}}
        ]}))
        .unwrap_err();
        assert!(repeat_bad_next
            .to_string()
            .contains("Repeat must be followed"));

        let path_template = Macro::from_value(json!({"name": "x", "actions": [
            {"type": "image_condition", "params": {"template": "../secret.png"}}
        ]}))
        .unwrap_err();
        assert!(path_template.to_string().contains("template"));

        let bad_schema = Macro::from_value(
            json!({"schema": "other/v2", "name": "x", "actions": [{"type": "stop"}]}),
        )
        .unwrap_err();
        assert!(bad_schema.to_string().contains("schema"));

        let bad_repeat_count = Macro::from_value(
            json!({"name": "x", "repeat_count": 100001, "actions": [{"type": "stop"}]}),
        )
        .unwrap_err();
        assert!(bad_repeat_count.to_string().contains("Repeat count"));
    }

    #[test]
    fn color_actions_round_trip() {
        let macro_model = Macro::create(
            "Color flow",
            "tests",
            1,
            vec![
                Action::DetectColor {
                    profile: "Red bobber".into(),
                },
                Action::WaitColorAppears {
                    profile: "Red bobber".into(),
                    timeout_seconds: 5.0,
                    on_timeout: OnTimeout::Stop,
                },
                Action::WaitColorDisappears {
                    profile: "Red bobber".into(),
                    timeout_seconds: 3.0,
                    on_timeout: OnTimeout::SkipNext,
                },
                Action::CheckDetectionStatus {
                    template: None,
                    profile: Some("Red bobber".into()),
                    min_confidence: 0.5,
                    on_detected: Branch::Continue,
                    on_not_detected: Branch::Stop,
                },
                Action::WaitTrackingId {
                    profile: "Red bobber".into(),
                    tracking_id: 7,
                    timeout_seconds: 2.0,
                    on_timeout: OnTimeout::Continue,
                },
                Action::Stop,
            ],
        )
        .unwrap();
        let back = Macro::from_value(macro_model.to_value()).unwrap();
        assert_eq!(back, macro_model);
        let value = macro_model.to_value();
        assert_eq!(value["actions"][0]["type"], "detect_color");
        assert_eq!(value["actions"][3]["params"]["on_not_detected"], "stop");
    }

    #[test]
    fn labels_are_readable() {
        let (title, detail) = action_label(&Action::Wait {
            min_seconds: 1.0,
            max_seconds: 1.0,
        });
        assert_eq!(title, "Wait");
        assert_eq!(detail, "1.00 s");
        let line = format_action_line(0, &Action::Stop);
        assert!(line.starts_with("01  Stop macro"));
        let (title, detail) = action_label(&Action::Key {
            key: "e".into(),
            mode: KeyMode::Hold,
            duration_min: 0.5,
            duration_max: 1.0,
        });
        assert_eq!(title, "Hold key");
        assert!(detail.contains("[e]"));
    }

    #[test]
    fn default_macros_are_valid() {
        let macros = default_macros();
        assert_eq!(macros.len(), 2);
        for item in &macros {
            assert!(item.validate().is_ok());
        }
        let mut ids = std::collections::HashSet::new();
        for item in &macros {
            assert!(ids.insert(item.id.clone()), "macro ids must be unique");
        }
        assert_eq!(macros[1].repeat_count, 3);
    }

    #[test]
    fn fishing_macro_builder_works() {
        let recipe = FishingRecipe {
            cast_key: "1".into(),
            reel_key: "1".into(),
            cast_delay_min: 1.5,
            cast_delay_max: 2.5,
            reel_hold_min: 0.8,
            reel_hold_max: 1.5,
            cycle_delay_min: 0.8,
            cycle_delay_max: 1.4,
            repeat_count: 5,
            bite_template: Some("bite_alert.png".into()),
            bite_threshold: 0.82,
            bite_timeout_seconds: 8.0,
        };
        let model = fishing_macro(&recipe).unwrap();
        assert_eq!(model.actions.len(), 5);
        assert_eq!(model.repeat_count, 5);
        let bad = FishingRecipe {
            cast_key: "bad key".into(),
            ..recipe
        };
        assert!(fishing_macro(&bad).is_err());
    }

    #[test]
    fn copy_gets_new_id() {
        let original = default_macros().remove(0);
        let copy = original.copy_with_new_id();
        assert_ne!(copy.id, original.id);
        assert_eq!(copy.actions, original.actions);
    }
}
