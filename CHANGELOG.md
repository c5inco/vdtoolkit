# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and version numbers
follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Fixed

- The Linux x86-64 release binary now runs on glibc 2.35 and newer. The
  v0.7.0 and v0.8.0 binaries required glibc 2.43.

## [0.8.0] - 2026-12-17

### Added

- `VDT029` suggests `--fit-to optical` for unevenly weighted adaptive icons
  and reports the shift from `--fit-to content`. Foreground and monochrome
  SVGs get one shared assessment through `Asset::to_adaptive_foreground`.

### Changed

- Adaptive `recommended_fit` now targets 26dp reach instead of 30dp, leaving
  10dp to the circular mask edge. Callers following the recommendation may
  get smaller icons. Default placement, explicit fits and `max_fit` are unchanged.

## [0.7.0] - 2026-12-08

### Added

- `vdt preview` renders an adaptive launcher icon to one PNG contact sheet the
  way launchers show it: the whole 108dp layer with what masks cut away
  shaded, the icon under the circle, squircle, and rounded-square masks AOSP
  ships, and, when there is a monochrome layer, the themed icon Android 13+
  tints, each labelled. It takes the same layer flags as `adaptive`
  (`--foreground`, `--background`, `--background-color`, `--monochrome`, their
  `-image` variants, `--fit`, `--fit-to`, and `--background-fit`), placing
  the layers and printing the findings `adaptive` would, or reads an icon
  already written into a `res/` directory with `--res` and `--name`: vector drawables, PNG, WebP, and JPEG layers, colors
  and `@color/` references, and `<inset>` layers as Android Studio writes
  them. Anything a drawable can say that preview cannot draw, such as a tint
  or a sweep gradient, is refused rather than left out. `--safe-zone` outlines
  the 66dp circle on every tile, and `--size` sets the pixels across each
  masked icon, 192 by default. `vdt guide adaptive` explains it.
- `--replace` on `vdt adaptive` deletes the old layer files vdt used to only
  name in a note, such as Android Studio's `drawable/ic_launcher_foreground.xml`,
  when a plain text search of the XML in `res/` and the manifest beside it
  finds no reference to them. It keeps a file, with a note saying why, when
  something refers to it, when another version such as `values-night/` would be
  left without it, or when it cannot tell. Without the flag nothing new is
  deleted, and the note now mentions `--replace`.
- `--fit-to content` on `vdt adaptive` and on `vdt inspect` and `vdt check`
  with `--as adaptive-foreground` scales and centres the painted content of a foreground
  or monochrome layer, instead of its viewBox, into the `--fit` square. Art
  drawn off-centre in its viewBox now comes out centred without editing the
  SVG. The content is what the layer paints, limited to the viewBox and
  measured by rendering, so paint that a clip or mask hides does not count, and
  paint past the viewBox stays hidden as it is in the SVG, so the layer shows what the SVG
  shows, centred. The foreground and monochrome share one placement, centred
  on the union of both layers' content, so they stay aligned. `viewbox`, the
  default, keeps the existing placement, and the background is unaffected. The
  internal Rust API gains `FitTo`, a `Fit::to` field, and `Asset::content_region` for the
  shared placement; `inspect --format json` reports `fit_to` for an adaptive
  foreground.
- `--fit-to optical`, wherever `--fit-to content` is accepted, centres the
  content optically: it places it as `content` does, then moves it halfway
  from the centre of its bounds toward the centre of its painted area, each
  pixel weighted by its alpha. A triangle, play glyph, or map pin whose
  weight sits to one side no longer looks low or off to that side; symmetric
  art does not move. The shifted art stays inside the `--fit` square, scaled
  down when the shift would push it past an edge, and `VDT019` measures it
  where it lands. The foreground and monochrome share one placement, shifted
  toward the mean of their painted centres. The Rust API gains
  `FitTo::Optical`, `FitTo::OpticalRegion`, `OPTICAL_WEIGHT`, and
  `Asset::content_center`.
- `VDT028`, a note when a foreground's content sits more than 1dp off the
  layer's centre under the viewBox fit, naming the offset and suggesting
  `--fit-to content`, or `--fit-to optical` for art whose weight sits to
  one side.

- `vdt inspect --as adaptive-foreground` reports where painted content sits
  whenever anything is painted, not only when `VDT019` fires: a `Safe zone:`
  line in text and a `safe_zone` object in JSON (`check` includes it in JSON
  too) with `reach` (dp from the centre) and `margin` (dp inside the 33dp
  safe radius, negative past it). For SVG art it adds `max_fit`, the largest
  whole-dp `--fit` with no `VDT019`, and `recommended_fit`, the largest fit
  that keeps the content within `recommended_reach` (30dp), a heuristic for
  comfortable room rather than an Android rule. A raster foreground gets no
  fits, since vdt never rescales it. The JSON change is additive. The Rust
  API gains `Analysis::safe_zone`, `SafeZone`, and
  `ADAPTIVE_ICON_RECOMMENDED_REACH`; the new public field breaks code that
  builds `Analysis` with a struct literal or destructures it exhaustively.


### Changed

- `content_bounds` of a fitted icon are clamped to its canvas, as they are
  to the viewBox before fitting. A background that `--background-fit cover`
  scales past the layer now reports bounds within 0..108 rather than past it.

