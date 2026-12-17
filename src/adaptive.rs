//! Adaptive launcher icon resources built from converted layer drawables.

use std::fmt::Write;

use serde::Serialize;

use crate::analysis::{Bounds, Diagnostic, DiagnosticCode, Severity};
use crate::vector::{
    ClipOp, Color, FillRule, LineCap, LineJoin, Paint, PathCommand, PathData, VectorClip,
    VectorDrawable, VectorGroup, VectorNode, VectorPath,
};

/// Edge length in dp of every adaptive icon layer.
pub const ADAPTIVE_ICON_SIZE: f32 = 108.0;

/// Edge length in dp of the square that is never masked away by launchers.
pub const ADAPTIVE_ICON_SAFE_ZONE: f32 = 66.0;

/// Diameter in dp of the circular area launchers show; the outer 18dp on each
/// side is reserved for masks and effects.
pub const ADAPTIVE_ICON_VISIBLE_DIAMETER: f32 = 72.0;

/// Radius in dp of the largest circle a launcher mask can show: the 72dp
/// visible window taken as a circle. Painted content past this is clipped.
pub const ADAPTIVE_ICON_MASK_RADIUS: f32 = ADAPTIVE_ICON_VISIBLE_DIAMETER / 2.0;

/// Radius in dp of the circle Android asks key content to stay inside, which
/// leaves room for masks that are not circles and for OEM variation.
pub const ADAPTIVE_ICON_SAFE_RADIUS: f32 = ADAPTIVE_ICON_SAFE_ZONE / 2.0;

/// Alpha above which a pixel counts as painted. An antialiased edge fades out
/// over a pixel or two, and a pixel this faint is not artwork anyone can see.
pub(crate) const PAINTED_ALPHA: u8 = 8;

/// How far past a radius painted content may reach before it is worth
/// reporting, in dp. An antialiased edge fades out past the shape it draws,
/// and a fraction of a dp is not the clipping these findings are about.
const REACH_TOLERANCE: f32 = 0.5;

/// The furthest painted content may reach from the centre without a `VDT019`
/// finding, in dp.
const SAFE_REACH: f32 = ADAPTIVE_ICON_SAFE_RADIUS + REACH_TOLERANCE;

/// Radius in dp that the recommended fit aims painted content at.
///
/// This heuristic leaves 10dp to the circular mask, even at the corners of
/// a wide mark. A round mark comes out about 52dp across, inside the 48–66dp
/// Android suggests for a logo.
pub const ADAPTIVE_ICON_RECOMMENDED_REACH: f32 = 26.0;

/// Where painted content sits relative to the circle Android asks key content
/// of an adaptive foreground or monochrome layer to stay inside.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub struct SafeZone {
    /// How far the furthest painted pixel reaches from the layer's centre, in
    /// dp, to a tenth.
    pub reach: f32,
    /// [`ADAPTIVE_ICON_SAFE_RADIUS`] minus [`SafeZone::reach`], in dp:
    /// positive when the content is inside the safe circle, negative when it
    /// reaches past it.
    pub margin: f32,
    /// The largest whole-dp `--fit` at which the content reaches no further
    /// than `VDT019` allows: rendering the layer shows it passes and one dp
    /// more does not, or it is 108, the full layer. `None` for a raster layer, which vdt cannot rescale, and
    /// when not even `--fit 1` passes, which only a [`FitTo::Region`] fit
    /// away from the content can cause.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_fit: Option<f32>,
    /// The largest whole-dp `--fit` at which the content reaches no further
    /// than [`SafeZone::recommended_reach`]. A heuristic for a comfortable
    /// size, never larger than [`SafeZone::max_fit`]. `None` when
    /// [`SafeZone::max_fit`] is, or when not even `--fit 1` keeps the content
    /// that close.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recommended_fit: Option<f32>,
    /// The radius in dp the recommendation aims at,
    /// [`ADAPTIVE_ICON_RECOMMENDED_REACH`].
    pub recommended_reach: f32,
}

impl SafeZone {
    /// The reach and margin of content reaching `reach` dp from the centre,
    /// with no fit advice.
    pub(crate) fn measured(reach: f32) -> Self {
        // Margin is taken from the rounded reach so the two always add up to
        // the safe radius, and `+ 0.0` turns a rounded -0.0 into 0.0.
        let tenth = |value: f32| (value * 10.0).round() / 10.0 + 0.0;
        let reach = tenth(reach);
        Self {
            reach,
            margin: tenth(ADAPTIVE_ICON_SAFE_RADIUS - reach),
            max_fit: None,
            recommended_fit: None,
            recommended_reach: ADAPTIVE_ICON_RECOMMENDED_REACH,
        }
    }

    /// Reach, margin, and fit advice for content reaching `reach` dp on a
    /// layer `fit_square` has already placed at `fit` dp.
    pub(crate) fn of_fitted(fitted: &VectorDrawable, fit: f32, reach: f32) -> Self {
        let max_fit = largest_fit(fitted, fit, reach, SAFE_REACH);
        let recommended_fit = largest_fit(fitted, fit, reach, ADAPTIVE_ICON_RECOMMENDED_REACH);
        Self {
            max_fit,
            recommended_fit: max_fit.and_then(|max| recommended_fit.map(|fit| fit.min(max))),
            ..Self::measured(reach)
        }
    }
}

/// How far painted content of a 108dp layer reaches from its centre, in dp,
/// or `None` when nothing is painted.
///
/// The layer is rendered and measured pixel by pixel, because a launcher mask
/// is a circle and a bounding box cannot answer a question about distance
/// from the centre: the corners of a box are further out than the artwork
/// inside it.
pub(crate) fn painted_reach(drawable: &VectorDrawable) -> Option<f32> {
    let size = crate::bitmap::ADAPTIVE_ICON_MAX_PIXELS;
    let pixmap = crate::render::render(drawable, size, size)?;
    pixmap
        .pixels()
        .iter()
        .enumerate()
        .filter(|(_, pixel)| pixel.alpha() > PAINTED_ALPHA)
        .map(|(index, _)| {
            let index = index as u32;
            reach_dp(index % size, index / size, size, size)
        })
        .reduce(f32::max)
}

