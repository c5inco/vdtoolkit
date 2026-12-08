//! Render an adaptive launcher icon the way launchers show it: its layers
//! stacked on the 108dp canvas, cut by the masks launchers use, and as the
//! themed icon Android 13+ draws from the monochrome layer.
//!
//! The result is one contact sheet, so the variants can be compared side by
//! side in a single image.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use tiny_skia as sk;

use crate::adaptive::{
    ADAPTIVE_ICON_SAFE_RADIUS, ADAPTIVE_ICON_SIZE, ADAPTIVE_ICON_VISIBLE_DIAMETER,
};
use crate::vector::{Color, VectorDrawable};
use crate::vector_xml::{self, ANDROID};
use crate::{Asset, Error, Result, bitmap, render};

/// Pixels a masked icon is drawn at unless asked otherwise: a 48dp launcher
/// icon at `xxxhdpi`, which shows the layer's 72dp visible area.
pub const PREVIEW_ICON_PIXELS: u32 = 192;

/// Pixels a masked icon may be drawn at. At the largest the sheet and its
/// tiles take about 100 MB, on top of any image layers, each of which may be
/// as large as Android will draw.
pub const PREVIEW_PIXELS: std::ops::RangeInclusive<u32> = 16..=1024;

/// One layer of an adaptive icon, as a launcher draws it: stretched over the
/// whole 108dp layer, less any inset.
#[derive(Clone)]
pub struct PreviewLayer {
    source: Source,
    /// Left, top, right, and bottom inset as fractions of the layer.
    inset: [f32; 4],
}

#[derive(Clone)]
enum Source {
    Vector(VectorDrawable, render::ZeroWidth),
    Image(sk::Pixmap),
}

impl PreviewLayer {
    /// A layer drawn from a converted drawable, such as one fitted with
    /// [`Asset::to_icon`] or [`Asset::solid_adaptive_layer`].
    pub fn vector(asset: &Asset) -> Self {
        Self::from_source(Source::Vector(
            asset.drawable.clone(),
            render::ZeroWidth::Omitted,
        ))
    }

    /// A layer drawn from a PNG, WebP, or JPEG, which Android stretches over
    /// the layer whatever its size.
    pub fn image(data: &[u8]) -> Result<Self> {
        Ok(Self::from_source(Source::Image(bitmap::decode_pixmap(
            data,
        )?)))
    }

    fn from_source(source: Source) -> Self {
        Self {
            source,
            inset: [0.0; 4],
        }
    }

    /// The layer drawn within `bounds` instead of over the whole layer.
    fn within(mut self, bounds: Bounds) -> Self {
        let [left, top, right, bottom] = bounds;
        self.inset = [
            left,
            top,
            ADAPTIVE_ICON_SIZE - right,
            ADAPTIVE_ICON_SIZE - bottom,
        ]
        .map(|dp| dp / ADAPTIVE_ICON_SIZE);
        self
    }

    /// Draw the layer, with `transform` mapping dp on the 108dp layer to
    /// pixels.
    fn draw(&self, pixmap: &mut sk::Pixmap, transform: sk::Transform) {
        let [left, top, right, bottom] = self.inset.map(|inset| inset * ADAPTIVE_ICON_SIZE);
        let (width, height) = (
            ADAPTIVE_ICON_SIZE - left - right,
            ADAPTIVE_ICON_SIZE - top - bottom,
        );
        if !(width > 0.0 && height > 0.0) {
            return;
        }
        let onto = transform.pre_translate(left, top);
        match &self.source {
            Source::Vector(drawable, zero) => {
                // Android draws a vector into a bitmap of its bounds, so
                // whatever reaches past its viewport is cut off there rather
                // than painted into an inset's margin.
                let mut layer = sk::Pixmap::new(pixmap.width(), pixmap.height())
                    .expect("tile size is non-zero");
                render::draw(
                    &mut layer,
                    drawable,
                    onto.pre_scale(
                        width / drawable.viewport_width,
                        height / drawable.viewport_height,
                    ),
                    *zero,
                );
                let bounds = sk::PathBuilder::from_rect(
                    sk::Rect::from_xywh(0.0, 0.0, width, height).expect("checked non-empty"),
                );
                let mut clip =
                    sk::Mask::new(pixmap.width(), pixmap.height()).expect("tile size is non-zero");
                clip.fill_path(&bounds, sk::FillRule::Winding, true, onto);
                layer.apply_mask(&clip);
                pixmap.draw_pixmap(
                    0,
                    0,
                    layer.as_ref(),
                    &sk::PixmapPaint::default(),
                    sk::Transform::identity(),
                    None,
                );
            }
            Source::Image(image) => pixmap.draw_pixmap(
                0,
                0,
                image.as_ref(),
                &sk::PixmapPaint {
                    // Android filters a scaled bitmap bilinearly.
                    quality: sk::FilterQuality::Bilinear,
                    ..sk::PixmapPaint::default()
                },
                onto.pre_scale(width / image.width() as f32, height / image.height() as f32),
                None,
            ),
        }
    }
}

/// The layers of an adaptive icon.
#[derive(Clone)]
pub struct AdaptiveIcon {
    pub background: PreviewLayer,
    pub foreground: PreviewLayer,
    /// The layer themed launchers tint, on Android 13 and newer.
    pub monochrome: Option<PreviewLayer>,
}

/// A shape a launcher cuts the icon to, or the whole layer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Tile {
    /// The whole 108dp layer, with what masks cut away shaded.
    Layer,
    Circle,
    Squircle,
    RoundedSquare,
    /// The monochrome layer, tinted on a tinted background under a circle.
    Themed,
}

impl Tile {
    fn label(self) -> &'static str {
        match self {
            Self::Layer => "FULL LAYER",
            Self::Circle => "CIRCLE",
            Self::Squircle => "SQUIRCLE",
            Self::RoundedSquare => "ROUNDED SQUARE",
            Self::Themed => "THEMED",
        }
    }

    /// The mask outline AOSP ships for the shape, on a 100-unit square that
    /// covers the 72dp visible area.
    fn mask(self) -> &'static str {
        match self {
            Self::Layer | Self::Circle | Self::Themed => {
                "M50,0A50,50 0 1 1 50,100A50,50 0 1 1 50,0Z"
            }
            Self::Squircle => {
                "M50,0C10,0 0,10 0,50C0,90 10,100 50,100C90,100 100,90 100,50C100,10 90,0 50,0Z"
            }
            Self::RoundedSquare => {
                "M50,0L92,0C96.42,0 100,4.58 100,8L100,92C100,96.42 96.42,100 92,100L8,100\
                 C4.58,100 0,96.42 0,92L0,8C0,4.42 4.42,0 8,0L50,0Z"
            }
        }
    }
}