- The `VDT011` normalization note names what vdt rewrites, such as `<rect>`,
  `transform`, `opacity`, or missing `width` and `height`, instead of saying
  only that normalization is required. Text output from `inspect` and `check`
  shows it only when it is why `--strict` rejects a file; JSON
  output always includes it. With `--strict`, `inspect` and `check` print
  `✗ Rejected by --strict: needs normalization` or
  `✗ Rejected by --strict: converts only approximately` instead of a `✓`
  verdict, matching their exit code, and a directory summary counts the files
  `--strict` rejects. The error listing for a file that cannot be converted
  no longer includes `VDT011`. The converting commands' `--strict` error lists what would
  be rewritten, and says when a file is rejected for being approximate rather
  than for needing normalization.

### Fixed

- A stroke whose width prints as zero, such as `stroke-width="0.0004"` after
  `--optimize` rounds it, is left out of the drawable instead of written as
  `android:strokeWidth="0"`. Android draws a zero-width stroke as a one-pixel
  hairline, where the SVG draws nothing. `compose` already left out a stroke of
  width zero and now also leaves out one too thin to print.
- A fitted adaptive layer or notification icon no longer shows paint that
  reaches past the SVG's viewport, such as a stroke or a round cap that crosses
  its edge. The viewport is the SVG's width and height, or its viewBox when it
  declares no size. A browser clips the SVG there, and `convert` and `compose`
  keep the clip because Android and Compose clip at the viewport, but a fit
  that placed
  the viewport inside a larger canvas revealed that paint. When the layer would
  show it, the fit now adds a `<clip-path>` of the placed viewport, so the
  drawable matches the SVG and `VDT019` measures what Android paints. The
  overflow is measured from the geometry, so artwork that stays inside its
  viewport is written as before, and so is artwork whose own clips keep the
  overflow out. The artwork's clips are measured by their boxes, so a clip
  that is not a rectangle can still let the fit add one it did not need. The
  added clip is counted in `clip_paths` and `path_commands`, and it needs API
  24 when the artwork has a clip of its own. In a `--legacy` icon over a solid
  background, the clip folds into the keyline circle, so the icon keeps the
  single clip API 21 draws. Over any other background, a clipped foreground
  makes the legacy icon need API 24, which writes lossless WebP fallbacks. A
  background fitted inside the layer no longer fills it with paint from past
  its viewport, so `VDT020` can now report the gaps that leaves.
  `content_bounds` keep their meaning: painted bounds limited to the viewport,
  which is now also what the fitted drawable paints.

- `VDT019`'s suggested `--fit` agrees with the check. It aimed at exactly
  33dp while the check allows half a dp for antialiasing, so it could name a
  fit one dp smaller than the largest that passes. The fit is now found by
  rendering the layer at the candidate fits, and the suggestion also names the
  recommended fit.
- A gradient whose geometry f32 arithmetic could not work out no longer paints
  one solid stop while reporting `exact_with_normalization`. A linear gradient
  with a very long axis and a radial gradient stretched into a very thin
  ellipse, such as `r="1"` under `gradientTransform="scale(10000 1)"` on a
  path a few units wide, are now lowered as gradients. A gradient whose
  transformed coordinates do not fit the numbers a drawable is written in,
  such as a radius of `1e38`, is rejected with `VDT003`; some of these used to
  write `inf` into the drawable. So is an
  ellipse more than 1000:1 whose shortened long axis would change what the
  path paints, by more than an 8-bit colour step or by moving a colour change,
  which includes one on a stroke that used to paint its last stop. `optimize`
  no longer rounds the pivot, rotation, or scale of an elliptical gradient's
  group to three decimals, which moved the path drawn in it: at a scale of
  `0.0014` a full-canvas fill shrank to the middle 70%. The path in that group
  is mapped in f64, so artwork tens of thousands of units across keeps its
  elliptical gradients. `optimize` no longer rounds a coordinate near the top
  of the f32 range to `inf`, and a `VDT003` error is no longer hidden behind a
  `VDT003` warning for the same file.
- `VDT011` lists a nested `<svg>` that has a width and height, which is
  positioned, scaled, and clipped like one without, so `--strict` no longer
  accepts it as exact.
- `VDT011` no longer lists a `<mask>` that `VDT001` rejects, such as a white
  shape filled by the even-odd rule.
- Elements in a namespace other than SVG, such as editor metadata, are no
  longer read as the SVG elements their names spell. `<custom:rect/>` raised
  `VDT011`, and the `<xmpGImg:image>` thumbnail in Illustrator's metadata
  failed conversion with `VDT005`. SVG elements inside them are no longer
  listed in `VDT011`, but are still reported when they cannot be converted,
  since a `<use>` can draw them. A `<style>` that is not CSS is no longer
  listed.
- `compose --draw --strict` accepts opacity, which the draw target keeps as a
  layer instead of rewriting it.

## [0.6.0] - 2026-11-11

### Added