/// The largest whole-dp fit, up to the full layer, at which the content of a
/// layer placed at `fit` dp, now reaching `reach` dp, reaches no further than
/// `limit` dp, or `None` when not even a fit of 1dp does.
///
/// Reach grows almost in proportion to the fit, so the proportional estimate
/// is right or off by one; each candidate is rendered and measured so the
/// answer agrees with the check that reports `VDT019`. The answer passes and
/// one dp more fails. Rasterizing can make reach jump by a pixel between
/// fits, for faint sub-pixel detail, so a larger fit past that failure is not
/// ruled out; searching every fit to rule it out would cost a render each.
fn largest_fit(fitted: &VectorDrawable, fit: f32, reach: f32, limit: f32) -> Option<f32> {
    let reach_at = |size: f32| {
        let mut drawable = fitted.clone();
        // The layer already fills the canvas, so fitting it into a smaller or
        // larger square rescales it about the centre.
        fit_square(
            &mut drawable,
            ADAPTIVE_ICON_SIZE,
            Fit::contain(ADAPTIVE_ICON_SIZE * size / fit),
        );
        painted_reach(&drawable)
    };
    let passes = |reach: Option<f32>| reach.is_none_or(|reach| reach <= limit);
    let estimate = |size: f32, reach: f32| {
        (size * limit / reach.max(f32::EPSILON))
            .floor()
            .clamp(1.0, ADAPTIVE_ICON_SIZE)
    };
    let mut size = estimate(fit, reach);
    // Estimate once more from a measurement at the first estimate: reach
    // measured at a tiny fit, or where the canvas clipped the art, scales
    // badly, and stepping a dp at a time from there would take many renders.
    let mut measured = reach_at(size);
    if let Some(reach) = measured {
        let refined = estimate(size, reach);
        if refined != size {
            size = refined;
            measured = reach_at(size);
        }
    }
    if passes(measured) {
        while size < ADAPTIVE_ICON_SIZE && passes(reach_at(size + 1.0)) {
            size += 1.0;
        }
    } else {
        loop {
            if size <= 1.0 {
                return None;
            }
            size -= 1.0;
            if passes(reach_at(size)) {
                break;
            }
        }
    }
    Some(size)
}

/// How far a pixel of a `width` × `height` raster of the whole layer sits from
/// the layer's centre, in dp.
///
/// The mask is a circle, so distance from the centre is what decides whether
/// a pixel survives; a bounding box cannot answer that, because its corners
/// are further out than the artwork inside it.
pub(crate) fn reach_dp(x: u32, y: u32, width: u32, height: u32) -> f32 {
    let (width, height) = (width.max(1) as f32, height.max(1) as f32);
    let dx = (x as f32 + 0.5 - width / 2.0) / width * ADAPTIVE_ICON_SIZE;
    let dy = (y as f32 + 0.5 - height / 2.0) / height * ADAPTIVE_ICON_SIZE;
    dx.hypot(dy)
}

/// What to report about a foreground whose painted content reaches `reach` dp
/// from the centre, or `None` when it stays inside the circle Android asks
/// for.
///
/// Past [`ADAPTIVE_ICON_MASK_RADIUS`] the clipping is a fact about rendering,
/// so it is a warning. Between that and [`ADAPTIVE_ICON_SAFE_RADIUS`] it is a
/// note: a circular mask still shows it, but a mask that is not a circle may
/// not.
pub(crate) fn safe_zone_finding(reach: f32, subject: &str, remedy: String) -> Option<Diagnostic> {
    let (severity, message) = if reach > ADAPTIVE_ICON_MASK_RADIUS + REACH_TOLERANCE {
        (
            Severity::Warning,
            format!(
                "{subject} reaches {reach:.1}dp from the centre, past the {}dp a circular \
                 launcher mask shows, so it is clipped",
                crate::xml::number(ADAPTIVE_ICON_MASK_RADIUS)
            ),
        )
    } else if reach > SAFE_REACH {
        (
            Severity::Info,
            format!(
                "{subject} reaches {reach:.1}dp from the centre, past the {}dp Android asks key \
                 content to stay inside; a circular mask still shows it, but other launcher \
                 masks may not",
                crate::xml::number(ADAPTIVE_ICON_SAFE_RADIUS)
            ),
        )
    } else {
        return None;
    };
    Some(Diagnostic {
        code: DiagnosticCode::OutsideSafeZone,
        severity,
        message,
        location: None,
        suggestion: Some(remedy),
    })
}

/// Edge length in dp of a legacy launcher icon for devices below API 26.
pub const LEGACY_ICON_SIZE: f32 = 48.0;

/// Diameter in dp of the circle keyline a legacy launcher icon fills, centered
/// in [`LEGACY_ICON_SIZE`].
pub const LEGACY_ICON_KEYLINE: f32 = 44.0;

/// Density buckets and pixel sizes for raster legacy launcher icons.
pub const LEGACY_ICON_DENSITIES: [(&str, u32); 5] = [
    ("mdpi", 48),
    ("hdpi", 72),
    ("xhdpi", 96),
    ("xxhdpi", 144),
    ("xxxhdpi", 192),
];

/// Write an `<adaptive-icon>` resource that references the given drawables.
///
/// Each argument is a resource reference such as `@drawable/ic_launcher_foreground`
/// or `@color/ic_launcher_background`.
pub fn adaptive_icon_xml(background: &str, foreground: &str, monochrome: Option<&str>) -> String {
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
    xml.push_str("<adaptive-icon xmlns:android=\"http://schemas.android.com/apk/res/android\">\n");
    let _ = writeln!(xml, "    <background android:drawable=\"{background}\"/>");
    let _ = writeln!(xml, "    <foreground android:drawable=\"{foreground}\"/>");
    if let Some(monochrome) = monochrome {
        let _ = writeln!(xml, "    <monochrome android:drawable=\"{monochrome}\"/>");
    }
    xml.push_str("</adaptive-icon>\n");
    xml
}

/// Write a values resource declaring one solid color.
pub fn color_resource_xml(name: &str, color: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<resources>\n    <color name=\"{name}\">{color}</color>\n</resources>\n"
    )
}

/// Whether artwork is scaled to fit inside the square it is placed in, or to
/// cover it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum FitMode {
    /// Scale until the whole source fits inside the square. Non-square
    /// artwork keeps all of its content and leaves bands of the square
    /// unpainted along its shorter side.
    #[default]
    Contain,
    /// Scale until the source covers the square. Non-square artwork overflows
    /// the canvas along its longer side, where the canvas crops it.
    Cover,
}

