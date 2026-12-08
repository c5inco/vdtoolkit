//! Read VectorDrawable XML back into the drawable model, so an icon already
//! written into a `res/` directory can be rendered.
//!
//! This reads what a drawable can say about its artwork: groups and their
//! transforms, clip paths, paths with solid or gradient paint, fill rules, and
//! stroke styles. Anything that would change how the artwork looks and that
//! this cannot draw, such as a tint or a sweep gradient, is an error rather
//! than silently left out, so a preview never shows a different icon.

use roxmltree::Node;

use crate::vector::{
    Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, PathCommand, PathData,
    RadialGradient, TileMode, VectorClip, VectorDrawable, VectorGroup, VectorNode, VectorPath,
};
use crate::{Error, Result};

pub(crate) const ANDROID: &str = "http://schemas.android.com/apk/res/android";
const AAPT: &str = "http://schemas.android.com/aapt";

/// Resolves a color attribute value, a literal or a `@color/` reference, to a
/// color and an alpha in `0..=1`.
pub(crate) type ColorResolver<'a> = dyn Fn(&str) -> Result<(Color, f32)> + 'a;

/// Read a `<vector>` element, the root of its own file or written inline,
/// drawn over bounds `aspect` times as wide as they are tall. `color`
/// resolves every color attribute.
pub(crate) fn read_node(root: Node, aspect: f32, color: &ColorResolver) -> Result<VectorDrawable> {
    if root.tag_name().name() != "vector" {
        return Err(Error::InvalidInput(format!(
            "expected a <vector> drawable, found <{}>",
            root.tag_name().name()
        )));
    }
    // A style can set any attribute, such as a tint or a path's fill, so a
    // drawable that uses one could draw differently from what is read here.
    if let Some(styled) = root
        .descendants()
        .find(|node| node.is_element() && node.has_attribute("style"))
    {
        return Err(Error::InvalidInput(format!(
            "<{}> sets a style, which preview cannot resolve",
            styled.tag_name().name()
        )));
    }
    if root.has_attribute((ANDROID, "tint")) {
        return Err(Error::InvalidInput(
            "android:tint on <vector> is not supported by preview".to_owned(),
        ));
    }
    let size = |name: &str| -> Result<f32> {
        let value = root
            .attribute((ANDROID, name))
            .ok_or_else(|| Error::InvalidInput(format!("<vector> has no android:{name}")))?;
        number(name, value.trim_end_matches("dp").trim_end_matches("dip"))
    };
    let (viewport_width, viewport_height) = (size("viewportWidth")?, size("viewportHeight")?);
    // Android refuses a vector whose size or viewport is not positive.
    let (width_dp, height_dp) = (size("width")?, size("height")?);
    if !(viewport_width > 0.0 && viewport_height > 0.0 && width_dp > 0.0 && height_dp > 0.0) {
        return Err(Error::InvalidInput(
            "<vector> needs a positive android:width, android:height, and viewport".to_owned(),
        ));
    }
    let mut children = nodes(root, color, 0)?;
    // The viewport is stretched over the bounds, evenly only when they have
    // its aspect.
    let even = (viewport_width / viewport_height - aspect).abs() <= 1e-4 * aspect;
    check_strokes(&children, tiny_skia::Transform::identity(), even)?;
    let alpha = optional(root, "alpha", 1.0)?;
    if alpha != 1.0 {
        let mut group = VectorGroup::new(children);
        group.alpha = alpha;
        children = vec![VectorNode::Group(group)];
    }
    Ok(VectorDrawable {
        width_dp,
        height_dp,
        viewport_width,
        viewport_height,
        children,
    })
}

/// How deep groups may nest. Every level can hold a clip the renderer keeps a
/// full-size mask for, so the bound caps the memory a preview takes; real
/// drawables nest a handful of levels.
const MAX_GROUP_DEPTH: usize = 32;

