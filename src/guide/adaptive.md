# vdt guide: launcher icons

```sh
vdt inspect logo.svg --as adaptive-foreground --fit 66 --format json
# Example: try optical centring for VDT029, then preview the recommended fit.
vdt inspect logo.svg --as adaptive-foreground --fit 66 --fit-to optical --format json
vdt preview --foreground logo.svg --background-color '#3DDC84' \
    --monochrome logo.svg --fit-to optical --fit 42 -o preview.png
vdt adaptive --foreground logo.svg --background-color '#3DDC84' \
    --monochrome logo.svg --fit-to optical --fit 42 -o app/src/main/res
```

`adaptive` writes an adaptive icon (API 26+) into a `res/` directory: the
layers as drawables, `mipmap-anydpi-v26/<name>.xml` and `<name>_round.xml`,
and, with `--legacy`, an icon for older devices. Every layer is converted
before anything is written, so a failure leaves `res/` untouched.

## Layers

- **Foreground**, exactly one: `--foreground <svg>` or
  `--foreground-image <png|webp>`. A raster foreground is copied byte for byte
  into `mipmap-nodpi/`, so it must already be drawn on the full square layer
  with its artwork inside the safe zone: `--fit` places vector artwork only.
  A JPEG is refused for this layer, because a layer with no alpha would hide
  the background; `VDT026` reports a PNG or WebP with the same problem.
- **Background**, exactly one: `--background <svg>` (art that fills the
  layer), `--background-color <#RRGGBB>` (a flat color), or
  `--background-image <png|webp|jpg>` (a photo, a render, anything that is not
  an SVG). A background image is copied byte for byte into `mipmap-nodpi/` and
  never resampled; `VDT024`, `VDT025`, and `VDT020` report one that is not
  square, too small, or not fully opaque.
- **Monochrome**, optional: `--monochrome <svg>` or `--monochrome-image`. This
  is the layer Android 13+ tints for themed icons. Without it, themed
  launchers show the icon untinted, so recommend it. Pass the foreground again
  when the logo reads well as a single-color silhouette. Android tints the
  layer by alpha only, so a mark drawn on an opaque plate or tile becomes a
  solid tinted shape: it needs a version without the plate, which is an
  artwork change to raise with the user.

## Fitting the foreground: `--fit`

`--fit` is the square, in dp, that foreground and monochrome vector art is
scaled to, centered on the 108dp layer.

- Keep the default 108 only when the SVG was drawn on the full 108dp adaptive
  layer with its padding built in. Inspect it anyway: `safe_zone` says
  whether that padding is enough.
- Otherwise inspect at 66. Choose centring before size: if `VDT029` reports
  uneven weight, try `--fit-to optical` first. Inspect again with the chosen
  `--fit-to`, because it changes the fit advice.
- Read `safe_zone` in the JSON (`Safe zone:` and
  `Fit:` in text). A launcher mask is a *circle* 72dp across, so what matters
  is how far the painted pixels reach from the centre, not the box:
  - `reach` is how far the furthest painted pixel sits from the centre, in
    dp, and `margin` is 33 minus that: how far inside the safe circle the art
    is, negative when it is past it.
  - `max_fit` is the largest whole-dp `--fit` with no `VDT019`, measured by
    rendering the layer: it passes and one dp more does not (or it is 108).
    It is a ceiling, not a target.
  - `recommended_fit` is the largest fit that keeps the art within
    `recommended_reach`, 26dp. This leaves 7dp inside the safe circle and
    10dp to the circular mask edge. It is a starting point, not an Android
    rule. Preview it before generating. If the mark looks crowded or small,
    compare a nearby size under the masks and inspect the fit you choose.
    Thin strokes, sparse silhouettes and narrow diagonal marks can look
    smaller than solid marks at the same reach. For those, also preview a
    slightly larger `--fit`, staying at or below `max_fit`.
- Shape decides the numbers. A round mark filling its box can take
  `--fit 66` (recommended about 51). A mark drawn into the corners of its box
  tops out at about 47, because the corners of a 66dp box sit 46.7dp from the
  centre (recommended about 37).
