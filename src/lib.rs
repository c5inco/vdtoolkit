//! Internal implementation of the `vdt` command-line tool.
//!
//! This crate is not a supported Rust library. Its items are public only so
//! the `vdt` binary, the WebAssembly bindings in `bindings/wasm`, and the
//! integration tests can share one converter. They are hidden from generated
//! docs and may change in any release without notice; use the `vdt` CLI.

mod adaptive;
mod analysis;
mod bitmap;
mod compose;
mod css;
mod draw;
mod error;
mod expansion;
mod icon;
mod kotlin;
mod notification;
mod optimize;
mod preview;
mod render;
mod resource;
mod short_path;
mod svg;
mod vector;
mod vector_xml;
mod xml;

use std::path::Path;

#[doc(hidden)]
pub use adaptive::{
    ADAPTIVE_ICON_MASK_RADIUS, ADAPTIVE_ICON_RECOMMENDED_REACH, ADAPTIVE_ICON_SAFE_RADIUS,
    ADAPTIVE_ICON_SAFE_ZONE, ADAPTIVE_ICON_SIZE, ADAPTIVE_ICON_VISIBLE_DIAMETER, Fit, FitMode,
    FitTo, LEGACY_ICON_DENSITIES, LEGACY_ICON_KEYLINE, LEGACY_ICON_SIZE, OPTICAL_WEIGHT, SafeZone,
    adaptive_icon_xml, color_resource_xml,
};
#[doc(hidden)]
pub use analysis::{
    Analysis, AnalysisReport, Bounds, Compatibility, Diagnostic, DiagnosticCode, ElementLocation,
    Metrics, MetricsReport, Severity,
};
#[doc(hidden)]
pub use bitmap::{
    ADAPTIVE_ICON_MAX_PIXELS, ImageFormat, LayerImage, LayerKind, analyze_layer_image,
};
#[doc(hidden)]
pub use compose::{Kotlin, is_kotlin_name, kotlin_name};
#[doc(hidden)]
pub use draw::Painter;
#[doc(hidden)]
pub use error::{Error, Result};
#[doc(hidden)]
pub use icon::IconKind;
#[doc(hidden)]
pub use notification::{Flattening, NOTIFICATION_ICON_LIVE_AREA, NOTIFICATION_ICON_SIZE};
#[doc(hidden)]
pub use preview::{AdaptiveIcon, PREVIEW_ICON_PIXELS, PREVIEW_PIXELS, PreviewLayer};
#[doc(hidden)]
pub use resource::{is_resource_name, resource_name};

/// A converted SVG and its compatibility analysis.
///
/// An asset converted for the draw target — [`convert_draw`] or
/// [`convert_draw_with_options`] — carries what only drawn paths can express:
/// a group's opacity, a dashed stroke, a blend mode, any clip path, and an
/// alpha or luminance mask. [`Asset::to_draw_kotlin`] writes all of it, and the
/// render methods draw all of it. [`Asset::to_xml`] and [`Asset::to_kotlin`]
/// write the subset a drawable or an `ImageVector` can hold, so they silently
/// drop a group's opacity, a dash, a blend mode, a mask, and all but the first
/// shape of a clip path, and they write a clip path filled by the nonzero rule
/// whatever it was: a clip that subtracts comes out as the intersection it is
/// not. Convert with [`convert`] for those targets.
#[doc(hidden)]
#[derive(Clone, Debug)]
pub struct Asset {
    drawable: vector::VectorDrawable,
    /// Compatibility, minimum Android API, diagnostics, and source metrics.
    pub analysis: Analysis,
    declared_size: bool,
    /// Set by `optimize`: path data is written in its shortest form.
    short_paths: bool,
    /// Original paints collapsed while lowering for a notification icon.
    whitening: notification::Whitening,
}

impl Asset {
    /// Serialize this asset as deterministic Android VectorDrawable XML.
    pub fn to_xml(&self) -> String {
        xml::write(&self.drawable, self.short_paths)
    }

    /// Measure the current readable XML, including optimization and fitting.
    /// This serializes the drawable only when the size is requested.
    pub fn estimated_xml_bytes(&self) -> usize {
        self.to_xml().len()
    }

    /// Consume the asset to report its analysis and current readable XML size.
    pub fn into_analysis(self) -> AnalysisReport {
        let bytes = self.estimated_xml_bytes();
        AnalysisReport::new(self.analysis, bytes)
    }