/// What a fit scales into its square and centers on the canvas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum FitTo {
    /// The SVG's viewBox, the frame a browser shows. Artwork drawn off-center
    /// in its viewBox stays off-center on the canvas.
    #[default]
    #[serde(rename = "viewbox")]
    ViewBox,
    /// The painted content of a foreground or monochrome layer;
    /// [`Asset::to_icon`](crate::Asset::to_icon) places a background by its
    /// viewBox. The bounds of what it paints, limited to the
    /// viewBox and measured by rendering so clips and masks count, are
    /// scaled into the square and centered on the canvas. Paint past the viewBox
    /// stays hidden, as it is in the SVG. Artwork with nothing painted falls
    /// back to the viewBox.
    Content,
    /// The painted content, as [`FitTo::Content`], centered optically: the
    /// point [`OPTICAL_WEIGHT`] of the way from the center of its bounds to
    /// the center of its painted area goes on the canvas center. A triangle
    /// or a map pin, whose weight sits toward its base, then no longer looks
    /// as if it sits off to that side. Art whose painted area is centered in
    /// its bounds, as symmetric art is, is placed as [`FitTo::Content`]
    /// places it. The content stays inside the square: when the shift would
    /// push it past an edge, it is scaled down until it fits.
    Optical,
    /// A region in dp on the canvas where a [`FitTo::ViewBox`] fit of the
    /// same size and mode places the artwork, scaled into the square and
    /// centered instead of the viewBox. Pass the union of
    /// [`Asset::content_region`](crate::Asset::content_region) of several
    /// layers so they keep their alignment, as a foreground and its
    /// monochrome version must.
    Region(Bounds),
    /// A region as in [`FitTo::Region`], placed optically as
    /// [`FitTo::Optical`] places content: `center`, the center of the painted
    /// area in the same dp units, pulls the placement [`OPTICAL_WEIGHT`] of
    /// the way toward it. Pass the union of several layers'
    /// [`Asset::content_region`](crate::Asset::content_region) and the mean
    /// of their [`Asset::content_center`](crate::Asset::content_center) so
    /// they keep their alignment.
    OpticalRegion {
        /// The region scaled into the square.
        region: Bounds,
        /// The center of the painted area, `(x, y)` in dp.
        center: (f32, f32),
    },
}

/// How far [`FitTo::Optical`] moves the content from centering its bounds
/// toward centering its painted area, as a fraction of the distance.
///
/// The eye judges position by both an object's extremes and its mass, so the
/// center it sees lies between the two: centering the bounds leaves a
/// triangle looking low, and centering its painted area overcorrects and
/// leaves its apex looking high. Halfway is what icon designers commonly
/// apply by hand to play buttons and similar glyphs.
pub const OPTICAL_WEIGHT: f32 = 0.5;

/// Where artwork is placed on an icon canvas: the centered square it is
/// scaled to, whether it fits inside that square or covers it, and what is
/// scaled into it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Fit {
    /// Edge length in dp of the centered square.
    pub size: f32,
    /// Whether the artwork fits inside the square or covers it.
    pub mode: FitMode,
    /// What is scaled into the square and centered: the viewBox, by default,
    /// or the painted content.
    pub to: FitTo,
}

impl Fit {
    pub(crate) fn validate_adaptive(self) -> crate::Result<()> {
        if !(self.size > 0.0 && self.size <= ADAPTIVE_ICON_SIZE) {
            return Err(crate::Error::InvalidInput(format!(
                "adaptive layer fit must be between 0 and {ADAPTIVE_ICON_SIZE} dp, got {}",
                self.size
            )));
        }
        Ok(())
    }

    /// Scale the whole source viewBox into a centered `size` dp square.
    pub const fn contain(size: f32) -> Self {
        Self {
            size,
            mode: FitMode::Contain,
            to: FitTo::ViewBox,
        }
    }

    /// Scale the source viewBox until it covers a centered `size` dp square.
    pub const fn cover(size: f32) -> Self {
        Self {
            size,
            mode: FitMode::Cover,
            to: FitTo::ViewBox,
        }
    }

    /// Uniform scale and the offsets that center the scaled source on a
    /// `canvas` dp square. Under [`FitMode::Cover`] the offsets are negative
    /// on the axis that overflows.
    ///
    /// A [`FitTo::Region`] is scaled into the square and centered instead
    /// of the viewBox, and a [`FitTo::OpticalRegion`] is placed so its
    /// optical center lands on the canvas center and the region stays inside
    /// the square. [`FitTo::Content`] and [`FitTo::Optical`] have to be
    /// resolved to a region first, which takes the asset's content; here
    /// they place the viewBox.
    pub(crate) fn placement(
        self,
        viewport_width: f32,
        viewport_height: f32,
        canvas: f32,
    ) -> (f32, f32, f32) {
        let scale = self.size / self.extent(viewport_width, viewport_height);
        let dx = (canvas - viewport_width * scale) / 2.0;
        let dy = (canvas - viewport_height * scale) / 2.0;
        let (region, painted) = match self.to {
            FitTo::Region(region) => (region, None),
            FitTo::OpticalRegion { region, center } => (region, Some(center)),
            FitTo::ViewBox | FitTo::Content | FitTo::Optical => return (scale, dx, dy),
        };
        let Some((zoom, anchor_x, anchor_y)) = self.region_placement(region, painted) else {
            return (scale, dx, dy);
        };
        let center = canvas / 2.0;
        (
            scale * zoom,
            center + (dx - anchor_x) * zoom,
            center + (dy - anchor_y) * zoom,
        )
    }

    fn extent(self, width: f32, height: f32) -> f32 {
        match self.mode {
            FitMode::Contain => width.max(height),
            FitMode::Cover => width.min(height),
        }
    }