/// Background and tint of a themed icon in a light theme: the
/// `system_accent1_100` and `system_neutral2_700` Launcher3 uses, from the
/// default blue palette.
const THEMED_BACKGROUND: Color = Color(0xD8, 0xE2, 0xFF);
const THEMED_TINT: Color = Color(0x44, 0x47, 0x4F);

const SHEET_BACKGROUND: Color = Color(0xEC, 0xEF, 0xF1);
const LABEL_COLOR: Color = Color(0x37, 0x47, 0x4F);
const SAFE_ZONE_COLOR: Color = Color(0xFF, 0x17, 0x44);

/// dp outside the visible area on each side of the layer.
const MARGIN: f32 = (ADAPTIVE_ICON_SIZE - ADAPTIVE_ICON_VISIBLE_DIAMETER) / 2.0;

impl AdaptiveIcon {
    /// Render a contact sheet: the whole layer, the icon under a circle, a
    /// squircle, and a rounded square, and the themed icon when there is a
    /// monochrome layer, side by side and labelled. Each masked icon is
    /// `size` pixels across. With `safe_zone`, every tile also outlines the
    /// 66dp circle Android asks key content to stay inside.
    pub fn preview_png(&self, size: u32, safe_zone: bool) -> Result<Vec<u8>> {
        self.sheet(size, safe_zone)?
            .encode_png()
            .map_err(|error| Error::InvalidInput(format!("cannot encode PNG: {error}")))
    }

    fn tiles(&self) -> Vec<Tile> {
        let mut tiles = vec![
            Tile::Layer,
            Tile::Circle,
            Tile::Squircle,
            Tile::RoundedSquare,
        ];
        if self.monochrome.is_some() {
            tiles.push(Tile::Themed);
        }
        tiles
    }

    fn sheet(&self, size: u32, safe_zone: bool) -> Result<sk::Pixmap> {
        if !PREVIEW_PIXELS.contains(&size) {
            return Err(Error::InvalidInput(format!(
                "preview size must be between {} and {} px, got {size}",
                PREVIEW_PIXELS.start(),
                PREVIEW_PIXELS.end()
            )));
        }
        let tiles: Vec<(Tile, sk::Pixmap)> = self
            .tiles()
            .into_iter()
            .map(|tile| Ok((tile, self.tile(tile, size, safe_zone)?)))
            .collect::<Result<_>>()?;
        let pad = (size / 6).max(4);
        let scale = (size / 96).max(1);
        let label_height = GLYPH_ROWS * scale;
        let row = tiles
            .iter()
            .map(|(_, pixmap)| pixmap.height())
            .max()
            .unwrap_or(0);
        let columns: Vec<u32> = tiles
            .iter()
            .map(|(tile, pixmap)| pixmap.width().max(text_width(tile.label(), scale)))
            .collect();
        let width = pad + columns.iter().map(|column| column + pad).sum::<u32>();
        let height = pad + row + pad / 2 + label_height + pad;
        let mut sheet = sk::Pixmap::new(width, height).expect("sheet size is non-zero");
        sheet.fill(color(SHEET_BACKGROUND, 1.0));
        let mut x = pad;
        for ((tile, pixmap), column) in tiles.iter().zip(&columns) {
            sheet.draw_pixmap(
                (x + (column - pixmap.width()) / 2) as i32,
                (pad + (row - pixmap.height()) / 2) as i32,
                pixmap.as_ref(),
                &sk::PixmapPaint::default(),
                sk::Transform::identity(),
                None,
            );
            let label = text_width(tile.label(), scale);
            draw_text(
                &mut sheet,
                tile.label(),
                x + (column - label) / 2,
                pad + row + pad / 2,
                scale,
            );
            x += column + pad;
        }
        Ok(sheet)
    }

    /// Render one tile. A masked tile is `size` pixels across; the whole
    /// layer is drawn at the same scale, so it is half as large again.
    fn tile(&self, tile: Tile, size: u32, safe_zone: bool) -> Result<sk::Pixmap> {
        let per_dp = size as f32 / ADAPTIVE_ICON_VISIBLE_DIAMETER;
        let pixels = if tile == Tile::Layer {
            (ADAPTIVE_ICON_SIZE * per_dp).round() as u32
        } else {
            size
        };
        let mut pixmap = sk::Pixmap::new(pixels, pixels)
            .ok_or_else(|| Error::InvalidInput(format!("cannot render at {pixels} px")))?;
        // dp on the 108dp layer to pixels; a masked tile shows only the 72dp
        // visible area, so it starts that many dp in.
        let transform = if tile == Tile::Layer {
            sk::Transform::from_scale(per_dp, per_dp)
        } else {
            sk::Transform::from_scale(per_dp, per_dp).pre_translate(-MARGIN, -MARGIN)
        };
        match (tile, &self.monochrome) {
            (Tile::Themed, Some(monochrome)) => {
                pixmap.fill(color(THEMED_BACKGROUND, 1.0));
                // Launchers tint the monochrome layer by its alpha alone.
                let mut layer = sk::Pixmap::new(pixels, pixels).expect("tile size is non-zero");
                monochrome.draw(&mut layer, transform);
                let tint = color(THEMED_TINT, 1.0);
                for pixel in layer.pixels_mut() {
                    let alpha = pixel.alpha();
                    let mut tinted = tint;
                    tinted.apply_opacity(f32::from(alpha) / 255.0);
                    *pixel = tinted.premultiply().to_color_u8();
                }
                pixmap.draw_pixmap(
                    0,
                    0,
                    layer.as_ref(),
                    &sk::PixmapPaint::default(),
                    sk::Transform::identity(),
                    None,
                );
            }
            _ => {
                // AdaptiveIconDrawable composites its layers onto opaque
                // black, which shows through a translucent background.
                pixmap.fill(sk::Color::BLACK);
                self.background.draw(&mut pixmap, transform);
                self.foreground.draw(&mut pixmap, transform);
            }
        }
        // A mask's 100 units cover the visible area.
        let mask_transform = transform.pre_translate(MARGIN, MARGIN).pre_scale(
            ADAPTIVE_ICON_VISIBLE_DIAMETER / 100.0,
            ADAPTIVE_ICON_VISIBLE_DIAMETER / 100.0,
        );
        if tile == Tile::Layer {
            // Shade what every mask cuts away, so the whole layer stays
            // visible but the part some launcher shows stands out.
            let mut shown = sk::Mask::new(pixels, pixels).expect("tile size is non-zero");
            for shape in [Tile::Circle, Tile::Squircle, Tile::RoundedSquare] {
                shown.fill_path(
                    &path(shape.mask())?,
                    sk::FillRule::Winding,
                    true,
                    mask_transform,
                );
            }
            shown.invert();
            let mut shade = sk::Pixmap::new(pixels, pixels).expect("tile size is non-zero");
            shade.fill(color(Color(0, 0, 0), 0.55));
            shade.apply_mask(&shown);
            pixmap.draw_pixmap(
                0,
                0,
                shade.as_ref(),
                &sk::PixmapPaint::default(),
                sk::Transform::identity(),
                None,
            );
        } else {
            let mut clip = sk::Mask::new(pixels, pixels).expect("tile size is non-zero");
            clip.fill_path(
                &path(tile.mask())?,
                sk::FillRule::Winding,
                true,
                mask_transform,
            );
            pixmap.apply_mask(&clip);
        }
        if safe_zone {
            let center = ADAPTIVE_ICON_SIZE / 2.0;
            let circle = sk::PathBuilder::from_circle(center, center, ADAPTIVE_ICON_SAFE_RADIUS)
                .expect("a circle builds")
                .transform(transform)
                .expect("finite transform");
            let width = (size as f32 / 96.0).max(1.0);
            let stroke = sk::Stroke {
                width,
                dash: sk::StrokeDash::new(vec![width * 3.0, width * 2.0], 0.0),
                ..sk::Stroke::default()
            };
            pixmap.stroke_path(
                &circle,
                &paint(SAFE_ZONE_COLOR, 1.0),
                &stroke,
                sk::Transform::identity(),
                None,
            );
        }
        Ok(pixmap)
    }