- `vdt compose` converts SVG to Kotlin source that builds an equivalent
  Compose `ImageVector`, in the shape the material-icons generator and the
  third-party `svg-to-compose` and Valkyrie converters emit: a top-level
  `public val <Name>: ImageVector` over a private backing field, with arguments
  that equal the `ImageVector` defaults left out. It accepts a file or a
  directory, `--name`, `--package`, `--size`, `--optimize`, `--strict`, and
  `--allow-approximate`, and names its output after the SVG in PascalCase
  (`arrow-left.svg` becomes `ArrowLeft.kt`). Compose draws the vector itself, so
  the VectorDrawable output format's rules do not apply: a gradient, an even-odd
  fill, or a clip path needs no Android API level, `minimum_api` and the
  `VDT004` note do not describe this output, and Compose needs `minSdk` 23. A
  group with more than one clip path becomes nested `group` calls, which is what
  the nested `<group>` elements it lowers for VectorDrawable do, and a stroke of
  width zero is left out because Compose draws it as a hairline. What an
  `ImageVector` can express is as limited as a drawable in every way that
  concerns artwork, so the SVGs that convert are the same set. The Rust API
  gains `Asset::to_kotlin`, and `vdt guide compose` explains the command. A
  drawing of over a thousand commands is written as path data strings, which is
  what keeps a generated getter inside the JVM's 64 KB method limit:
  `docs/benchmarks.md` records that a 6,000-command drawing compiles here and
  fails as `Method too large` with every other converter measured, and compares
  five of them on the pinned 100-icon corpus.

- `vdt compose --draw` writes a Compose `Painter` that draws an SVG's paths
  directly with `DrawScope`, instead of Kotlin that builds an `ImageVector`. An
  `ImageVector` is as limited as a VectorDrawable in every way that concerns
  artwork, so this is the target that lifts those limits: it expresses a group's
  opacity composited as one layer, so overlapping shapes darken together as the
  SVG draws them; a dashed stroke with its dash array and offset; a blend mode
  on the layer it blends; a clip path that is not one nonzero path, so an
  even-odd clip keeps its hole through its path's fill type, a clip path of
  several shapes is unioned with `Path.op`, and a luminance mask that subtracts
  a shape becomes `ClipOp.Difference`; and an alpha or luminance mask, as a
  layer the group is composited through with `BlendMode.DstIn`, a luminance mask
  through a second such layer that applies the alpha its colour matrix replaced.
  A mask every
  shape of which is opaque is exactly the region its shapes cover, so it is
  written as clips rather than as a layer; the group is still isolated, so a
  blend mode inside it reaches the group's own backdrop and not the artwork
  behind. A drawing that blends is composited
  in a layer of its own first, so a blend mode reaches the artwork's own
  backdrop rather than the view the icon is drawn on. A blend mode that
  Android's `PorterDuff` has no equivalent for — every `mix-blend-mode` except
  `screen`, `overlay`, `darken`, and `lighten` — is drawn only on API 29 and
  newer, so `minimum_api` is 29 and a `VDT004` note reports it for such a
  drawing; below API 29 Compose paints the group normally.
- The output is a `Painter` subclass behind a `@Composable` factory, the shape
  `rememberVectorPainter` has. `Painter` is what keeps `Icon(painter = …)` and
  tinting working, and the factory is what makes the intrinsic size right: a
  `Painter` reports its size in pixels, and the only density a non-composable
  declaration can see is none. `--draw` takes the same options as `compose`,
  writes the same file names, and shares the 64 KB method budget, the path data
  strings, and the number formatting. That budget is estimated from the bytecode
  each construct compiles to, where a gradient brush, a dash, or a layer costs
  several times a plain `Color`, and a drawing that would pass 64 KB is rejected
  with `VDT027` rather than written, so what `--draw` accepts compiles. The Rust
  API gains `Asset::to_draw_kotlin`, `convert_draw`, and
  `convert_draw_with_options`, and the lowering keeps the extra constructs only
  for this target, so the drawable and `ImageVector` outputs are unchanged. A
  radial gradient's focal point, a pattern paint, an SVG filter, a non-uniform
  scale on a stroked path, and text that is not outlined are still rejected by
  either target.

- `vdt guide [topic]` prints usage guidance compiled into the binary: the
  workflow, and pages for `adaptive`, `notification`, `drawables`,
  `diagnostics`, and `ci`. `vdt explain <code>` explains a diagnostic code
  such as `VDT019` in depth, and `vdt explain` lists every code. `vdt --help`
  points to both.

- `adaptive --legacy` writes its API 21–23 density fallbacks as lossless WebP
  instead of PNG when the composed icon needs API 24. The files decode to the
  renderer's exact RGBA pixels, are deterministic, and replace generated PNGs
  from earlier vdt versions. The Rust API gains `Asset::to_webp`.
- Elliptical and rotated radial gradients (arising from non-square bounding
  boxes or non-uniform `gradientTransform` scales and rotations) are supported
  by lowering into circular VectorDrawable radial gradients wrapped in a
  `<group>` with `scaleY`, `pivotX`, `pivotY`, and `rotation` transforms, with
  the path geometry counter-transformed. When a path has both an elliptical
  radial fill and a stroke, it splits into a filled transformed `<group>` and
  an unscaled stroked sibling path to keep the stroke uniform. Strokes using
  an elliptical gradient remain rejected.
- `--allow-approximate` opt-in flag on `convert`, `optimize`, `notification`,
  `adaptive`, `check`, and `inspect` (`*_with_options` in the Rust API and
  `allowApproximate` in WebAssembly bindings) allows lossy lowering for
  constructs VectorDrawable cannot draw exactly. When enabled, radial gradients
  with off-center focal points (`fx != cx` or `fy != cy`) are centered with
  warning `VDT003` and reported as `approximate` compatibility, rather than
  blocking conversion.