    /// Serialize this asset as Kotlin that draws the artwork's paths directly
    /// with Compose, as a `Painter`.
    ///
    /// `name` is the name of the generated `remember` function and of the
    /// private `Painter` class, and `package` an optional `package`
    /// declaration.
    ///
    /// The output is for an asset converted with [`convert_draw_with_options`]
    /// or [`convert_draw_file_with_options`], which keep a group's opacity, a
    /// dashed stroke, a blend mode, any clip path, and an alpha or luminance
    /// mask. An asset converted for a drawable has none of those and draws the
    /// same either way.
    pub fn to_draw_kotlin(&self, name: &str, package: Option<&str>) -> String {
        draw::write(&self.drawable, &draw::Painter { name, package })
    }

    /// Serialize this asset as Kotlin that builds an equivalent Compose
    /// `ImageVector`.
    ///
    /// `name` is the name of the generated property, and `package` an
    /// optional `package` declaration. Compose draws the vector itself, so
    /// nothing here follows the VectorDrawable output format: a gradient, an
    /// even-odd fill, or a clip path needs no particular Android API level,
    /// and `minimum_api` does not describe what is written. An optimized
    /// asset carries its shortened numbers.
    pub fn to_kotlin(&self, name: &str, package: Option<&str>) -> String {
        compose::write(&self.drawable, &compose::Kotlin { name, package })
    }

    /// Serialize this asset as deterministic, whitespace-minimized
    /// VectorDrawable XML.
    pub fn to_compact_xml(&self) -> String {
        xml::compact(&self.to_xml())
    }

    /// Safely reduce numeric precision in the generated drawable, and write
    /// its path data in the shortest form Android reads as the same points.
    pub fn optimize(&mut self) {
        optimize::optimize(&mut self.drawable);
        self.short_paths = true;
    }

    /// Scale `android:width` and `android:height` down so neither exceeds
    /// `max_dp`, keeping the viewport. Returns whether the size changed.
    ///
    /// The larger side lands exactly on the cap and the other rounds to a whole
    /// dp, so the aspect ratio can shift by at most half a dp.
    pub fn fit_within(&mut self, max_dp: f32) -> bool {
        let drawable = &mut self.drawable;
        let (width, height) = (drawable.width_dp, drawable.height_dp);
        if max_dp.is_nan() || max_dp <= 0.0 || width.max(height) <= max_dp {
            return false;
        }
        let scaled = |side: f32| (side * max_dp / width.max(height)).round().max(1.0);
        if width >= height {
            drawable.width_dp = max_dp;
            drawable.height_dp = scaled(height);
        } else {
            drawable.width_dp = scaled(width);
            drawable.height_dp = max_dp;
        }
        self.resized();
        true
    }

    /// Set `android:width` and `android:height` so the longer side is
    /// `size_dp` and the other keeps the aspect ratio exactly. The viewport is
    /// kept, so the drawing is unchanged apart from its size.
    pub fn set_size(&mut self, size_dp: f32) -> Result<()> {
        if !(size_dp.is_finite() && size_dp > 0.0) {
            return Err(Error::InvalidInput(format!(
                "size must be a positive number of dp, got {size_dp}"
            )));
        }
        let drawable = &mut self.drawable;
        let (width, height) = (drawable.width_dp, drawable.height_dp);
        if width >= height {
            drawable.width_dp = size_dp;
            drawable.height_dp = height * size_dp / width;
        } else {
            drawable.width_dp = width * size_dp / height;
            drawable.height_dp = size_dp;
        }
        self.resized();
        Ok(())
    }

    /// Whether the SVG declared its own `width` or `height`. An SVG with only
    /// a `viewBox` has no size of its own, so its viewBox units become dp.
    pub fn has_declared_size(&self) -> bool {
        self.declared_size
    }

    /// Update the metrics and the large-dimensions warning after the drawable
    /// size changed.
    fn resized(&mut self) {
        let (width, height) = (self.drawable.width_dp, self.drawable.height_dp);
        self.analysis.metrics.width = width;
        self.analysis.metrics.height = height;
        self.analysis.diagnostics.retain(|diagnostic| {
            diagnostic.code.as_str() != DiagnosticCode::LargeDimensions.as_str()
        });
        self.analysis
            .diagnostics
            .extend(vector::large_dimensions_warning(width, height));
    }