    /// Read the adaptive icon `name` from an Android `res/` directory, the way
    /// `@mipmap/<name>` resolves on a high-density device running API 26 or
    /// newer: its layers may be vector drawables, PNG, WebP, or JPEG images,
    /// colors, or insets of any of those.
    pub fn read(res: &Path, name: &str) -> Result<Self> {
        if !crate::is_resource_name(name) {
            return Err(Error::InvalidInput(format!(
                "resource name must match [a-z_][a-z0-9_]* and not be a Java keyword, got {name:?}"
            )));
        }
        Resources::new(res)?.adaptive_icon(name)
    }
}

fn path(data: &str) -> Result<sk::Path> {
    render::build(&vector_xml::parse_path_data(data)?)
        .ok_or_else(|| Error::InvalidInput("empty mask path".to_owned()))
}

fn color(rgb: Color, alpha: f32) -> sk::Color {
    sk::Color::from_rgba8(rgb.0, rgb.1, rgb.2, crate::vector::alpha_byte(alpha))
}

fn paint(rgb: Color, alpha: f32) -> sk::Paint<'static> {
    let mut paint = sk::Paint::default();
    paint.set_color(color(rgb, alpha));
    paint.anti_alias = true;
    paint
}

/// Rows of the label font: 5 × 7 glyphs on a 6 × 8 cell.
const GLYPH_ROWS: u32 = 7;

/// Rows of a glyph, top first, the leftmost column in the highest of 5 bits.
fn glyph(c: char) -> [u8; 7] {
    match c {
        'A' => [14, 17, 17, 31, 17, 17, 17],
        'B' => [30, 17, 17, 30, 17, 17, 30],
        'C' => [14, 17, 16, 16, 16, 17, 14],
        'D' => [30, 17, 17, 17, 17, 17, 30],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'G' => [14, 17, 16, 23, 17, 17, 15],
        'H' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [14, 4, 4, 4, 4, 4, 14],
        'J' => [7, 2, 2, 2, 2, 18, 12],
        'K' => [17, 18, 20, 24, 20, 18, 17],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 17, 25, 21, 19, 17, 17],
        'O' => [14, 17, 17, 17, 17, 17, 14],
        'P' => [30, 17, 17, 30, 16, 16, 16],
        'Q' => [14, 17, 17, 17, 21, 18, 13],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 17, 17, 14],
        'V' => [17, 17, 17, 17, 17, 10, 4],
        'W' => [17, 17, 17, 21, 21, 21, 10],
        'X' => [17, 17, 10, 4, 10, 17, 17],
        'Y' => [17, 17, 10, 4, 4, 4, 4],
        'Z' => [31, 1, 2, 4, 8, 16, 31],
        _ => [0; 7],
    }
}

fn text_width(text: &str, scale: u32) -> u32 {
    (text.chars().count() as u32 * 6).saturating_sub(1) * scale
}

fn draw_text(pixmap: &mut sk::Pixmap, text: &str, x: u32, y: u32, scale: u32) {
    let paint = paint(LABEL_COLOR, 1.0);
    for (index, c) in text.chars().enumerate() {
        for (row, bits) in glyph(c).iter().enumerate() {
            for column in 0..5 {
                if bits & (0b10000 >> column) == 0 {
                    continue;
                }
                let rect = sk::Rect::from_xywh(
                    (x + (index as u32 * 6 + column) * scale) as f32,
                    (y + row as u32 * scale) as f32,
                    scale as f32,
                    scale as f32,
                )
                .expect("a glyph cell is non-empty");
                pixmap.fill_rect(rect, &paint, sk::Transform::identity(), None);
            }
        }
    }
}

/// The parts of a `res/` directory a launcher icon resolves through.
struct Resources {
    res: PathBuf,
    /// Every resource folder, by name.
    dirs: Vec<String>,
    /// Raw `<color>` values by name, each from the most specific values
    /// folder a recent phone in a light theme reads.
    colors: HashMap<String, (Rank, String)>,
    /// Values files that could not be read, each of which may declare a
    /// color that would win over the one found.
    unreadable: Vec<(Rank, PathBuf)>,
}

/// Left, top, right, and bottom edges in dp on the 108dp layer.
type Bounds = [f32; 4];

const FULL_LAYER: Bounds = [0.0, 0.0, ADAPTIVE_ICON_SIZE, ADAPTIVE_ICON_SIZE];

/// How many references a color may pass through before it is a cycle.
const MAX_COLOR_REFERENCES: usize = 16;

/// How many insets and references a layer may pass through before it is a
/// cycle.
const MAX_DRAWABLE_NESTING: usize = 16;