    /// Zoom and anchor in layer dp, before the region is recentered.
    pub(crate) fn region_placement(
        self,
        region: Bounds,
        painted: Option<(f32, f32)>,
    ) -> Option<(f32, f32, f32)> {
        let (width, height) = (region.right - region.left, region.bottom - region.top);
        let valid = |side: f32| side.is_finite() && side > 0.0;
        if !(valid(width) && valid(height)) {
            return None;
        }
        // The point that goes on the canvas center: the region's center, or
        // part of the way from it toward the painted center.
        let toward = |middle: f32, painted: f32, low: f32, high: f32| {
            if painted.is_finite() {
                middle + OPTICAL_WEIGHT * (painted.clamp(low, high) - middle)
            } else {
                middle
            }
        };
        let (middle_x, middle_y) = (region.left + width / 2.0, region.top + height / 2.0);
        let (anchor_x, anchor_y) = painted.map_or((middle_x, middle_y), |(x, y)| {
            (
                toward(middle_x, x, region.left, region.right),
                toward(middle_y, y, region.top, region.bottom),
            )
        });
        // Scale about the anchor until the region, as wide on each side of
        // the anchor as its far side is, fits into or covers the square, so
        // a shifted region stays inside it, then move the anchor onto the
        // canvas center. A centered anchor scales the region itself.
        let span = |anchor: f32, middle: f32, side: f32, low: f32, high: f32| {
            if anchor == middle {
                side
            } else {
                2.0 * (anchor - low).max(high - anchor)
            }
        };
        let zoom = self.size
            / self.extent(
                span(anchor_x, middle_x, width, region.left, region.right),
                span(anchor_y, middle_y, height, region.top, region.bottom),
            );
        Some((zoom, anchor_x, anchor_y))
    }

    /// Fraction of the source's area that falls outside a `canvas` dp square,
    /// which the canvas crops away. Zero unless the placement overflows.
    pub(crate) fn cropped(self, viewport_width: f32, viewport_height: f32, canvas: f32) -> f32 {
        let (scale, ..) = self.placement(viewport_width, viewport_height, canvas);
        let (width, height) = (viewport_width * scale, viewport_height * scale);
        if !(width > 0.0 && height > 0.0) {
            return 0.0;
        }
        1.0 - (width.min(canvas) * height.min(canvas)) / (width * height)
    }
}

/// Move the drawable onto a square canvas, scaling its content uniformly so
/// the source viewport fits inside, or covers, a centered square of `fit`
/// units. Under [`FitTo::Region`] the region is scaled into the square
/// instead, and the viewport may then overflow the canvas, which crops it.
///
/// Uniform scaling and translation are applied to geometry, stroke widths, and
/// gradient coordinates, so rendering is unchanged apart from placement. Under
/// [`FitMode::Cover`] the canvas also crops whatever overflows it.
///
/// Under either mode, paint past the source viewport stays clipped at it, as
/// it was before the fit. Returns whether that took a clip path of its own.
pub(crate) fn fit_square(drawable: &mut VectorDrawable, canvas: f32, fit: Fit) -> bool {
    let (scale, dx, dy) = fit.placement(drawable.viewport_width, drawable.viewport_height, canvas);
    let viewport = Bounds {
        left: dx.max(0.0),
        top: dy.max(0.0),
        right: (dx + drawable.viewport_width * scale).min(canvas),
        bottom: (dy + drawable.viewport_height * scale).min(canvas),
    };
    transform_nodes(&mut drawable.children, scale, dx, dy);
    drawable.width_dp = canvas;
    drawable.height_dp = canvas;
    drawable.viewport_width = canvas;
    drawable.viewport_height = canvas;
    // A browser clips an SVG at its viewport, and Android clips a drawable
    // at its viewport, so paint past it never shows until the fit puts
    // the viewport inside a larger canvas. Clip it there, so the layer shows
    // what the SVG shows, but only when something does paint outside: the
    // clip is one more `<clip-path>`, which can raise the minimum API.
    if !paints_outside(drawable, viewport) {
        return false;
    }
    let rect = PathData(vec![
        PathCommand::Move(viewport.left, viewport.top),
        PathCommand::Line(viewport.right, viewport.top),
        PathCommand::Line(viewport.right, viewport.bottom),
        PathCommand::Line(viewport.left, viewport.bottom),
        PathCommand::Close,
    ]);
    // The layer is the drawable's only content, so its own root-level clips
    // after this one only narrow it further and need no group of their own.
    drawable
        .children
        .insert(0, VectorNode::ClipPath(VectorClip::intersect(rect)));
    true
}

/// Whether a fitted drawable paints outside `viewport`, the placed source
/// viewport in canvas units, where the canvas would show it.
///
/// The paint is measured from the geometry, shape by shape, so the source's
/// own clips count and paint they already hide needs no clip, and paint past
/// the canvas, which the canvas hides, does not either. A clip narrows by
/// its box, so paint a clip that is not a rectangle hides in the corners of
/// its box can still add a clip: one more than needed, never one too few.
/// A hundredth of a dp on a 108dp layer, a twentieth of a pixel at xxxhdpi,
/// is the measurement's rounding, not paint anyone could see.
fn paints_outside(drawable: &VectorDrawable, viewport: Bounds) -> bool {
    let (width, height) = (drawable.viewport_width, drawable.viewport_height);
    let slack = width * 1e-4;
    // A viewport that covers the canvas leaves the canvas to clip.
    if viewport.left <= slack
        && viewport.top <= slack
        && viewport.right >= width - slack
        && viewport.bottom >= height - slack
    {
        return false;
    }
    crate::render::paints_any(drawable, |painted| {
        let shown = Bounds {
            left: painted.left.max(0.0),
            top: painted.top.max(0.0),
            right: painted.right.min(width),
            bottom: painted.bottom.min(height),
        };
        // Paint that only touches the canvas edge paints none of it.
        shown.right > shown.left
            && shown.bottom > shown.top
            && (shown.left < viewport.left - slack
                || shown.top < viewport.top - slack
                || shown.right > viewport.right + slack
                || shown.bottom > viewport.bottom + slack)
    })
}

/// The part of `geometry`, content bounds in the drawable's viewport units,
/// that rendering actually paints, or `None` when nothing in it is painted.
///
/// Content bounds come from path geometry before clipping, so a clip or a
/// mask can leave much of them empty. The box is rendered at
/// [`ADAPTIVE_ICON_MAX_PIXELS`](crate::bitmap::ADAPTIVE_ICON_MAX_PIXELS)
/// across, and a measured edge within a pixel of the geometric one is the
/// geometric one, so unclipped artwork keeps its exact bounds. Clipped
/// artwork is measured to within a pixel of a second render over what it
/// paints, about 0.15dp once a 66dp fit scales it.
pub(crate) fn painted_bounds(drawable: &VectorDrawable, geometry: Bounds) -> Option<Bounds> {
    // A clip that leaves a small part of the geometry is measured coarsely
    // at first, so measure again over what the first pass found. The first
    // pass can miss a faint antialiased edge pixel, so the second looks one
    // first-pass pixel further on every side.
    let first = painted_within(drawable, geometry)?;
    if first == geometry {
        return Some(first);
    }
    let pad = (geometry.right - geometry.left).max(geometry.bottom - geometry.top)
        / crate::bitmap::ADAPTIVE_ICON_MAX_PIXELS as f32;
    painted_within(
        drawable,
        Bounds {
            left: (first.left - pad).max(geometry.left),
            top: (first.top - pad).max(geometry.top),
            right: (first.right + pad).min(geometry.right),
            bottom: (first.bottom + pad).min(geometry.bottom),
        },
    )
}