    /// Turn this asset into an adaptive icon layer: a 108dp square drawable
    /// whose content is scaled uniformly and centered so the source viewport
    /// fits inside, or covers, a `fit` dp square.
    ///
    /// Use [`Fit::contain`] with [`ADAPTIVE_ICON_SIZE`] to scale the whole
    /// artwork onto the layer and [`ADAPTIVE_ICON_SAFE_ZONE`] to keep it
    /// inside the area no launcher mask hides. Use [`Fit::cover`] for a
    /// background, which must paint every pixel: non-square artwork then fills
    /// the layer and the layer crops what overflows. Rendering is unchanged
    /// apart from placement and that cropping, so the compatibility is
    /// preserved. Paint past the source viewport stays hidden, as it is in a
    /// browser: when the layer would show it, the fit adds a clip to the
    /// viewport, which needs API 24 if the artwork has clips of its own.
    ///
    /// With [`FitTo::Content`] the painted content, not the viewport, is
    /// scaled into the square and centered, which corrects artwork drawn
    /// off-center in its viewBox; [`FitTo::Optical`] also moves it part of
    /// the way toward the center of its painted area, for art whose weight
    /// sits to one side. The viewBox clip still applies, so the
    /// layer shows what the SVG shows. This applies to whatever layer it is
    /// given; [`Asset::to_icon`] is what keeps a background on its viewBox.
    ///
    /// Fitting clears [`Analysis::safe_zone`], `VDT019`, `VDT028` and `VDT029`,
    /// which describe an earlier placement; call [`Asset::to_icon`] to measure
    /// the new one.
    pub fn fit_adaptive_layer(&mut self, fit: Fit) -> Result<()> {
        if !(fit.size > 0.0 && fit.size <= adaptive::ADAPTIVE_ICON_SIZE) {
            return Err(Error::InvalidInput(format!(
                "adaptive layer fit must be between 0 and {} dp, got {}",
                adaptive::ADAPTIVE_ICON_SIZE,
                fit.size
            )));
        }
        self.fit_canvas(adaptive::ADAPTIVE_ICON_SIZE, fit);
        Ok(())
    }

    /// Turn this asset into a notification icon: every fill and stroke
    /// flattened to white, keeping opacity, on a 24dp square canvas whose
    /// content is scaled uniformly and centered to fit inside a `fit` dp
    /// square. Returns what the flattening changed.
    ///
    /// Android draws a status bar and notification icon from its alpha channel
    /// alone and tints it with the system color, so color in the source cannot
    /// survive. Use [`NOTIFICATION_ICON_SIZE`] as the fit for artwork that
    /// already carries its own padding, such as a Material system icon, and
    /// [`NOTIFICATION_ICON_LIVE_AREA`] for artwork drawn edge to edge. Paint
    /// past the source viewport stays hidden, as it is in a browser: when the
    /// canvas would show it, the fit adds a clip to the viewport, which needs
    /// API 24 if the artwork has clips of its own.
    pub fn to_notification_icon(&mut self, fit: Fit) -> Result<Flattening> {
        if !(fit.size > 0.0 && fit.size <= notification::NOTIFICATION_ICON_SIZE) {
            return Err(Error::InvalidInput(format!(
                "notification icon fit must be between 0 and {} dp, got {}",
                notification::NOTIFICATION_ICON_SIZE,
                fit.size
            )));
        }
        let flattening =
            notification::whiten(&mut self.drawable, std::mem::take(&mut self.whitening));
        self.fit_canvas(notification::NOTIFICATION_ICON_SIZE, fit);
        // Flattening a gradient to solid white can lower the minimum API, and
        // only the clip the fit can add raises it.
        self.analysis.minimum_api = self
            .analysis
            .minimum_api
            .map(|_| self.drawable.minimum_api());
        self.analysis.diagnostics.retain(|diagnostic| {
            diagnostic.code.as_str() != DiagnosticCode::ApiLevelRequirement.as_str()
        });
        if self.analysis.minimum_api.is_some() {
            self.analysis
                .diagnostics
                .extend(vector::api_level_note(&self.drawable));
        }
        Ok(flattening)
    }

    /// Where the painted content of this unfitted asset lands on the 108dp
    /// adaptive layer when `fit`'s size and mode place its viewBox, or `None`
    /// when nothing is painted.
    ///
    /// These are the bounds of what it paints, limited to the viewBox, as the
    /// fit maps them. They are measured by rendering, so paint that a clip or
    /// a mask hides does not count. Pass the union of several layers' regions as [`FitTo::Region`]
    /// to center them together, so a foreground and its monochrome version
    /// keep their alignment.
    pub fn content_region(&self, fit: Fit) -> Option<Bounds> {
        self.content_on(adaptive::ADAPTIVE_ICON_SIZE, fit)
    }