fn nodes(parent: Node, color: &ColorResolver, depth: usize) -> Result<Vec<VectorNode>> {
    if depth > MAX_GROUP_DEPTH {
        return Err(Error::InvalidInput(format!(
            "groups nest more than {MAX_GROUP_DEPTH} deep"
        )));
    }
    let mut out = Vec::new();
    for child in parent.children().filter(Node::is_element) {
        match child.tag_name().name() {
            "group" => {
                let mut group = VectorGroup::new(nodes(child, color, depth + 1)?);
                group.rotation = optional(child, "rotation", 0.0)?;
                group.pivot_x = optional(child, "pivotX", 0.0)?;
                group.pivot_y = optional(child, "pivotY", 0.0)?;
                group.scale_x = optional(child, "scaleX", 1.0)?;
                group.scale_y = optional(child, "scaleY", 1.0)?;
                group.translate_x = optional(child, "translateX", 0.0)?;
                group.translate_y = optional(child, "translateY", 0.0)?;
                out.push(VectorNode::Group(group));
            }
            // A clip path reads only its path data: Android clips by the
            // nonzero rule whatever fillType says.
            "clip-path" => out.push(VectorNode::ClipPath(VectorClip::intersect(path_data(
                child,
            )?))),
            "path" => out.push(VectorNode::Path(path(child, color)?)),
            other => {
                return Err(Error::InvalidInput(format!(
                    "<{other}> is not a VectorDrawable element"
                )));
            }
        }
    }
    Ok(out)
}

/// Refuse a stroke that is scaled more along one axis than the other: by
/// groups, or by a viewport stretched over bounds of another aspect. Android
/// strokes it at one width, the smaller viewport scale times what the groups
/// do to area, where the renderer would stretch the stroke with the path.
fn check_strokes(
    nodes: &[VectorNode],
    transform: tiny_skia::Transform,
    even_viewport: bool,
) -> Result<()> {
    for node in nodes {
        match node {
            VectorNode::Group(group) => check_strokes(
                &group.children,
                transform.pre_concat(group.transform()),
                even_viewport,
            )?,
            // A zero width is a one-pixel hairline whatever the transform.
            VectorNode::Path(path) if path.stroke.is_some() && path.stroke_width != 0.0 => {
                let x = transform.sx.hypot(transform.ky);
                let y = transform.kx.hypot(transform.sy);
                let skew = transform.sx * transform.kx + transform.ky * transform.sy;
                let tolerance = 1e-3 * x.max(y);
                if !even_viewport || (x - y).abs() > tolerance || skew.abs() > tolerance * x.max(y)
                {
                    return Err(Error::InvalidInput(
                        "a stroke is scaled more along one axis than the other, which preview \
                         cannot draw as Android does"
                            .to_owned(),
                    ));
                }
            }
            VectorNode::Path(_) | VectorNode::ClipPath(_) => {}
        }
    }
    Ok(())
}

fn fill_rule(node: Node) -> Result<FillRule> {
    match node.attribute((ANDROID, "fillType")) {
        None | Some("nonZero") => Ok(FillRule::NonZero),
        Some("evenOdd") => Ok(FillRule::EvenOdd),
        Some(other) => Err(invalid("fillType", other)),
    }
}