/// One measuring pass of [`painted_bounds`] over `region`.
fn painted_within(drawable: &VectorDrawable, region: Bounds) -> Option<Bounds> {
    let extent = (region.right - region.left).max(region.bottom - region.top);
    if !extent.is_finite() || extent <= 0.0 {
        return None;
    }
    let size = crate::bitmap::ADAPTIVE_ICON_MAX_PIXELS;
    let scale = size as f32 / extent;
    let mut probe = drawable.clone();
    transform_nodes(
        &mut probe.children,
        scale,
        -region.left * scale,
        -region.top * scale,
    );
    probe.viewport_width = size as f32;
    probe.viewport_height = size as f32;
    let pixmap = crate::render::render(&probe, size, size)?;
    // The probe is square, so on a region's shorter side it also shows paint
    // past the region, which is past the viewBox; only the region counts.
    // A partial last row or column is left out, since it can hold paint
    // past the viewBox alone; content reaching it is within a pixel of the
    // edge, which the measure snaps to anyway. The measure resolves one
    // pixel, so a region thinner than that is measured as one pixel.
    let width = ((region.right - region.left) * scale).floor().max(1.0) as u32;
    let height = ((region.bottom - region.top) * scale).floor().max(1.0) as u32;
    let (mut left, mut top, mut right, mut bottom) = (u32::MAX, u32::MAX, 0, 0);
    for (index, _) in pixmap
        .pixels()
        .iter()
        .enumerate()
        .filter(|(_, color)| color.alpha() > PAINTED_ALPHA)
    {
        let (x, y) = (index as u32 % size, index as u32 / size);
        if x >= width || y >= height {
            continue;
        }
        left = left.min(x);
        top = top.min(y);
        right = right.max(x + 1);
        bottom = bottom.max(y + 1);
    }
    if left > right {
        return None;
    }
    let pixel = 1.0 / scale;
    let edge = |pixels: u32, origin: f32, exact: f32| {
        let measured = origin + pixels as f32 * pixel;
        if (measured - exact).abs() <= pixel {
            exact
        } else {
            measured
        }
    };
    let bounds = Bounds {
        left: edge(left, region.left, region.left).max(region.left),
        top: edge(top, region.top, region.top).max(region.top),
        right: edge(right, region.left, region.right).min(region.right),
        bottom: edge(bottom, region.top, region.bottom).min(region.bottom),
    };
    (bounds.right > bounds.left && bounds.bottom > bounds.top).then_some(bounds)
}

/// The center of the area rendering paints inside `region`, in the
/// drawable's viewport units, each pixel weighted by its alpha, or `None`
/// when nothing in it is painted.
///
/// Alpha is how much a pixel covers whatever is behind it, so a half-covered
/// edge pixel or a half-transparent shape weighs half as much as solid paint.
/// Color is left out: a launcher puts the layer on backgrounds and themes vdt
/// cannot know, and a monochrome layer has nothing but alpha. Pass
/// [`painted_bounds`] as the region, so paint past the viewBox stays out.
///
/// The region is rendered centered in a square
/// [`ADAPTIVE_ICON_MAX_PIXELS`](crate::bitmap::ADAPTIVE_ICON_MAX_PIXELS)
/// across, so mirror-symmetric art is sampled symmetrically. A center within
/// half a pixel of the region's center is the region's center, so symmetric
/// art centers exactly as its bounds do.
pub(crate) fn painted_center(drawable: &VectorDrawable, region: Bounds) -> Option<(f32, f32)> {
    let (width, height) = (region.right - region.left, region.bottom - region.top);
    let extent = width.max(height);
    if !extent.is_finite() || extent <= 0.0 {
        return None;
    }
    let size = crate::bitmap::ADAPTIVE_ICON_MAX_PIXELS;
    let scale = size as f32 / extent;
    let (left, top) = (
        (size as f32 - width * scale) / 2.0,
        (size as f32 - height * scale) / 2.0,
    );
    let mut probe = drawable.clone();
    transform_nodes(
        &mut probe.children,
        scale,
        left - region.left * scale,
        top - region.top * scale,
    );
    probe.viewport_width = size as f32;
    probe.viewport_height = size as f32;
    let pixmap = crate::render::render(&probe, size, size)?;
    // On the region's shorter side the square also shows paint past it,
    // which is past the viewBox; a pixel counts when its center is inside.
    let inside = |pixel: u32, low: f32, side: f32| {
        let middle = pixel as f32 + 0.5;
        middle >= low && middle <= low + side * scale
    };
    let (mut mass, mut x_moment, mut y_moment) = (0.0_f64, 0.0_f64, 0.0_f64);
    for (index, color) in pixmap.pixels().iter().enumerate() {
        let (x, y) = (index as u32 % size, index as u32 / size);
        if color.alpha() == 0 || !inside(x, left, width) || !inside(y, top, height) {
            continue;
        }
        let weight = f64::from(color.alpha());
        mass += weight;
        x_moment += weight * (f64::from(x) + 0.5);
        y_moment += weight * (f64::from(y) + 0.5);
    }
    if mass <= 0.0 {
        return None;
    }
    let half = size as f32 / 2.0;
    let snap = |moment: f64| {
        let pixel = (moment / mass) as f32;
        if (pixel - half).abs() <= 0.5 {
            half
        } else {
            pixel
        }
    };
    let (x, y) = (snap(x_moment), snap(y_moment));
    Some((
        region.left + width / 2.0 + (x - half) / scale,
        region.top + height / 2.0 + (y - half) / scale,
    ))
}