- Optional Codicons stress suite, `tools/check-codicons.py`, covering all 659
  icons of the set VS Code draws its own interface with, from a pinned commit.
  Every one converts exactly and byte-identically on repeat, and the 112 whose
  fills are even-odd report `VDT004`. The suite checks a coverage floor,
  repeated-output determinism, and that no upstream name collides as an Android
  resource name.

### Changed

- The internal Rust API measures XML size on demand with
  `Asset::estimated_xml_bytes()` instead of storing
  `Metrics::estimated_xml_bytes`. The `analyze*` functions now return an
  `AnalysisReport`; `Asset::into_analysis()` creates the same report from a
  converted asset. CLI JSON, `inspect`, and WebAssembly results retain their
  existing fields and values, including the current readable XML size after
  optimization or fitting.

- Compatibility diagnostics name both output targets rather than only the
  drawable format, so an SVG rejected by `vdt compose` reads as accurately as
  one rejected by `convert`: "dashed strokes cannot be represented by a vector
  drawable or an ImageVector", not "by VectorDrawable". Diagnostic codes,
  severities, locations, and suggestions are unchanged.

- The agent skill in `skills/vdt/SKILL.md` is now a short entry point that
  sends the agent to `vdt guide` and `vdt explain`, so its guidance always
  matches the installed binary.

- Diagnostic codes use the `VDT` prefix. `VDT001` is the same finding
  `SVGVD001` was, through `VDT026`. `inspect`, generator warnings, JSON
  reports, the Rust API, and the WebAssembly bindings all emit the new
  prefix.

### Fixed

- A document whose elements each need a diagnostic location converts in time
  linear in its size. Every location rescanned the source text from its start,
  and one is asked for per transformed group, `<use>`, or `<style>` element, so
  a 20,000-group drawing spent nine seconds in a release build and nearly four
  minutes in a debug one — slow enough that a sweep reads it as a hang, because
  the process outlives the run that started it. Line starts are computed once
  per document and a position is a binary search over them, and the
  normalization note is located only for the element that records it. Resolving
  `color()` functions shares the same index rather than looking up positions
  the same way.

- A deeply nested SVG returns an input error instead of overflowing the stack,
  which aborted the native process and trapped the WebAssembly build and the
  Figma plugin. XML parsing uses roxmltree 0.21.2, which no longer recurses, and
  conversion rejects elements nested more than 200 levels deep on every build.
  References count toward that limit, as the next entry describes.

- An SVG whose references multiply its content is rejected before anything
  expands it, instead of after gigabytes have been allocated. A `<use>` copies
  its target, and a mask, clip path, filter, `<feImage>`, pattern, or marker is
  built again for each element that points at it, so content referenced twice
  per level doubles per level: twenty masks that each hold two references to
  the one before, a 3.3 KB file, held 1.6 GB of resident memory and were still
  running after two minutes. The limits on emitted path commands and generated
  bytecode could not stop that, because they are checked after the expanded
  tree is built. A pass over the parsed XML now adds up what the references
  would build and rejects a document they expand by more than 250,000 elements
  beyond those it writes out, counting every 32 bytes of copied attribute or
  stylesheet text as one more; the same file is rejected at 4 MB. The pass
  follows a reference however it is spelled — an attribute, a `style`
  attribute, a stylesheet rule, an inherited paint or marker, a filter's
  `href`, or a duplicated `id` — and counts a stylesheet rule's values once for
  every element the rule matches, since each is copied there. The most that
  any of the 7,690 icons and illustrations it was measured on adds is 1,413. A
  large document that uses no references is not affected and costs what it
  always did.

- A chain or a cycle of references returns an input error instead of
  overflowing the stack. Each reference followed counts as a level of the
  200-level nesting limit, so a chain of more than about 66 masks, patterns,
  markers, or `<use>` elements that each point at the next is rejected, where
  a chain of 166 patterns aborted a release build. References that form a
  cycle are rejected too: three masks that each mask the next one's content,
  or a pattern whose content inherits the fill that names the pattern,
  overflowed the stack. This also rejects the cycles that converted before
  with the offending element left out, such as a `<use>` that points at its
  own ancestor or a clip path clipped by itself.

- A strongly elliptical radial gradient no longer disappears after `optimize`.
  Group attributes are rounded to three decimals, so a gradient near 2500:1
  produced `android:scaleY="0"`, which collapses the group and erases the
  drawable. The group scale is now clamped to the smallest value that spelling
  can express, and the gradient radius is derived from the clamped scale so the
  ellipse's short axis stays exact rather than being stretched to match.
  Verified on Android across API 21 to 36.
- A stroke under a skew or uneven scale is rejected with `VDT012` however
  small the drawing is scaled. The check used an absolute tolerance, so in a
  960-unit viewBox drawn at 24dp, `skewX(5)` passed and the stroke was drawn
  with one uniform width.