    /// Where the center of the area this unfitted asset paints lands on the
    /// 108dp adaptive layer when `fit`'s size and mode place its viewBox, as
    /// `(x, y)` in dp, or `None` when nothing is painted.
    ///
    /// Each pixel of what it paints inside [`Asset::content_region`] counts by
    /// its alpha, so faint and antialiased paint weighs less than solid
    /// paint. Pass it with that region as [`FitTo::OpticalRegion`], or the
    /// mean of several layers' centers with the union of their regions, to
    /// center them optically together.
    pub fn content_center(&self, fit: Fit) -> Option<(f32, f32)> {
        self.center_on(adaptive::ADAPTIVE_ICON_SIZE, fit)
    }

    /// Content bounds mapped by a viewBox fit of `fit`'s size and mode onto a
    /// `canvas` dp square.
    fn content_on(&self, canvas: f32, fit: Fit) -> Option<Bounds> {
        let (scale, dx, dy) = self.viewbox_placement(canvas, fit);
        self.painted_bounds().map(|bounds| Bounds {
            left: bounds.left * scale + dx,
            top: bounds.top * scale + dy,
            right: bounds.right * scale + dx,
            bottom: bounds.bottom * scale + dy,
        })
    }

    /// The center of the painted area mapped as [`Asset::content_on`] maps
    /// its bounds.
    fn center_on(&self, canvas: f32, fit: Fit) -> Option<(f32, f32)> {
        let (scale, dx, dy) = self.viewbox_placement(canvas, fit);
        let (x, y) = adaptive::painted_center(&self.drawable, self.painted_bounds()?)?;
        Some((x * scale + dx, y * scale + dy))
    }

    /// The bounds of what this asset paints inside its viewBox, in viewport
    /// units.
    fn painted_bounds(&self) -> Option<Bounds> {
        adaptive::painted_bounds(&self.drawable, self.analysis.metrics.content_bounds?)
    }

    /// Scale and offsets of a viewBox fit of `fit`'s size and mode onto a
    /// `canvas` dp square.
    fn viewbox_placement(&self, canvas: f32, fit: Fit) -> (f32, f32, f32) {
        let metrics = &self.analysis.metrics;
        Fit {
            to: FitTo::ViewBox,
            ..fit
        }
        .placement(metrics.viewport_width, metrics.viewport_height, canvas)
    }

    /// Scale the content uniformly into, or over, a centered `fit` dp square
    /// on a `canvas` dp square, updating the metrics that placement changes.
    fn fit_canvas(&mut self, canvas: f32, fit: Fit) {
        // Content is centered as the region it occupies under a viewBox fit,
        // which a region fit then scales into the square. Artwork with
        // nothing painted has nothing to center, so its viewBox is placed.
        let fit = match fit.to {
            FitTo::Content => Fit {
                to: self
                    .content_on(canvas, fit)
                    .map_or(FitTo::ViewBox, FitTo::Region),
                ..fit
            },
            FitTo::Optical => Fit {
                // Content too thin for the probe to sample has no measured
                // center, so it is centered on its bounds, as content is.
                to: match (self.content_on(canvas, fit), self.center_on(canvas, fit)) {
                    (Some(region), Some(center)) => FitTo::OpticalRegion { region, center },
                    (Some(region), None) => FitTo::Region(region),
                    (None, _) => FitTo::ViewBox,
                },
                ..fit
            },
            FitTo::ViewBox | FitTo::Region(_) | FitTo::OpticalRegion { .. } => fit,
        };
        let metrics = &self.analysis.metrics;
        let (scale, dx, dy) =
            fit.placement(metrics.viewport_width, metrics.viewport_height, canvas);
        let clipped = adaptive::fit_square(&mut self.drawable, canvas, fit);
        // The canvas replaces the source size, so a large-dimensions warning
        // about the source no longer describes the output, and reach and
        // centring measured at an earlier placement no longer describe this
        // one.
        self.analysis.diagnostics.retain(|diagnostic| {
            ![
                DiagnosticCode::LargeDimensions.as_str(),
                DiagnosticCode::OutsideSafeZone.as_str(),
                DiagnosticCode::OffCenterContent.as_str(),
                DiagnosticCode::UnevenVisualWeight.as_str(),
            ]
            .contains(&diagnostic.code.as_str())
        });
        self.analysis.safe_zone = None;
        let metrics = &mut self.analysis.metrics;
        metrics.width = canvas;
        metrics.height = canvas;
        metrics.viewport_width = canvas;
        metrics.viewport_height = canvas;
        if clipped {
            metrics.clip_paths += 1;
            metrics.path_commands += 5;
        }
        // Content bounds stay limited to the viewport, which is now the
        // canvas: a content fit can scale the source viewBox past it.
        metrics.content_bounds = metrics.content_bounds.and_then(|bounds| {
            let bounds = Bounds {
                left: (bounds.left * scale + dx).max(0.0),
                top: (bounds.top * scale + dy).max(0.0),
                right: (bounds.right * scale + dx).min(canvas),
                bottom: (bounds.bottom * scale + dy).min(canvas),
            };
            (bounds.right > bounds.left && bounds.bottom > bounds.top).then_some(bounds)
        });
        // A clip beside the artwork's own clips needs API 24 in a drawable,
        // and the note names it even when a gradient already needs API 24.
        // The fit never lowers the level, so a draw-target asset, which needs
        // API 29 for a blend mode or none at all, keeps its own.
        let level = self.drawable.minimum_api();
        if clipped
            && self
                .analysis
                .minimum_api
                .is_some_and(|current| level >= current)
        {
            self.analysis.minimum_api = Some(level);
            self.analysis.diagnostics.retain(|diagnostic| {
                diagnostic.code.as_str() != DiagnosticCode::ApiLevelRequirement.as_str()
            });
            self.analysis
                .diagnostics
                .extend(vector::api_level_note(&self.drawable));
        }
    }

