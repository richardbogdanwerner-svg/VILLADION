# Macro library

The VILLADION macro library contains macros and rod profiles for the Fisch rod set.

## Macro schema

Working macros use the `villadion-macro/v1` schema. This is the same schema used by the app's macro engine and the example macros in the repository.

## Rod profiles

Rod profiles describe each Fisch rod. They are stored in `macros/fisch-rod-profiles/` and are paired with a working macro file for that rod.

## Working macros

Each rod has a complete working macro file in `macros/working/`. To use a rod in VILLADION, upload the working macro file for that rod.

## Files

macros/fisch-rod-profiles/rod-index.json
macros/macro-section-manifest.json
macros/working/rod-carbon_macro.json
...

## Conventions

- Rod profile file: `rod-<id>.json`
- Paired working macro file: `rod-<id>_macro.json`
- Each macro file is a full `villadion-macro/v1` document, not just a rod description

