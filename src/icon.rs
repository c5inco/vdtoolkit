//! Icon kinds: what an SVG is being made into, and the findings each kind
//! adds once the artwork sits on its canvas.

use serde::Serialize;

use crate::analysis::{Bounds, Diagnostic, DiagnosticCode, Severity};
use crate::{Asset, Fit, FitMode, FitTo, Flattening, Result, adaptive, notification};

/// What an SVG is being turned into, which decides the canvas it is fitted
/// to and the findings that apply to the result.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum IconKind {
    /// A white 24dp notification icon.
    Notification,
    /// The foreground or monochrome layer of a 108dp adaptive launcher icon,
    /// whose artwork should stay inside the 66dp safe zone.
    AdaptiveForeground,
    /// The background layer of a 108dp adaptive launcher icon, which should
    /// paint every pixel.
    AdaptiveBackground,
}

impl IconKind {
    /// Edge length in dp of the square canvas the kind is drawn on.
    pub fn canvas(self) -> f32 {
        match self {
            Self::Notification => notification::NOTIFICATION_ICON_SIZE,
            Self::AdaptiveForeground | Self::AdaptiveBackground => adaptive::ADAPTIVE_ICON_SIZE,
        }
    }

    /// The fit the generator commands use unless told otherwise: the whole
    /// canvas, scaled to fit inside it.
    ///
    /// A background covers the canvas instead. Android crops that layer with
    /// launcher masks and shifts it for parallax either way, so a background
    /// that does not reach every edge shows through; covering is what makes
    /// non-square artwork usable there.
    pub fn default_fit(self) -> Fit {
        match self {
            Self::AdaptiveBackground => Fit::cover(self.canvas()),
            Self::Notification | Self::AdaptiveForeground => Fit::contain(self.canvas()),
        }
    }
}

/// Fraction of the canvas above which a notification icon is more likely a
/// solid plate than a silhouette.
const NOTIFICATION_PLATE_COVERAGE: f32 = 0.9;

/// Fraction of a background below which cropping is rounding, not a decision
/// worth reporting.
const BACKGROUND_CROP_NOTE: f32 = 0.005;

/// How far in dp the center of a foreground's content may sit from the
/// layer's center before it is worth a note. Below a dp the offset is
/// rounding in the artwork, or optical centering too small to see.
const OFF_CENTER_NOTE: f32 = 1.0;