    /// How far painted content reaches from the centre of a fitted adaptive
    /// layer, in dp, or `None` when nothing is painted.
    ///
    /// The layer is rendered and measured pixel by pixel, because a launcher
    /// mask is a circle and a bounding box cannot answer a question about
    /// distance from the centre: the corners of a box are further out than
    /// the artwork inside it, so a round logo would look like it leaves the
    /// safe zone when it does not.
    pub fn painted_reach(&self) -> Option<f32> {
        adaptive::painted_reach(&self.drawable)
    }

    /// Whether a fitted adaptive layer paints every pixel of the 108dp layer.
    ///
    /// The layer is rendered at one pixel per dp with clipping, fill rules,
    /// and alpha applied, so letterboxed non-square artwork, inset clips,
    /// holes, and transparent paint all count as not filling. Uncovered areas
    /// in a background show through launcher masks and parallax.
    pub fn fills_adaptive_layer(&self) -> bool {
        let size = adaptive::ADAPTIVE_ICON_SIZE as u32;
        render::render(&self.drawable, size, size)
            .is_some_and(|pixmap| pixmap.pixels().iter().all(|pixel| pixel.alpha() > 0))
    }

    /// Fraction of the drawable's pixels that any paint reaches, from 0 for
    /// empty artwork to 1 for artwork that covers every pixel.
    ///
    /// The drawable is rendered at one pixel per dp with clipping, fill rules,
    /// and alpha applied. A notification icon close to 1 is likely a solid
    /// plate rather than a silhouette, which the system tints into a filled
    /// square.
    pub fn painted_coverage(&self) -> f32 {
        let width = self.drawable.width_dp.round().max(1.0) as u32;
        let height = self.drawable.height_dp.round().max(1.0) as u32;
        let Some(pixmap) = render::render(&self.drawable, width, height) else {
            return 0.0;
        };
        let pixels = pixmap.pixels();
        if pixels.is_empty() {
            return 0.0;
        }
        let painted = pixels.iter().filter(|pixel| pixel.alpha() > 0).count();
        painted as f32 / pixels.len() as f32
    }

    /// A 108dp adaptive icon layer filled with one solid `#RRGGBB` or
    /// `#AARRGGBB` color, for composing a legacy icon over a color background.
    pub fn solid_adaptive_layer(color: &str) -> Result<Asset> {
        let (rgb, alpha) = adaptive::parse_color(color).ok_or_else(|| {
            Error::InvalidInput(format!("color must be #RRGGBB or #AARRGGBB, got {color:?}"))
        })?;
        Ok(Self::synthesized(adaptive::solid_layer(rgb, alpha), &[]))
    }

