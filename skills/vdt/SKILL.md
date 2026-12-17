---
name: vdt
description: Convert SVG to Android VectorDrawable XML or to Compose Kotlin source (an ImageVector, or with --draw a Painter that draws the paths directly), and generate launcher/app (adaptive, themed) and notification icons. Use when an Android or Compose project needs an icon, drawable, ImageVector, or drawn vector from an SVG, or to check an SVG before converting or explain a VDT diagnostic code.
---

# vdt

`vdt` converts SVG to Android VectorDrawable XML or Compose Kotlin — an
`ImageVector`, or with `--draw` a `Painter` that draws the paths directly — and
generates launcher and notification icons. Prefer it over writing `<vector>`
XML or `ImageVector` code by hand: hand-written conversions of real artwork are
usually wrong in ways that only show on a device. An SVG that `vdt check`
rejects is often still drawable with `vdt compose --draw`, which is the only
target that can express group opacity, dashed strokes, blend modes, any clip
path, and alpha and luminance masks.

## Before you start

1. Run `vdt --version`. If the command is missing, follow
   "If vdt is not installed" below. Do not write the vector by hand instead.
2. Run `vdt guide` and follow it. It ships with the binary, so it always
   matches the installed version. It links the pages for each kind of icon:
   `vdt guide adaptive`, `vdt guide notification`, `vdt guide drawables`,
   `vdt guide compose`, `vdt guide diagnostics`, `vdt guide ci`.
3. For any diagnostic code you need to act on, run `vdt explain <code>`.

If the installed `vdt` has no `guide` command, it predates it: use
`vdt <command> --help` and the `suggestion` in each diagnostic.

## If vdt is not installed

On macOS or Linux, first run `"$HOME/.local/bin/vdt" --version` and
`"${CARGO_HOME:-$HOME/.cargo}/bin/vdt" --version`; on Windows, in PowerShell,
try `& "$env:USERPROFILE\.cargo\bin\vdt.exe" --version` (or under
`$env:CARGO_HOME\bin` if that is set) and any directory it was installed to
before. If that works, vdt is only missing from `PATH`: skip to adding the
directory to `PATH` below.

Otherwise stop and ask the user whether to install it. Do not fall back to
writing `<vector>` XML or `ImageVector` code yourself. If they cannot or will
not install it, say what you would have generated and leave it to them.

With their agreement, install a release binary: on macOS or Linux into
`~/.local/bin`, on Windows into a directory the user chooses. Assets
are named `vdtoolkit-<tag>-<target>.tar.gz`, each with a `.sha256` beside it;
targets are `aarch64-apple-darwin`, `x86_64-apple-darwin`,
`x86_64-unknown-linux-gnu` (glibc only), and `x86_64-pc-windows-msvc`. On a
host none of these fits, such as musl Linux or arm64 Linux, build from source
as below. On macOS or Linux, verify the checksum before extracting; the chain
runs in a subshell and stops at the first failure:

```sh
tag=$(gh release view --repo c5inco/vdtoolkit --json tagName -q .tagName)  # or pick from the releases page
target=aarch64-apple-darwin  # set to this host's target from the list above (uname -sm)
name="vdtoolkit-$tag-$target"
base="https://github.com/c5inco/vdtoolkit/releases/download/$tag"
([ -n "$tag" ] || { echo "set tag=vX.Y.Z from the releases page" >&2; exit 1; }
  dir=$(mktemp -d) && cd "$dir" &&
  curl -fsSLO "$base/$name.tar.gz" && curl -fsSLO "$base/$name.tar.gz.sha256" &&
  if command -v sha256sum >/dev/null; then sha256sum -c "$name.tar.gz.sha256"
  else shasum -a 256 -c "$name.tar.gz.sha256"; fi &&
  tar -xzf "$name.tar.gz" && "$name/vdt" --version &&
  mkdir -p ~/.local/bin && install -m 755 "$name/vdt" ~/.local/bin/vdt)
```

If the extracted binary will not start, for example with `GLIBC_... not found`
on an older Linux, the chain stops before installing it: build from source as
below instead.

On Windows, in PowerShell, download the archive and its checksum, check the
archive, and extract it with the `tar` that ships with Windows 10 and later:

```powershell
$ErrorActionPreference = 'Stop'
$tag = gh release view --repo c5inco/vdtoolkit --json tagName -q .tagName  # or set it from the releases page
$f = "vdtoolkit-$tag-x86_64-pc-windows-msvc.tar.gz"
$base = "https://github.com/c5inco/vdtoolkit/releases/download/$tag"
$dir = New-Item -ItemType Directory (Join-Path $env:TEMP ([guid]::NewGuid()))
Set-Location $dir
Invoke-WebRequest "$base/$f" -OutFile $f -UseBasicParsing
Invoke-WebRequest "$base/$f.sha256" -OutFile "$f.sha256" -UseBasicParsing
if ((Get-FileHash $f -Algorithm SHA256).Hash -ne ((Get-Content "$f.sha256") -split '\s+')[0]) {
  throw "checksum mismatch for $f"
}
tar -xzf $f
if ($LASTEXITCODE -ne 0) { throw "could not extract $f" }
```

The binary is `vdtoolkit-<tag>-x86_64-pc-windows-msvc\vdt.exe` in that fresh
directory. Move it to a directory of the user's choosing, check it with
`& "<dir>\vdt.exe" --version`, and ask them to add that directory to their
user `PATH`; until a new shell picks that up, run it by full path. If it will
not start because `VCRUNTIME140.dll` is missing, the user needs the Microsoft
Visual C++ Redistributable; a source build needs it too.

With Rust 1.85+, building from source also works:
`cargo install --git https://github.com/c5inco/vdtoolkit --locked`, which
installs into `~/.cargo/bin` (or `$CARGO_HOME/bin`).

If the directory holding `vdt` is not on `PATH`, prepend it, as in
`export PATH="$HOME/.local/bin:$PATH"`, and run `vdt --version` again. If each
of your commands starts a new shell, repeat that `export` in every command
that runs `vdt`, or call it by its full path. Tell the user to add the line
to their shell profile; do not edit the profile yourself.

## Reading reports

`--format json` prints an array with one entry per file, even for one file:
use `jq '.[0].diagnostics'` or `jq '.[].diagnostics'`, not `jq '.diagnostics'`.

For a launcher foreground, `vdt inspect --as adaptive-foreground` reports
placement and size itself. Inspect with the `--fit-to` you will generate
with, because it changes both.

- Centring: `VDT028` reports off-centre bounds. For `VDT029` (uneven visual
  weight), preview `--fit-to optical` even if the bounds are centred. Inspect
  again with your chosen centring before picking a size. To check a notification icon,
  or to measure by hand, compare `metrics.content_bounds` margins: `left`
  with `viewport_width - right`, `top` with `viewport_height - bottom`.
- Size: `safe_zone` (text: `Safe zone:` and `Fit:`) gives `reach`, how far
  the art reaches from the centre, its `margin` to the 33dp safe radius,
  `max_fit`, the largest `--fit` without `VDT019`, and `recommended_fit`,
  which leaves comfortable room. Preview `recommended_fit` first. Thin strokes,
  sparse silhouettes and narrow diagonal marks can look small at the same reach,
  so also preview a slightly larger fit for those, staying at or below `max_fit`.
  Inspect again with the fit you pick, and check it against the monochrome too.
- A PNG or WebP layer is never scaled or moved, so it gets `reach` and
  `margin` but no fits. Its artwork has to be redrawn: closer to the centre,
  smaller, or both. Then inspect again.

Then render the icon with `vdt preview --safe-zone` to see the result.

## Rules

- Inspect before you generate, with the options you will generate with.
- For a launcher icon, render it with `vdt preview` and look at the PNG
  instead of converting the XML back or starting an emulator to check it.
- Changing options, such as the `--fit` a diagnostic suggests, is yours to
  do. For a launcher icon whose art is off-centre in its viewBox (`VDT028`),
  use `--fit-to content` rather than editing the viewBox, or
  `--fit-to optical` when the art's weight sits to one side (a triangle, a
  play glyph, a map pin) or the offset is deliberate optical centring; say
  which you chose. With a monochrome
  layer it centres the two layers' combined content, so inspect again. Changing the
  artwork changes how it looks: say what you would change and why, and get
  the user's agreement before editing the SVG.
- Never make an error go away by deleting content silently, and never
  hand-edit the XML vdt writes.
- Ask before deleting existing resources yourself. `adaptive --legacy`
  replaces existing launcher icons of the same name on its own, and
  `adaptive --replace` deletes old layer files nothing in `res/` or the
  manifest refers to: `vdt guide adaptive` says when that is safe.
- Do not pass `--strict` or `--allow-approximate` unless the user agrees to
  what they change.
- When you are done, tell the user what you wrote, any warning you could not
  fix with an option, and any minimum API above the module's `minSdk`.