impl Asset {
    /// Turn this asset into an icon of `kind`, scaled uniformly and centered
    /// so the source viewport, or for an adaptive foreground under
    /// [`FitTo::Content`] or [`FitTo::Optical`] its painted content, fits
    /// inside a `fit` dp square on the kind's canvas, and record what that
    /// found as diagnostics.
    ///
    /// A notification icon is flattened to white first, as
    /// [`Asset::to_notification_icon`] does, and the flattening is reported
    /// as a `VDT021` note. Artwork that paints almost the whole canvas
    /// gets a `VDT017` warning, and artwork with nothing painted a
    /// `VDT018` warning. An adaptive foreground with painted content gets
    /// [`Analysis::safe_zone`](crate::Analysis::safe_zone): how far it
    /// reaches, the largest fit without `VDT019`, and a heuristic recommended
    /// fit. One whose content leaves the 66dp safe zone also gets `VDT019`,
    /// whose suggestion names both fits, and one whose content a viewBox fit
    /// leaves off the layer's center gets a `VDT028` note. `VDT029` suggests
    /// optical centering when the artwork's weight sits to one side. An adaptive
    /// background that does not paint every pixel of the layer gets `VDT020`,
    /// and an adaptive
    /// background that [`FitMode::Cover`] scaled past the edges of the layer
    /// gets `VDT023` naming how much the layer cropped. None of these change
    /// the compatibility or the minimum API, but the fit can: it clips paint
    /// past the source viewport, which needs API 24 beside a clip of the
    /// artwork's own.
    pub fn to_icon(&mut self, kind: IconKind, fit: Fit) -> Result<()> {
        match kind {
            IconKind::Notification => {
                let flattening = self.to_notification_icon(fit)?;
                if !flattening.is_empty() {
                    self.analysis.diagnostics.push(Diagnostic {
                        code: DiagnosticCode::PaintFlattened,
                        severity: Severity::Info,
                        message: format!(
                            "flattened {} to white; Android tints the alpha channel only",
                            flattened(flattening)
                        ),
                        location: None,
                        suggestion: None,
                    });
                }
                let coverage = self.painted_coverage();
                if coverage >= NOTIFICATION_PLATE_COVERAGE {
                    self.analysis.diagnostics.push(Diagnostic {
                        code: DiagnosticCode::NotificationPlate,
                        severity: Severity::Warning,
                        message: format!(
                            "artwork paints {:.0}% of the {}dp canvas; a notification icon \
                             should be a silhouette on transparency, or the system tints it \
                             into a filled square",
                            coverage * 100.0,
                            crate::xml::number(notification::NOTIFICATION_ICON_SIZE)
                        ),
                        location: None,
                        suggestion: Some(
                            "Draw the icon as a silhouette on a transparent background; a \
                             plate cannot be tinted into a shape."
                                .to_owned(),
                        ),
                    });
                } else if coverage == 0.0 || self.analysis.metrics.content_bounds.is_none() {
                    // Content bounds are measured before clipping, so artwork
                    // clipped away entirely still has bounds; only rendering
                    // shows it is empty.
                    self.analysis.diagnostics.push(Diagnostic {
                        code: DiagnosticCode::EmptyArtwork,
                        severity: Severity::Warning,
                        message: "no painted content, so the notification icon is invisible"
                            .to_owned(),
                        location: None,
                        suggestion: Some(
                            "Give the artwork a visible fill or stroke, and check that no clip or \
                             mask hides it."
                                .to_owned(),
                        ),
                    });
                }
            }
            IconKind::AdaptiveForeground => {
                self.to_adaptive_foreground(fit, None)?;
            }
            IconKind::AdaptiveBackground => {
                // A background is placed by its viewBox: it is meant to fill
                // the layer, and VDT023 measures the crop of that placement.
                let fit = Fit {
                    to: FitTo::ViewBox,
                    ..fit
                };
                // The fit replaces the source viewport with the canvas, so
                // what it crops has to be measured before it runs.
                let cropped = fit.cropped(
                    self.analysis.metrics.viewport_width,
                    self.analysis.metrics.viewport_height,
                    adaptive::ADAPTIVE_ICON_SIZE,
                );
                self.fit_adaptive_layer(fit)?;
                if cropped > BACKGROUND_CROP_NOTE {
                    self.analysis.diagnostics.push(Diagnostic {
                        code: DiagnosticCode::BackgroundCropped,
                        severity: Severity::Info,
                        message: format!(
                            "scaled the background to cover the {}dp layer, which cropped {:.0}% \
                             of the artwork",
                            crate::xml::number(adaptive::ADAPTIVE_ICON_SIZE),
                            cropped * 100.0
                        ),
                        location: None,
                        suggestion: Some(
                            "Draw the background on a square canvas to control what the layer \
                             keeps, or use --background-fit contain to scale all of it in, which \
                             leaves part of the layer unpainted."
                                .to_owned(),
                        ),
                    });
                }
                if !self.fills_adaptive_layer() {
                    let detail = match self.short_of_layer() {
                        Some(bounds) => {
                            format!("content spans {} and does not fill", span(bounds))
                        }
                        None if self.analysis.metrics.content_bounds.is_none() => {
                            "has no painted content, so it does not fill".to_owned()
                        }
                        None => "leaves unpainted pixels, from clipping, holes, or \
                                 transparent paint, in"
                            .to_owned(),
                    };
                    self.analysis.diagnostics.push(Diagnostic {
                        code: DiagnosticCode::BackgroundGap,
                        severity: Severity::Warning,
                        message: format!(
                            "background {detail} the {}dp layer; uncovered areas show through \
                             launcher masks and parallax",
                            crate::xml::number(adaptive::ADAPTIVE_ICON_SIZE)
                        ),
                        location: None,
                        suggestion: Some(match fit.mode {
                            FitMode::Contain => "Use --background-fit cover to fill the layer \
                                                 with the artwork, draw it edge to edge on a \
                                                 square canvas with no transparent pixels, or use \
                                                 --background-color."
                                .to_owned(),
                            FitMode::Cover => "Draw the background edge to edge with no \
                                               transparent pixels, or use --background-color."
                                .to_owned(),
                        }),
                    });
                }
            }
        }
        Ok(())
    }

