use crate::analysis::{
    Analysis, Compatibility, Diagnostic, DiagnosticCode, ElementLocation, Metrics, Severity,
};
use crate::error::{Error, Result};
use crate::expansion::SVG_NS;
use crate::vector::{self, VectorDrawable};

pub(crate) struct Processed {
    pub analysis: Analysis,
    pub drawable: Option<VectorDrawable>,
    /// Whether the root declares a size rather than borrowing its viewBox.
    pub declared_size: bool,
    pub whitening: crate::notification::Whitening,
}

pub(crate) fn process(
    source: &[u8],
    keep_drawable: bool,
    allow_approximate: bool,
) -> Result<Processed> {
    process_as(
        source,
        keep_drawable,
        allow_approximate,
        None,
        vector::Target::Vector,
    )
}

pub(crate) fn process_as(
    source: &[u8],
    keep_drawable: bool,
    allow_approximate: bool,
    kind: Option<crate::IconKind>,
    target: vector::Target,
) -> Result<Processed> {
    let text = std::str::from_utf8(source)?;
    reject_unsafe_xml(text)?;
    let document = roxmltree::Document::parse(text)?;
    reject_deep_nesting(&document)?;
    crate::expansion::check(&document, MAX_ELEMENT_DEPTH)?;

    let options = usvg::Options {
        resources_dir: None,
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..Default::default()
    };
    // Wide-gamut colors have to be resolved before parsing: the parser drops
    // the `color()` functions it cannot read, along with the sRGB fallbacks
    // beside them, leaving strokes unpainted and fills black.
    let resolved = crate::css::resolve_color_functions(text, &document);
    let tree = usvg::Tree::from_data(
        resolved.source.as_deref().map_or(source, str::as_bytes),
        &options,
    )?;
    let (mut compatibility, mut diagnostics) =
        preflight(&document, target, vector::masks_lower(&tree));
    if resolved.colors > 0 {
        diagnostics.push(Diagnostic {
            code: DiagnosticCode::WideGamutColor,
            severity: Severity::Info,
            message: format!(
                "resolved {} to sRGB; a vector drawable has no wide-gamut color",
                plural(resolved.colors, "wide-gamut color")
            ),
            location: None,
            suggestion: None,
        });
    }
    // A notification icon is repainted white, so the hue of an opaque fill
    // the parser drops is lost there anyway. A dropped stroke or opacity is
    // not.
    let notification = kind == Some(crate::IconKind::Notification);
    let unresolved: Vec<&ElementLocation> = resolved
        .unresolved
        .iter()
        .filter(|unresolved| !(notification && unresolved.opaque_fill))
        .map(|unresolved| &unresolved.location)
        .collect();
    if let Some(location) = unresolved.first() {
        push_unsupported(
            &mut compatibility,
            &mut diagnostics,
            DiagnosticCode::UnsupportedPaint,
            &format!(
                "{} a color() function that cannot be resolved to sRGB, so the \
                 color would be dropped along with its fallback",
                match unresolved.len() {
                    1 => "an element's paint uses".to_owned(),
                    count => format!("{count} elements' paint use"),
                }
            ),
            Some((*location).clone()),
            "Write the color as sRGB hex, or as color() in srgb, srgb-linear, or \
             display-p3 spelled without character references.",
        );
    }
    let mut metrics = Metrics::default();
    let mut options = vector::LowerOptions {
        allow_approximate,
        notification: notification.then(Default::default),
        target,
    };
    let drawable = vector::lower(
        &tree,
        &mut options,
        &mut compatibility,
        &mut diagnostics,
        &mut metrics,
    );
    // Neither Kotlin target follows the VectorDrawable output format, so no API
    // level describes the artwork for the `ImageVector` target. Drawn Kotlin
    // can need one: a blend mode that Compose falls back on below API 29.
    let minimum_api = if compatibility.is_convertible(allow_approximate) {
        match target {
            vector::Target::Vector => {
                diagnostics.extend(drawable.as_ref().and_then(vector::api_level_note));
                drawable.as_ref().map(VectorDrawable::minimum_api)
            }
            vector::Target::Draw => drawable.as_ref().and_then(|drawable| {
                vector::draw_api_level(drawable).inspect(|level| {
                    diagnostics.push(vector::draw_api_level_note(*level));
                })
            }),
        }
    } else {
        None
    };
    Ok(Processed {
        analysis: Analysis {
            compatibility,
            minimum_api,
            diagnostics,
            metrics,
            image: None,
            safe_zone: None,
        },
        drawable: keep_drawable.then_some(drawable).flatten(),
        declared_size: ["width", "height"]
            .into_iter()
            .any(|attribute| document.root_element().has_attribute(attribute)),
        whitening: options.notification.unwrap_or_default(),
    })
}

