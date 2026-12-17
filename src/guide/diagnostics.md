# vdt guide: diagnostics

`vdt inspect <file> --format json` writes a JSON array with one entry per
file. It is an array even for a single file, so index it before reading a
field:

```sh
vdt inspect logo.svg --format json | jq '.[0].diagnostics'
vdt inspect logo.svg --format json | jq '.[0].metrics.content_bounds'
vdt check icons/ --format json | jq -r '.[] | "\(.path): \(.compatibility // .error)"'
```

These show the report. A pipe's exit status is `jq`'s, so to gate CI on the
report, see `vdt guide ci`.

Each entry looks like this one, abridged, from
`vdt inspect logo.svg --as adaptive-foreground --fit 66 --format json`:

```json
{
  "path": "logo.svg",
  "icon": { "kind": "adaptive-foreground", "fit": 66.0, "fit_mode": "contain", "fit_to": "viewbox" },
  "compatibility": "exact",
  "minimum_api": 21,
  "diagnostics": [
    { "code": "VDT019", "severity": "warning", "message": "...", "suggestion": "..." }
  ],
  "metrics": { "width": 108.0, "height": 108.0, "viewport_width": 108.0, "viewport_height": 108.0, "content_bounds": { "left": 21.0, "top": 21.0, "right": 87.0, "bottom": 87.0 } }
}
```

- `icon` is present when `--as` was given. `fit_to` is there for
  `adaptive-foreground` only.
- `compatibility` is `exact`, `exact_with_normalization`, `approximate`, or
  `unsupported`. The first two convert. `approximate` converts only with
  `--allow-approximate`; `--strict` accepts only `exact`.
- `minimum_api` is the lowest Android API level that draws the result.
- `metrics` gives the size, the viewport, and `content_bounds`, the painted
  area in viewport units. For an icon, `viewport_*` and `content_bounds` are dp
  on the icon's canvas. They are the bounds of the painted shapes before any
  clip or mask, so they can be larger than what shows; `--fit-to content`
  and `optical` measure what shows instead.
- `safe_zone` is present, in `inspect` and `check` JSON, for
  `--as adaptive-foreground` (which also covers a monochrome layer) when
  anything is painted: `reach` and `margin` in dp, and for SVG art `max_fit`
  and the heuristic `recommended_fit`, aimed at `recommended_reach`. It is
  measured after the placement, so under `--fit-to content` or `optical`
  the fits are content fits. `vdt guide adaptive` explains them.
- A raster layer image instead has `"image": "png"`, `"webp"`, or `"jpg"` and
  `"compatibility": "not_applicable"`. `metrics.width` and `metrics.height`
  are its pixels.
- A file that could not be read or parsed appears as `{ "path", "error" }`.

## Severity

- `error` blocks conversion. The SVG uses something VectorDrawable cannot
  draw: text, filters, masks, patterns, images, dashed strokes, animation. The
  fix is in the artwork, usually in the design tool that exported it.
- `warning` means the file converts but will look wrong on a device, such as
  an icon outside the safe zone. These are usually fixed with an option such
  as `--fit` or `--size`.
- `info` needs no action, except `VDT004` when `minimum_api` is above the
  module's `minSdk`, `VDT023`, which says part of the background artwork
  was cropped and is worth repeating to the user, `VDT028` for off-centre
  bounds, and `VDT029` for uneven visual weight. Preview `--fit-to optical`
  for `VDT029`, even when the bounds are centred.
  `VDT011` lists what vdt normalizes; it matters only under `--strict`, so
  text output shows it only when it is why `--strict` rejects a file, while
  JSON always includes it.

Every error and warning carries a `suggestion`; follow it. When the fix is a
mechanical SVG edit that does not change the look, such as setting a viewBox,
you can make it. Otherwise explain the trade-off and let the user decide.
`vdt explain <code>` explains a code in depth; `vdt explain` lists them all.

## Exit codes

`0` everything converted or is convertible; `1` a file was malformed,
unreadable, or failed; `2` (`check` and `inspect` only) an input is
incompatible.