    /// Place a foreground and optional monochrome SVG together. Content fits
    /// use the union of their bounds, optical fits the mean of their painted
    /// centers. The first painted layer carries any shared optical advice. This note
    /// applies only to contain fits: cover can crop the measured bounds.
    pub fn to_adaptive_foreground(
        &mut self,
        mut fit: Fit,
        monochrome: Option<&mut Asset>,
    ) -> Result<()> {
        fit.validate_adaptive()?;
        let mut note = None;
        let mut advice =
            "Keep intentional padding or inspect again with --fit-to content to center the bounds.";
        let mut regions = [None, None];
        if matches!(fit.to, FitTo::ViewBox | FitTo::Content | FitTo::Optical) {
            let canvas = adaptive::ADAPTIVE_ICON_SIZE;
            let mut centers = [None, None];
            for (i, asset) in std::iter::once(&*self)
                .chain(monochrome.as_deref())
                .enumerate()
            {
                if let Some(bounds) = asset.painted_bounds() {
                    regions[i] = Some(asset.content_on(canvas, fit, bounds));
                    if fit.to == FitTo::Optical || fit.mode == FitMode::Contain {
                        centers[i] = asset.center_on(canvas, fit, bounds);
                    }
                }
            }
            let region = regions.into_iter().flatten().reduce(|a, b| Bounds {
                left: a.left.min(b.left),
                top: a.top.min(b.top),
                right: a.right.max(b.right),
                bottom: a.bottom.max(b.bottom),
            });
            if let Some(region) = region {
                let center = centers
                    .into_iter()
                    .flatten()
                    .reduce(|a, b| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0));
                if fit.to != FitTo::Optical && fit.mode == FitMode::Contain {
                    note = center.and_then(|center| optical_finding(fit, region, center));
                    if note.is_some() {
                        advice = "Try --fit-to optical to account for uneven weight, then inspect again before choosing --fit.";
                    } else if monochrome.is_some() && offset_from_center(region).is_none() {
                        advice = "The combined bounds are already centered. Check the two layers together in preview.";
                    }
                }
                fit.to = match (fit.to, center) {
                    (FitTo::ViewBox, _) => FitTo::ViewBox,
                    (FitTo::Optical, Some(center)) => FitTo::OpticalRegion { region, center },
                    _ => FitTo::Region(region),
                };
            }
        }
        self.place_foreground(fit, regions[0], advice);
        if let Some(layer) = monochrome {
            layer.place_foreground(fit, regions[1], advice);
            if regions[0].is_none() {
                layer.analysis.diagnostics.extend(note.take());
            }
        }
        self.analysis.diagnostics.extend(note);
        Ok(())
    }

    fn place_foreground(&mut self, fit: Fit, region: Option<Bounds>, advice: &str) {
        self.fit_canvas(adaptive::ADAPTIVE_ICON_SIZE, fit);
        if fit.to == FitTo::ViewBox {
            // Cover can crop the source bounds, so measure the visible part.
            let visible = match fit.mode {
                FitMode::Contain => region,
                FitMode::Cover => self.painted_bounds(),
            };
            if let Some((dx, dy)) = visible.and_then(offset_from_center) {
                let offset = displacement(dx, dy, ["left of", "right of", "above", "below"]);
                self.analysis.diagnostics.push(Diagnostic {
                    code: DiagnosticCode::OffCenterContent,
                    severity: Severity::Info,
                    message: format!(
                        "the content's center is {offset} the layer's center because --fit centers the viewBox"
                    ),
                    location: None,
                    suggestion: Some(advice.to_owned()),
                });
            }
        }
        if let Some(reach) = self.painted_reach() {
            let zone = adaptive::SafeZone::of_fitted(&self.drawable, fit.size, reach);
            let remedy = match (zone.max_fit, zone.recommended_fit) {
                (Some(max), Some(recommended)) => format!(
                    "Scale the artwork into the circle with --fit {} or smaller; --fit {} \
                     leaves it comfortable room (a heuristic: content within {}dp of the \
                     centre).",
                    crate::xml::number(max),
                    crate::xml::number(recommended),
                    crate::xml::number(zone.recommended_reach)
                ),
                (Some(max), None) => format!(
                    "Scale the artwork into the circle with --fit {} or smaller.",
                    crate::xml::number(max)
                ),
                (None, _) => "No --fit of 1dp or more brings the content inside the circle; \
                      center the fit region on the content."
                    .to_owned(),
            };
            self.analysis
                .diagnostics
                .extend(adaptive::safe_zone_finding(reach, "content", remedy));
            self.analysis.safe_zone = Some(zone);
        }
    }

    /// Content bounds when they stop short of some edge of the 108dp layer.
    fn short_of_layer(&self) -> Option<Bounds> {
        let far = adaptive::ADAPTIVE_ICON_SIZE - 1e-3;
        self.analysis.metrics.content_bounds.filter(|bounds| {
            bounds.left > 1e-3 || bounds.top > 1e-3 || bounds.right < far || bounds.bottom < far
        })
    }
}