fn reject_unsafe_xml(source: &str) -> Result<()> {
    let uppercase = source.to_ascii_uppercase();
    if uppercase.contains("<!DOCTYPE") {
        return Err(Error::UnsafeXml("DOCTYPE declarations are forbidden"));
    }
    if uppercase.contains("<!ENTITY") {
        return Err(Error::UnsafeXml("entity declarations are forbidden"));
    }
    Ok(())
}

/// Deepest element nesting accepted, counting the root `<svg>` as 1. usvg and
/// the lowering recurse once per level, and the WebAssembly build first traps
/// at 338 nested `<svg>` elements; 200 also leaves room on a 1 MiB release
/// native stack and a 2 MiB debug test thread, though not on a 1 MiB debug
/// stack. A `<use>` or `url()` reference adds the depth of its target where it
/// is used. [`reject_deep_nesting`] counts written nesting only;
/// [`crate::expansion::check`] applies the same limit along references, where
/// each reference followed is a level of its own because it costs usvg more
/// stack than a child element does.
const MAX_ELEMENT_DEPTH: usize = 200;

fn reject_deep_nesting(document: &roxmltree::Document<'_>) -> Result<()> {
    // Document order visits a parent before its children, so each depth is its
    // parent's plus one without walking ancestors.
    let mut depths = vec![0; document.descendants().count()];
    for node in document.descendants().filter(roxmltree::Node::is_element) {
        let parent = node
            .parent()
            .map_or(0, |parent| depths[parent.id().get_usize()]);
        let depth = parent + 1;
        if depth > MAX_ELEMENT_DEPTH {
            return Err(Error::InvalidInput(format!(
                "SVG elements are nested more than {MAX_ELEMENT_DEPTH} levels deep; flatten nested groups and SVGs in the source artwork"
            )));
        }
        depths[node.id().get_usize()] = depth;
    }
    Ok(())
}

/// Source line starts, for turning a byte offset into a diagnostic location.
///
/// `roxmltree::Document::text_pos_at` scans the text from its start on every
/// call — the crate calls the operation "very expensive" — and preflight asks
/// for a location once per element it reports on, so a document with tens of
/// thousands of transformed groups or `<use>` references spent minutes there.
/// A run that slow outlives the sweep that started it and reads as a hang, so
/// the line starts are computed once here and a position is a binary search.
pub(crate) struct SourceLines<'a> {
    text: &'a str,
    /// Byte offset of the first character of each line, starting with 0.
    starts: Vec<usize>,
}

impl<'a> SourceLines<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        let mut starts = vec![0];
        starts.extend(text.match_indices('\n').map(|(offset, _)| offset + 1));
        Self { text, starts }
    }

    /// One-based line and column of `offset`, matching
    /// [`roxmltree::Document::text_pos_at`]: the column counts characters since
    /// the last newline.
    pub(crate) fn position(&self, offset: usize) -> (u32, u32) {
        let offset = offset.min(self.text.len());
        let line = self.starts.partition_point(|start| *start <= offset) - 1;
        let column = self.text[self.starts[line]..offset].chars().count();
        (line as u32 + 1, column as u32 + 1)
    }
}