impl Resources {
    fn new(res: &Path) -> Result<Self> {
        let entries = std::fs::read_dir(res).map_err(|source| Error::Read {
            path: res.to_owned(),
            source,
        })?;
        let mut dirs: Vec<String> = entries
            .filter_map(std::result::Result::ok)
            .filter(|entry| entry.path().is_dir())
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        dirs.sort();
        // The most specific folder a recent device reads wins, such as
        // values-v31 over values.
        let mut values: Vec<(Rank, &String)> = dirs
            .iter()
            .filter_map(|dir| Some((rank(dir, "values")?, dir)))
            .collect();
        values.sort_by(|(a, a_dir), (b, b_dir)| b.cmp(a).then_with(|| a_dir.cmp(b_dir)));

        let mut colors = HashMap::new();
        let mut unreadable = Vec::new();
        for (rank, dir) in values {
            let Ok(files) = std::fs::read_dir(res.join(dir)) else {
                unreadable.push((rank, res.join(dir)));
                continue;
            };
            let mut files: Vec<PathBuf> = files
                .filter_map(std::result::Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "xml"))
                .collect();
            files.sort();
            for file in files {
                let Ok(text) = std::fs::read_to_string(&file) else {
                    unreadable.push((rank, file));
                    continue;
                };
                let Ok(document) = roxmltree::Document::parse(&text) else {
                    unreadable.push((rank, file));
                    continue;
                };
                for color in document.root_element().children().filter(|node| {
                    node.has_tag_name("color")
                        || (node.has_tag_name("item") && node.attribute("type") == Some("color"))
                }) {
                    // The value is all the text, around any comments.
                    let value: String = color
                        .children()
                        .filter(roxmltree::Node::is_text)
                        .filter_map(|text| text.text())
                        .collect();
                    if let Some(name) = color.attribute("name") {
                        colors
                            .entry(name.to_owned())
                            .or_insert_with(|| (rank, value.trim().to_owned()));
                    }
                }
            }
        }
        Ok(Self {
            res: res.to_owned(),
            dirs,
            colors,
            unreadable,
        })
    }

    /// The file a `@<kind>/<name>` reference resolves to: the folder a
    /// high-density device would pick, whatever the file's extension, so a
    /// format preview cannot draw is refused rather than passed over for
    /// another density's file.
    fn file(&self, kind: &str, name: &str) -> Option<PathBuf> {
        self.ranked_file(kind, name, |_| true).map(|(_, path)| path)
    }

    /// [`Resources::file`] with the rank of the folder it is in, among files
    /// whose extension `accept` takes. A value name may hold a dot, so the
    /// extension is what follows `<name>.`.
    fn ranked_file(
        &self,
        kind: &str,
        name: &str,
        accept: impl Fn(&str) -> bool,
    ) -> Option<(Rank, PathBuf)> {
        let prefix = format!("{name}.");
        let mut candidates: Vec<(Rank, PathBuf)> = Vec::new();
        for dir in &self.dirs {
            let Some(rank) = rank(dir, kind) else {
                continue;
            };
            let Ok(entries) = std::fs::read_dir(self.res.join(dir)) else {
                continue;
            };
            for entry in entries.filter_map(std::result::Result::ok) {
                let path = entry.path();
                let file_name = entry.file_name();
                let Some(extension) = file_name
                    .to_str()
                    .and_then(|file_name| file_name.strip_prefix(&prefix))
                else {
                    continue;
                };
                // aapt skips editor backups and source-control files, so
                // they are not resources.
                let ignored = extension.ends_with('~') || extension.ends_with(".scc");
                if !extension.is_empty() && !ignored && accept(extension) && path.is_file() {
                    candidates.push((rank, path));
                }
            }
        }
        // Sorted so a folder holding the name twice, which aapt refuses,
        // still resolves the same way every run.
        candidates.sort();
        candidates.into_iter().max_by_key(|(rank, _)| *rank)
    }

    fn adaptive_icon(&self, name: &str) -> Result<AdaptiveIcon> {
        // The resource a recent device picks for the name, whatever it is.
        let found = ["mipmap", "drawable"]
            .iter()
            .find_map(|kind| self.file(kind, name))
            .ok_or_else(|| {
                // Folders with qualifiers preview does not model, such as
                // port or ldltr, are passed over; name any that hold it.
                let skipped: Vec<&str> = self
                    .dirs
                    .iter()
                    .filter(|dir| {
                        ["mipmap", "drawable"]
                            .iter()
                            .all(|kind| rank(dir, kind).is_none())
                            && (dir.starts_with("mipmap-") || dir.starts_with("drawable-"))
                            && self
                                .res
                                .join(dir)
                                .join(name)
                                .with_extension("xml")
                                .is_file()
                    })
                    .map(String::as_str)
                    .collect();
                let hint = if skipped.is_empty() {
                    String::new()
                } else {
                    format!(
                        "; preview reads only density, vNN, and notnight qualifiers, so it \
                         passed over {}",
                        skipped.join(", ")
                    )
                };
                Error::InvalidInput(format!(
                    "no icon named {name} in {}; expected mipmap-anydpi-v26/{name}.xml holding \
                     <adaptive-icon>{hint}",
                    self.res.display()
                ))
            })?;
        let not_adaptive = || {
            Error::InvalidInput(format!(
                "{} is the {name} an API 26+ device picks, and it is not an <adaptive-icon>",
                found.display()
            ))
        };
        if found.extension().is_none_or(|ext| ext != "xml") {
            return Err(not_adaptive());
        }
        let text = read(&found)?;
        let document = roxmltree::Document::parse(&text)
            .map_err(|error| Error::InvalidInput(format!("{}: {error}", found.display())))?;
        if !document.root_element().has_tag_name("adaptive-icon") {
            return Err(not_adaptive());
        }
        let layer = |tag: &str| -> Result<Option<PreviewLayer>> {
            document
                .root_element()
                .children()
                // Android keeps the last of a repeated layer.
                .rfind(|node| node.has_tag_name(tag))
                .map(|node| {
                    self.layer(node, 0, FULL_LAYER)
                        .map_err(|error| in_file(&found, &format!("<{tag}>"), error))
                })
                .transpose()
        };
        let missing =
            |tag: &str| Error::InvalidInput(format!("{}: has no <{tag}> layer", found.display()));
        Ok(AdaptiveIcon {
            background: layer("background")?.ok_or_else(|| missing("background"))?,
            foreground: layer("foreground")?.ok_or_else(|| missing("foreground"))?,
            monochrome: layer("monochrome")?,
        })
    }

    /// A `<background>`, `<foreground>`, `<monochrome>`, or `<inset>`
    /// element's drawable, drawn within `bounds`. `depth` counts the insets
    /// and references already followed.
    ///
    /// The two choose differently, as Android does: an adaptive layer takes
    /// its `android:drawable`, else its first child, while an inset's last
    /// child replaces its `android:drawable`.
    fn layer(&self, node: roxmltree::Node, depth: usize, bounds: Bounds) -> Result<PreviewLayer> {
        if depth > MAX_DRAWABLE_NESTING {
            return Err(Error::InvalidInput(format!(
                "drawables nest more than {MAX_DRAWABLE_NESTING} deep; is an inset referring \
                 to itself?"
            )));
        }
        if node.has_attribute("style") {
            return Err(Error::InvalidInput(format!(
                "<{}> sets a style, which preview cannot resolve",
                node.tag_name().name()
            )));
        }
        let mut children = node.children().filter(roxmltree::Node::is_element);
        let inline = if node.has_tag_name("inset") {
            children.next_back()
        } else {
            children.next()
        };
        match (node.attribute((ANDROID, "drawable")), inline) {
            (Some(reference), None) => self.reference(reference, depth + 1, bounds),
            (Some(reference), Some(_)) if !node.has_tag_name("inset") => {
                self.reference(reference, depth + 1, bounds)
            }
            (_, Some(inline)) => self.element(inline, depth + 1, bounds),
            (None, None) => Err(Error::InvalidInput("has no drawable".to_owned())),
        }
    }

    /// A drawable written inline or as the root of its own file, drawn
    /// within `bounds`.
    fn element(&self, node: roxmltree::Node, depth: usize, bounds: Bounds) -> Result<PreviewLayer> {
        match node.tag_name().name() {
            "inset" => {
                // A percentage is of the bounds the inset is drawn in, which
                // an outer inset has already narrowed; a dimension is fixed.
                let [left, top, right, bottom] = bounds;
                let (width, height) = (right - left, bottom - top);
                let all = node.attribute((ANDROID, "inset"));
                let mut margins = [0.0; 4];
                for (side, name) in ["insetLeft", "insetTop", "insetRight", "insetBottom"]
                    .iter()
                    .enumerate()
                {
                    if let Some(value) = node.attribute((ANDROID, *name)).or(all) {
                        let along = if side % 2 == 0 { width } else { height };
                        margins[side] = inset_dp(value, along)?;
                    }
                }
                let inner = [
                    left + margins[0],
                    top + margins[1],
                    right - margins[2],
                    bottom - margins[3],
                ];
                if !(inner[2] > inner[0] && inner[3] > inner[1]) {
                    return Err(Error::InvalidInput(
                        "the insets leave no room for the drawable".to_owned(),
                    ));
                }
                self.layer(node, depth, inner)
            }
            "vector" => {
                let [left, top, right, bottom] = bounds;
                let aspect = (right - left) / (bottom - top);
                let drawable = vector_xml::read_node(node, aspect, &|value| self.color(value))?;
                // Read from XML: a zero width is one Android draws.
                Ok(
                    PreviewLayer::from_source(Source::Vector(
                        drawable,
                        render::ZeroWidth::Hairline,
                    ))
                    .within(bounds),
                )
            }
            "color" => {
                let value = node.attribute((ANDROID, "color")).ok_or_else(|| {
                    Error::InvalidInput("<color> has no android:color".to_owned())
                })?;
                Ok(self.solid(value)?.within(bounds))
            }
            other => Err(Error::InvalidInput(format!(
                "a <{other}> drawable is not supported by preview; use a vector, an image, a \
                 color, or an inset of one"
            ))),
        }
    }

    fn reference(&self, reference: &str, depth: usize, bounds: Bounds) -> Result<PreviewLayer> {
        if reference.starts_with('#')
            || reference.starts_with("@color/")
            || reference.starts_with("@android:color/")
        {
            return Ok(self.solid(reference)?.within(bounds));
        }
        let (kind, name) = reference
            .strip_prefix('@')
            .and_then(|rest| rest.split_once('/'))
            .filter(|(kind, name)| {
                matches!(*kind, "drawable" | "mipmap") && crate::is_resource_name(name)
            })
            .ok_or_else(|| {
                Error::InvalidInput(format!(
                    "cannot preview {reference:?}; a layer must be a @drawable, @mipmap, or \
                     @color resource or a color"
                ))
            })?;
        let path = self.file(kind, name).ok_or_else(|| {
            Error::InvalidInput(format!(
                "{reference} does not resolve to a file in {}/{kind}*/",
                self.res.display()
            ))
        })?;
        let in_this = |error| in_file(&path, reference, error);
        // The file is <name>.<extension>, as Resources::file found it.
        let extension = path
            .file_name()
            .and_then(|file_name| file_name.to_str())
            .and_then(|file_name| file_name.strip_prefix(&format!("{name}.")))
            .unwrap_or_default()
            .to_owned();
        match extension.as_str() {
            "xml" | "png" | "webp" | "jpg" | "jpeg" => {}
            "9.png" | "gif" | "bmp" => {
                return Err(in_this(Error::InvalidInput(
                    "a nine-patch, GIF, or BMP layer is not supported by preview".to_owned(),
                )));
            }
            other => {
                return Err(in_this(Error::InvalidInput(format!(
                    "a .{other} layer is not supported by preview"
                ))));
            }
        }
        if extension == "xml" {
            let text = read(&path)?;
            let document = roxmltree::Document::parse(&text).map_err(|e| in_this(e.into()))?;
            self.element(document.root_element(), depth, bounds)
                .map_err(in_this)
        } else {
            let data = std::fs::read(&path).map_err(|source| Error::Read {
                path: path.clone(),
                source,
            })?;
            Ok(PreviewLayer::image(&data).map_err(in_this)?.within(bounds))
        }
    }

    fn solid(&self, value: &str) -> Result<PreviewLayer> {
        let (rgb, alpha) = self.color(value)?;
        let hex = format!(
            "#{:02X}{:02X}{:02X}{:02X}",
            crate::vector::alpha_byte(alpha),
            rgb.0,
            rgb.1,
            rgb.2
        );
        Ok(PreviewLayer::vector(&Asset::solid_adaptive_layer(&hex)?))
    }

    /// Resolve a color literal or a `@color/` reference.
    fn color(&self, value: &str) -> Result<(Color, f32)> {
        let mut value = value.trim().to_owned();
        for _ in 0..MAX_COLOR_REFERENCES {
            if let Some(color) = vector_xml::color_literal(&value) {
                return Ok(color);
            }
            value = match value.as_str() {
                "@android:color/white" => "#FFFFFFFF".to_owned(),
                "@android:color/black" => "#FF000000".to_owned(),
                "@android:color/transparent" => "#00000000".to_owned(),
                other => {
                    let name = other
                        .strip_prefix("@color/")
                        .filter(|name| is_value_name(name))
                        .ok_or_else(|| {
                            Error::InvalidInput(format!(
                                "cannot preview color {other:?}; use a #RRGGBB literal or a \
                                 @color/ resource"
                            ))
                        })?;
                    let declared = self.colors.get(name);
                    // A values file preview could not read may declare it
                    // in a folder that wins.
                    if let Some((_, file)) = self
                        .unreadable
                        .iter()
                        .find(|(rank, _)| declared.is_none_or(|(declared, _)| rank > declared))
                    {
                        return Err(Error::InvalidInput(format!(
                            "cannot read {}, which may declare @color/{name}",
                            file.display()
                        )));
                    }
                    // A color state list in a color folder is the same
                    // resource; when its folder ranks higher it is the one a
                    // device reads, and preview cannot read it.
                    let list = self
                        .ranked_file("color", name, |extension| extension == "xml")
                        .filter(|(list_rank, _)| {
                            declared.is_none_or(|(rank, _)| list_rank >= rank)
                        });
                    if let Some((_, list)) = list {
                        return Err(Error::InvalidInput(format!(
                            "@color/{name} is the color state list {}, which preview cannot \
                             read",
                            list.display()
                        )));
                    }
                    declared.map(|(_, value)| value.clone()).ok_or_else(|| {
                        Error::InvalidInput(format!(
                            "@color/{name} is not declared in {}/values*/",
                            self.res.display()
                        ))
                    })?
                }
            };
        }
        Err(Error::InvalidInput(format!(
            "color {value:?} refers to itself"
        )))
    }
}