fn offset_from_center(bounds: Bounds) -> Option<(f32, f32)> {
    let center = adaptive::ADAPTIVE_ICON_SIZE / 2.0;
    let dx = (bounds.left + bounds.right) / 2.0 - center;
    let dy = (bounds.top + bounds.bottom) / 2.0 - center;
    (dx.hypot(dy) > OFF_CENTER_NOTE).then_some((dx, dy))
}

fn optical_finding(fit: Fit, region: Bounds, center: (f32, f32)) -> Option<Diagnostic> {
    let (zoom, x, y) = fit.region_placement(region, Some(center))?;
    let middle = adaptive::ADAPTIVE_ICON_SIZE / 2.0;
    // The SVG may already have padding that centers its optical anchor.
    if fit.to == FitTo::ViewBox && (x - middle).hypot(y - middle) <= OFF_CENTER_NOTE {
        return None;
    }
    let dx = ((region.left + region.right) / 2.0 - x) * zoom;
    let dy = ((region.top + region.bottom) / 2.0 - y) * zoom;
    if dx.hypot(dy) <= OFF_CENTER_NOTE {
        return None;
    }
    let horizontal = if dx > 0.0 { "left" } else { "right" };
    let vertical = if dy > 0.0 { "top" } else { "bottom" };
    let weight = if dx.abs() >= 0.5 && dy.abs() >= 0.5 {
        format!("{vertical}-{horizontal}")
    } else if dy.abs() > dx.abs() {
        vertical.to_owned()
    } else {
        horizontal.to_owned()
    };
    let shift = displacement(dx, dy, ["left", "right", "up", "down"]);
    Some(Diagnostic {
        code: DiagnosticCode::UnevenVisualWeight,
        severity: Severity::Info,
        message: format!(
            "the artwork is {weight}-heavy; --fit-to optical shifts the bounds \
             {shift} compared with --fit-to content"
        ),
        location: None,
        suggestion: Some(if fit.to == FitTo::ViewBox {
            "Inspect again with --fit-to optical: it sizes the paint without viewBox padding, so the same --fit can enlarge the mark. Preview before generating."
        } else {
            "Preview with --fit-to optical, then inspect again before choosing --fit. Optical centering can shrink the artwork to keep it inside the fit square."
        }.to_owned()),
    })
}

fn displacement(dx: f32, dy: f32, [left, right, up, down]: [&str; 4]) -> String {
    let axis = |offset: f32, negative: &str, positive: &str| {
        (offset.abs() >= 0.05).then(|| {
            format!(
                "{}dp {}",
                short(offset.abs()),
                if offset < 0.0 { negative } else { positive }
            )
        })
    };
    [axis(dx, left, right), axis(dy, up, down)]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" and ")
}

/// What flattening changed, as `2 colors and 1 gradient`.
fn flattened(flattening: Flattening) -> String {
    let plural =
        |count: usize, noun: &str| format!("{count} {noun}{}", if count == 1 { "" } else { "s" });
    match (flattening.colors, flattening.gradients) {
        (colors, 0) => plural(colors, "color"),
        (0, gradients) => plural(gradients, "gradient"),
        (colors, gradients) => format!(
            "{} and {}",
            plural(colors, "color"),
            plural(gradients, "gradient")
        ),
    }
}

/// Bounds as `left..right × top..bottom` in dp.
pub(crate) fn span(bounds: Bounds) -> String {
    format!(
        "{}..{} × {}..{}dp",
        short(bounds.left),
        short(bounds.right),
        short(bounds.top),
        short(bounds.bottom)
    )
}

/// One-decimal dp value for messages.
fn short(value: f32) -> String {
    let text = format!("{value:.1}");
    text.strip_suffix(".0").map(str::to_owned).unwrap_or(text)
}
