# VILLADION 4.0.0 — Phase 3: Macro Studio 2.0

This document describes the Phase 3 workflow editor. All statements here
match the code and tests in this repository.

## Crates

- `villadion-macro-studio` (`crates/macro-studio`, library name `macro_studio`)
  owns the workflow graph, validation, editor state, clipboard, undo/redo,
  groups, search, viewport and the project file store. It does not depend on
  the engine or the GUI.
- `villadion-macro-compiler` (`crates/macro-compiler`, library name
  `macro_compiler`) depends on `macro-studio` and `macro-engine`. It validates
  a workflow and lowers it to a `CompiledPlan` with resolved targets.
- `villadion-desktop` uses both crates on the **Macro Studio** page. The engine
  still does not depend on the studio or compiler.

## Workflow model (`villadion-workflow/v1`)

`Workflow` stores schema, id, name, description, version, repeat count,
`nodes`, `connections`, `groups`, `created_at` and `updated_at`. Limits:
500 nodes, 1000 connections, 100 groups. Corrupt files are moved to
`*.json.corrupt` with a warning.

Node kinds and typed parameters:

| Node | Parameters | Output ports |
| --- | --- | --- |
| Start | none (one per workflow) | Next |
| Keyboard | key, mode (tap/hold), hold min/max seconds | Next |
| Mouse | button, clicks (1..=5), aim (cursor / last detection center) | Next |
| Wait | min/max seconds | Next |
| Repeat | count (1..=10000) | Body, Done |
| Condition | detection(target, min confidence) or last detection(expected) | True, False |
| Branch | 1..=32 cases (label, condition) | Case 1..N, Default |
| Image Detection | template file, threshold, timeout | Found, Not found |
| Color Detection | color profile, min confidence, timeout | Found, Not found |
| Recovery | max retries (0..=100), delay ms (0..=60000) | Next |
| Stop | reason | none |

A connection is `{ from, port, to }`. Each output port has at most one
connection. Start cannot have incoming connections. Every non-Stop node must
connect all its output ports. Reachability warnings do not block compilation.

Validation errors block compilation and are listed in the editor panel:

- schema, name, description, version, repeat count and size limits;
- duplicate node ids and invalid node parameters;
- missing/multiple Start nodes;
- invalid, duplicate or dangling connections;
- an unreachable Stop (no path from Start to a Stop node);
- unbounded cycles: any directed cycle must leave a Repeat node through its
  Body port. A cycle through Repeat's Done port is rejected.

## Compiler

`macro_compiler::compile(&Workflow) -> Result<CompiledPlan, CompileError>`:

- returns `CompileError::Validation` with error-level issues; warnings are
  ignored;
- assigns instruction indices to executable nodes in workflow order, then
  Stop nodes; Start is not an instruction;
- resolves `next`, branch targets, repeat Body/Done targets and detection
  Found/Not found targets to instruction indices;
- maps Condition/Branch targets to engine `ConditionSpec` and `BranchCase`;
- compiles Stop nodes to `Op::Stop { status: Completed, category: None, reason }`;
- assigns one `repeat_slots` counter per Repeat node;
- validates the plan through `CompiledPlan::validate()`.

Compilation never panics: a missing connection or target returns
`CompileError::Invalid`.

## Engine integration

- Instruction `source.node_id` carries the studio node id, so engine `Node`
  and `Recovery` events, timing records and `EngineSnapshot.current_node_id`
  and `failed_node_id` refer to real workflow nodes.
- `AutomationCore::start_plan` and `Execute preview` in the studio call
  `MacroEngine::start_plan` with the validated plan.
- Image detection and color detection nodes map to `Op::WaitImage` and
  `Op::WaitColor`, which poll with the existing detection pipeline (poll
  interval, timeout, branch targets).
- Mouse nodes with `LastDetectionCenter` use the center of the last detection
  and fail explicitly with `mouse_aim_missing` when no detection exists.