/// Findings read from the source, before the parser normalizes it away.
///
/// `masks_lower` says whether lowering keeps every mask the drawing uses,
/// which the source alone cannot tell.
fn preflight(
    document: &roxmltree::Document<'_>,
    target: vector::Target,
    masks_lower: bool,
) -> (Compatibility, Vec<Diagnostic>) {
    let mut compatibility = Compatibility::Exact;
    let mut diagnostics = Vec::new();
    let direct = target == vector::Target::Draw;
    let lines = SourceLines::new(document.input_text());
    // Where the foreign element being walked ends, in bytes of the source.
    let mut foreign_until = 0;
    for node in document.descendants().filter(roxmltree::Node::is_element) {
        let name = node.tag_name().name();
        let inside_foreign = node.range().start < foreign_until;
        // The parser reads an element only in the SVG namespace or in none,
        // and skips any other along with its attributes. One in a foreign
        // namespace is not the SVG element its local name spells: the
        // `<xmpGImg:image>` thumbnail Illustrator writes into `<metadata>` is
        // no image.
        if !matches!(node.tag_name().namespace(), None | Some(SVG_NS)) {
            foreign_until = foreign_until.max(node.range().end);
            if name != "style" {
                continue;
            }
        }
        // The parser applies every stylesheet it can read, wherever it is and
        // whatever its namespace, and reads only CSS.
        if name == "style" && !matches!(node.attribute("type"), None | Some("text/css")) {
            continue;
        }
        // An SVG element inside a foreign one is drawn only when a `<use>`
        // reaches it. What it would rewrite is not listed, since usually
        // nothing does; what cannot be converted is still reported, since a
        // `<use>` that draws it would draw it wrongly.
        let notes = !inside_foreign || name == "style";
        let location = || {
            let (line, column) = lines.position(node.range().start);
            Some(ElementLocation {
                element: name.to_owned(),
                line,
                column,
            })
        };
        let note = |compatibility: &mut Compatibility,
                    diagnostics: &mut Vec<Diagnostic>,
                    construct: &str| {
            if notes {
                vector::note_normalization(compatibility, diagnostics, construct, location);
            }
        };
        match name {
            "svg" => {
                let width = node.attribute("width");
                let height = node.attribute("height");
                let nested = node.parent_element().is_some();
                if width.is_some_and(is_percentage) || height.is_some_and(is_percentage) {
                    push_unsupported(
                        &mut compatibility,
                        &mut diagnostics,
                        DiagnosticCode::UnsupportedDimensions,
                        "percentage dimensions depend on an external SVG viewport",
                        location(),
                        "Use absolute width and height values for an asset.",
                    );
                } else if width.is_none() || height.is_none() {
                    if width.is_none() && height.is_none() && node.has_attribute("viewBox") {
                        note(
                            &mut compatibility,
                            &mut diagnostics,
                            // A nested `<svg>` without a size fills the
                            // viewport around it; only the root takes its
                            // size from the viewBox.
                            if nested {
                                "nested <svg>"
                            } else {
                                "missing width and height"
                            },
                        );
                    } else {
                        push_unsupported(
                            &mut compatibility,
                            &mut diagnostics,
                            DiagnosticCode::UnsupportedDimensions,
                            "both width and height are required unless viewBox supplies both",
                            location(),
                            "Set width and height or provide a viewBox.",
                        );
                    }
                } else if nested {
                    // A nested `<svg>` with a size is rewritten as well: it
                    // becomes a clip, and its position and viewBox are
                    // applied to the geometry inside it.
                    note(&mut compatibility, &mut diagnostics, "nested <svg>");
                }
            }
            "mask" if direct => {}
            "mask" if source_mask_may_lower(&node) => {
                // The source cannot show everything lowering checks, a fill
                // rule the mask inherits for one. A mask lowering rejects is
                // not rewritten, and lowering reports it.
                if masks_lower {
                    note(&mut compatibility, &mut diagnostics, "<mask>");
                }
            }
            "mask" => push_unsupported(
                &mut compatibility,
                &mut diagnostics,
                DiagnosticCode::UnsupportedMask,
                "only one fully opaque white mask shape can be lowered exactly",
                location(),
                "Replace alpha, grayscale, or subtractive masking with outlined geometry.",
            ),
            "filter"
                if node
                    .parent_element()
                    .is_some_and(|parent| parent.has_tag_name("svg")) =>
            {
                push_unsupported(
                    &mut compatibility,
                    &mut diagnostics,
                    DiagnosticCode::UnsupportedFilter,
                    &unrepresentable("SVG filters", direct),
                    location(),
                    "Remove the filter, or draw its effect, such as a shadow, as shapes.",
                )
            }
            value if value.starts_with("fe") => push_unsupported(
                &mut compatibility,
                &mut diagnostics,
                DiagnosticCode::UnsupportedFilter,
                &unrepresentable("SVG filter primitives", direct),
                location(),
                "Remove the filter, or draw its effect, such as a shadow, as shapes.",
            ),
            "text" | "textPath" | "tspan" => push_unsupported(
                &mut compatibility,
                &mut diagnostics,
                DiagnosticCode::TextNotOutlined,
                "text must be converted to outlines before conversion",
                location(),
                "Convert text to paths in the source design tool.",
            ),
            "image" => {
                let href = href(&node).unwrap_or_default();
                let (code, message) = if href.starts_with("data:") {
                    (
                        DiagnosticCode::EmbeddedImage,
                        "embedded raster or SVG images are unsupported",
                    )
                } else {
                    (
                        DiagnosticCode::ExternalImage,
                        "external images are unsupported and are never loaded",
                    )
                };
                push_unsupported(
                    &mut compatibility,
                    &mut diagnostics,
                    code,
                    message,
                    location(),
                    "Replace the image with vector path geometry.",
                );
            }
            "pattern" => push_unsupported(
                &mut compatibility,
                &mut diagnostics,
                DiagnosticCode::UnsupportedPattern,
                &unrepresentable("patterns", direct),
                location(),
                "Replace the pattern with the shapes it repeats.",
            ),
            "animate" | "animateColor" | "animateMotion" | "animateTransform" | "set" => {
                push_unsupported(
                    &mut compatibility,
                    &mut diagnostics,
                    DiagnosticCode::UnsupportedAnimation,
                    // A drawable and an `ImageVector` cannot represent
                    // animation at all, and the draw target draws one frame.
                    if direct {
                        "SVG animation is not supported by the draw target"
                    } else {
                        "SVG animation is outside what a vector drawable or an ImageVector can represent"
                    },
                    location(),
                    "Remove the animation, and animate the drawable with an AnimatedVectorDrawable instead.",
                )
            }
            "foreignObject" | "switch" | "script" => push_unsupported(
                &mut compatibility,
                &mut diagnostics,
                DiagnosticCode::UnsupportedPaint,
                "this SVG container has no reliable VectorDrawable equivalent",
                location(),
                "Remove the element, or replace its content with plain SVG shapes.",
            ),
            "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon" | "use" | "style"
            | "marker" | "symbol" | "a" => {
                note(&mut compatibility, &mut diagnostics, &format!("<{name}>"))
            }
            _ => {}
        }

        if node.has_attribute("transform") {
            note(&mut compatibility, &mut diagnostics, "transform");
        }
        // A drawable folds opacity into each shape's alpha. The draw target
        // rewrites nothing: it keeps the opacity on a layer of its own.
        if !direct && has_nondefault_opacity(&node) {
            note(&mut compatibility, &mut diagnostics, "opacity");
        }
        if node.has_attribute("filter") || style_contains(&node, "filter:") {
            push_unsupported(
                &mut compatibility,
                &mut diagnostics,
                DiagnosticCode::UnsupportedFilter,
                if direct {
                    "filter usage is not supported by the draw target"
                } else {
                    "filter usage cannot be represented by a vector drawable or an ImageVector"
                },
                location(),
                "Remove the filter, or draw its effect, such as a shadow, as shapes.",
            );
        }
        if node
            .attribute("vector-effect")
            .is_some_and(|value| value != "none")
            || style_contains(&node, "vector-effect:")
        {
            push_unsupported(
                &mut compatibility,
                &mut diagnostics,
                DiagnosticCode::UnsupportedStrokeTransform,
                &unrepresentable("non-scaling strokes", direct),
                location(),
                "Remove vector-effect, or convert the stroke to a filled outline.",
            );
        }
        let composited = style_contains(&node, "mix-blend-mode:")
            || style_contains(&node, "isolation:")
            || (name == "style"
                && node.text().is_some_and(|text| {
                    let text = text.to_ascii_lowercase();
                    text.contains("filter:")
                        || text.contains("mix-blend-mode:")
                        || text.contains("isolation:")
                }));
        if composited && !direct {
            push_unsupported(
                &mut compatibility,
                &mut diagnostics,
                DiagnosticCode::UnsupportedPaint,
                "filtering or compositing styles cannot be represented by a vector drawable or an ImageVector",
                location(),
                "Remove filters, blend modes, and isolation from the styles, or flatten the artwork in the source design tool.",
            );
        }
        if name != "image"
            && href(&node).is_some_and(|value| !value.is_empty() && !value.starts_with('#'))
        {
            push_unsupported(
                &mut compatibility,
                &mut diagnostics,
                DiagnosticCode::ExternalReference,
                "external references are unsupported and are never loaded",
                location(),
                "Copy the referenced content into this SVG.",
            );
        }
        if node
            .attributes()
            .any(|attribute| has_external_url(attribute.value()))
            || (name == "style" && node.text().is_some_and(has_external_url))
        {
            push_unsupported(
                &mut compatibility,
                &mut diagnostics,
                DiagnosticCode::ExternalReference,
                "external URL references are unsupported and are never loaded",
                location(),
                "Copy the referenced content into this SVG.",
            );
        }
    }
    (compatibility, diagnostics)
}