    /// A legacy launcher icon for devices below API 26: the fitted
    /// `background` and `foreground` layers composed under a circular clip,
    /// with the 72dp area launchers show mapped onto the 44dp circle keyline
    /// of a 48dp icon. Fit both layers with [`Asset::fit_adaptive_layer`]
    /// first.
    ///
    /// The result needs API 24 when a layer uses gradients, even-odd fills, or
    /// clip paths of its own, including the clip a fit gives a foreground
    /// whose paint reaches past its viewport, unless the background is one
    /// solid color. [`Asset::to_webp`] renders a lossless fallback for
    /// earlier devices.
    pub fn legacy_launcher_icon(background: &Asset, foreground: &Asset) -> Asset {
        let (scale, offset) = adaptive::legacy_mapping();
        let (drawable, folded) = adaptive::legacy_icon(&background.drawable, &foreground.drawable);
        let mut asset = Self::synthesized(drawable, &[background, foreground]);
        // A foreground's fit clip folded into the keyline is one clip fewer,
        // with commands of its own.
        if let Some(change) = folded {
            let metrics = &mut asset.analysis.metrics;
            metrics.clip_paths -= 1;
            metrics.path_commands = metrics.path_commands.saturating_add_signed(change);
        }
        if let Some(bounds) = &mut asset.analysis.metrics.content_bounds {
            let map = |value: f32| (value * scale + offset).clamp(0.0, adaptive::LEGACY_ICON_SIZE);
            *bounds = Bounds {
                left: map(bounds.left),
                top: map(bounds.top),
                right: map(bounds.right),
                bottom: map(bounds.bottom),
            };
        }
        asset
    }

    /// Render the drawable at `width` × `height` pixels and return
    /// unpremultiplied RGBA8 pixels, row by row from the top left.
    ///
    /// Geometry, fill rules, strokes, gradients, alpha, and clip scope follow
    /// VectorDrawable semantics, with anti-aliasing.
    pub fn render_rgba(&self, width: u32, height: u32) -> Result<Vec<u8>> {
        let pixmap = self.render(width, height)?;
        Ok(pixmap
            .pixels()
            .iter()
            .flat_map(|pixel| {
                let color = pixel.demultiply();
                [color.red(), color.green(), color.blue(), color.alpha()]
            })
            .collect())
    }

    /// Render the drawable at `width` × `height` pixels as a PNG, as
    /// [`Asset::render_rgba`] does.
    pub fn to_png(&self, width: u32, height: u32) -> Result<Vec<u8>> {
        self.render(width, height)?
            .encode_png()
            .map_err(|error| Error::InvalidInput(format!("cannot encode PNG: {error}")))
    }

    /// Render the drawable at `width` × `height` pixels as a lossless WebP,
    /// as [`Asset::render_rgba`] does.
    pub fn to_webp(&self, width: u32, height: u32) -> Result<Vec<u8>> {
        let rgba = self.render_rgba(width, height)?;
        let mut webp = Vec::new();
        image_webp::WebPEncoder::new(&mut webp)
            .encode(&rgba, width, height, image_webp::ColorType::Rgba8)
            .map_err(|error| Error::InvalidInput(format!("cannot encode WebP: {error}")))?;
        Ok(webp)
    }

    fn render(&self, width: u32, height: u32) -> Result<tiny_skia::Pixmap> {
        render::render(&self.drawable, width, height)
            .ok_or_else(|| Error::InvalidInput(format!("cannot render at {width} × {height} px")))
    }

    fn synthesized(drawable: vector::VectorDrawable, layers: &[&Asset]) -> Asset {
        let mut metrics = Metrics {
            width: drawable.width_dp,
            height: drawable.height_dp,
            viewport_width: drawable.viewport_width,
            viewport_height: drawable.viewport_height,
            ..Metrics::default()
        };
        let mut compatibility = Compatibility::Exact;
        for layer in layers {
            let source = &layer.analysis.metrics;
            metrics.paths += source.paths;
            metrics.path_commands += source.path_commands;
            metrics.groups += source.groups;
            metrics.gradients += source.gradients;
            metrics.clip_paths += source.clip_paths;
            if let Some(bounds) = source.content_bounds {
                metrics.content_bounds = Some(match metrics.content_bounds {
                    None => bounds,
                    Some(union) => Bounds {
                        left: union.left.min(bounds.left),
                        top: union.top.min(bounds.top),
                        right: union.right.max(bounds.right),
                        bottom: union.bottom.max(bounds.bottom),
                    },
                });
            }
            compatibility.worsen(layer.analysis.compatibility);
        }
        if layers.is_empty() {
            metrics.paths = 1;
            metrics.path_commands = 5;
            metrics.content_bounds = Some(Bounds {
                left: 0.0,
                top: 0.0,
                right: drawable.viewport_width,
                bottom: drawable.viewport_height,
            });
        } else {
            metrics.clip_paths += 1;
            metrics.path_commands += 6;
        }
        metrics.groups += drawable
            .children
            .iter()
            .filter(|node| matches!(node, vector::VectorNode::Group(_)))
            .count();
        let minimum_api = Some(drawable.minimum_api());
        let diagnostics = vector::api_level_note(&drawable).into_iter().collect();
        Asset {
            drawable,
            analysis: Analysis {
                compatibility,
                minimum_api,
                diagnostics,
                metrics,
                image: None,
                safe_zone: None,
            },
            declared_size: true,
            short_paths: false,
            whitening: Default::default(),
        }
    }
}

