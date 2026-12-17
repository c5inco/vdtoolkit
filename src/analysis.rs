use serde::Serialize;

use crate::adaptive::SafeZone;
use crate::bitmap::ImageFormat;

/// How faithfully an SVG can be represented as a VectorDrawable.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Compatibility {
    /// A raster adaptive layer: not a VectorDrawable, so conversion does not apply.
    NotApplicable,
    Exact,
    ExactWithNormalization,
    Approximate,
    Unsupported,
}

impl Compatibility {
    /// Whether conversion is allowed without approximation or data loss.
    pub fn convertible(self) -> bool {
        matches!(self, Self::Exact | Self::ExactWithNormalization)
    }

    /// Whether conversion is allowed with the given options.
    pub fn is_convertible(self, allow_approximate: bool) -> bool {
        if allow_approximate {
            matches!(
                self,
                Self::Exact | Self::ExactWithNormalization | Self::Approximate
            )
        } else {
            self.convertible()
        }
    }

    pub(crate) fn worsen(&mut self, other: Self) {
        *self = (*self).max(other);
    }
}

/// Compatibility and output requirements discovered for one SVG.
#[derive(Clone, Debug, Serialize)]
pub struct Analysis {
    /// The strongest compatibility classification encountered.
    pub compatibility: Compatibility,
    /// The minimum verified Android API for converted output, when convertible.
    pub minimum_api: Option<u32>,
    /// Actionable compatibility and normalization findings.
    pub diagnostics: Vec<Diagnostic>,
    /// Geometry measurements, without serializing the drawable.
    pub metrics: Metrics,
    /// Raster format when this analysis is of a layer image rather than an SVG.
    ///
    /// `"png"`, `"webp"`, or `"jpg"`. Omitted from JSON for SVG input. When
    /// present, [`Metrics::width`] and [`Metrics::height`] are pixels,
    /// [`Metrics::viewport_width`] / [`Metrics::viewport_height`] are the
    /// 108dp layer, and [`Metrics::content_bounds`] are dp on that layer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<ImageFormat>,
    /// How far an adaptive foreground or monochrome layer's painted content
    /// reaches, and the fits that keep it inside the safe circle. Set for
    /// [`crate::IconKind::AdaptiveForeground`] with painted content; omitted
    /// from JSON otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub safe_zone: Option<SafeZone>,
}

/// Measurements collected while analyzing an SVG.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Metrics {
    /// Normalized drawable width in dp, or pixel width when [`Analysis::image`]
    /// is set.
    pub width: f32,
    /// Normalized drawable height in dp, or pixel height when
    /// [`Analysis::image`] is set.
    pub height: f32,
    /// VectorDrawable viewport width, or the 108dp adaptive layer when
    /// [`Analysis::image`] is set.
    pub viewport_width: f32,
    /// VectorDrawable viewport height, or the 108dp adaptive layer when
    /// [`Analysis::image`] is set.
    pub viewport_height: f32,
    /// Number of visible painted paths.
    pub paths: usize,
    /// Number of emitted path commands, including clip geometry.
    pub path_commands: usize,
    /// Number of normalized SVG groups.
    pub groups: usize,
    /// Number of source gradients.
    pub gradients: usize,
    /// Number of source clip paths.
    pub clip_paths: usize,
    /// Bounds of the painted paths that are emitted, including strokes,
    /// clamped to the viewport, in viewport units (dp on a fitted icon).
    ///
    /// Hidden, unpainted, and fully transparent geometry is excluded, and a
    /// transparent stroke does not widen the bounds of a visible fill.
    /// Clipping is not applied, so
    /// the bounds can be larger than what is visible. `None` when no painted
    /// path lies inside the viewport. When [`Analysis::image`] is set, this is
    /// the painted pixel box mapped onto the 108dp layer, not pixel coordinates.
    pub content_bounds: Option<Bounds>,
}

/// An analysis snapshot with the readable XML size measured for reporting.
///
/// Assets keep only [`Analysis`]; creating a report measures their current
/// drawable, including any optimization or fitting, once.
#[derive(Clone, Debug)]
pub struct AnalysisReport {
    analysis: Analysis,
    estimated_xml_bytes: usize,
}

impl AnalysisReport {
    /// Attach a measured readable XML size, or zero when there is no drawable.
    pub fn new(analysis: Analysis, estimated_xml_bytes: usize) -> Self {
        Self {
            analysis,
            estimated_xml_bytes,
        }
    }