- Paint whose `color()` function cannot be resolved to sRGB is rejected with
  `VDT013` instead of silently turning black or vanishing: color spaces other
  than sRGB, linear sRGB, and Display P3, and values spelled with character
  references. `color()` in a `<style>` element's CDATA section is now
  resolved like any other, and `color()` inside a CSS comment or string is
  ignored. A notification icon, repainted white, still whitens an opaque
  fill as before; only a stroke or an opacity it would lose is rejected.
- `convert`, `optimize`, and `notification` with one input write into the
  directory `-o` names when it exists or ends in a separator. Previously
  `-o res/drawable-anydpi/` wrote a file named `res/drawable_anydpi`.
- A layer image over the 100 MB Android can draw is refused from its header,
  before it is decoded. A small file claiming a huge size could take tens of
  gigabytes of memory, and was then accepted.
- WebAssembly `convertNotificationSvg` lowers paint for notification icons as
  the CLI does, so a gradient with uniform alpha is no longer rejected or
  reported as approximate when the CLI converts it exactly.
- The Figma plugin names exported files with the CLI's rules, exposed as
  WebAssembly `resourceName`. A layer named after a Java keyword such as
  `class` exported as `class.xml`, which aapt2 rejects; it is now
  `ic_class.xml`.
- A crash inside vdtoolkit in the Figma plugin is reported as an internal
  error, not a problem with the layer, and the next layer is converted by a
  new WebAssembly instance. A Rust panic showed as the SVG error
  `unreachable`, and the rest of the batch and every later conversion reused
  the crashed instance.
- The WebAssembly module logs a Rust panic's message and source location to
  `console.error`, so a crash in the Figma plugin shows where it happened in
  the developer console instead of only `RuntimeError: unreachable`.

## [0.5.0] - 2026-09-19

### Added

- `inspect --as adaptive-foreground` and `--as adaptive-background` (and
  `check` with the same flags) accept a PNG, WebP, or JPEG layer image and
  report the same findings `adaptive --foreground-image` and
  `--background-image` would, without writing anything. A directory mixes
  SVGs and layer images. `--fit` does not place a raster layer, which is
  copied, never resampled. A JPEG foreground is still rejected (no alpha).
  A raster file argument without
  `--as`, or with `--as notification`, is refused rather than parsed as SVG;
  a directory with `--as notification` still keeps only SVGs. A JPEG in a
  directory scanned as `--as adaptive-foreground` is skipped the same way,
  because a JPEG has no alpha and would fail the whole run; pass the file
  itself to see that rejection. The JSON report gains an `image` field
  (`png`, `webp`, or `jpg`) on those entries, `compatibility` is then
  `not_applicable`, `metrics.width` / `height` are pixels of the image, and
  `content_bounds` / `viewport_*` stay dp on the 108dp layer. Their JSON
  `icon` keeps the layer kind but omits the unused `fit` / `fit_mode`, and
  zeroed vector-only metrics are omitted.

### Fixed

- `convert`, `optimize`, and `notification`, including the default
  `vdt <file>` form, recognize PNG, WebP, and JPEG headers and refuse those
  files as raster images instead of reporting UTF-8 or malformed XML errors.
  The CLI points to adaptive icon image options and `inspect --as`; the Rust
  and WebAssembly conversion APIs keep the flag-free error.

## [0.4.0] - 2026-09-18

### Added

- `adaptive --foreground-image <png|webp>` and `--monochrome-image` take a
  raster foreground or monochrome layer and place it the same way. Because
  `--fit` places vector artwork and vdt will not resample a bitmap, the image
  must already be drawn on the full square layer: `SVGVD019` measures the
  painted pixels against the 66dp safe zone and says when it is not, with half
  a dp of tolerance for antialiased edges. A foreground is judged the opposite
  way round to a background — the new `SVGVD026` reports one with no
  transparent pixels, which covers the background entirely, and `SVGVD018`
  reports one with nothing painted. A JPEG is rejected for these layers, since
  a layer with no alpha channel cannot sit over anything. `--fit` is rejected
  when every layer it would place is a raster image, and `--legacy` alongside
  `--foreground-image`.
- `adaptive --background-image <png|webp|jpg>` takes a raster background from
  anywhere on disk and places it, so a bitmap background no longer needs a res
  folder laid out or the icon XML wired up by hand. The file is copied byte for
  byte into `mipmap-nodpi/<name>_background.<ext>`, where Android draws it onto
  the layer without scaling it for density; vdt never resamples it. The format
  is read from the file's own header, so a mislabeled file is still written
  under the extension it really is; `.jpeg` is normalized to `.jpg`. Every
  image is decoded in full before anything is written, so one whose header
  reads but whose data is cut short or damaged is refused, rather than copied
  into the project to fail when Android packages or draws it. A JPEG carries no
  alpha channel, so it can never raise `SVGVD020`; it has no checksum either, so
  data damaged into bytes that still decode is caught by no decoder. An
  animated WebP and `--legacy`, which composes both layers into one vector, are
  both rejected alongside it.
- `SVGVD024` and `SVGVD025`, which report a background image that is not square
  or does not carry the 432px an xxxhdpi device draws the 108dp layer at.
  `SVGVD020` now also reports a background image that is not fully opaque, the
  same finding a vector background that leaves gaps gets. vdt decodes the image
  without changing it, so the layer it does not convert is still checked.