- `VDT019` is a warning past 36dp (clipped by a circular mask) and a note past
  33dp (outside the radius Android asks key content to stay inside), with half
  a dp of tolerance for antialiased edges, so `margin` can be slightly
  negative without a finding. Its suggestion names `max_fit` and
  `recommended_fit` when they exist. Inspect and preview the new fit.
- `adaptive` applies one `--fit` to the foreground and the monochrome layer.
  When they are different SVGs, start with the smaller of their individual
  recommendations. Preview both together before generating: `content` and
  `optical` use a shared placement that can change both layers' reach.
  Check the combined preview for `VDT019` and adjust the fit if needed.
- `safe_zone` is omitted when nothing is painted. A raster foreground
  reports `reach`, `margin` and `recommended_reach` but no fits: vdt never
  rescales it. Redraw the art until there is no `VDT019` (`reach` below
  about 33.5), and aim for `recommended_reach` for the same comfortable room.
- For SVG art, `recommended_fit` is missing when even `--fit 1` reaches past
  26dp, and both are missing when not even `--fit 1` passes. With the
  `adaptive` and `inspect` fits, paint past the viewBox is hidden, so neither
  happens.

## Off-centre art: `--fit-to content`

By default `--fit` scales and centres the SVG's *viewBox*, so art drawn
off-centre in its viewBox stays off-centre on the device. `VDT028` reports
that, naming the offset. `--fit-to content` scales and centres the *painted
content* instead: the bounds of what it paints, limited to the viewBox, go
into the `--fit` square, centred on the layer. Paint a clip or mask hides
does not count. Do not shift the viewBox by hand.

- `--fit` then sizes the content, not the viewBox, so padding the SVG drew
  around the art no longer counts. Inspect again with `--fit-to content`
  and follow `VDT019`.
- The foreground and monochrome share one placement, centred on the union of
  both layers' content, so they stay aligned. When their content differs,
  inspecting one alone places it differently, possibly much smaller or
  larger, so read the `VDT019` that `adaptive` prints for the shared
  placement.
- Paint outside the viewBox stays hidden, as it is in the SVG. The content
  measured is what the SVG shows, so the layer shows exactly that, centred.
- A small offset can be deliberate optical centring, such as a play triangle
  nudged right. Keep the default then, or use `--fit-to optical`, which
  centres optically by itself.
- The background always places its viewBox.
- It needs the foreground and any monochrome layer as SVGs: a raster layer
  is copied unchanged, so it could not move to stay aligned.

## Weight to one side: `--fit-to optical`

`VDT029` names the heavier side and how far optical centring moves the
bounds compared with `--fit-to content` at the same fit. For example, a
top-heavy mark moves down. The note can appear even when `VDT028` does not:
the bounds can be centred while most of the paint sits above the centre.

Centring the bounds is not what the eye sees for a shape whose weight sits
to one side: a triangle with its apex up looks low, a play triangle looks
left, and a map pin looks high. `--fit-to optical` places the content as
`content` does, then moves it halfway from the centre of its bounds toward
the centre of its painted area. Centring the painted area itself overcorrects:
the triangle then looks high.

- The painted area counts each pixel by its alpha, so a half-transparent
  shape or an antialiased edge weighs less than solid paint, and holes weigh
  nothing. Colour does not count; the launcher's background and theme are
  unknown, and a monochrome layer has only alpha.
- Symmetric art does not move: its painted area is centred in its bounds.
- The art stays inside the `--fit` square. When the shift would push it past
  an edge, it is scaled down until it fits, so it can come out a little
  smaller than under `content` (about 10% for an upright triangle). A shape
  narrower than the square on the axis it shifts along, such as a play
  triangle, uses that room first and keeps its size. `VDT019` measures the
  shifted art, so inspect with `--fit-to optical` and follow it.
- With a monochrome layer the two share one placement: the union of their
  content, shifted toward the mean of their painted centres, each layer
  counting once.
- The same rules as `content` apply otherwise: SVG layers only, paint past
  the viewBox hidden, and the background placed by its viewBox.

## See it: `preview`

`preview` renders the icon to one PNG contact sheet: the whole 108dp layer
with what masks cut away shaded, the icon under a circle, a squircle, and a
rounded square, and the themed icon when there is a monochrome layer. Look at
it before and after generating instead of guessing from numbers.

