# vdtoolkit

Turn SVGs into Android assets without Android Studio, the Android SDK, Gradle, or a JVM. `vdt` is a native CLI that converts SVGs to VectorDrawable XML or Compose Kotlin (an `ImageVector`, or a `Painter` that draws the paths), generates adaptive launcher and notification icons, optimizes path and coordinate precision, and checks SVG compatibility. The same converter also runs as WebAssembly in a local Figma plugin.

Output is deterministic across machines, and anything VectorDrawable cannot render faithfully is rejected with a diagnostic code instead of silently approximated.

## Install

> **Note:** `vdtoolkit` is not published to crates.io yet. Use a prebuilt binary from [Releases](https://github.com/c5inco/vdtoolkit/releases) (macOS on Apple Silicon, Linux, Windows) or install from source with Rust 1.85+.

On Linux x86-64, the v0.7.0 and v0.8.0 binaries require glibc 2.43. Newer builds target glibc 2.35 (Ubuntu 22.04) or later. Check with `getconf GNU_LIBC_VERSION`. For older glibc or musl, build from source:

```sh
cargo install --git https://github.com/c5inco/vdtoolkit --locked
# or from a local clone:
cargo install --path . --locked
```

The package is `vdtoolkit` and the installed command is `vdt` (released as `svg2vd` in v0.1.0).

## Usage

```sh
vdt icon.svg -o ic_icon.xml                           # shorthand for `convert`
vdt convert icons/ -o res/drawable-anydpi/            # directories work; tree is preserved
vdt check icon.svg                                    # is it convertible? (no output written)
vdt inspect icon.svg --format json                    # diagnostics, min API, metrics
vdt inspect bell.svg --as notification --format json  # would it make a good notification icon?
vdt optimize icon.svg -o ic_icon.xml                  # shorter numbers and path data, same rendering
vdt adaptive --foreground fg.svg --background-color '#3DDC84' -o app/src/main/res
vdt adaptive --foreground fg.svg --background-image hero.webp -o app/src/main/res
vdt preview --res app/src/main/res --safe-zone -o preview.png   # see it under launcher masks
vdt notification bell.svg -o res/drawable-anydpi/ic_stat_bell.xml
vdt convert icon.svg --pretty                         # indented XML instead of single-line compact
vdt compose icon.svg --package com.example.icons -o Icons/Icon.kt
```

| Command | What it does |
| --- | --- |
| `convert` | Write VectorDrawable XML. Directory input requires `-o`. |
| `check` | Report compatibility only. |
| `inspect` | Report compatibility, diagnostics, minimum Android API, content bounds, and metrics. |
| `optimize` | Convert, then shorten numbers and path data where it cannot change rendering. |
| `adaptive` | Generate an adaptive launcher icon and its layer drawables into a `res/` directory. |
| `preview` | Render an adaptive launcher icon to a PNG contact sheet: the whole layer, the circle, squircle, and rounded-square masks, and the themed icon. |
| `notification` | Convert to a white 24dp notification icon drawable. |
| `compose` | Convert to Compose Kotlin source, as an `ImageVector` or with `--draw` a `Painter` that draws the paths. Directory input requires `-o`. |

Every command except `adaptive` and `preview` accepts a file or a directory (failed files in a directory are reported on stderr while remaining files continue).

- `--format json`: emit a stable report with diagnostic codes for CI.
- `--strict`: accept only inputs that need zero normalization (`exact`).
- `--allow-approximate`: accept constructs VectorDrawable cannot draw exactly (such as an off-center radial gradient focal point) with a warning.
- `--pretty`: format XML across lines instead of the default single-line output.

Output filenames are normalized to valid Android resource names (`lowercase_with_underscores`, prefixed with `ic_` if starting with a digit or matching a Java keyword, and symbols like `+` or `#` expanded to `plus`/`sharp`). Colliding output names in a directory fail rather than overwriting.

`convert` and `optimize` keep the SVG's `width` and `height` in `dp` (or use `viewBox` dimensions, defaulting to `24dp` when a keyless `viewBox` exceeds 200 units, as in Material Symbols). Pass `--size <dp>` to scale the longer side while preserving aspect ratio:

```sh
vdt convert hero.svg --size 24 -o res/drawable-anydpi/ic_hero.xml
```

Pass `--as <notification|adaptive-foreground|adaptive-background>` (plus `--fit`, `--fit-to`, or `--background-fit`) to `check` or `inspect` to run icon-specific placement and compatibility checks without writing files. Adaptive layer inspection also accepts PNG, WebP, and (for backgrounds) JPEG files:

```sh
vdt inspect icons/ --as notification --format json
vdt check logo.svg --as adaptive-foreground --fit 66
vdt inspect fg.webp --as adaptive-foreground --format json
vdt inspect hero.svg --as adaptive-background --background-fit contain
```

| Exit code | Meaning |
| --- | --- |
| 0 | Every input converted, or is convertible. |
| 1 | At least one file was malformed, unreadable, or failed to convert. |
| 2 | `check`/`inspect` only: at least one input is incompatible. |

### Notification icons

Android draws status bar and notification icons from the alpha channel alone, so `notification` flattens fills and strokes to white, keeps opacity, and places artwork onto a 24dp canvas (uniform-opacity gradients flatten to solid white on API 21; alpha-fading gradients keep white stops).

```sh
vdt notification bell.svg -o res/drawable-anydpi/ic_stat_bell.xml
vdt notification icons/ --fit 20 -o res/drawable-anydpi/
```

| Option | Meaning |
| --- | --- |
| `--fit <dp>` | Centered square that artwork is scaled to fit on the 24dp canvas (default `24`; use `20` for edge-to-edge artwork to leave 2dp system-icon padding). |
| `--optimize` | Shorten numbers and path data after fitting. |
| `--strict` | Reject input that needs normalization or approximation. |

| Code | Meaning |
| --- | --- |
| `VDT021` | Note naming colors and gradients flattened to white. |
| `VDT017` | Warning: artwork paints almost the entire canvas and will tint into a solid square rather than a silhouette. |
| `VDT018` | Warning: artwork has no painted content. |

Reference the drawable with `setSmallIcon(R.drawable.ic_stat_bell)`.

### Adaptive icons

`adaptive` converts layer SVGs into 108dp VectorDrawables (or copies raster layers into `mipmap-nodpi/`) and writes `mipmap-anydpi-v26/<name>.xml` and `<name>_round.xml`. Reference them in `AndroidManifest.xml` with `android:icon="@mipmap/<name>"` and `android:roundIcon="@mipmap/<name>_round"`.

Choose centering before size. If `inspect` reports `VDT029`, try optical centering and read the new `recommended_fit`. This example assumes 42dp. Substitute your result, check `preview.png` under each mask, then generate with the same settings.

```sh
vdt inspect logo.svg --as adaptive-foreground --fit 66
vdt inspect logo.svg --as adaptive-foreground --fit 66 --fit-to optical
vdt preview --foreground logo.svg --background bg.svg --monochrome logo.svg \
    --fit-to optical --fit 42 -o preview.png
vdt adaptive --foreground logo.svg --background bg.svg --monochrome logo.svg \
    --fit-to optical --fit 42 --name ic_launcher -o app/src/main/res
```

| Option | Meaning |
| --- | --- |
| `--foreground <svg>` or `--foreground-image <png\|webp>` | Required foreground layer. Raster layers are copied unchanged into `mipmap-nodpi/` without resampling (JPEGs and `--legacy` are rejected). |
| `--background <svg>`, `--background-color <#RRGGBB>`, or `--background-image <png\|webp\|jpg>` | Required background layer (vector drawable, color resource, or raster image in `mipmap-nodpi/`). Animated WebPs and `--legacy` with raster backgrounds are rejected. |
| `--background-fit cover\|contain` | How a background SVG scales onto the 108dp layer (`cover` by default so non-square art fills every edge; `contain` letterboxes). |
| `--monochrome <svg>` or `--monochrome-image <png\|webp>` | Optional monochrome layer for Android 13+ themed icons. |
| `--fit <dp>` | Centered square that *vector* foreground and monochrome artwork is scaled to fit on the 108dp layer (default `108`). Circular launcher masks show a 36dp radius, so a round mark can fill `66` while a full-bleed square mark needs ~`47`. `inspect --as adaptive-foreground` reports the content's reach and margin, the largest fit without `VDT019`, and a heuristic recommended fit. |
| `--fit-to viewbox\|content\|optical` | What `--fit` scales and centers: the SVG's viewBox (default) or its painted content, for art drawn off-center in its viewBox. `optical` places the content like `content`, then moves it halfway toward the center of its painted area (alpha-weighted), so a triangle, play glyph, or map pin whose weight sits to one side looks centered; symmetric art does not move, and art the shift would push out of the `--fit` square is scaled down to stay inside. Under `content` and `optical` the foreground and monochrome share one placement, centered on the union of their content, and paint past the viewBox stays hidden. Both need the foreground and any monochrome layer as SVGs, since a raster layer cannot be moved to match. |
| `--name <name>` | Resource name (`ic_launcher` by default). |
| `--legacy` | Also write a pre-API 26 48dp icon (`mipmap/<name>.xml`, or `mipmap-anydpi-v24/` plus density WebPs for API 21–23 when the vector uses API 24 features), removing conflicting legacy mipmap files. |
| `--replace` | Delete old layer files the icon no longer uses, such as the template's `drawable/ic_launcher_foreground.xml`, when a text search of `res/` XML and the manifest finds no reference to them. Reports each file removed or kept, and why. |
| `--optimize` | Shorten numbers and path data in generated vectors after fitting. |

| Code | Meaning |
| --- | --- |
| `VDT019` | Foreground/monochrome painted pixels extend past the 33dp keyline radius (note) or 36dp circular mask radius (warning); names the largest `--fit` that brings it inside and a smaller recommended one. |
| `VDT020` | Warning: background leaves part of the 108dp layer unpainted. |
| `VDT023` | Note: non-square background SVG was cropped by `--background-fit cover` (with crop percentage). |
| `VDT024` | Warning: raster layer image is not square and will be stretched by Android. |
| `VDT025` | Raster layer image differs from the 432px xxxhdpi target (warning when smaller, note when larger). |
| `VDT026` | Warning: `--foreground-image` has no transparent pixels and hides the background layer. |
| `VDT028` | Note: foreground/monochrome content is more than 1dp off the layer's center because the art is off-center in its viewBox; suggests `--fit-to content`, or `--fit-to optical` for art whose weight sits to one side. |
| `VDT029` | Note: uneven visual weight. Reports how far `--fit-to optical` shifts the bounds compared with `content` when the shift exceeds 1dp. Preview the centering before choosing a size. |

Every layer is validated before any file is written, leaving the output directory untouched on error.

#### Previewing a launcher icon

`preview` renders the icon the way launchers show it, as one PNG contact sheet: the whole 108dp layer with what masks cut away shaded, the icon under the circle, squircle, and rounded-square masks AOSP ships, and, with a monochrome layer, the themed icon Android 13+ tints. It takes the same layer flags as `adaptive` (`--foreground`, `--background`, `--background-color`, `--monochrome`, the `-image` variants, `--fit`, `--fit-to`, `--background-fit`), or reads an icon already in a `res/` directory with `--res`, including one Android Studio wrote. `--safe-zone` outlines the 66dp circle on every tile and `--size` sets the pixels across each masked icon (192 by default).

```sh
vdt preview --foreground logo.svg --background-color '#3DDC84' --monochrome logo.svg \
    --fit 66 --safe-zone -o preview.png
vdt preview --res app/src/main/res --name ic_launcher_round -o preview.png
```

[Run the adaptive fit evaluation](tools/eval-fit) to compare spacing and optical centering with v0.7.0 across ten marks and three launcher masks.

### Compose Kotlin

`compose` writes Kotlin that draws the SVG instead of a drawable. By default it builds a Compose `ImageVector`, in the shape the Vector Asset importer and the material-icons generator emit: `public val <Name>: ImageVector` over a private backing field.

```sh
vdt compose icon.svg --package com.example.icons -o src/main/java/com/example/icons/Icon.kt
vdt compose icons/ --package com.example.icons -o src/main/java/com/example/icons/
vdt compose icon.svg --package com.example.icons --size 24 --optimize
```

| Option | Meaning |
| --- | --- |
| `--name <Name>` | Kotlin name of the property, and of the file written for a single input. Defaults to the file name in PascalCase. |
| `--package <package>` | `package` line of the generated file. Without it the property lands in the default package, which no other package can import. |
| `--size <dp>` | Same as `convert`: the longer side is that size and the aspect ratio is kept. |
| `--optimize` | Shorten numbers where it cannot change rendering, as `optimize` does. |
| `--strict`, `--allow-approximate` | Same as `convert`. |
| `--draw` | Write a `Painter` that draws the artwork's paths directly, instead of an `ImageVector`. |

The file name and the property are the same name: the SVG's file name in PascalCase, so `arrow-left.svg` becomes `ArrowLeft.kt` containing `ArrowLeft`. Load it with `Image(painter = rememberVectorPainter(Icon), ...)`; `Icon(imageVector = Icon)` tints it with `LocalContentColor` unless it is passed `tint = Color.Unspecified`.

Compose draws the vector itself, so nothing here follows the VectorDrawable output format: a gradient, an even-odd fill, or a clip path needs no Android API level, and `minimum_api` and the `VDT004` note do not describe this output. Compose needs `minSdk` 23. A drawing with more than a thousand commands is written as path data strings, so long paths do not push the generated getter past the JVM's 64 KB method limit; every path is still one statement in it, and a few hundred gradient-filled paths can exceed the limit and fail to compile. What an `ImageVector` can express is as limited as a drawable in every way that concerns artwork, so the same SVGs convert and the same ones are rejected. [docs/benchmarks.md](docs/benchmarks.md) compares the output with other SVG-to-`ImageVector` converters.

`--draw` writes the target that lifts those limits, because it does not go through a vector model at all. It emits a `Painter` subclass behind a `@Composable` factory — the shape `rememberVectorPainter` has — that draws the paths with `DrawScope`, and it is the only target that can express a group's opacity composited as one layer, a dashed stroke, a blend mode, a clip path that is not one nonzero path, and an alpha or luminance mask. A drawing that blends is composited in a layer of its own first, so a blend mode reaches the artwork's own backdrop and not whatever is behind the icon. One thing it needs an API level for: below API 29 Compose has only Android's `PorterDuff` modes, and paints the group normally for every mode `PorterDuff` has no equivalent for — every `mix-blend-mode` except `normal`, `screen`, `overlay`, `darken`, and `lighten` — so `minimum_api` is 29 for such a drawing and `compose --draw` prints a `VDT004` note saying so. It inlines its blocks the way Kotlin inlines `apply { }`, so it estimates the bytecode its statements compile to — a gradient brush or a layer costs several times a plain `Color` — and rejects with `VDT027` a drawing whose estimate passes 60,000 bytes, below the JVM's 64 KB method limit, or that expands past a million path commands, rather than write one that does not compile.

```sh
vdt compose --draw icon.svg --package com.example.icons -o src/main/java/com/example/icons/Icon.kt
```

```kotlin
@Composable
public fun rememberIcon(): Painter {
    val density = LocalDensity.current
    return remember(density) { IconPainter(density) }
}

private class IconPainter(private val density: Density) : Painter() {
    override val intrinsicSize: Size = with(density) {
        Size(24.dp.toPx(), 24.dp.toPx())
    }

    override fun DrawScope.onDraw() {
        scale(size.width / 24f, size.height / 24f, pivot = Offset.Zero) {
            clipRect(0f, 0f, 24f, 24f) {
                drawPath(path = ..., color = Color(0xFF3DDC84))
            }
        }
    }
}
```

Use `Icon(painter = rememberIcon())`, which tints it with `LocalContentColor` unless it is passed `tint = Color.Unspecified`. A `Painter` is what keeps that call site the same as the `ImageVector` target's, and `rememberIcon()` is what makes the intrinsic size right, because a `Painter` reports its size in pixels and the only density a non-composable declaration can see is none. The painter rebuilds its paths every time it draws, where a `VectorPainter` caches a bitmap, so keep an icon on the `ImageVector` target when nothing needs the extra features. `--draw` still rejects what neither target can draw, with or without `--allow-approximate`, including a pattern, an SVG filter, animation, text that is not outlined, a non-scaling stroke, a `miter-clip` join, a stroke painted before its fill, a non-uniform scale on a stroked path, an elliptical radial gradient on a stroke, a `<clipPath>` whose contents carry their own clip path, mask, filter, blend mode, or image, and a mask applied to another mask. A radial gradient with an off-center focal point or a focal radius is rejected unless `--allow-approximate` centers it. A luminance mask kept as a layer draws its content twice, so nested masks multiply what the painter draws, and a few levels of them can reach that `VDT027` limit. Where a mask is drawn as a clip, each of the masked group's shapes is clipped on its own, so where two of them overlap on a partly covered edge that edge comes out slightly darker than the SVG's. `vdt guide compose` has the details.

## Example

```xml
<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">
  <path d="M12 2L2 22h20z" fill="#3DDC84"/>
</svg>
```

becomes, with `--pretty` (by default the same XML is written on one line):

```xml
<?xml version="1.0" encoding="utf-8"?>
<vector xmlns:android="http://schemas.android.com/apk/res/android"
    android:width="24dp"
    android:height="24dp"
    android:viewportWidth="24"
    android:viewportHeight="24">
    <path
        android:pathData="M12,2 L2,22 L22,22 Z"
        android:fillColor="#3DDC84"
        />
</vector>
```

## What converts

| Supported | Rejected |
| --- | --- |
| Paths and basic shapes | Patterns |
| `width`/`height` and `viewBox` | Text, images, filters, animation |
| `<use>`, `<defs>`, inherited CSS styles | DTDs, entity declarations, external references |
| Nested affine transforms (flattened into geometry) | Strokes under non-uniform scale or skew |
| Solid fills, fill opacity, fill rules | Alpha or grayscale masks, even-odd or multi-path clips |
| Wide-gamut `color()` values, resolved to the sRGB they render as (`VDT022`) | Color spaces that are not Display P3, sRGB, or linear sRGB |
| Linear gradients and circular, elliptical, and rotated radial gradients, including stop opacity and spread methods | Radial gradients with a focal radius; strokes painted with an elliptical gradient |
| Radial gradients with an off-center focal point, centered under `--allow-approximate` | |
| Solid strokes: opacity, width, caps, joins | Nested effects or paint effects inside `<clipPath>`/`<mask>` |
| Single-path clips and hard white single-shape masks (lowered to clips) | |

Elements may be nested at most 200 levels deep, counting the root `<svg>`; deeper input is rejected with an error rather than risking a stack overflow. References count toward the same limit: a `<use>`, or a `url()` reference to a mask, clip path, filter, pattern, marker, or gradient, adds the depth of its target at the point of use plus one level for the reference itself, and references that form a cycle are rejected.

References are also bounded by what they expand to, before anything expands them. A `<use>` copies its target, and a mask, clip path, filter, pattern, or marker is built again for each element that points at it, so content referenced twice per level doubles per level and a file of a few kilobytes can ask for gigabytes of memory. An SVG whose references and stylesheet rules add more than 250,000 elements to what it writes out — counting every 32 bytes of copied attribute or stylesheet text as one more — is rejected with an error. Artwork that reuses a symbol a few thousand times is far below that; flatten the references in artwork that is not.

`inspect` reports `exact`, `exact_with_normalization`, `approximate`, or `unsupported`. Plain paths and a single clip target API 21; multiple clips, `android:fillType`, or inline `aapt` gradients raise the minimum to API 24 (`VDT004`). See [docs/research.md](docs/research.md) for renderer details.

## Using with AI agents

`vdt guide` prints the workflow and a page for each kind of icon (`adaptive`, `notification`, `drawables`, `compose`, `diagnostics`, `ci`); `vdt explain VDT019` explains a diagnostic code, and `vdt explain` lists them all. The guidance is compiled into the binary, so it always matches the installed version and any agent with a shell can read it.

[`skills/vdt/SKILL.md`](skills/vdt/SKILL.md) is a short agent skill: it tells agents to use `vdt` instead of writing VectorDrawable XML by hand, points them at `vdt guide`, and sets the rules (inspect first; ask before changing artwork or deleting resources). [tools/eval-guide](tools/eval-guide) compares agents using the guide with agents using the longer skill it replaced.

## WebAssembly and Figma

`bindings/wasm` provides browser `wasm-bindgen` bindings used by the local Figma plugin in `figma-plugin/`. In Dev Mode it shows VectorDrawable XML for a selection; in Design Mode it batch-inspects and exports layers as drawables or 24dp notification icons. See [docs/figma-codegen.md](docs/figma-codegen.md).

## Development

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Behavior is checked against AOSP's `Svg2Vector` ([docs/research.md](docs/research.md)); see [docs/v1-acceptance.md](docs/v1-acceptance.md) for the Android renderer harness and [docs/releasing.md](docs/releasing.md) for the release checklist. When a command, flag, or diagnostic changes, update [src/guide/](src/guide) and [skills/vdt/SKILL.md](skills/vdt/SKILL.md); `cargo test` fails while either names a command or flag `vdt` lacks, or a diagnostic code has no `vdt explain` entry.

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at
your option.