    /// Size of the readable XML at the time this report was made.
    pub fn estimated_xml_bytes(&self) -> usize {
        self.estimated_xml_bytes
    }

    /// Metrics with the size included under the stable JSON key.
    pub fn metrics_report(&self) -> MetricsReport<'_> {
        MetricsReport::new(&self.analysis.metrics, self.estimated_xml_bytes)
    }
}

impl std::ops::Deref for AnalysisReport {
    type Target = Analysis;

    fn deref(&self) -> &Analysis {
        &self.analysis
    }
}

impl Serialize for AnalysisReport {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;

        let Analysis {
            compatibility,
            minimum_api,
            diagnostics,
            metrics,
            image,
            safe_zone,
        } = &self.analysis;
        let fields = 4 + usize::from(image.is_some()) + usize::from(safe_zone.is_some());
        let mut report = serializer.serialize_struct("Analysis", fields)?;
        report.serialize_field("compatibility", compatibility)?;
        report.serialize_field("minimum_api", minimum_api)?;
        report.serialize_field("diagnostics", diagnostics)?;
        report.serialize_field(
            "metrics",
            &MetricsReport::new(metrics, self.estimated_xml_bytes),
        )?;
        if let Some(image) = image {
            report.serialize_field("image", image)?;
        }
        if let Some(safe_zone) = safe_zone {
            report.serialize_field("safe_zone", safe_zone)?;
        }
        report.end()
    }
}

/// The stable report metrics, including a size measured at the output boundary.
#[derive(Serialize)]
pub struct MetricsReport<'a> {
    width: f32,
    height: f32,
    viewport_width: f32,
    viewport_height: f32,
    paths: usize,
    path_commands: usize,
    groups: usize,
    gradients: usize,
    clip_paths: usize,
    content_bounds: &'a Option<Bounds>,
    estimated_xml_bytes: usize,
}

impl<'a> MetricsReport<'a> {
    fn new(metrics: &'a Metrics, estimated_xml_bytes: usize) -> Self {
        let Metrics {
            width,
            height,
            viewport_width,
            viewport_height,
            paths,
            path_commands,
            groups,
            gradients,
            clip_paths,
            content_bounds,
        } = metrics;
        Self {
            width: *width,
            height: *height,
            viewport_width: *viewport_width,
            viewport_height: *viewport_height,
            paths: *paths,
            path_commands: *path_commands,
            groups: *groups,
            gradients: *gradients,
            clip_paths: *clip_paths,
            content_bounds,
            estimated_xml_bytes,
        }
    }
}

/// Axis-aligned bounds in VectorDrawable viewport units.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Bounds {
    /// Left edge.
    pub left: f32,
    /// Top edge.
    pub top: f32,
    /// Right edge.
    pub right: f32,
    /// Bottom edge.
    pub bottom: f32,
}

/// One compatibility, safety, or normalization finding.
#[derive(Clone, Debug, Serialize)]
pub struct Diagnostic {
    /// Stable machine-readable diagnostic identifier.
    pub code: DiagnosticCode,
    /// Diagnostic severity.
    pub severity: Severity,
    /// Human-readable explanation.
    pub message: String,
    /// Source element location when available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<ElementLocation>,
    /// Suggested remediation when available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
}

/// Diagnostic severity.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

/// Location of an SVG element in the source document.
#[derive(Clone, Debug, Serialize)]
pub struct ElementLocation {
    /// Local SVG element name.
    pub element: String,
    /// One-based source line.
    pub line: u32,
    /// One-based source column.
    pub column: u32,
}