```sh
vdt preview --foreground logo.svg --background-color '#3DDC84' \
    --monochrome logo.svg --fit 66 --safe-zone -o preview.png
vdt preview --res app/src/main/res --safe-zone -o preview.png
```

It takes the same layer flags, `--fit`, and `--fit-to` as `adaptive`, so you
can try fits without writing into `res/`. `--res` reads `mipmap-anydpi-v26/<name>.xml` and
what it refers to instead, which also previews an icon Android Studio wrote;
`--name` picks another icon, such as `ic_launcher_round`. `--safe-zone`
outlines the 66dp circle key content belongs inside. Check that the mark is
centred, that nothing important is cut by the squircle or the rounded square,
and that the themed tile reads as a silhouette. Show the sheet to the user.

## Fitting a background SVG: `--background-fit`

`cover`, the default, fills the layer and crops whatever overflows. That is
what a background wants, because Android masks and shifts the layer and
anything it does not reach shows through. `VDT023` says how much was cropped;
repeat it to the user. Use `contain` only when the user says the whole
background must stay visible: it letterboxes non-square art and earns
warning `VDT020`.

## Older devices: `--legacy`

Pass `--legacy` when the module's `minSdk` is below 26. It writes the
background and foreground under a circular mask as a vector in `mipmap/`, or,
when the art needs API 24, a vector in `mipmap-anydpi-v24/` plus lossless
WebPs in `mipmap-mdpi/` through `mipmap-xxxhdpi/`. `--legacy` is refused with
`--foreground-image` and `--background-image`.

## Existing launcher icons

`--name` defaults to `ic_launcher`. Before generating, list
`res/mipmap-*/<name>.*` and `res/mipmap-*/<name>_round.*`. A new project
template leaves bitmaps such as `mipmap-hdpi/ic_launcher.webp`.

- With `--legacy`, vdt replaces every other version of `<name>` and
  `<name>_round` in the `mipmap-*` folders, deleting each one and printing
  `removed stale resource` for it: on devices below API 26 a density-specific
  bitmap would otherwise outrank the legacy icon vdt writes. That is what you
  want for template placeholders. If they could be the user's real icon and
  the project is not under version control, ask first, or pass a new `--name`
  and point the manifest at it, which leaves them in place.
- Without `--legacy`, vdt leaves them, and devices below API 26 keep showing
  them. Tell the user, and ask before deleting them.
- vdt overwrites its own files from an earlier run in place, and names any
  layer file it no longer uses in a `note:` without deleting it, such as the
  template's `drawable/ic_launcher_foreground.xml` once the new layer is in
  `drawable-anydpi/`. `--replace` deletes them.

## Removing old layers: `--replace`

Pass `--replace` to delete the files named in those notes instead. The check
is conservative and text-based, and it reads only the XML files in `res/` and
the `AndroidManifest.xml` beside `res/`. vdt deletes a file only when none of
them, other than the files this run writes, contains a reference to it:
`@drawable/<name>`, `@mipmap/<name>`, or `@color/<name>` (also with a package,
as `@com.example:color/<name>`), or `R.drawable.<name>`. It decides everything
before it writes, then prints `removed unused resource <file>: <reason>` for
each file it deletes and `note: kept <file>, which the icon no longer uses,
because <reason>` for each it leaves. A file also stays when:

- another version of the resource stays, such as one in `values-night/`, and
  vdt writes no version of it: removing one version can leave devices that
  match no other without it
- it is a values file that holds anything besides the one color
- it is or lies in a symbolic link, there is no `AndroidManifest.xml` beside
  `res/`, or vdt cannot read a file it needs to search
- another leftover refers to it

vdt does not read Kotlin or Java code, build scripts, or other source sets
such as `src/debug/`. A deleted layer that one of those names fails the next
build: search for the names first, or build afterwards and restore the file
from version control. Without `--replace`, vdt deletes none of these files.

## Wire it up

The `<application>` element in `AndroidManifest.xml` needs
`android:icon="@mipmap/ic_launcher"` and
`android:roundIcon="@mipmap/ic_launcher_round"`, using `--name` if you changed
it. Add `roundIcon` if it is missing.
