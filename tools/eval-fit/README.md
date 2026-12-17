# Adaptive fit evaluation

Run `uv run tools/eval-fit/run.py` from the repository root. It builds the
working tree and the `v0.7.0` tag with Cargo, then writes comparison sheets
and `measurements.csv` to `build/eval-fit/`. If your checkout lacks the tag,
run `git fetch origin tag v0.7.0` first. [uv](https://docs.astral.sh/uv/)
supplies Python and Pillow. The evaluation needs no Android SDK or device.

Read each row of `circle.png`, `squircle.png` and `rounded-square.png` from
left to right. The numbers are `--fit` values in dp:

1. **v0.7.0** uses the old `recommended_fit` with `--fit-to content`.
2. **Content** keeps the same centering and uses the current recommendation.
3. **Guided** follows `VDT029` at `--fit 66` by inspecting again with
   `--fit-to optical` and using that placement's recommendation. Without a
   hint, the last two columns match.

`sparse.png` compares Pulse and Pencil at the current content fit, a size
halfway back to the old fit (rounded down), and the old fit. Look for a
legible stroke without crowding the rim. The midpoint is a visual experiment,
not a second recommendation.

The ten original SVGs in [fixtures](fixtures) include balanced controls and
marks with uneven weight. The script checks the expected hints at 66dp and
records them again at the chosen size. Search is deliberately borderline:
its diagonal shift can fall below 1dp at a smaller size.

The run fails if a recommendation misses its reach target, triggers `VDT019`,
or leaves a `VDT029` after following the hint. It also checks that each mask
shows the same white silhouette and that the content `max_fit` and masked
pixels at the old explicit fit still match v0.7.0. These comparisons use
`vdt preview`, not a device. Judge apparent size and balance from the sheets.