/// Stable diagnostic identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum DiagnosticCode {
    #[serde(rename = "VDT001")]
    UnsupportedMask,
    #[serde(rename = "VDT002")]
    UnsupportedFilter,
    #[serde(rename = "VDT003")]
    UnsupportedGradient,
    /// A convertible drawable needs API 24 for gradients, even-odd fills, or
    /// more than one clip path. Informational: it mirrors `minimum_api` and
    /// names what raised it.
    #[serde(rename = "VDT004")]
    ApiLevelRequirement,
    #[serde(rename = "VDT005")]
    ExternalImage,
    #[serde(rename = "VDT006")]
    TextNotOutlined,
    #[serde(rename = "VDT007")]
    EmbeddedImage,
    #[serde(rename = "VDT008")]
    UnsupportedPattern,
    #[serde(rename = "VDT009")]
    UnsupportedAnimation,
    #[serde(rename = "VDT010")]
    ExternalReference,
    #[serde(rename = "VDT011")]
    NormalizationRequired,
    #[serde(rename = "VDT012")]
    UnsupportedStrokeTransform,
    #[serde(rename = "VDT013")]
    UnsupportedPaint,
    #[serde(rename = "VDT014")]
    UnsupportedClipPath,
    #[serde(rename = "VDT015")]
    UnsupportedDimensions,
    #[serde(rename = "VDT016")]
    LargeDimensions,
    /// A notification icon paints almost the whole canvas, so it tints into
    /// a filled square rather than a silhouette.
    #[serde(rename = "VDT017")]
    NotificationPlate,
    /// A notification icon has no painted content.
    #[serde(rename = "VDT018")]
    EmptyArtwork,
    /// Adaptive foreground or monochrome content leaves the 66dp safe zone.
    #[serde(rename = "VDT019")]
    OutsideSafeZone,
    /// An adaptive background does not paint every pixel of the 108dp layer.
    #[serde(rename = "VDT020")]
    BackgroundGap,
    /// Colors or gradients were flattened to white for a notification icon.
    #[serde(rename = "VDT021")]
    PaintFlattened,
    /// Wide-gamut `color()` values were resolved to the sRGB they render as.
    #[serde(rename = "VDT022")]
    WideGamutColor,
    /// An adaptive background was scaled to cover the 108dp layer, so the
    /// layer cropped what overflowed it.
    #[serde(rename = "VDT023")]
    BackgroundCropped,
    /// A bitmap background layer is not square, so Android stretches it onto
    /// the square layer.
    #[serde(rename = "VDT024")]
    BackgroundImageShape,
    /// A bitmap background layer carries fewer or more pixels than the
    /// densest screen draws the layer at.
    #[serde(rename = "VDT025")]
    BackgroundImageResolution,
    /// A bitmap foreground layer has no transparent pixels, so it covers the
    /// background layer entirely.
    #[serde(rename = "VDT026")]
    ForegroundOpaque,
    /// The drawing is too large for the one method a target writes it into.
    #[serde(rename = "VDT027")]
    TooLargeToCompile,
    /// Adaptive foreground or monochrome content is centered away from the
    /// layer's center, because the artwork is off-center in its viewBox.
    #[serde(rename = "VDT028")]
    OffCenterContent,
    /// The painted weight of an adaptive foreground pulls its optical
    /// center noticeably away from the center of its bounds.
    #[serde(rename = "VDT029")]
    UnevenVisualWeight,
}

impl DiagnosticCode {
    /// Return the stable `VDTnnn` identifier.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UnsupportedMask => "VDT001",
            Self::UnsupportedFilter => "VDT002",
            Self::UnsupportedGradient => "VDT003",
            Self::ApiLevelRequirement => "VDT004",
            Self::ExternalImage => "VDT005",
            Self::TextNotOutlined => "VDT006",
            Self::EmbeddedImage => "VDT007",
            Self::UnsupportedPattern => "VDT008",
            Self::UnsupportedAnimation => "VDT009",
            Self::ExternalReference => "VDT010",
            Self::NormalizationRequired => "VDT011",
            Self::UnsupportedStrokeTransform => "VDT012",
            Self::UnsupportedPaint => "VDT013",
            Self::UnsupportedClipPath => "VDT014",
            Self::UnsupportedDimensions => "VDT015",
            Self::LargeDimensions => "VDT016",
            Self::NotificationPlate => "VDT017",
            Self::EmptyArtwork => "VDT018",
            Self::OutsideSafeZone => "VDT019",
            Self::BackgroundGap => "VDT020",
            Self::PaintFlattened => "VDT021",
            Self::WideGamutColor => "VDT022",
            Self::BackgroundCropped => "VDT023",
            Self::BackgroundImageShape => "VDT024",
            Self::BackgroundImageResolution => "VDT025",
            Self::ForegroundOpaque => "VDT026",
            Self::TooLargeToCompile => "VDT027",
            Self::OffCenterContent => "VDT028",
            Self::UnevenVisualWeight => "VDT029",
        }
    }
}