- `adaptive --background-fit cover|contain` chooses how a background SVG is
  scaled onto the 108dp layer. `cover` fills the layer and lets it crop
  whatever overflows; `contain` is the previous behavior. `inspect` and
  `check` take the same option with `--as adaptive-background`, and their
  JSON `icon` object gained a `fit_mode` field.
- `SVGVD023`, a note naming what percentage of a background the layer cropped
  when covering it. Like `SVGVD021` it is printed by the generator, because it
  names something the generator changed about the artwork rather than
  something the source already had.
- The Figma plugin can batch-export selected frames, components, and instances
  as optimized white 24dp notification icons. It uses the existing review UI,
  reports notification-specific plate and empty-artwork warnings, and bundles
  results as `notification-icons.zip`.
- Optional Hugeicons stress suite, `tools/check-hugeicons.py`, covering all
  6,143 free Stroke Rounded icons from a pinned commit. It checks a coverage
  floor and repeated-output determinism.

### Fixed

- `adaptive --legacy` now replaces the legacy icon Android Studio leaves in a
  project. Studio writes it as `ic_launcher.webp` and `ic_launcher_round.webp`
  in every density folder, for new projects and from its Image Asset wizard,
  and vdt only removed `.png` copies. With art that needs API 24, vdt's PNGs
  landed beside Studio's WebPs and the build failed with a conflicting
  resource; with API 21 art the build succeeded but Studio's icons could be
  chosen over vdt's on devices below API 26. Every other version of the legacy
  icon in any mipmap folder, in any format, is now removed when `--legacy`
  writes one. Without `--legacy`, Studio's icon is still the project's icon
  for older devices and is left alone.
- Wide-gamut `color()` values, which Figma writes into `style` after an sRGB
  fallback, are resolved to sRGB before parsing. The SVG parser dropped the
  declaration it could not read, and the `style` attribute outranks the
  matching presentation attribute, so strokes silently vanished and fills
  silently turned black. Display P3, sRGB, and linear sRGB resolve; other
  color spaces are left untouched. `inspect` reports the resolution as a new
  `SVGVD022` note; like the other informational notes it does not reach
  `convert` output or the Figma export dialog, where every notification icon
  flattens to white anyway.

### Changed

- Output names keep more of the file name. `convert`, `optimize`, and
  `notification` drop accents instead of the accented letters, so `Café.svg`
  becomes `cafe.xml` rather than `caf.xml`. They also spell out `+`, `#`, `&`,
  `@`, and `%`, so `C++.svg` becomes `c_plus_plus.xml` rather than colliding
  with `C.svg`. Inputs with these characters get new output names; delete the
  old outputs and update references. The Figma plugin spells out the same
  symbols.
- `vdtoolkit` is now a CLI only. The experimental Rust API is no longer
  documented or supported: its items are hidden from generated docs and exist
  only so the `vdt` binary, WebAssembly bindings, and tests can share code.
  Use `vdt` instead of depending on the crate.
- **`SVGVD019` now measures distance from the centre of the layer, not a
  bounding box, and reports against the circle a launcher mask actually shows.**
  The old check asked whether content stayed inside a 66dp *square*, but a mask
  is a circle: the corners of that square sit 46.7dp from the centre while a
  circular mask shows 36dp, so artwork drawn edge to edge at the recommended
  `--fit 66` passed the check and was visibly clipped on a device. vdt now
  renders the layer and measures the painted pixels, which also removes the
  false positive a box test would have: a round logo filling the 66dp box
  reaches only 33dp and is fine. Past 36dp is a warning, because the clipping is
  certain; between 33 and 36dp is a note, because a circular mask still shows it
  but another mask may not. `adaptive` prints the note as well as `inspect`. The finding names the `--fit` that would bring the
  artwork in. Expect new warnings on unchanged input: artwork that was certified
  before and is genuinely clipped now says so.
- Regenerating an adaptive icon removes a file an earlier run left behind only
  when keeping it would break the build, the way switching legacy layouts
  already did to avoid showing the old icon: changing a raster layer's format,
  say from `.png` to `.webp`, leaves two files with one resource name in one
  folder, which `aapt2` refuses to build. Writing a raster layer also removes
  the versions of it in density folders such as `mipmap-xxhdpi/`, which
  Android Studio's Image Asset wizard writes for every density: Android picks
  those over `mipmap-nodpi/` on a device of that density, so a project moved
  from Studio to vdt kept showing its old icon. Verified on an emulator at API
  36. Any other leftover, such as a vector layer replaced by an image or a
  color background replaced by an SVG, is a different resource type that
  collides with nothing. vdt cannot tell whether the rest of the project still
  refers to it, and deleting a resource in use would break the build itself,
  so it names the file in a note and leaves it.
- **Adaptive backgrounds now cover the layer by default.** Android crops the
  background layer with launcher masks and shifts it for parallax, so a
  background that does not reach every edge shows through. Non-square
  background artwork was scaled to fit and left letterboxed, which earned an
  `SVGVD020` warning that nothing but redrawing the artwork could clear;
  it now fills the layer. Regenerating an icon from non-square background
  artwork produces a different drawable than 0.3.0 did, and part of that
  artwork is cropped; pass `--background-fit contain` to restore the old
  result. Square backgrounds are unaffected.
- The Figma export dialog closes once the zip is handed to the browser, and
  reports the count as it closes instead of leaving itself open behind the
  save prompt. Enter now runs Export, the way a dialog's default button does,
  except while a button or the filter box has focus.