/// Remove formatting whitespace from XML that has no meaningful text nodes.
///
/// This is useful for the adaptive icon and values resources generated by the
/// command-line interface. Do not use it on arbitrary XML containing text.
#[doc(hidden)]
pub fn compact_xml(xml: &str) -> String {
    xml::compact(xml)
}

/// Analyze an SVG file without converting it.
#[doc(hidden)]
pub fn analyze_file(path: &Path) -> Result<AnalysisReport> {
    analyze_file_with_options(path, false)
}

/// Analyze an SVG file without converting it, optionally allowing approximations.
#[doc(hidden)]
pub fn analyze_file_with_options(path: &Path, allow_approximate: bool) -> Result<AnalysisReport> {
    let source = std::fs::read(path).map_err(|source| Error::Read {
        path: path.to_owned(),
        source,
    })?;
    analyze_with_options(&source, allow_approximate)
}

/// Analyze SVG bytes without converting them.
#[doc(hidden)]
pub fn analyze(source: &[u8]) -> Result<AnalysisReport> {
    analyze_with_options(source, false)
}

/// Analyze SVG bytes without converting them, optionally allowing approximations.
#[doc(hidden)]
pub fn analyze_with_options(source: &[u8], allow_approximate: bool) -> Result<AnalysisReport> {
    if bitmap::ImageFormat::sniff(source).is_some() {
        return Err(Error::InvalidInput(
            "this is a raster image, not an SVG".to_owned(),
        ));
    }
    let processed = svg::process(source, true, allow_approximate)?;
    let bytes = processed
        .drawable
        .as_ref()
        .map_or(0, |drawable| xml::write(drawable, false).len());
    Ok(AnalysisReport::new(processed.analysis, bytes))
}

/// Analyze an SVG file as an icon of `kind` fitted to `fit` dp, without
/// writing anything, as [`analyze_as`] does.
#[doc(hidden)]
pub fn analyze_file_as(path: &Path, kind: IconKind, fit: Fit) -> Result<AnalysisReport> {
    analyze_file_as_with_options(path, kind, fit, false)
}

/// Analyze an SVG file as an icon of `kind` fitted to `fit` dp, optionally allowing approximations.
#[doc(hidden)]
pub fn analyze_file_as_with_options(
    path: &Path,
    kind: IconKind,
    fit: Fit,
    allow_approximate: bool,
) -> Result<AnalysisReport> {
    let source = std::fs::read(path).map_err(|source| Error::Read {
        path: path.to_owned(),
        source,
    })?;
    analyze_as_with_options(&source, kind, fit, allow_approximate)
}

/// Analyze SVG bytes as an icon of `kind` fitted to `fit` dp, without
/// keeping the drawable.
///
/// A convertible SVG is converted and turned into the icon with
/// [`Asset::to_icon`], so the analysis carries the kind's findings and the
/// metrics of the fitted result. An SVG that cannot be converted yields its
/// compatibility analysis alone, as [`analyze`] would.
///
/// A PNG, WebP, or JPEG is decoded as an adaptive layer image instead, the
/// way `adaptive --foreground-image` and `--background-image` do. `--fit`
/// does not apply: a raster layer is placed, never resampled. A raster
/// notification icon is rejected, because `notification` only writes a
/// vector drawable.
#[doc(hidden)]
pub fn analyze_as(source: &[u8], kind: IconKind, fit: Fit) -> Result<AnalysisReport> {
    analyze_as_with_options(source, kind, fit, false)
}

/// Analyze SVG bytes as an icon of `kind` fitted to `fit` dp, optionally allowing approximations.
#[doc(hidden)]
pub fn analyze_as_with_options(
    source: &[u8],
    kind: IconKind,
    fit: Fit,
    allow_approximate: bool,
) -> Result<AnalysisReport> {
    if bitmap::ImageFormat::sniff(source).is_some() {
        return analyze_layer_as(source, kind);
    }
    match convert_as_with_options(source, kind, fit, allow_approximate) {
        Ok(asset) => Ok(asset.into_analysis()),
        Err(Error::Incompatible(analysis)) => Ok(AnalysisReport::new(*analysis, 0)),
        Err(error) => Err(error),
    }
}