fn path(node: Node, color: &ColorResolver) -> Result<VectorPath> {
    // An inline attribute preview does not read would be left out.
    if let Some(child) = node.children().find(|child| {
        child.is_element() && !matches!(inline_attribute(*child), Some("fillColor" | "strokeColor"))
    }) {
        return Err(Error::InvalidInput(format!(
            "<path> holds <{}{}>, which preview cannot read",
            child.tag_name().name(),
            child
                .attribute("name")
                .map_or(String::new(), |name| format!(" name=\"{name}\""))
        )));
    }
    // Trimming draws part of a path, which preview cannot; refuse it rather
    // than draw the whole path.
    for (name, untrimmed) in [
        ("trimPathStart", 0.0),
        ("trimPathEnd", 1.0),
        ("trimPathOffset", 0.0),
    ] {
        if optional(node, name, untrimmed)? != untrimmed {
            return Err(Error::InvalidInput(format!(
                "android:{name} trims a path, which preview cannot draw"
            )));
        }
    }
    let (fill, fill_color_alpha) = paint(node, "fillColor", color)?;
    let (stroke, stroke_color_alpha) = paint(node, "strokeColor", color)?;
    let stroke_width = optional(node, "strokeWidth", 0.0)?;
    Ok(VectorPath {
        path_data: path_data(node)?,
        fill,
        fill_alpha: optional(node, "fillAlpha", 1.0)? * fill_color_alpha,
        fill_rule: fill_rule(node)?,
        // A zero width is a one-pixel hairline, as Skia draws it on Android.
        stroke,
        stroke_alpha: optional(node, "strokeAlpha", 1.0)? * stroke_color_alpha,
        stroke_width,
        stroke_cap: match node.attribute((ANDROID, "strokeLineCap")) {
            None | Some("butt") => LineCap::Butt,
            Some("round") => LineCap::Round,
            Some("square") => LineCap::Square,
            Some(other) => return Err(invalid("strokeLineCap", other)),
        },
        stroke_join: match node.attribute((ANDROID, "strokeLineJoin")) {
            None | Some("miter") => LineJoin::Miter,
            Some("round") => LineJoin::Round,
            Some("bevel") => LineJoin::Bevel,
            Some(other) => return Err(invalid("strokeLineJoin", other)),
        },
        stroke_miter: optional(node, "strokeMiterLimit", 4.0)?,
        dash: None,
    })
}

/// The Android attribute an `<aapt:attr>` element sets, such as `fillColor`,
/// whatever prefix the file binds the Android namespace to. `None` for any
/// other element.
fn inline_attribute<'a>(node: Node<'a, '_>) -> Option<&'a str> {
    if node.tag_name().namespace() != Some(AAPT) || node.tag_name().name() != "attr" {
        return None;
    }
    let (prefix, name) = node.attribute("name")?.split_once(':')?;
    (node.lookup_namespace_uri(Some(prefix)) == Some(ANDROID)).then_some(name)
}

/// A path's fill or stroke: the paint, and the alpha a solid color carries,
/// which the drawable multiplies into the path's own alpha.
fn paint(node: Node, name: &str, color: &ColorResolver) -> Result<(Option<Paint>, f32)> {
    let inline = node
        .children()
        .find(|child| inline_attribute(*child) == Some(name));
    if let Some(attr) = inline {
        let gradient = attr
            .children()
            .find(|child| child.is_element() && child.tag_name().name() == "gradient")
            .ok_or_else(|| {
                Error::InvalidInput(format!("inline android:{name} holds no <gradient>"))
            })?;
        return Ok((Some(self::gradient(gradient, color)?), 1.0));
    }
    match node.attribute((ANDROID, name)) {
        None => Ok((None, 1.0)),
        Some(value) => {
            let (rgb, alpha) = color(value)?;
            Ok((Some(Paint::Solid(rgb)), alpha))
        }
    }
}

fn gradient(node: Node, color: &ColorResolver) -> Result<Paint> {
    let tile_mode = match node.attribute((ANDROID, "tileMode")) {
        None | Some("clamp") | Some("disabled") => TileMode::Clamp,
        Some("mirror") => TileMode::Mirror,
        Some("repeat") => TileMode::Repeat,
        Some(other) => return Err(invalid("tileMode", other)),
    };
    let mut stops = Vec::new();
    for item in node
        .children()
        .filter(|child| child.is_element() && child.tag_name().name() == "item")
    {
        let (rgb, alpha) = color(required(item, "color")?)?;
        stops.push(GradientStop {
            offset: number("offset", required(item, "offset")?)?,
            color: rgb,
            alpha,
        });
    }
    if stops.is_empty() {
        // Without items, the gradient runs from startColor through an
        // optional centerColor to endColor; Android makes a missing end
        // transparent.
        let named = [
            ("startColor", 0.0, true),
            ("centerColor", 0.5, false),
            ("endColor", 1.0, true),
        ];
        for (name, offset, end) in named {
            let value = node.attribute((ANDROID, name));
            let (rgb, alpha) = match value {
                Some(value) => color(value)?,
                None if end => (Color(0, 0, 0), 0.0),
                None => continue,
            };
            stops.push(GradientStop {
                offset,
                color: rgb,
                alpha,
            });
        }
    }
    let coordinate = |name: &str| optional(node, name, 0.0);
    match node.attribute((ANDROID, "type")).unwrap_or("linear") {
        "linear" => Ok(Paint::Linear(LinearGradient {
            start_x: coordinate("startX")?,
            start_y: coordinate("startY")?,
            end_x: coordinate("endX")?,
            end_y: coordinate("endY")?,
            stops,
            tile_mode,
        })),
        "radial" => {
            let radius = coordinate("gradientRadius")?;
            // Android refuses a radial gradient without a positive radius.
            if radius <= 0.0 {
                return Err(Error::InvalidInput(
                    "a radial gradient needs a positive android:gradientRadius".to_owned(),
                ));
            }
            Ok(Paint::Radial(RadialGradient {
                center_x: coordinate("centerX")?,
                center_y: coordinate("centerY")?,
                radius,
                stops,
                tile_mode,
            }))
        }
        other => Err(Error::InvalidInput(format!(
            "a {other} gradient is not supported by preview"
        ))),
    }
}