- Vector drawables packaged by the Figma exporter and adaptive icon layers
  now use `drawable-anydpi/`. CLI examples recommend the same directory for
  caller-selected `convert`, `optimize`, and `notification` outputs.

## [0.3.0] - 2026-09-15

### Added

- An agent skill, `skills/vdt/SKILL.md`, teaches coding agents such as Claude
  Code and Codex when to use `vdt`, which order to run its commands in, and how
  to act on its diagnostics. A test fails when the skill names a command or
  flag that `vdt` does not have.
- Every error and warning diagnostic carries a suggestion naming the fix, such
  as converting a dashed stroke to filled outlines or copying referenced content
  into the SVG. `check` and `inspect` print it under the diagnostic, as the JSON
  report and the Figma plugin already did.
- A drawable that needs API 24 carries an `SVGVD004` note naming why:
  gradients, even-odd fills (`android:fillType`), or more than one clip path,
  with a suggestion for staying on API 21. `inspect` and `check` list it and
  the JSON report includes it; it is informational, so compatibility, exit
  codes, and `convert` output are unchanged. The code was defined but never
  emitted before. A notification icon whose gradients flatten to white drops
  the note along with the API 24 requirement.

## [0.2.0] - 2026-09-14

### Added

- `convert`, `optimize`, and `notification` write valid Android resource names.
  A file name Android would reject, such as `Arrow-Left.svg`, is written as
  `arrow_left.xml` with a note on stderr; a name starting with a digit or equal
  to a Java keyword gains an `ic_` prefix. An input whose name is already taken
  by another input's output fails instead of overwriting it. `adaptive --name`
  also rejects Java keywords.
- `convert --size <dp>` and `optimize --size <dp>` set the drawable's longer
  side, keeping the aspect ratio and the viewport. An SVG with only a viewBox
  larger than 200 is drawn at 24dp by default, and a drawable with a declared
  size over 200dp gets a hint to pass `--size`. The Rust API gains
  `Asset::set_size` and `Asset::has_declared_size`.
- The findings of the generator commands carry diagnostic codes. `SVGVD017`
  warns that a notification icon paints almost the whole canvas, `SVGVD018`
  that it has no painted content, `SVGVD019` that adaptive foreground or
  monochrome content leaves the 66dp safe zone, `SVGVD020` that an adaptive
  background does not fill the layer, and the `SVGVD021` note names what was
  flattened to white. `notification` and `adaptive` print them with their
  codes on stderr, as `convert` prints its warnings.
- `check --as <kind>` and `inspect --as <kind>` report those findings without
  writing anything, for `notification`, `adaptive-foreground`, and
  `adaptive-background`, with `--fit` as the generator's fit. The metrics
  describe the fitted result, and the JSON report gains an `icon` object with
  the kind and fit. The Rust API gains `IconKind`, `Asset::to_icon`,
  `analyze_as`, and `analyze_file_as`.
- `adaptive --optimize` shortens numbers in the foreground, background, and
  monochrome layer drawables and the legacy vector the way the `optimize`
  command does. Fitting a layer scales every coordinate by a non-round factor,
  which is exactly what produces long decimals, so the pass runs after the
  fit. Legacy PNGs are rendered from the exact vector either way, since a
  thousandth of a dp can still move an anti-aliased edge by one coverage step
  at 96px and above.
- `notification` command that converts SVGs to white 24dp notification icon
  drawables: every fill and stroke is flattened to white with its opacity kept,
  since Android tints the alpha channel alone, and the artwork is scaled
  uniformly into a centered `--fit` square on the 24dp canvas. A gradient with
  uniform stop opacity collapses to solid white, which drops the minimum API
  back to 21; a fading gradient is kept with white stops. Stderr names what was
  flattened, and warns about artwork that covers almost the whole canvas or
  paints nothing. `--optimize` shortens numbers the way the `optimize` command
  does, after the fit. The Rust API gains `Asset::to_notification_icon`,
  `Asset::painted_coverage`, `Flattening`, `NOTIFICATION_ICON_SIZE`, and
  `NOTIFICATION_ICON_LIVE_AREA`.
- The Android renderer harness generates notification icons with
  `vdt notification` and verifies on device that the artwork is pure white,
  keeps its opacity, takes `setTint` at every painted pixel, and keeps a fading
  gradient's alpha ramp on API 24+, then posts a notification and checks the
  shade shows it.
- `SVGVD016` warning for drawables larger than Android's recommended 200×200dp
  vector icon size. It does not change compatibility; `convert` and `optimize`
  print it to stderr, and `check` and `inspect` list it with other diagnostics.
- `Asset::fit_within` scales `android:width` and `android:height` down to a
  maximum size in dp while keeping the viewport.
- `adaptive` command that generates an Android adaptive launcher icon from
  layer SVGs: 108dp foreground, background, and optional monochrome drawables,
  a solid background as a color resource, and the `mipmap-anydpi-v26` icon
  resources. `--fit` scales artwork uniformly into a centered square such as
  the 66dp safe zone, with warnings when foreground content leaves it or a
  background does not fill the layer, and
  `--legacy` writes a masked fallback icon for devices below API 26: a vector,
  or, when the art needs API 24, an API 24 vector plus PNGs at every density.
  The Rust API gains `Asset::fit_adaptive_layer`, `outside_adaptive_safe_zone`,
  `fills_adaptive_layer`,
  `solid_adaptive_layer`, `legacy_launcher_icon`, `render_rgba`, `to_png`, `adaptive_icon_xml`, and
  `color_resource_xml`.
