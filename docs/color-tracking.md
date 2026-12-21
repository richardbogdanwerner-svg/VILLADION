# Color tracking and profile guide

## What it does

Colour tracking is a recognition provider next to template matching and pixel detection. It finds objects by colour in one frame and keeps a stable tracking id for each object across frames.

The implementation is pure Rust in `crates/color-tracking` (no OpenCV library). See `docs/known-limitations.md` item 4 for why the OpenCV crate is not used.

## Pipeline

1. Convert RGB pixels to HSV (`rgb_to_hsv`). Saturation and value are compared inside the same interval, so "red" does not include near-white or near-black pixels.
2. Match against one or more `HueInterval` entries. A red interval can wrap around hue 0 (`hue_start > hue_end`); hue near 0 and near 179 then both match.
3. Limit the search to the optional ROI `[x, y, width, height]`.
4. Apply morphology when the kernel is not 0: opening removes noise, closing fills holes.
5. Find 4-connected components.
6. Filter by `min_area`, `max_area`, `min_aspect_ratio` and `max_aspect_ratio`.
7. Compute bounding box and centroid for each remaining blob.
8. Associate blobs with existing tracks by centroid distance (greedy, active tracks first). Tracks keep their id, become `Lost` when they disappear and are dropped after the reacquisition window. A lost track can take its id back when a blob reappears near its last position.

A single frame detection is a blob. A tracking id comes from the temporal tracker. The two are reported separately (`color_detect` returns the best object and its id; `tracking_id_present` checks one id).

## Profile fields

| Field | Meaning | Default |
| --- | --- | --- |
| `id` | Unique profile id (generated). | random |
| `name` | Display name, 1-64 chars: letters, digits, space, `.`, `_`, `-`. | required |
| `color_rgb` | Sample colour used to build the default intervals. | required |
| `intervals` | List of HSV intervals: `hue_start`, `hue_end`, `s_min`, `s_max`, `v_min`, `v_max`. Hue is 0-179 (OpenCV scale). S and V are 0-255. | derived from colour |
| `min_area` / `max_area` | Blob area limits in pixels. | 40 / 200000 |
| `min_aspect_ratio` / `max_aspect_ratio` | Bounding box width/height limits. | 0.15 / 6.67 |
| `morphology` | Kernel size; 0 disables morphology. | 2 |
| `roi` | Optional `[x, y, width, height]` search region in frame pixels. | none |
| `max_age_seconds` | Time before a missing track is marked lost. | 0.6 |
| `reacquisition_seconds` | Time before a lost track is dropped. | 1.0 |
| `fps` | Requested detection rate for the profile. | 10.0 |

Files are JSON with `"schema": "villadion-color-profile/v1"` and `"version": 1` (see `PROFILE_SCHEMA` / `PROFILE_VERSION` in `crates/color-tracking/src/profile.rs`). The store validates schema and version, clamps numeric ranges on load and keeps the file name tied to the profile id.

```json
{
  "schema": "villadion-color-profile/v1",
  "version": 1,
  "id": "c-abc123",
  "name": "Bite red",
  "color_rgb": [255, 32, 32],
  "intervals": [
    {"hue_start": 170, "hue_end": 8, "s_min": 110, "s_max": 255, "v_min": 90, "v_max": 255}
  ],
  "min_area": 40,
  "max_area": 200000,
  "min_aspect_ratio": 0.15,
  "max_aspect_ratio": 6.67,
  "morphology": 2,
  "roi": null,
  "max_age_seconds": 0.6,
  "reacquisition_seconds": 1.0,
  "fps": 10.0
}
```

## Storage and recovery

Profiles live in `<data folder>/color_profiles/<id>.json`. Saves use atomic write (temp file + rename). A corrupt profile file is renamed to `*.json.corrupt` and a warning is logged; the file is not deleted. Import gives a fresh id when the id already exists. Export writes the profile JSON to the path you enter.

## Image Recognition page

- **Preview modes**: Original screenshot, Color mask, Detection overlay (bounding boxes and centroids, yellow cross on centroid).
- **Live** refreshes the preview from the newest captured frame about every 200 ms. Refresh frame takes one frame now.
- **Eyedropper**: click the preview; the pixel colour is written as `#rrggbb` into the new-profile colour field and the open profile draft.
- **Profiles**: select, create, edit thresholds/area/aspect/morphology/FPS/ROI, Save, Delete, Duplicate, Import JSON, Export JSON.
- **Test color detection** runs the saved profile on a fresh frame and shows detected/not detected, quality (pixel coverage inside the box), bounding box, centre, area, processing time, tracking id and frame age.

## Tuning and lighting

- Pick the sample colour from the actual game frame with the eyedropper; then adjust the HSV spread and edit intervals for tighter control.
- Widen V (and S) if the object gets brighter or darker with lighting; do not widen hue much or other colours may match.
- Use the Color mask preview to see false positives before using the profile in a macro.
- Raise `min_area` to drop small noise; lower `max_area` to drop large same-colour areas.
- Use an ROI around the fishing bar or HUD to cut processing time and false positives.
- Lighting, bloom, fog, water reflections, transparency and game effects change the pixel values. The engine is not invariant to lighting. Re-sample the colour or add an interval when the game scene changes.
- On the target CPU, keep capture FPS and profile FPS moderate; colour processing cost grows with frame size, so an ROI helps most.

## Tests

`cargo test -p color-tracking` covers HSV conversion, hue wrap-around, masking, morphology noise removal, contours/boxes, centroids, multiple objects, area and aspect filtering, ROI, temporal tracking, lost target and reacquisition, and profile store CRUD/corrupt recovery.