/// `1 thing` or `2 things`, for counted diagnostics.
fn plural(count: usize, noun: &str) -> String {
    format!("{count} {noun}{}", if count == 1 { "" } else { "s" })
}

fn href<'a, 'input>(node: &roxmltree::Node<'a, 'input>) -> Option<&'a str> {
    node.attributes()
        .find(|attribute| attribute.name() == "href")
        .map(|attribute| attribute.value())
}

fn style_contains(node: &roxmltree::Node<'_, '_>, property: &str) -> bool {
    node.attribute("style")
        .is_some_and(|style| style.to_ascii_lowercase().contains(property))
}

fn has_nondefault_opacity(node: &roxmltree::Node<'_, '_>) -> bool {
    let nondefault = |value: &str| value.trim().parse::<f32>() != Ok(1.0);
    node.attribute("opacity").is_some_and(nondefault)
        || node.attribute("style").is_some_and(|style| {
            style.split(';').any(|declaration| {
                declaration.split_once(':').is_some_and(|(name, value)| {
                    name.trim().eq_ignore_ascii_case("opacity") && nondefault(value)
                })
            })
        })
}

fn source_mask_may_lower(mask: &roxmltree::Node<'_, '_>) -> bool {
    let children = mask
        .children()
        .filter(roxmltree::Node::is_element)
        .collect::<Vec<_>>();
    if children.len() != 1 {
        return false;
    }
    let shape = children[0];
    if !matches!(
        shape.tag_name().name(),
        "path" | "rect" | "circle" | "ellipse" | "polygon" | "polyline"
    ) || shape.children().any(|child| child.is_element())
    {
        return false;
    }

    let fill = shape.attribute("fill").or_else(|| mask.attribute("fill"));
    if !fill.is_some_and(is_white) || has_nondefault_alpha(mask) || has_nondefault_alpha(&shape) {
        return false;
    }
    if [mask, &shape].into_iter().any(|node| {
        node.attribute("stroke")
            .is_some_and(|stroke| !stroke.eq_ignore_ascii_case("none"))
            || node.has_attribute("filter")
            || node.has_attribute("mask")
            || node.has_attribute("clip-path")
    }) {
        return false;
    }

    if mask
        .attribute("mask-type")
        .is_some_and(|kind| !kind.eq_ignore_ascii_case("luminance"))
        || mask.attribute("style").is_some_and(|style| {
            style
                .split(';')
                .filter(|declaration| !declaration.trim().is_empty())
                .any(|declaration| {
                    declaration.split_once(':').is_none_or(|(name, value)| {
                        !name.trim().eq_ignore_ascii_case("mask-type")
                            || !value.trim().eq_ignore_ascii_case("luminance")
                    })
                })
        })
    {
        return false;
    }
    for attribute in ["width", "height"] {
        if mask.attribute(attribute).is_some_and(|value| {
            value
                .trim()
                .parse::<f32>()
                .map_or(true, |value| value <= 0.0)
        }) {
            return false;
        }
    }
    true
}