fn path_data(node: Node) -> Result<PathData> {
    parse_path_data(required(node, "pathData")?)
}

/// Read path data in the syntax `android:pathData` and SVG share, with arcs
/// and shorthand commands turned into the curves they draw.
pub(crate) fn parse_path_data(text: &str) -> Result<PathData> {
    let mut commands = Vec::new();
    for segment in svgtypes::SimplifyingPathParser::from(text) {
        use svgtypes::SimplePathSegment as S;
        let segment = segment.map_err(|error| {
            Error::InvalidInput(format!("cannot read android:pathData: {error}"))
        })?;
        commands.push(match segment {
            S::MoveTo { x, y } => PathCommand::Move(x as f32, y as f32),
            S::LineTo { x, y } => PathCommand::Line(x as f32, y as f32),
            S::Quadratic { x1, y1, x, y } => {
                PathCommand::Quad(x1 as f32, y1 as f32, x as f32, y as f32)
            }
            S::CurveTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => PathCommand::Cubic(
                x1 as f32, y1 as f32, x2 as f32, y2 as f32, x as f32, y as f32,
            ),
            S::ClosePath => PathCommand::Close,
        });
    }
    Ok(PathData(commands))
}

/// Parse a color literal: `#RGB`, `#ARGB`, `#RRGGBB`, or `#AARRGGBB`.
pub(crate) fn color_literal(text: &str) -> Option<(Color, f32)> {
    let digits = text.trim().strip_prefix('#')?;
    if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let expanded: String = match digits.len() {
        3 | 4 => digits.chars().flat_map(|c| [c, c]).collect(),
        6 | 8 => digits.to_owned(),
        _ => return None,
    };
    crate::adaptive::parse_color(&expanded)
}

fn required<'a>(node: Node<'a, '_>, name: &str) -> Result<&'a str> {
    node.attribute((ANDROID, name)).ok_or_else(|| {
        Error::InvalidInput(format!(
            "<{}> has no android:{name}",
            node.tag_name().name()
        ))
    })
}

fn optional(node: Node, name: &str, default: f32) -> Result<f32> {
    node.attribute((ANDROID, name))
        .map_or(Ok(default), |value| number(name, value))
}

fn number(name: &str, value: &str) -> Result<f32> {
    value
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|value| value.is_finite())
        .ok_or_else(|| invalid(name, value))
}