/// How well a resource folder suits a high-density phone on a recent API in
/// a light theme. Greater is better, compared as Android compares folders:
/// night mode first, then density, then API level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rank {
    light: bool,
    /// Dots per inch, or [`ANYDPI`] or [`NODPI`].
    dpi: u32,
    version: u32,
}

impl Ord for Rank {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.light
            .cmp(&other.light)
            .then_with(|| density_order(self.dpi, other.dpi))
            .then(self.version.cmp(&other.version))
    }
}

impl PartialOrd for Rank {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Whether density `a` suits the device better than `b`, as AOSP's
/// `ResTable_config::isBetterThan` decides: `anydpi` wins, `nodpi` counts as a
/// very high density, the smaller density wins when both are at least the
/// device's and the larger when both are below it, and between one above and
/// one below, scaling down counts as twice as good as scaling up. For a fixed
/// device density this is a total order.
fn density_order(a: u32, b: u32) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    if a == b {
        return Ordering::Equal;
    }
    if a == ANYDPI {
        return Ordering::Greater;
    }
    if b == ANYDPI {
        return Ordering::Less;
    }
    let (high, low) = (i64::from(a.max(b)), i64::from(a.min(b)));
    let device = i64::from(DEVICE_DPI);
    let higher_wins = if device >= high {
        true
    } else if low >= device {
        false
    } else {
        (2 * low - device) * high <= device * device
    };
    if higher_wins == (a > b) {
        Ordering::Greater
    } else {
        Ordering::Less
    }
}