/// Decode a raster file as an adaptive icon layer and report the same
/// findings `adaptive` would, without writing anything.
fn analyze_layer_as(source: &[u8], kind: IconKind) -> Result<AnalysisReport> {
    let layer = match kind {
        IconKind::AdaptiveForeground => bitmap::LayerKind::Foreground,
        IconKind::AdaptiveBackground => bitmap::LayerKind::Background,
        IconKind::Notification => {
            return Err(Error::InvalidInput(
                "notification icons are vector drawables; a raster file is an adaptive icon layer"
                    .to_owned(),
            ));
        }
    };
    let (image, diagnostics) = bitmap::analyze_layer_image(source, layer)?;
    Ok(AnalysisReport::new(
        Analysis {
            compatibility: Compatibility::NotApplicable,
            minimum_api: None,
            diagnostics,
            metrics: Metrics {
                width: image.width as f32,
                height: image.height as f32,
                viewport_width: adaptive::ADAPTIVE_ICON_SIZE,
                viewport_height: adaptive::ADAPTIVE_ICON_SIZE,
                content_bounds: image.content,
                ..Metrics::default()
            },
            image: Some(image.format),
            safe_zone: (layer == bitmap::LayerKind::Foreground)
                .then_some(image.reach)
                .flatten()
                .map(adaptive::SafeZone::measured),
        },
        0,
    ))
}

/// Convert an SVG file exactly or with safe normalization.
#[doc(hidden)]
pub fn convert_file(path: &Path) -> Result<Asset> {
    convert_file_with_options(path, false)
}

/// Convert an SVG file, optionally allowing approximations.
#[doc(hidden)]
pub fn convert_file_with_options(path: &Path, allow_approximate: bool) -> Result<Asset> {
    let source = std::fs::read(path).map_err(|source| Error::Read {
        path: path.to_owned(),
        source,
    })?;
    convert_with_options(&source, allow_approximate)
}

/// Convert SVG bytes exactly or with safe normalization.
#[doc(hidden)]
pub fn convert(source: &[u8]) -> Result<Asset> {
    convert_with_options(source, false)
}

/// Convert SVG bytes, optionally allowing approximations.
#[doc(hidden)]
pub fn convert_with_options(source: &[u8], allow_approximate: bool) -> Result<Asset> {
    convert_source(source, allow_approximate, None, vector::Target::Vector)
}

/// Convert SVG bytes for an icon, applying its paint semantics during lowering.
#[doc(hidden)]
pub fn convert_as_with_options(
    source: &[u8],
    kind: IconKind,
    fit: Fit,
    allow_approximate: bool,
) -> Result<Asset> {
    let mut asset = convert_source(
        source,
        allow_approximate,
        Some(kind),
        vector::Target::Vector,
    )?;
    asset.to_icon(kind, fit)?;
    Ok(asset)
}

/// Convert an SVG file to an asset for the draw target, which keeps a group's
/// opacity, a dashed stroke, a blend mode, any clip path, and a mask.
#[doc(hidden)]
pub fn convert_draw_file_with_options(path: &Path, allow_approximate: bool) -> Result<Asset> {
    let source = std::fs::read(path).map_err(|source| Error::Read {
        path: path.to_owned(),
        source,
    })?;
    convert_draw_with_options(&source, allow_approximate)
}

/// Convert SVG bytes to an asset for the draw target.
#[doc(hidden)]
pub fn convert_draw(source: &[u8]) -> Result<Asset> {
    convert_draw_with_options(source, false)
}

/// Convert SVG bytes to an asset for the draw target, optionally allowing
/// approximations.
#[doc(hidden)]
pub fn convert_draw_with_options(source: &[u8], allow_approximate: bool) -> Result<Asset> {
    convert_source(source, allow_approximate, None, vector::Target::Draw)
}

fn convert_source(
    source: &[u8],
    allow_approximate: bool,
    kind: Option<IconKind>,
    target: vector::Target,
) -> Result<Asset> {
    if bitmap::ImageFormat::sniff(source).is_some() {
        return Err(Error::InvalidInput(
            "this is a raster image, not an SVG".to_owned(),
        ));
    }
    let processed = svg::process_as(source, true, allow_approximate, kind, target)?;
    if !processed
        .analysis
        .compatibility
        .is_convertible(allow_approximate)
    {
        return Err(Error::Incompatible(Box::new(processed.analysis)));
    }
    Ok(Asset {
        drawable: processed
            .drawable
            .expect("conversion requested for a compatible SVG"),
        analysis: processed.analysis,
        declared_size: processed.declared_size,
        short_paths: false,
        whitening: processed.whitening,
    })
}