fn invalid(name: &str, value: &str) -> Error {
    if value.starts_with('@') || value.starts_with('?') {
        Error::InvalidInput(format!(
            "android:{name}=\"{value}\" is a resource reference, which preview reads only for \
             colors"
        ))
    } else {
        Error::InvalidInput(format!("android:{name} has an invalid value {value:?}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(source: &str, color: &ColorResolver) -> Result<VectorDrawable> {
        read_node(
            roxmltree::Document::parse(source)?.root_element(),
            1.0,
            color,
        )
    }

    fn literal(text: &str) -> Result<(Color, f32)> {
        color_literal(text)
            .ok_or_else(|| Error::InvalidInput(format!("not a color literal: {text}")))
    }

    #[test]
    fn reads_short_and_alpha_color_literals() {
        let (color, alpha) = color_literal("#8F00").unwrap();
        assert_eq!((color.0, color.1, color.2), (0xFF, 0, 0));
        assert!((alpha - 0x88 as f32 / 255.0).abs() < 1e-6);
        assert!(color_literal("#12345").is_none());
        assert!(color_literal("red").is_none());
    }

    #[test]
    fn color_alpha_multiplies_into_the_path_alpha_and_arcs_become_curves() {
        let xml = r##"<vector xmlns:android="http://schemas.android.com/apk/res/android"
            android:width="24dp" android:height="24dp"
            android:viewportWidth="24" android:viewportHeight="24">
            <path android:pathData="M2,12a10,10 0,1 1,20 0z"
                android:fillColor="#80FF0000" android:fillAlpha="0.5"/>
        </vector>"##;
        let drawable = read(xml, &literal).unwrap();
        let VectorNode::Path(path) = &drawable.children[0] else {
            panic!("expected a path");
        };
        assert!((path.fill_alpha - 0.5 * 128.0 / 255.0).abs() < 1e-6);
        assert!(
            path.path_data
                .0
                .iter()
                .any(|command| matches!(command, PathCommand::Cubic(..)))
        );
    }

    #[test]
    fn refuses_what_it_would_otherwise_draw_differently() {
        let tinted = r##"<vector xmlns:android="http://schemas.android.com/apk/res/android"
            android:width="24dp" android:height="24dp" android:viewportWidth="24" android:viewportHeight="24" android:tint="#FFF"/>"##;
        assert!(read(tinted, &literal).is_err());
        let sweep = r##"<vector xmlns:android="http://schemas.android.com/apk/res/android"
            xmlns:aapt="http://schemas.android.com/aapt"
            android:width="24dp" android:height="24dp" android:viewportWidth="24" android:viewportHeight="24">
            <path android:pathData="M0,0H24V24Z"><aapt:attr name="android:fillColor">
            <gradient android:type="sweep" android:startColor="#000" android:endColor="#FFF"/>
            </aapt:attr></path></vector>"##;
        let error = read(sweep, &literal).unwrap_err().to_string();
        assert!(error.contains("sweep"), "{error}");
        let trimmed = r##"<vector xmlns:android="http://schemas.android.com/apk/res/android"
            android:width="24dp" android:height="24dp" android:viewportWidth="24" android:viewportHeight="24">
            <path android:pathData="M0,0H24" android:strokeColor="#000"
                android:strokeWidth="2" android:trimPathEnd="0.5"/></vector>"##;
        let error = read(trimmed, &literal).unwrap_err().to_string();
        assert!(error.contains("trimPathEnd"), "{error}");
        let styled = r##"<vector xmlns:android="http://schemas.android.com/apk/res/android"
            android:width="24dp" android:height="24dp" android:viewportWidth="24" android:viewportHeight="24">
            <path style="@style/Mark" android:pathData="M0,0H24V24Z"/></vector>"##;
        let error = read(styled, &literal).unwrap_err().to_string();
        assert!(error.contains("style"), "{error}");
        let flat = r##"<vector xmlns:android="http://schemas.android.com/apk/res/android"
            xmlns:aapt="http://schemas.android.com/aapt"
            android:width="24dp" android:height="24dp" android:viewportWidth="24" android:viewportHeight="24">
            <path android:pathData="M0,0H24V24Z"><aapt:attr name="android:fillColor">
            <gradient android:type="radial" android:startColor="#000" android:endColor="#FFF"/>
            </aapt:attr></path></vector>"##;
        let error = read(flat, &literal).unwrap_err().to_string();
        assert!(error.contains("gradientRadius"), "{error}");
        let sizeless = r##"<vector xmlns:android="http://schemas.android.com/apk/res/android"
            android:viewportWidth="24" android:viewportHeight="24"/>"##;
        let error = read(sizeless, &literal).unwrap_err().to_string();
        assert!(error.contains("android:width"), "{error}");
    }

    #[test]
    fn refuses_a_stroke_under_a_non_uniform_scale() {
        let vector = |viewport: &str, group: &str| {
            format!(
                r##"<vector xmlns:android="http://schemas.android.com/apk/res/android"
                {viewport}><group {group}><path android:pathData="M0,0V12"
                android:strokeColor="#000" android:strokeWidth="1"/></group></vector>"##
            )
        };
        let square = r#"android:width="24dp" android:height="24dp" android:viewportWidth="24" android:viewportHeight="24""#;
        let wide = r#"android:width="48dp" android:height="24dp" android:viewportWidth="48" android:viewportHeight="24""#;
        assert!(read(&vector(square, r#"android:scaleX="2""#), &literal).is_err());
        assert!(read(&vector(wide, ""), &literal).is_err());
        // Rotated or scaled evenly, the stroke keeps one width.
        let even = r#"android:scaleX="2" android:scaleY="2" android:rotation="30""#;
        assert!(read(&vector(square, even), &literal).is_ok());
        // Android scales the stroke by the smaller viewport scale whatever
        // the groups do, so a group that evens out the geometry of a wide
        // viewport still strokes thinner there than the renderer would.
        assert!(read(&vector(wide, r#"android:scaleX="2""#), &literal).is_err());
        // A hairline is one pixel whatever the scale.
        let hairline = vector(wide, "").replace(r#" android:strokeWidth="1""#, "");
        assert!(read(&hairline, &literal).is_ok());
    }

    #[test]
    fn a_gradient_missing_an_end_color_fades_to_transparent() {
        let xml = r##"<vector xmlns:android="http://schemas.android.com/apk/res/android"
            xmlns:aapt="http://schemas.android.com/aapt"
            android:width="24dp" android:height="24dp" android:viewportWidth="24" android:viewportHeight="24">
            <path android:pathData="M0,0H24V24Z"><aapt:attr name="android:fillColor">
            <gradient android:endX="24" android:startColor="#FF0000"/>
            </aapt:attr></path></vector>"##;
        let drawable = read(xml, &literal).unwrap();
        let VectorNode::Path(path) = &drawable.children[0] else {
            panic!("expected a path");
        };
        let Some(Paint::Linear(gradient)) = &path.fill else {
            panic!("expected a linear gradient");
        };
        let alphas: Vec<f32> = gradient.stops.iter().map(|stop| stop.alpha).collect();
        assert_eq!(alphas, [1.0, 0.0]);
    }

    #[test]
    fn reads_inline_paint_under_any_prefix_and_refuses_what_it_cannot_read() {
        let gradient = |prefix: &str, attribute: &str| {
            format!(
                r##"<vector xmlns:{prefix}="http://schemas.android.com/apk/res/android"
                xmlns:aapt="http://schemas.android.com/aapt"
                {prefix}:width="24dp" {prefix}:height="24dp" {prefix}:viewportWidth="24" {prefix}:viewportHeight="24">
                <path {prefix}:pathData="M0,0H24V24Z">
                <aapt:attr name="{prefix}:{attribute}"><gradient {prefix}:endX="24"
                {prefix}:startColor="#000" {prefix}:endColor="#FFF"/></aapt:attr>
                </path></vector>"##
            )
        };
        let drawable = read(&gradient("a", "fillColor"), &literal).unwrap();
        let VectorNode::Path(path) = &drawable.children[0] else {
            panic!("expected a path");
        };
        assert!(matches!(path.fill, Some(Paint::Linear(_))));
        let error = read(&gradient("android", "tint"), &literal)
            .unwrap_err()
            .to_string();
        assert!(error.contains("android:tint"), "{error}");
    }

    #[test]
    fn clips_by_the_nonzero_rule_as_android_does() {
        let xml = r##"<vector xmlns:android="http://schemas.android.com/apk/res/android"
            android:width="24dp" android:height="24dp" android:viewportWidth="24" android:viewportHeight="24">
            <clip-path android:pathData="M0,0H24V24H0Z M6,6H18V18H6Z"
                android:fillType="evenOdd"/></vector>"##;
        let drawable = read(xml, &literal).unwrap();
        let VectorNode::ClipPath(clip) = &drawable.children[0] else {
            panic!("expected a clip path");
        };
        assert_eq!(clip.shapes[0].fill_rule, FillRule::NonZero);
    }
}