/// The rank of `dir` as a `kind` folder, or `None` when it is not one or
/// describes a configuration other than the phone preview models.
fn rank(dir: &str, kind: &str) -> Option<Rank> {
    let qualifiers = dir.strip_prefix(kind)?;
    if !(qualifiers.is_empty() || qualifiers.starts_with('-')) {
        return None;
    }
    // An unqualified folder is mdpi.
    let mut rank = Rank {
        light: false,
        dpi: 160,
        version: 0,
    };
    for qualifier in qualifiers.split('-').skip(1) {
        rank.dpi = match qualifier {
            // Night mode outranks density, so a light-theme folder wins over
            // any density of the unqualified one.
            "notnight" => {
                rank.light = true;
                rank.dpi
            }
            "anydpi" => ANYDPI,
            "nodpi" => NODPI,
            "xxxhdpi" => DEVICE_DPI,
            "xxhdpi" => 480,
            "xhdpi" => 320,
            "hdpi" => 240,
            "mdpi" => 160,
            "tvdpi" => 213,
            "ldpi" => 120,
            _ => match (
                qualifier.strip_prefix('v').map(str::parse::<u32>),
                // A density given in dots per inch, such as 560dpi.
                qualifier.strip_suffix("dpi").map(str::parse::<u32>),
            ) {
                (Some(Ok(api)), _) => {
                    rank.version = api;
                    rank.dpi
                }
                (_, Some(Ok(dpi))) => dpi.clamp(1, ANYDPI - 1),
                // Night, locale, orientation, and other qualifiers describe
                // some other configuration.
                (_, _) => return None,
            },
        };
    }
    Some(rank)
}

/// The density of the xxxhdpi device preview resolves resources for.
const DEVICE_DPI: u32 = 640;

/// `anydpi` and `nodpi` as Android encodes them.
const ANYDPI: u32 = 0xFFFE;
const NODPI: u32 = 0xFFFF;

/// How many dp on the 108dp layer one device dp covers.
///
/// Android resolves a dimension in device pixels, but a launcher draws the
/// layer at one and a half times its icon size, not at 108dp: a 48dp icon
/// shows the layer as 72dp. A fixed inset therefore takes up 108 / 72 times as
/// much of the layer as its value says.
const LAYER_DP_PER_DEVICE_DP: f32 = ADAPTIVE_ICON_SIZE / (48.0 * 1.5);

/// Whether `name` can be a resource declared in a values file, such as
/// `colorPrimary`. These names need not be lowercase, but they never hold a
/// path separator or `..`, which keeps a lookup inside `res/`.
fn is_value_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
        && !name.contains("..")
}

/// An inset in dp on the 108dp layer: a percentage of `along`, the extent of
/// the bounds it insets, or a device dimension in dp.
fn inset_dp(value: &str, along: f32) -> Result<f32> {
    let value = value.trim();
    let parsed = if let Some(percent) = value.strip_suffix('%') {
        percent
            .parse::<f32>()
            .ok()
            .filter(|percent| (0.0..100.0).contains(percent))
            .map(|percent| percent / 100.0 * along)
    } else {
        value
            .strip_suffix("dp")
            .or_else(|| value.strip_suffix("dip"))
            .and_then(|dp| dp.parse::<f32>().ok())
            .map(|dp| dp * LAYER_DP_PER_DEVICE_DP)
            .filter(|dp| (0.0..ADAPTIVE_ICON_SIZE).contains(dp))
    };
    parsed.ok_or_else(|| {
        Error::InvalidInput(format!(
            "cannot preview inset {value:?}; use a percentage or a dp dimension"
        ))
    })
}