fn transform_nodes(nodes: &mut [VectorNode], scale: f32, dx: f32, dy: f32) {
    for node in nodes {
        match node {
            VectorNode::Group(group) => {
                group.pivot_x = group.pivot_x * scale + dx;
                group.pivot_y = group.pivot_y * scale + dy;
                group.translate_x *= scale;
                group.translate_y *= scale;
                if let Some(mask) = &mut group.mask {
                    if let Some(region) = &mut mask.region {
                        transform_path_data(region, scale, dx, dy);
                    }
                    transform_nodes(&mut mask.children, scale, dx, dy);
                }
                transform_nodes(&mut group.children, scale, dx, dy);
            }
            VectorNode::ClipPath(clip) => {
                for shape in &mut clip.shapes {
                    transform_path_data(&mut shape.data, scale, dx, dy);
                }
            }
            VectorNode::Path(path) => {
                transform_path_data(&mut path.path_data, scale, dx, dy);
                path.stroke_width *= scale;
                if let Some(dash) = &mut path.dash {
                    for interval in &mut dash.intervals {
                        *interval *= scale;
                    }
                    dash.offset *= scale;
                }
                for paint in [&mut path.fill, &mut path.stroke].into_iter().flatten() {
                    transform_paint(paint, scale, dx, dy);
                }
            }
        }
    }
}

fn transform_path_data(path_data: &mut PathData, scale: f32, dx: f32, dy: f32) {
    let point = |x: &mut f32, y: &mut f32| {
        *x = *x * scale + dx;
        *y = *y * scale + dy;
    };
    for command in &mut path_data.0 {
        match command {
            PathCommand::Move(x, y) | PathCommand::Line(x, y) => point(x, y),
            PathCommand::Quad(a, b, x, y) => {
                point(a, b);
                point(x, y);
            }
            PathCommand::Cubic(a, b, c, d, x, y) => {
                point(a, b);
                point(c, d);
                point(x, y);
            }
            PathCommand::Close => {}
        }
    }
}

fn transform_paint(paint: &mut Paint, scale: f32, dx: f32, dy: f32) {
    match paint {
        Paint::Solid(_) => {}
        Paint::Linear(gradient) => {
            gradient.start_x = gradient.start_x * scale + dx;
            gradient.start_y = gradient.start_y * scale + dy;
            gradient.end_x = gradient.end_x * scale + dx;
            gradient.end_y = gradient.end_y * scale + dy;
        }
        Paint::Radial(gradient) => {
            gradient.center_x = gradient.center_x * scale + dx;
            gradient.center_y = gradient.center_y * scale + dy;
            gradient.radius *= scale;
        }
    }
}