- The Material corpus suites in `tools/check-material-symbols.py` also
  generate an adaptive icon from every icon and verify determinism, the
  generated resources, and that the foreground layer is the plain drawable
  fitted to the safe zone.
- The Android renderer harness builds an adaptive icon from Material Symbols
  layers with `vdt adaptive`, checks the layers and the `@color` background on
  device, and drives the launcher through `UiAutomation` to confirm the icon
  is composed, saving screenshots. A new `tools/android-renderer/run.sh` runs
  the harness on emulator.wtf across a device matrix or on a local adb device.
- Linear gradients and circular radial gradients on fills and strokes, written
  as inline `aapt` gradients. Stop opacity and all spread methods are kept, and
  gradients report API 24 as the minimum. Radial gradients with a focal point,
  a focal radius, or an elliptical shape are still rejected.
- `inspect` reports content bounds: the painted area including strokes,
  clamped to the viewport.
- Optional Compose renderer harness under `tools/android-renderer/compose`
  that verifies generated drawables, including gradients, through Jetpack
  Compose's VectorDrawable parser. It records one Compose divergence: a
  `</group>` closes enclosing clip paths, so a sibling after a nested group
  renders unclipped in Compose while the platform clips it correctly.
- Optional complex-illustration corpus, `tools/check-illustrations.py`: 637
  SVGs from four openly licensed sources, pinned by commit and content hash in
  `tests/illustrations.txt`, covering many-path scenes, nested clips, masks,
  gradients on most paths, and group opacity. It reports compatibility and
  the rejection reasons per source, checks determinism and that every file
  pinned in `tests/illustrations-convertible.txt` still converts, and compares each converted drawable against a resvg
  render of its source, by differing pixels and by mean channel difference
  over painted pixels, through the new `examples/compare.rs`, which adds
  `resvg` as a dev-dependency. Findings are in `docs/research.md`.
- Optional Rune Icons stress suite, `tools/check-runeicons.py`, covering 908
  icons in five styles from a pinned commit. It checks per-style coverage
  floors and repeated-output determinism.

### Fixed

- Numbers above about 64 in generated drawables no longer spell out binary
  noise: `107.64` printed as `107.639999`, because six fixed decimals is finer
  than an `f32` can resolve there. The writer now uses the shortest decimal
  that reads back as the same value whenever that is shorter, which is what
  made `optimize` ineffective on 108dp adaptive layers.
- `convert`, `check`, and `inspect` no longer stop at the first failing file in
  a directory. Each failure is reported with its path, the remaining files are
  processed, and the command exits 1. JSON reports include an entry with the
  path and error for files that could not be read or parsed.

### Changed

- The project is renamed from `svg2vd` to `vdtoolkit`. The installed command is
  now `vdt`, and release archives are named `vdtoolkit-v<version>-<target>`.
  Scripts that call `svg2vd` need to call `vdt` instead; its commands and
  options are otherwise unchanged.
- The macOS release binaries are signed with a Developer ID certificate and
  notarized by Apple.
- `optimize`, and `--optimize` on `notification` and `adaptive`, write path data
  in its shortest form: each command absolute or relative, whichever is shorter,
  `H` and `V` for horizontal and vertical lines, and no repeated command letters,
  unneeded separators, or leading zeros. A relative spelling is used only where
  Android's parser, adding it up in floats, reaches exactly the number the
  absolute spelling gives, so drawables render as they did with absolute path
  data. `convert` output is unchanged; `Asset::optimize` does the same in the
  Rust API.
- The experimental Rust API now boxes the analysis inside
  `Error::Incompatible`. Field access and pattern matches are unchanged; code
  that moves the analysis out needs to dereference the box.

## [0.1.0] - 2026-09-10

### Added

- Native `convert`, `check`, `inspect`, and `optimize` commands for files and
  directory trees.
- Deterministic lowering of paths, primitive shapes, local uses, inherited
  styles, affine transforms, solid fills and strokes, opacity, and fill rules.
- Conservative single-path clip support and hard white mask lowering with
  Android API requirements derived from generated output.
- Stable diagnostics, JSON reports, strict compatibility checks, and rejection
  of unsupported or lossy SVG constructs.
- A small experimental Rust API for embedding analysis and conversion during
  the `0.x` series.
- Paired Material corpus conformance, Studio Icons stress coverage, release
  packaging, and optional Android pixel-renderer verification.

[Unreleased]: https://github.com/c5inco/vdtoolkit/compare/v0.8.0...HEAD
[0.8.0]: https://github.com/c5inco/vdtoolkit/compare/v0.7.0...v0.8.0
[0.7.0]: https://github.com/c5inco/vdtoolkit/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/c5inco/vdtoolkit/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/c5inco/vdtoolkit/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/c5inco/vdtoolkit/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/c5inco/vdtoolkit/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/c5inco/vdtoolkit/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/c5inco/vdtoolkit/releases/tag/v0.1.0