fn read(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).map_err(|source| Error::Read {
        path: path.to_owned(),
        source,
    })
}

fn in_file(path: &Path, what: &str, error: Error) -> Error {
    match error {
        Error::InvalidInput(message) => {
            Error::InvalidInput(format!("{} ({what}): {message}", path.display()))
        }
        error => error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(color: &str) -> PreviewLayer {
        PreviewLayer::vector(&Asset::solid_adaptive_layer(color).unwrap())
    }

    /// A 36dp square foreground centered on the layer, in red.
    fn square() -> PreviewLayer {
        let asset = crate::convert(
            br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 108 108">
                <rect x="36" y="36" width="36" height="36" fill="#FF0000"/></svg>"##,
        )
        .unwrap();
        PreviewLayer::vector(&asset)
    }

    fn icon(monochrome: bool) -> AdaptiveIcon {
        AdaptiveIcon {
            background: layer("#0000FF"),
            foreground: square(),
            monochrome: monochrome.then(square),
        }
    }

    /// The pixel `dx`, `dy` dp from the centre of a masked tile `size` px
    /// across.
    fn at(pixmap: &sk::Pixmap, dx: f32, dy: f32) -> sk::ColorU8 {
        let per_dp = pixmap.width() as f32 / ADAPTIVE_ICON_VISIBLE_DIAMETER;
        let center = pixmap.width() as f32 / 2.0;
        let x = (center + dx * per_dp) as u32;
        let y = (center + dy * per_dp) as u32;
        pixmap.pixel(x, y).unwrap().demultiply()
    }

    fn rgba(color: sk::ColorU8) -> (u8, u8, u8, u8) {
        (color.red(), color.green(), color.blue(), color.alpha())
    }

    #[test]
    fn masks_cut_the_visible_area_to_the_launcher_shape() {
        let icon = icon(false);
        let circle = icon.tile(Tile::Circle, 144, false).unwrap();
        let rounded = icon.tile(Tile::RoundedSquare, 144, false).unwrap();
        let squircle = icon.tile(Tile::Squircle, 144, false).unwrap();
        // The foreground covers the middle 36dp, over a blue background.
        assert_eq!(rgba(at(&circle, 0.0, 0.0)), (255, 0, 0, 255));
        assert_eq!(rgba(at(&circle, 25.0, 0.0)), (0, 0, 255, 255));
        // 31dp along both axes is 43.8dp out: past the 36dp circle, but
        // inside the rounded square, whose corners round off only the last
        // 5.8dp. The squircle bulges less than a square, so it cuts it too.
        assert_eq!(at(&circle, 31.0, 31.0).alpha(), 0);
        assert_eq!(rgba(at(&rounded, 31.0, 31.0)), (0, 0, 255, 255));
        assert_eq!(at(&squircle, 31.0, 31.0).alpha(), 0);
        // 28dp along both axes, the squircle still shows the background.
        assert_eq!(rgba(at(&squircle, 28.0, 28.0)), (0, 0, 255, 255));
        assert_eq!(at(&circle, 28.0, 28.0).alpha(), 0);
    }

    #[test]
    fn a_translucent_background_shows_black_through_it() {
        let icon = AdaptiveIcon {
            background: layer("#80FFFFFF"),
            foreground: layer("#00000000"),
            monochrome: None,
        };
        let tile = icon.tile(Tile::Circle, 96, false).unwrap();
        assert_eq!(rgba(at(&tile, 0.0, 0.0)), (128, 128, 128, 255));
    }

    #[test]
    fn the_whole_layer_tile_shades_what_masks_cut_away() {
        let tile = icon(false).tile(Tile::Layer, 144, false).unwrap();
        assert_eq!(tile.width(), 216, "108dp at the 72dp tile's scale");
        let inside = tile.pixel(108, 108 - 60).unwrap();
        let outside = tile.pixel(5, 5).unwrap();
        assert_eq!(inside.blue(), 255);
        assert!(
            outside.blue() < 130 && outside.alpha() == 255,
            "{outside:?}"
        );
        // 31dp along both axes from the centre is outside the circle but
        // inside the rounded square, so some launcher shows it.
        let corner = tile.pixel(108 + 62, 108 + 62).unwrap();
        assert_eq!(corner.blue(), 255);
    }

    #[test]
    fn a_vector_is_cut_at_its_inset_bounds_and_insets_nest() {
        // A vector whose path runs past its viewport, inset by a quarter.
        let overflowing = crate::convert(
            br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
                <rect x="-10" y="-10" width="30" height="30" fill="#FF0000"/></svg>"##,
        )
        .unwrap();
        let mut foreground = PreviewLayer::vector(&overflowing);
        foreground.inset = [0.25; 4];
        let icon = AdaptiveIcon {
            background: layer("#0000FF"),
            foreground,
            monochrome: None,
        };
        let tile = icon.tile(Tile::Circle, 144, false).unwrap();
        // The inset leaves the middle 54dp, 27dp either side of the centre.
        assert_eq!(rgba(at(&tile, 25.0, 0.0)), (255, 0, 0, 255));
        assert_eq!(rgba(at(&tile, 30.0, 0.0)), (0, 0, 255, 255));

        // An inset of 25% inside one of 25% leaves the middle quarter.
        let res = tempfile::tempdir().unwrap();
        let xml = |path: &str, text: &str| {
            let path = res.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        xml(
            "mipmap-anydpi-v26/ic_launcher.xml",
            r##"<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
                <background android:drawable="#0000FF"/>
                <foreground><inset android:drawable="@drawable/inner" android:inset="25%"/>
                </foreground></adaptive-icon>"##,
        );
        xml(
            "drawable/inner.xml",
            r##"<inset xmlns:android="http://schemas.android.com/apk/res/android"
                android:drawable="#FF0000" android:inset="25%"/>"##,
        );
        let icon = AdaptiveIcon::read(res.path(), "ic_launcher").unwrap();
        assert_eq!(icon.foreground.inset, [0.375; 4]);

        // A fixed 6dp inset inside a 25% one keeps its 6dp, which is 9dp of
        // the layer as a 48dp icon shows it.
        xml(
            "drawable/inner.xml",
            r##"<inset xmlns:android="http://schemas.android.com/apk/res/android"
                android:drawable="#FF0000" android:inset="6dp"/>"##,
        );
        let icon = AdaptiveIcon::read(res.path(), "ic_launcher").unwrap();
        assert_eq!(icon.foreground.inset, [(27.0 + 9.0) / 108.0; 4]);

        // An inset's inline child replaces its android:drawable.
        xml(
            "drawable/inner.xml",
            r##"<inset xmlns:android="http://schemas.android.com/apk/res/android"
                android:drawable="@drawable/missing" android:inset="0%">
                <color android:color="#FF0000"/></inset>"##,
        );
        assert!(AdaptiveIcon::read(res.path(), "ic_launcher").is_ok());

        // A one-sided 60% inset is valid; 60% on both sides leaves nothing.
        xml(
            "drawable/inner.xml",
            r##"<inset xmlns:android="http://schemas.android.com/apk/res/android"
                android:drawable="#FF0000" android:insetLeft="60%"/>"##,
        );
        let icon = AdaptiveIcon::read(res.path(), "ic_launcher").unwrap();
        assert!((icon.foreground.inset[0] - (27.0 + 0.6 * 54.0) / 108.0).abs() < 1e-6);
        xml(
            "drawable/inner.xml",
            r##"<inset xmlns:android="http://schemas.android.com/apk/res/android"
                android:drawable="#FF0000" android:inset="60%"/>"##,
        );
        assert!(AdaptiveIcon::read(res.path(), "ic_launcher").is_err());

        // The icon an API 26+ device picks must be the adaptive one.
        xml(
            "mipmap-anydpi-v33/ic_launcher.xml",
            r##"<vector xmlns:android="http://schemas.android.com/apk/res/android"
                android:viewportWidth="1" android:viewportHeight="1"/>"##,
        );
        let error = AdaptiveIcon::read(res.path(), "ic_launcher").err().unwrap();
        assert!(
            error.to_string().contains("not an <adaptive-icon>"),
            "{error}"
        );
    }

    #[test]
    fn themed_tile_tints_the_monochrome_layer_by_alpha() {
        let tile = icon(true).tile(Tile::Themed, 144, false).unwrap();
        let tint = (THEMED_TINT.0, THEMED_TINT.1, THEMED_TINT.2, 255);
        let background = (
            THEMED_BACKGROUND.0,
            THEMED_BACKGROUND.1,
            THEMED_BACKGROUND.2,
            255,
        );
        assert_eq!(rgba(at(&tile, 0.0, 0.0)), tint);
        assert_eq!(rgba(at(&tile, 25.0, 0.0)), background);
        assert_eq!(at(&tile, 31.0, 31.0).alpha(), 0);
    }

    #[test]
    fn safe_zone_outlines_the_66dp_circle_only_when_asked() {
        let icon = icon(false);
        let plain = icon.tile(Tile::Circle, 192, false).unwrap();
        let outlined = icon.tile(Tile::Circle, 192, true).unwrap();
        let on_circle = |pixmap: &sk::Pixmap| {
            // Somewhere along the dashed circle is drawn in the overlay color.
            (0..360).any(|degrees| {
                let angle = (degrees as f32).to_radians();
                let (dx, dy) = (
                    ADAPTIVE_ICON_SAFE_RADIUS * angle.cos(),
                    ADAPTIVE_ICON_SAFE_RADIUS * angle.sin(),
                );
                let pixel = at(pixmap, dx, dy);
                pixel.red() > 200 && pixel.blue() < 120
            })
        };
        assert!(!on_circle(&plain));
        assert!(on_circle(&outlined));
        // Inside the safe zone the artwork is untouched.
        assert_eq!(rgba(at(&outlined, 25.0, 0.0)), (0, 0, 255, 255));
    }

    #[test]
    fn sheet_holds_a_themed_tile_only_with_a_monochrome_layer() {
        let without = icon(false).sheet(96, false).unwrap();
        let with = icon(true).sheet(96, false).unwrap();
        assert!(with.width() > without.width());
        assert_eq!(with.height(), without.height());
        assert!(icon(false).sheet(8, false).is_err());
    }

    #[test]
    fn ranks_the_folder_a_high_density_device_picks() {
        let mipmap = |dir: &str| rank(dir, "mipmap").unwrap();
        assert!(mipmap("mipmap-anydpi-v26") > mipmap("mipmap-xxxhdpi"));
        // At or above the device's density, the closest wins.
        assert!(mipmap("mipmap-xxxhdpi") > mipmap("mipmap-700dpi"));
        assert!(mipmap("mipmap-700dpi") > mipmap("mipmap-800dpi"));
        // Below it, the closest wins too.
        assert!(mipmap("mipmap-560dpi") > mipmap("mipmap-xxhdpi"));
        assert!(mipmap("mipmap-xxxhdpi") > mipmap("mipmap-hdpi"));
        // One on each side: (2 * 560 - 640) * 800 <= 640², so the higher
        // wins; (2 * 630 - 640) * 1280 > 640², so the lower does.
        assert!(mipmap("mipmap-800dpi") > mipmap("mipmap-560dpi"));
        assert!(mipmap("mipmap-630dpi") > mipmap("mipmap-1280dpi"));
        // nodpi counts as a very high density, so it beats lower densities
        // and loses to the device's own.
        assert!(mipmap("mipmap-nodpi") > mipmap("mipmap"));
        assert!(mipmap("mipmap-nodpi") > mipmap("mipmap-xhdpi"));
        assert!(mipmap("mipmap-xxxhdpi") > mipmap("mipmap-nodpi"));
        assert_eq!(rank("drawable-night", "drawable"), None);
        assert!(rank("drawable-notnight", "drawable") > rank("drawable-anydpi-v26", "drawable"));
        assert!(rank("drawable-v31", "drawable") > rank("drawable", "drawable"));
        assert!(mipmap("mipmap-tvdpi") > mipmap("mipmap"));
        assert!(is_value_name("colorPrimary") && is_value_name("brand.dark"));
        assert!(!is_value_name("../outside") && !is_value_name("a/b") && !is_value_name("a..b"));
        assert_eq!(rank("drawables", "drawable"), None);
        assert_eq!(rank("mipmap-anydpi-v26", "drawable"), None);
    }

    #[test]
    fn reads_insets_as_a_share_of_their_bounds_or_fixed_dp() {
        assert!((inset_dp("25%", 54.0).unwrap() - 13.5).abs() < 1e-6);
        // A 48dp icon shows the 108dp layer as 72dp.
        assert!((inset_dp("18dp", 54.0).unwrap() - 27.0).abs() < 1e-6);
        assert!(inset_dp("@dimen/inset", 108.0).is_err());
        // One side may take most of the bounds; what both leave is checked
        // where they are applied.
        assert!((inset_dp("60%", 100.0).unwrap() - 60.0).abs() < 1e-4);
        assert!(inset_dp("100%", 108.0).is_err());
    }
}