/// Parse `#RRGGBB` or `#AARRGGBB` into a color and an alpha in `0..=1`.
pub(crate) fn parse_color(text: &str) -> Option<(Color, f32)> {
    let digits = text.strip_prefix('#').unwrap_or(text);
    if !matches!(digits.len(), 6 | 8) || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    let (alpha, rgb) = if digits.len() == 8 {
        ((value >> 24) as u8, value & 0x00FF_FFFF)
    } else {
        (u8::MAX, value)
    };
    let color = Color((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
    Some((color, f32::from(alpha) / 255.0))
}

/// A full-layer rectangle in one solid color.
pub(crate) fn solid_layer(color: Color, alpha: f32) -> VectorDrawable {
    let size = ADAPTIVE_ICON_SIZE;
    VectorDrawable {
        width_dp: size,
        height_dp: size,
        viewport_width: size,
        viewport_height: size,
        children: vec![VectorNode::Path(VectorPath {
            path_data: PathData(vec![
                PathCommand::Move(0.0, 0.0),
                PathCommand::Line(size, 0.0),
                PathCommand::Line(size, size),
                PathCommand::Line(0.0, size),
                PathCommand::Close,
            ]),
            fill: Some(Paint::Solid(color)),
            fill_alpha: alpha,
            fill_rule: FillRule::NonZero,
            stroke: None,
            stroke_alpha: 1.0,
            stroke_width: 1.0,
            stroke_cap: LineCap::Butt,
            stroke_join: LineJoin::Miter,
            stroke_miter: 4.0,
            dash: None,
        })],
    }
}

/// A circle as four cubic Béziers, the closest VectorDrawable can come.
fn circle(cx: f32, cy: f32, r: f32) -> PathData {
    const KAPPA: f32 = 0.552_284_8;
    let k = r * KAPPA;
    PathData(vec![
        PathCommand::Move(cx, cy - r),
        PathCommand::Cubic(cx + k, cy - r, cx + r, cy - k, cx + r, cy),
        PathCommand::Cubic(cx + r, cy + k, cx + k, cy + r, cx, cy + r),
        PathCommand::Cubic(cx - k, cy + r, cx - r, cy + k, cx - r, cy),
        PathCommand::Cubic(cx - r, cy - k, cx - k, cy - r, cx, cy - r),
        PathCommand::Close,
    ])
}

/// Scale and offset from adaptive layer units to legacy icon units, which put
/// the 72dp visible circle on the 44dp keyline centered in 48dp.
pub(crate) fn legacy_mapping() -> (f32, f32) {
    let scale = LEGACY_ICON_KEYLINE / ADAPTIVE_ICON_VISIBLE_DIAMETER;
    (scale, (LEGACY_ICON_SIZE - ADAPTIVE_ICON_SIZE * scale) / 2.0)
}

/// Compose fitted background and foreground layers into one legacy icon under
/// a circular clip, the way launchers mask adaptive icons.
///
/// A layer with clip paths of its own is wrapped in a group so its clips
/// cannot reach the layer after it. Layers without clips are not wrapped,
/// which keeps the drawable at the single clip API 21 applies reliably.
///
/// A foreground whose only clip is the rectangle a fit gives it, over a solid
/// background, keeps that single clip too: the background is drawn as the
/// keyline circle itself, and one clip of the circle cut to the rectangle
/// scopes the foreground, in a group after it.
///
/// Also returns how many path commands the fold changed the drawable by, or
/// `None` when it did not fold.
pub(crate) fn legacy_icon(
    background: &VectorDrawable,
    foreground: &VectorDrawable,
) -> (VectorDrawable, Option<isize>) {
    let (scale, offset) = legacy_mapping();
    let center = LEGACY_ICON_SIZE / 2.0;
    let radius = LEGACY_ICON_KEYLINE / 2.0;
    let keyline = circle(center, center, radius);
    let [mut back, front] = [background, foreground].map(|layer| {
        let mut nodes = layer.children.clone();
        transform_nodes(&mut nodes, scale, offset, offset);
        nodes
    });
    // A match guard rather than a `let` chain, which needs Rust 1.88.
    match (&mut back[..], fit_clip(&front, center)) {
        ([VectorNode::Path(plate)], Some((rect, fit_commands, rest)))
            if plate.stroke.is_none()
                && matches!(plate.fill, Some(Paint::Solid(_)))
                && rect_of(&plate.path_data).is_some_and(|plate| {
                    plate.left <= center - radius
                        && plate.top <= center - radius
                        && plate.right >= center + radius
                        && plate.bottom >= center + radius
                }) =>
        {
            let folded = circle_in_rect(center, center, radius, rect);
            // The plate becomes the keyline, and the keyline and the fit's clip
            // become the folded clip.
            let change = (keyline.0.len() as isize - plate.path_data.0.len() as isize)
                + (folded.0.len() as isize - keyline.0.len() as isize - fit_commands as isize);
            plate.path_data = keyline;
            // The clip and what it scopes go in a group of their own, because a
            // clip comes before everything it scopes in Compose's writers.
            let mut scoped = vec![VectorNode::ClipPath(VectorClip::intersect(folded))];
            scoped.extend_from_slice(rest);
            let mut children = back.clone();
            children.push(VectorNode::Group(VectorGroup::new(scoped)));
            return (
                VectorDrawable {
                    width_dp: LEGACY_ICON_SIZE,
                    height_dp: LEGACY_ICON_SIZE,
                    viewport_width: LEGACY_ICON_SIZE,
                    viewport_height: LEGACY_ICON_SIZE,
                    children,
                },
                Some(change),
            );
        }
        _ => {}
    }
    let mut children = vec![VectorNode::ClipPath(VectorClip::intersect(keyline))];
    for nodes in [back, front] {
        if contains_clip(&nodes) {
            children.push(VectorNode::Group(VectorGroup::new(nodes)));
        } else {
            children.extend(nodes);
        }
    }
    (
        VectorDrawable {
            width_dp: LEGACY_ICON_SIZE,
            height_dp: LEGACY_ICON_SIZE,
            viewport_width: LEGACY_ICON_SIZE,
            viewport_height: LEGACY_ICON_SIZE,
            children,
        },
        None,
    )
}

/// The rectangle a fit's clip scopes a foreground to, when that clip comes
/// first, holds `center`, and is the foreground's only one; with how many
/// commands it has and the nodes it scopes.
fn fit_clip(nodes: &[VectorNode], center: f32) -> Option<(Bounds, usize, &[VectorNode])> {
    let [VectorNode::ClipPath(clip), rest @ ..] = nodes else {
        return None;
    };
    let [shape] = &clip.shapes[..] else {
        return None;
    };
    let rect = rect_of(&shape.data)?;
    (clip.op == ClipOp::Intersect
        && (rect.left..=rect.right).contains(&center)
        && (rect.top..=rect.bottom).contains(&center)
        && !contains_clip(rest))
    .then_some((rect, shape.data.0.len(), rest))
}

/// The bounds of path data that is one closed axis-aligned rectangle.
fn rect_of(data: &PathData) -> Option<Bounds> {
    let [
        PathCommand::Move(x0, y0),
        PathCommand::Line(x1, y1),
        PathCommand::Line(x2, y2),
        PathCommand::Line(x3, y3),
        PathCommand::Close,
    ] = data.0[..]
    else {
        return None;
    };
    // The sides alternate between horizontal and vertical, so the four
    // corners are a rectangle, not a shape that doubles back on itself.
    let rectangle = (y0 == y1 && x1 == x2 && y2 == y3 && x3 == x0)
        || (x0 == x1 && y1 == y2 && x2 == x3 && y3 == y0);
    let bounds = Bounds {
        left: x0.min(x2),
        top: y0.min(y2),
        right: x0.max(x2),
        bottom: y0.max(y2),
    };
    (rectangle && bounds.right > bounds.left && bounds.bottom > bounds.top).then_some(bounds)
}

/// The circle at (`cx`, `cy`) cut to `rect`, which must hold its centre: arcs
/// of the circle inside the rectangle, joined by the rectangle's sides.
fn circle_in_rect(cx: f32, cy: f32, r: f32, rect: Bounds) -> PathData {
    use std::f32::consts::{FRAC_PI_2, TAU};
    let inside = |x: f32, y: f32| {
        let slack = r * 1e-4;
        x >= rect.left - slack
            && x <= rect.right + slack
            && y >= rect.top - slack
            && y <= rect.bottom + slack
    };
    // The corners of the region: the rectangle's corners inside the circle,
    // and the points where the circle crosses the rectangle's sides.
    let mut corners = Vec::new();
    for (x, y) in [
        (rect.left, rect.top),
        (rect.right, rect.top),
        (rect.right, rect.bottom),
        (rect.left, rect.bottom),
    ] {
        if (x - cx).hypot(y - cy) <= r {
            corners.push((y - cy).atan2(x - cx));
        }
    }
    for x in [rect.left, rect.right] {
        let dx = x - cx;
        if dx.abs() < r {
            let dy = (r * r - dx * dx).sqrt();
            for y in [cy - dy, cy + dy] {
                if inside(x, y) {
                    corners.push((y - cy).atan2(dx));
                }
            }
        }
    }
    for y in [rect.top, rect.bottom] {
        let dy = y - cy;
        if dy.abs() < r {
            let dx = (r * r - dy * dy).sqrt();
            for x in [cx - dx, cx + dx] {
                if inside(x, y) {
                    corners.push(dy.atan2(x - cx));
                }
            }
        }
    }
    corners.sort_by(f32::total_cmp);
    corners.dedup_by(|a, b| (*a - *b).abs() < 1e-5);
    // The same point can be found on both sides of the turn at ±π.
    if corners.len() > 1 && corners[0] + TAU - corners[corners.len() - 1] < 1e-5 {
        corners.pop();
    }
    if corners.len() < 2 {
        return circle(cx, cy, r);
    }
    // A corner of the rectangle sits further out than the circle, so it is
    // found again from its angle by walking out to the rectangle's edge.
    let point = |angle: f32| {
        let (sin, cos) = angle.sin_cos();
        let reach = [
            (cos < 0.0).then(|| (rect.left - cx) / cos),
            (cos > 0.0).then(|| (rect.right - cx) / cos),
            (sin < 0.0).then(|| (rect.top - cy) / sin),
            (sin > 0.0).then(|| (rect.bottom - cy) / sin),
        ]
        .into_iter()
        .flatten()
        .fold(r, f32::min);
        (cx + reach * cos, cy + reach * sin)
    };
    let (x, y) = point(corners[0]);
    let mut commands = vec![PathCommand::Move(x, y)];
    for (index, &start) in corners.iter().enumerate() {
        let mut end = corners[(index + 1) % corners.len()];
        if end <= start {
            end += TAU;
        }
        let middle = (start + end) / 2.0;
        if inside(cx + r * middle.cos(), cy + r * middle.sin()) {
            // An arc, in cubics of at most a quarter turn each.
            let pieces = ((end - start) / FRAC_PI_2).ceil().max(1.0);
            let step = (end - start) / pieces;
            let k = 4.0 / 3.0 * (step / 4.0).tan() * r;
            for piece in 0..pieces as usize {
                let a = start + step * piece as f32;
                let b = a + step;
                let (sa, ca) = a.sin_cos();
                let (sb, cb) = b.sin_cos();
                commands.push(PathCommand::Cubic(
                    cx + r * ca - k * sa,
                    cy + r * sa + k * ca,
                    cx + r * cb + k * sb,
                    cy + r * sb - k * cb,
                    cx + r * cb,
                    cy + r * sb,
                ));
            }
        } else {
            // Along a side of the rectangle. A corner of it on the way would
            // be inside the circle, so it is one of the region's corners.
            let (x, y) = point(end);
            commands.push(PathCommand::Line(x, y));
        }
    }
    commands.push(PathCommand::Close);
    PathData(commands)
}

fn contains_clip(nodes: &[VectorNode]) -> bool {
    nodes.iter().any(|node| match node {
        VectorNode::Group(group) => contains_clip(&group.children),
        VectorNode::ClipPath(_) => true,
        VectorNode::Path(_) => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folded_legacy_icon_draws_what_two_clips_draw() {
        // Over a solid background the legacy icon folds a fitted
        // foreground's clip into the keyline circle. It must draw what the
        // keyline clip and the foreground's own clip draw together, wherever
        // the rectangle falls: inside the circle, across it, or around it.
        let (scale, offset) = legacy_mapping();
        let center = LEGACY_ICON_SIZE / 2.0;
        let background = solid_layer(Color(0, 0, 255), 1.0);
        for (width, height, fit) in [
            (24.0, 24.0, 40.0),
            (24.0, 24.0, 52.0),
            (24.0, 24.0, 66.0),
            (48.0, 24.0, 66.0),
            (24.0, 24.0, 90.0),
            (48.0, 24.0, 90.0),
        ] {
            // A red plate past every edge of the viewBox, so the fit clips it.
            let VectorNode::Path(mut plate) = solid_layer(Color(255, 0, 0), 1.0).children.remove(0)
            else {
                unreachable!("a solid layer is one path");
            };
            plate.path_data = PathData(vec![
                PathCommand::Move(-6.0, -6.0),
                PathCommand::Line(width + 6.0, -6.0),
                PathCommand::Line(width + 6.0, height + 6.0),
                PathCommand::Line(-6.0, height + 6.0),
                PathCommand::Close,
            ]);
            let mut foreground = VectorDrawable {
                width_dp: width,
                height_dp: height,
                viewport_width: width,
                viewport_height: height,
                children: vec![VectorNode::Path(plate)],
            };
            assert!(fit_square(
                &mut foreground,
                ADAPTIVE_ICON_SIZE,
                Fit::contain(fit)
            ));
            let (folded, change) = legacy_icon(&background, &foreground);
            assert!(!matches!(folded.children[0], VectorNode::ClipPath(_)));
            assert_eq!(folded.minimum_api(), 21);

            let mut back = background.children.clone();
            transform_nodes(&mut back, scale, offset, offset);
            let mut front = foreground.children.clone();
            transform_nodes(&mut front, scale, offset, offset);
            let mut children = vec![VectorNode::ClipPath(VectorClip::intersect(circle(
                center,
                center,
                LEGACY_ICON_KEYLINE / 2.0,
            )))];
            children.extend(back);
            children.push(VectorNode::Group(VectorGroup::new(front)));
            let unfolded = VectorDrawable {
                children,
                ..folded.clone()
            };
            // The command change it reports is the one it made.
            assert_eq!(
                crate::kotlin::commands(&unfolded.children) as isize + change.unwrap(),
                crate::kotlin::commands(&folded.children) as isize
            );

            let size = 480;
            let a = crate::render::render(&folded, size, size).unwrap();
            let b = crate::render::render(&unfolded, size, size).unwrap();
            // Only antialiased edges may differ, and only by part of a pixel:
            // a side half a pixel out of place differs by half along a whole
            // edge, hundreds of pixels at this size.
            let differences: Vec<u8> = a
                .pixels()
                .iter()
                .zip(b.pixels())
                .map(|(a, b)| {
                    [
                        a.red().abs_diff(b.red()),
                        a.blue().abs_diff(b.blue()),
                        a.alpha().abs_diff(b.alpha()),
                    ]
                    .into_iter()
                    .max()
                    .unwrap()
                })
                .collect();
            let worst = differences.iter().max().unwrap();
            let visible = differences.iter().filter(|&&d| d > 16).count();
            assert!(
                *worst <= 64 && visible <= 100,
                "{width}×{height} at {fit}: worst {worst}, {visible} visible"
            );
        }
    }

    #[test]
    fn a_shape_that_doubles_back_is_not_a_rectangle() {
        let shape = |points: [(f32, f32); 4]| {
            let mut commands = vec![PathCommand::Move(points[0].0, points[0].1)];
            commands.extend(points[1..].iter().map(|&(x, y)| PathCommand::Line(x, y)));
            commands.push(PathCommand::Close);
            PathData(commands)
        };
        assert!(rect_of(&shape([(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)])).is_some());
        assert!(rect_of(&shape([(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (10.0, 0.0)])).is_none());
    }

    #[test]
    fn margin_agrees_with_rounded_reach_and_is_never_negative_zero() {
        // Rounded separately, 23.65 gives reach 23.7 and margin 9.4, which
        // add up to 33.1.
        for reach in [23.65, 33.04, 32.96, 46.55] {
            let zone = SafeZone::measured(reach);
            assert!((zone.reach + zone.margin - 33.0).abs() < 1e-4, "{zone:?}");
        }
        let edge = SafeZone::measured(33.04);
        assert!(
            edge.margin == 0.0 && edge.margin.is_sign_positive(),
            "{edge:?}"
        );
    }
}
