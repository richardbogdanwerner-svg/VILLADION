# Legacy Python implementation (reference only)

This folder contains the original VILLADION 1.0.0 Python implementation (PySide6, PyAutoGUI, pynput, OpenCV). It is kept for reference and historical comparison only. Nothing in the Rust workspace builds, imports or runs these files.

- The Rust replacement lives in `crates/`, `app/` and `tests/` at the repository root.
- The earlier Python-only history is preserved on the `feature/villadion-macro-reliability` branch (`56372d5`).
- `config/defaults.py` and `macro_engine/models.py` were used as the source of truth for default macros and validation rules.
- `examples/` at the repository root stays where it is because the Rust regression tests read those macro JSON files.

Do not ship or run this folder as part of VILLADION REBORN.