- A Condition node timeout is not applicable; `WaitImage`/`WaitColor` never
  report a missing detection as success: they take the Not-found branch.

## Editor state

`EditorState` (UI-independent) provides:

- add/remove/update nodes; move with one undo step per drag (`begin_drag`,
  `translate_nodes`, `end_drag`);
- connect/disconnect with port and duplicate checks;
- undo/redo snapshot stacks bounded to `MAX_UNDO` (100) entries; a new edit
  clears the redo stack;
- selection (single, toggle, select all, select by search/group);
- copy/paste with new ids and remapped internal connections; duplicate
  selected keeps the clipboard;
- groups: create from 2+ selected nodes, ungroup, rename, membership tracking,
  a node belongs to at most one group;
- search over id, name, kind title, kind name and parameter JSON (case
  insensitive);
- viewport: pan, zoom clamped to 0.25..=2.5, world/screen conversion;
- rename/description/repeat count setters;
- dirty flag and `mark_saved()`.

`WorkflowStore` stores one JSON file per workflow using
`villadion_core::io::atomic_write_json`; it supports list, save, load, delete,
export to a path and import from an external path (an existing id gets a fresh
project id on import).

## Desktop UI

`app/villadion-desktop/src/app/pages_studio.rs` replaces the old prototype
studio. It uses only the real workflow model, compiler and engine:

- **Toolbar**: project name, New, Save, Delete (with a Confirm delete
  checkbox), Undo, Redo, Validate, Compile, Run preview, Pause, Resume, Stop,
  Import path and Export path.
- **Left column**: saved projects, search field and results, node palette for
  all 11 node types, group list with Select/Ungroup and Create group.
- **Canvas**: grid, group boxes, directed connections with arrowheads, nodes
  with title/name/parameter summary and output port labels, selection outline,
  current-node highlight while running, failed-node highlight after failure,
  pending connection line, minimap with viewport rectangle, zoom/pan display.
  Interactions: click to select, Shift+click to toggle, drag selected nodes,
  drag background to pan, Ctrl+wheel to zoom, click an output port then a
  target node to connect, Delete/Backspace removes selection, Escape clears,
  Ctrl+Z/Y/C/V/D/A shortcuts.
- **Right column**: workflow description and repeat count, node inspector for
  every node type parameter, validation issues (click to select the node),
  execution panel (state, macro, current node, failed node, failure category,
  last error, attempted/completed/failed/skipped/cancelled counts, recovery
  counts, last run result).
- The app calls `refresh()` on every frame and requests repaint every 100 ms,
  so the engine state and node highlight update while a preview runs.

The old `villadion-custom-macro` crate remains in the workspace with its
honest limited runner; the desktop app no longer uses it for the studio page.

## Tests

- `crates/macro-studio`: 15 unit tests for graph editing, connection rules,
  undo/redo, bounded undo, copy/paste remapping, duplicate, groups, search,
  drag grouping into one undo step, viewport conversion, serialization
  round-trip and schema rejection, validation rules, unbounded cycle detection
  and Repeat Body cycles; store tests for save/list/load/delete, corrupt file
  quarantine and import/export.
- `crates/macro-compiler`: 7 unit tests for linear compilation, validation
  errors, Branch targets, Repeat slots, cycles through Repeat Done, detection
  nodes, and mapping to engine condition/mouse types.
- `tests/integration/studio_workflow.rs`: 10 end-to-end tests running compiled
  projects on the native engine with recording/scripted inputs: linear run
  with node events, Condition True/False routing, image detection Found branch
  moving the mouse to the detection center, Not-found branch, Repeat count,
  Recovery success, failed-node reporting for error visualization, a 300-node
  workflow validating, compiling and running, project store round-trip and
  compile, and `AutomationController::start_plan`.

## Not verified here

The VM has no display, so the new studio page was compiled and lint-clean but
not opened or visually inspected. Mouse/keyboard interactions on the canvas
and the Windows build/installer are unverified.