fn has_nondefault_alpha(node: &roxmltree::Node<'_, '_>) -> bool {
    ["opacity", "fill-opacity"].into_iter().any(|attribute| {
        node.attribute(attribute)
            .is_some_and(|value| value.trim().parse::<f32>() != Ok(1.0))
    })
}

fn is_white(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "white" | "#fff" | "#ffffff" | "rgb(255,255,255)"
    )
}

fn is_percentage(value: &str) -> bool {
    value.trim_end().ends_with('%')
}

fn has_external_url(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    let mut remainder = lower.as_str();
    while let Some(index) = remainder.find("url(") {
        let target = remainder[index + 4..].trim_start();
        let target = target.trim_start_matches(['\'', '"']);
        if !target.starts_with('#') {
            return true;
        }
        remainder = &target[1..];
    }
    lower.contains("@import")
}

/// Name a construct neither Kotlin target draws for the target that rejects
/// it: a drawable and an `ImageVector` cannot represent it at all, and the draw
/// target does not draw it either.
fn unrepresentable(subject: &str, direct: bool) -> String {
    if direct {
        format!("{subject} are not supported by the draw target")
    } else {
        format!("{subject} cannot be represented by a vector drawable or an ImageVector")
    }
}

fn push_unsupported(
    compatibility: &mut Compatibility,
    diagnostics: &mut Vec<Diagnostic>,
    code: DiagnosticCode,
    message: &str,
    location: Option<ElementLocation>,
    suggestion: &str,
) {
    compatibility.worsen(Compatibility::Unsupported);
    diagnostics.push(Diagnostic {
        code,
        severity: Severity::Error,
        message: message.to_owned(),
        location,
        suggestion: Some(suggestion.to_owned()),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_lines_report_the_positions_roxmltree_reports() {
        let text = "<svg>\n  <g id=\"a\"/>\n  <text>é</text>\n</svg>\n";
        let document = roxmltree::Document::parse(text).unwrap();
        let lines = SourceLines::new(text);
        for (offset, _) in text
            .char_indices()
            .chain(std::iter::once((text.len(), ' ')))
        {
            let expected = document.text_pos_at(offset);
            assert_eq!(
                lines.position(offset),
                (expected.row, expected.col),
                "at offset {offset}"
            );
        }
    }

    #[test]
    fn rejects_doctype_before_xml_parser() {
        let error = process(b"<!DOCTYPE svg><svg/>", false, false)
            .err()
            .unwrap();
        assert!(matches!(error, Error::UnsafeXml(_)));
    }

    #[test]
    fn preflight_sees_features_normalization_may_drop() {
        let source = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
            <filter id="blur"><feGaussianBlur stdDeviation="2"/></filter>
            <path d="M0 0h1v1z" filter="url(#blur)"/>
        </svg>"#;
        let analysis = process(source, false, false).unwrap().analysis;
        assert_eq!(analysis.compatibility, Compatibility::Unsupported);
        assert!(
            analysis
                .diagnostics
                .iter()
                .any(|diagnostic| { matches!(diagnostic.code, DiagnosticCode::UnsupportedFilter) })
        );
    }

    #[test]
    fn rejects_external_css_urls_and_relative_dimensions() {
        for source in [
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="100%" height="24"><path d="M0 0L1 1"/></svg>"##,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M0 0L1 1" fill="url(https://example.com/colors.svg#red)"/></svg>"##,
        ] {
            assert_eq!(
                process(source.as_bytes(), false, false)
                    .unwrap()
                    .analysis
                    .compatibility,
                Compatibility::Unsupported
            );
        }
    }
}
