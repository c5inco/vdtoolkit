use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{ArgGroup, Args, Parser, Subcommand, ValueEnum};
use serde::Serialize;
use vdtoolkit::{
    Analysis, AnalysisReport, Asset, Bounds, Compatibility, Diagnostic, DiagnosticCode, Error, Fit,
    FitMode, FitTo, IconKind, ImageFormat, Metrics, MetricsReport, Result, SafeZone, Severity,
};
use walkdir::WalkDir;

mod guide;

#[derive(Parser)]
#[command(
    name = "vdt",
    version,
    about,
    after_help = "New to vdt? `vdt guide` explains the workflow. `vdt explain VDT019` explains a diagnostic code."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Convert SVG files to deterministic VectorDrawable XML.
    Convert(ConvertArgs),
    /// Report whether SVG files are exactly convertible.
    Check(ReportArgs),
    /// Report compatibility, diagnostics, API level, and metrics.
    Inspect(ReportArgs),
    /// Convert and reduce safe numeric precision for Android.
    Optimize(ConvertArgs),
    /// Generate an adaptive launcher icon and its layer drawables.
    Adaptive(AdaptiveArgs),
    /// Render an adaptive launcher icon to a PNG contact sheet under the
    /// masks launchers use, and as a themed icon.
    Preview(PreviewArgs),
    /// Convert SVG files to white 24dp notification icon drawables.
    Notification(NotificationArgs),
    /// Convert SVG files to Compose Kotlin source, as an ImageVector or a
    /// Painter that draws the paths.
    Compose(ComposeArgs),
    /// Explain how to use vdt: the workflow, each kind of icon, diagnostics.
    Guide(GuideArgs),
    /// Explain a diagnostic code such as VDT019, or list every code.
    Explain(ExplainArgs),
}

#[derive(Args)]
struct GuideArgs {
    /// Page to show. Defaults to the workflow, which links the others.
    #[arg(value_enum)]
    topic: Option<guide::Topic>,
}

#[derive(Args)]
struct ExplainArgs {
    /// Diagnostic code, such as VDT019. Omit it to list every code.
    code: Option<String>,
}

#[derive(Args)]
struct ConvertArgs {
    /// SVG file or directory to convert.
    input: PathBuf,
    /// Output XML file or directory. Required for directory input.
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Size in dp of the drawable's longer side; the other side keeps the
    /// aspect ratio and the drawing is unchanged. Defaults to the SVG's width
    /// and height, or 24 for an SVG with only a viewBox larger than 200.
    #[arg(long, value_name = "DP")]
    size: Option<f32>,
    /// Accept only SVGs that convert exactly, rejecting ones that need safe
    /// normalization or, even with --allow-approximate, approximation.
    #[arg(long)]
    strict: bool,
    /// Allow lossy lowering for constructs VectorDrawable cannot draw exactly.
    #[arg(long)]
    allow_approximate: bool,
    /// Keep readable indentation and line breaks instead of compact XML.
    #[arg(long)]
    pretty: bool,
}

#[derive(Args)]
struct ComposeArgs {
    /// SVG file or directory to convert.
    input: PathBuf,
    /// Output Kotlin file or directory. Required for directory input.
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Kotlin name of the generated property, and of the file when the output
    /// is a directory. Defaults to the input's file name in PascalCase.
    #[arg(long, value_name = "NAME")]
    name: Option<String>,
    /// Kotlin package of the generated file. Without it the property lands in
    /// the default package, which no other package can import.
    #[arg(long, value_name = "PACKAGE")]
    package: Option<String>,
    /// Size in dp of the vector's longer side; the other side keeps the
    /// aspect ratio and the drawing is unchanged. Defaults to the SVG's width
    /// and height, or 24 for an SVG with only a viewBox larger than 200.
    #[arg(long, value_name = "DP")]
    size: Option<f32>,
    /// Shorten numbers where it cannot change rendering, as `optimize` does.
    #[arg(long)]
    optimize: bool,
    /// Accept only SVGs that convert exactly, rejecting ones that need safe
    /// normalization or, even with --allow-approximate, approximation.
    #[arg(long)]
    strict: bool,
    /// Allow lossy lowering for constructs Compose cannot draw exactly.
    #[arg(long)]
    allow_approximate: bool,
    /// Write a Painter that draws the artwork's paths directly, instead of an
    /// ImageVector. It keeps group opacity, dashed strokes, blend modes, any
    /// clip path, and alpha and luminance masks, which an ImageVector cannot
    /// hold.
    #[arg(long)]
    draw: bool,
}

#[derive(Args)]
struct NotificationArgs {
    /// SVG file or directory to convert.
    input: PathBuf,
    /// Output XML file or directory. Required for directory input.
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Size in dp of the centered square the artwork is scaled to fit on the
    /// 24dp canvas. 24, the default, keeps artwork that already carries its
    /// own padding, such as a Material system icon, at its drawn size; use 20
    /// for artwork drawn edge to edge.
    #[arg(long, default_value_t = vdtoolkit::NOTIFICATION_ICON_SIZE)]
    fit: f32,
    /// Shorten numbers where it cannot change rendering, as `optimize` does.
    #[arg(long)]
    optimize: bool,
    /// Accept only SVGs that convert exactly, rejecting ones that need safe
    /// normalization or, even with --allow-approximate, approximation.
    #[arg(long)]
    strict: bool,
    /// Allow lossy lowering for constructs VectorDrawable cannot draw exactly.
    #[arg(long)]
    allow_approximate: bool,
    /// Keep readable indentation and line breaks instead of compact XML.
    #[arg(long)]
    pretty: bool,
}

#[derive(Args)]
#[command(group(
    ArgGroup::new("background_layer")
        .required(true)
        .args(["background", "background_color", "background_image"])
), group(
    ArgGroup::new("foreground_layer")
        .required(true)
        .args(["foreground", "foreground_image"])
), group(
    ArgGroup::new("monochrome_layer").args(["monochrome", "monochrome_image"])
))]
struct AdaptiveArgs {
    /// Foreground layer SVG.
    #[arg(long)]
    foreground: Option<PathBuf>,
    /// Foreground layer as a PNG or WebP. The file is copied unchanged into
    /// `mipmap-nodpi/` and must already be drawn on the full square layer with
    /// the artwork inside the 66dp safe zone: vdt cannot scale a raster layer
    /// without resampling it. A JPEG is rejected, because a layer with no
    /// alpha channel would hide the background.
    #[arg(long, value_name = "IMAGE")]
    foreground_image: Option<PathBuf>,
    /// Background layer SVG, scaled onto the whole 108dp layer.
    #[arg(long)]
    background: Option<PathBuf>,
    /// How a background SVG is scaled onto the 108dp layer. `cover`, the
    /// default, fills the layer and lets it crop whatever overflows, so
    /// non-square artwork still reaches every edge. `contain` scales all of
    /// the artwork in, which leaves non-square artwork letterboxed and the
    /// bands showing through launcher masks and parallax.
    #[arg(long, value_enum, value_name = "MODE")]
    background_fit: Option<FitModeArg>,
    /// Background layer as a PNG, WebP, or JPEG. The file is copied unchanged into
    /// `mipmap-nodpi/`, where Android draws it onto the layer without scaling
    /// it for density. vdt never resamples the image, but it does decode it to
    /// report what the layer will look like.
    #[arg(long, value_name = "IMAGE")]
    background_image: Option<PathBuf>,
    /// Solid background color as #RRGGBB or #AARRGGBB, written as a color
    /// resource instead of a drawable.
    #[arg(long, value_name = "COLOR")]
    background_color: Option<String>,
    /// Monochrome layer SVG for themed icons on Android 13 and newer.
    #[arg(long)]
    monochrome: Option<PathBuf>,
    /// Monochrome layer as a PNG or WebP, placed like --foreground-image.
    #[arg(long, value_name = "IMAGE")]
    monochrome_image: Option<PathBuf>,
    /// Resource name of the icon and prefix of its layers.
    #[arg(long, default_value = "ic_launcher")]
    name: String,
    /// Size in dp of the centered square that the foreground and monochrome
    /// artwork is scaled to fit. 108 fills the layer. Android recommends 48 to
    /// 66 for a logo; 66 is the safe zone that no launcher mask hides.
    /// `inspect --as adaptive-foreground` reports the largest fit that stays
    /// inside and a recommended one.
    #[arg(long)]
    fit: Option<f32>,
    /// What --fit scales into its square and centers on the layer, for the
    /// foreground and monochrome SVGs. `viewbox`, the default, places the
    /// SVG's viewBox, so art drawn off-center in it stays off-center.
    /// `content` places the painted content instead: the foreground and
    /// monochrome share one placement, the union of their content, so they
    /// stay aligned. `optical` places it like `content`, then centers it
    /// halfway toward the center of its painted area, so a triangle or pin
    /// whose weight sits to one side does not look off-center; symmetric art
    /// does not move, and art the shift would push out of the --fit square is
    /// scaled down to stay inside. Paint outside the viewBox stays hidden, as
    /// in the SVG. The background is not affected.
    #[arg(long, value_enum, value_name = "TARGET")]
    fit_to: Option<FitToArg>,
    /// Also write a legacy icon for devices below API 26: the background and
    /// foreground under a circular mask. It is a vector in `mipmap/`, or, when
    /// the art needs API 24, a vector in `mipmap-anydpi-v24/` plus lossless
    /// WebPs in `mipmap-mdpi/` through `mipmap-xxxhdpi/`.
    #[arg(long)]
    legacy: bool,
    /// Delete old layer files the icon no longer uses, such as Android
    /// Studio's `drawable/ic_launcher_foreground.xml`, when a text search of
    /// the XML in `res/` and the manifest beside it finds no reference to
    /// them. Reports each file removed or kept, and why.
    #[arg(long)]
    replace: bool,
    /// Shorten numbers in every layer drawable and the legacy vector where it
    /// cannot change rendering, as `optimize` does. It runs after the fit,
    /// which is what introduces long decimals, so placement is unchanged.
    #[arg(long)]
    optimize: bool,
    /// Android `res/` directory to write into.
    #[arg(short, long, value_name = "RES_DIR")]
    output: PathBuf,
    /// Accept only SVGs that convert exactly, rejecting ones that need safe
    /// normalization or, even with --allow-approximate, approximation.
    #[arg(long)]
    strict: bool,
    /// Allow lossy lowering for constructs VectorDrawable cannot draw exactly.
    #[arg(long)]
    allow_approximate: bool,
    /// Keep readable indentation and line breaks instead of compact XML.
    #[arg(long)]
    pretty: bool,
}

#[derive(Args)]
#[command(group(
    ArgGroup::new("background_layer")
        .args(["background", "background_color", "background_image"])
        .conflicts_with("res")
), group(
    ArgGroup::new("foreground_layer")
        .args(["foreground", "foreground_image"])
        .conflicts_with("res")
), group(
    ArgGroup::new("monochrome_layer")
        .args(["monochrome", "monochrome_image"])
        .conflicts_with("res")
))]
struct PreviewArgs {
    /// Foreground layer SVG, fitted as `adaptive` fits it.
    #[arg(long)]
    foreground: Option<PathBuf>,
    /// Foreground layer as a PNG or WebP, drawn over the whole layer. A JPEG
    /// is refused, as `adaptive` refuses it, because it has no alpha.
    #[arg(long, value_name = "IMAGE")]
    foreground_image: Option<PathBuf>,
    /// Background layer SVG, scaled onto the whole 108dp layer.
    #[arg(long)]
    background: Option<PathBuf>,
    /// How a background SVG is scaled onto the 108dp layer, as for
    /// `adaptive`: `cover`, the default, or `contain`.
    #[arg(long, value_enum, value_name = "MODE", conflicts_with = "res")]
    background_fit: Option<FitModeArg>,
    /// Background layer as a PNG, WebP, or JPEG, drawn over the whole layer.
    #[arg(long, value_name = "IMAGE")]
    background_image: Option<PathBuf>,
    /// Solid background color as #RRGGBB or #AARRGGBB.
    #[arg(long, value_name = "COLOR")]
    background_color: Option<String>,
    /// Monochrome layer SVG, which the themed tile tints. Without one the
    /// sheet has no themed tile.
    #[arg(long)]
    monochrome: Option<PathBuf>,
    /// Monochrome layer as a PNG or WebP; a JPEG is refused.
    #[arg(long, value_name = "IMAGE")]
    monochrome_image: Option<PathBuf>,
    /// Size in dp of the centered square that the foreground and monochrome
    /// artwork is scaled to fit, as for `adaptive`. Defaults to 108.
    #[arg(long, conflicts_with = "res")]
    fit: Option<f32>,
    /// What --fit scales into its square and centers, as for `adaptive`:
    /// `viewbox`, the default, `content`, which centers the painted content
    /// of the foreground and monochrome on one shared placement, or
    /// `optical`, which places it like `content` and then centers it halfway
    /// toward the center of its painted area.
    #[arg(long, value_enum, value_name = "TARGET", conflicts_with = "res")]
    fit_to: Option<FitToArg>,
    /// Read the icon from an Android `res/` directory instead of from layer
    /// files: `mipmap-anydpi-v26/<name>.xml` and the drawables, images, and
    /// colors it refers to, as `adaptive` or Android Studio writes them. Each
    /// resource is the one a high-density phone on the newest Android, in a
    /// light theme, would pick.
    #[arg(long, value_name = "RES_DIR")]
    res: Option<PathBuf>,
    /// Resource name of the icon to read from --res, such as
    /// ic_launcher_round. Defaults to ic_launcher.
    #[arg(long, requires = "res")]
    name: Option<String>,
    /// Pixels across each masked icon. 192 is how large a launcher draws a
    /// 48dp icon on an xxxhdpi screen; the whole-layer tile is half as large
    /// again.
    #[arg(
        long,
        value_name = "PX",
        default_value_t = vdtoolkit::PREVIEW_ICON_PIXELS,
        value_parser = clap::value_parser!(u32).range(
            i64::from(*vdtoolkit::PREVIEW_PIXELS.start())..=i64::from(*vdtoolkit::PREVIEW_PIXELS.end())
        )
    )]
    size: u32,
    /// Outline the 66dp safe-zone circle on every tile, the area Android asks
    /// key content to stay inside.
    #[arg(long)]
    safe_zone: bool,
    /// PNG file to write the contact sheet to.
    #[arg(short, long, value_name = "PNG")]
    output: PathBuf,
    /// Accept only SVGs that convert exactly, rejecting ones that need safe
    /// normalization or, even with --allow-approximate, approximation.
    #[arg(long, conflicts_with = "res")]
    strict: bool,
    /// Allow lossy lowering for constructs VectorDrawable cannot draw exactly.
    #[arg(long, conflicts_with = "res")]
    allow_approximate: bool,
}

#[derive(Args)]
struct ReportArgs {
    /// SVG file or directory to inspect. With `--as adaptive-foreground` or
    /// `--as adaptive-background`, a PNG, WebP, or JPEG layer image too.
    input: PathBuf,
    /// Report format. `json` prints an array with one entry per file, even
    /// for a single file: read it with `jq '.[0].diagnostics'` or `jq '.[]'`.
    #[arg(long, value_enum, default_value_t = Format::Human)]
    format: Format,
    /// Also report what making the file into this kind of icon would find,
    /// as `notification` or `adaptive` would, without writing anything.
    /// A monochrome layer follows the adaptive-foreground rules. A PNG,
    /// WebP, or JPEG is inspected as an adaptive layer image.
    #[arg(long = "as", value_enum, value_name = "KIND")]
    as_kind: Option<IconKindArg>,
    /// Size in dp of the centered square the artwork is scaled to fit on the
    /// canvas of the kind given with --as. Defaults to the whole canvas: 24
    /// for a notification icon and 108 for an adaptive layer.
    #[arg(long, requires = "as_kind")]
    fit: Option<f32>,
    /// How the artwork is scaled onto the square given by --fit, for
    /// `--as adaptive-background`. Defaults to what `adaptive` uses: `cover`.
    #[arg(long, value_enum, value_name = "MODE", requires = "as_kind")]
    background_fit: Option<FitModeArg>,
    /// What --fit scales into its square and centers, for
    /// `--as adaptive-foreground`: `viewbox`, the default, `content`, the
    /// painted content, or `optical`, the painted content centered toward
    /// its painted area, as `adaptive --fit-to` places it. `adaptive` centers
    /// a foreground and monochrome on the union of both, so inspecting one
    /// alone places it differently when their content differs; the findings
    /// `adaptive` prints are the ones for the shared placement.
    #[arg(long, value_enum, value_name = "TARGET", requires = "as_kind")]
    fit_to: Option<FitToArg>,
    /// Treat safe normalization and approximation, even with
    /// --allow-approximate, as incompatible.
    #[arg(long)]
    strict: bool,
    /// Allow lossy lowering for constructs VectorDrawable cannot draw exactly.
    #[arg(long)]
    allow_approximate: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum IconKindArg {
    /// White 24dp notification icon.
    Notification,
    /// Foreground or monochrome layer of an adaptive launcher icon.
    AdaptiveForeground,
    /// Background layer of an adaptive launcher icon.
    AdaptiveBackground,
}

impl From<IconKindArg> for IconKind {
    fn from(kind: IconKindArg) -> Self {
        match kind {
            IconKindArg::Notification => Self::Notification,
            IconKindArg::AdaptiveForeground => Self::AdaptiveForeground,
            IconKindArg::AdaptiveBackground => Self::AdaptiveBackground,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum FitModeArg {
    /// Scale the artwork until it covers the layer, cropping the overflow.
    Cover,
    /// Scale all of the artwork onto the layer, leaving bands unpainted.
    Contain,
}

impl From<FitModeArg> for FitMode {
    fn from(mode: FitModeArg) -> Self {
        match mode {
            FitModeArg::Cover => Self::Cover,
            FitModeArg::Contain => Self::Contain,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum FitToArg {
    /// Scale and center the SVG's viewBox.
    Viewbox,
    /// Scale and center the painted content.
    Content,
    /// Scale the painted content and center it optically, halfway toward the
    /// center of its painted area, for shapes such as triangles and pins.
    Optical,
}

impl From<FitToArg> for FitTo {
    fn from(to: FitToArg) -> Self {
        match to {
            FitToArg::Viewbox => Self::ViewBox,
            FitToArg::Content => Self::Content,
            FitToArg::Optical => Self::Optical,
        }
    }
}

/// The icon a report was made for, when `--as` was given.
#[derive(Clone, Copy, Serialize)]
struct IconTarget {
    kind: IconKind,
    fit: f32,
    fit_mode: FitMode,
    /// What the fit places, for the kinds `--fit-to` applies to.
    #[serde(skip_serializing_if = "Option::is_none")]
    fit_to: Option<FitTo>,
}

impl IconTarget {
    /// The placement the report's analysis is made with.
    fn placement(self) -> Fit {
        Fit {
            size: self.fit,
            mode: self.fit_mode,
            to: self.fit_to.unwrap_or_default(),
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Human,
    Json,
}

#[derive(Serialize)]
struct FileAnalysis<'a> {
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    icon: Option<ReportIcon>,
    compatibility: Compatibility,
    minimum_api: Option<u32>,
    diagnostics: &'a [Diagnostic],
    metrics: ReportMetrics<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    image: Option<ImageFormat>,
    #[serde(skip_serializing_if = "Option::is_none")]
    safe_zone: Option<SafeZone>,
}

impl<'a> FileAnalysis<'a> {
    fn new(path: String, icon: Option<IconTarget>, analysis: &'a AnalysisReport) -> Self {
        let raster = analysis.image.is_some();
        Self {
            path,
            icon: icon.map(|icon| {
                if raster {
                    ReportIcon::Raster { kind: icon.kind }
                } else {
                    ReportIcon::Vector(icon)
                }
            }),
            compatibility: analysis.compatibility,
            minimum_api: analysis.minimum_api,
            diagnostics: &analysis.diagnostics,
            metrics: if raster {
                ReportMetrics::Raster(RasterMetrics::from(&analysis.metrics))
            } else {
                ReportMetrics::Vector(analysis.metrics_report())
            },
            image: analysis.image,
            safe_zone: analysis.safe_zone,
        }
    }
}

#[derive(Serialize)]
#[serde(untagged)]
enum ReportIcon {
    Vector(IconTarget),
    Raster { kind: IconKind },
}

#[derive(Serialize)]
#[serde(untagged)]
enum ReportMetrics<'a> {
    Vector(MetricsReport<'a>),
    Raster(RasterMetrics<'a>),
}

#[derive(Serialize)]
struct RasterMetrics<'a> {
    width: f32,
    height: f32,
    viewport_width: f32,
    viewport_height: f32,
    content_bounds: &'a Option<Bounds>,
}

impl<'a> From<&'a Metrics> for RasterMetrics<'a> {
    fn from(metrics: &'a Metrics) -> Self {
        Self {
            width: metrics.width,
            height: metrics.height,
            viewport_width: metrics.viewport_width,
            viewport_height: metrics.viewport_height,
            content_bounds: &metrics.content_bounds,
        }
    }
}

#[derive(Serialize)]
struct FileFailure {
    path: String,
    error: String,
}

#[derive(Serialize)]
#[serde(untagged)]
enum ReportEntry<'a> {
    Analysis(FileAnalysis<'a>),
    Failed(FileFailure),
}

/// Overall result of a command across every input file.
#[derive(Clone, Copy)]
enum Outcome {
    Passed,
    Incompatible,
    Failed,
}

fn main() -> ExitCode {
    let args = normalized_args();
    let cli = Cli::parse_from(args);
    match run(cli) {
        Ok(Outcome::Passed) => ExitCode::SUCCESS,
        Ok(Outcome::Incompatible) => ExitCode::from(2),
        Ok(Outcome::Failed) => ExitCode::from(1),
        Err(error) => {
            print_error(None, &error);
            ExitCode::from(1)
        }
    }
}

fn normalized_args() -> Vec<OsString> {
    let mut args: Vec<_> = std::env::args_os().collect();
    if args
        .get(1)
        .and_then(|value| value.to_str())
        .is_some_and(|first| {
            !matches!(
                first,
                "convert"
                    | "check"
                    | "inspect"
                    | "optimize"
                    | "adaptive"
                    | "preview"
                    | "notification"
                    | "compose"
                    | "guide"
                    | "explain"
                    | "help"
            ) && !first.starts_with('-')
        })
    {
        args.insert(1, OsString::from("convert"));
    }
    args
}

fn run(cli: Cli) -> Result<Outcome> {
    match cli.command {
        Command::Convert(args) => convert(args, false),
        Command::Optimize(args) => convert(args, true),
        Command::Check(args) => report(args, false),
        Command::Inspect(args) => report(args, true),
        Command::Adaptive(args) => adaptive(args),
        Command::Preview(args) => preview(args),
        Command::Notification(args) => notification(args),
        Command::Compose(args) => compose(args),
        Command::Guide(args) => {
            print!("{}", args.topic.unwrap_or(guide::Topic::Workflow).page());
            Ok(Outcome::Passed)
        }
        Command::Explain(args) => explain(args),
    }
}

fn explain(args: ExplainArgs) -> Result<Outcome> {
    let Some(code) = args.code else {
        print!("{}", guide::index());
        return Ok(Outcome::Passed);
    };
    let text = guide::explain(&code).ok_or_else(|| {
        Error::InvalidInput(format!(
            "no diagnostic code {code}; `vdt explain` lists every code"
        ))
    })?;
    print!("{text}");
    Ok(Outcome::Passed)
}

fn notification(args: NotificationArgs) -> Result<Outcome> {
    let inputs = inputs(&args.input)?;
    if args.input.is_dir() && args.output.is_none() {
        return Err(Error::InvalidInput(
            "directory conversion requires an output directory".to_owned(),
        ));
    }
    if !(args.fit > 0.0 && args.fit <= vdtoolkit::NOTIFICATION_ICON_SIZE) {
        return Err(Error::InvalidInput(format!(
            "--fit must be between 0 and {} dp, got {}",
            vdtoolkit::NOTIFICATION_ICON_SIZE,
            args.fit
        )));
    }
    let outputs = plan_outputs(
        &args.input,
        &inputs,
        args.output.as_deref(),
        RESOURCE_NAMING,
        None,
    );
    let mut failures = 0;
    for (input, output) in inputs.iter().zip(outputs) {
        if let Err(error) = output.and_then(|output| notification_one(&args, input, output)) {
            print_error(Some(input), &error);
            failures += 1;
        }
    }
    if failures > 0 && inputs.len() > 1 {
        eprintln!("{failures} of {} SVGs failed", inputs.len());
    }
    Ok(if failures == 0 {
        Outcome::Passed
    } else {
        Outcome::Failed
    })
}

fn notification_one(args: &NotificationArgs, input: &Path, output: Option<Output>) -> Result<()> {
    let source = std::fs::read(input).map_err(|source| Error::Read {
        path: input.to_owned(),
        source,
    })?;
    let mut asset = vdtoolkit::convert_as_with_options(
        &source,
        IconKind::Notification,
        Fit::contain(args.fit),
        args.allow_approximate,
    )
    .map_err(hint_raster_convert)?;
    if args.strict && asset.analysis.compatibility != Compatibility::Exact {
        return Err(rejected_by_strict(&asset.analysis));
    }
    print_findings(input, &asset.analysis);
    if args.optimize {
        asset.optimize();
    }
    let xml = asset_xml(&asset, args.pretty);
    match output {
        Some(output) => output.write(input, &xml)?,
        None => print!("{xml}"),
    }
    Ok(())
}

/// Convert SVG files to Compose Kotlin source, as an `ImageVector` or a
/// `Painter` that draws the paths.
fn compose(args: ComposeArgs) -> Result<Outcome> {
    let inputs = inputs(&args.input)?;
    if args.input.is_dir() && args.output.is_none() {
        return Err(Error::InvalidInput(
            "directory conversion requires an output directory".to_owned(),
        ));
    }
    if args.name.is_some() && args.input.is_dir() {
        return Err(Error::InvalidInput(
            "--name names the one declaration a file holds, and a directory writes one per SVG; \
             rename the files instead, or convert them one at a time"
                .to_owned(),
        ));
    }
    if let Some(name) = args
        .name
        .as_deref()
        .filter(|name| !vdtoolkit::is_kotlin_name(name))
    {
        return Err(Error::InvalidInput(format!(
            "--name must match [A-Za-z_][A-Za-z0-9_]* and not be a Kotlin keyword, got {name:?}"
        )));
    }
    if let Some(size) = args.size.filter(|size| !(size.is_finite() && *size > 0.0)) {
        return Err(Error::InvalidInput(format!(
            "--size must be a positive number of dp, got {size}"
        )));
    }
    if let Some(package) = args.package.as_deref().and_then(|package| {
        package
            .split('.')
            .find(|part| !vdtoolkit::is_kotlin_name(part))
    }) {
        return Err(Error::InvalidInput(format!(
            "--package must be dot-separated Kotlin identifiers and not a keyword, got {package:?}"
        )));
    }
    let outputs = plan_outputs(
        &args.input,
        &inputs,
        args.output.as_deref(),
        KOTLIN_NAMING,
        args.name.as_deref(),
    );
    // One package holds one property per name, so two SVGs of a directory run
    // that derive the same name would become a duplicate declaration even when
    // their files land in different directories. Nothing is written until
    // every name is known to be its own.
    let mut names: HashMap<String, &Path> = HashMap::new();
    for (input, output) in inputs.iter().zip(&outputs) {
        let Ok(Some(output)) = output else {
            continue;
        };
        let name = stem_of(Some(&output.path), input);
        if let Some(first) = names.insert(name.clone(), input) {
            return Err(Error::InvalidInput(format!(
                "{}: {name} is already the Kotlin name of {}; two declarations in one package \
                 cannot share a name, so rename one of the SVGs",
                input.display(),
                first.display()
            )));
        }
    }
    let mut failures = 0;
    for (input, output) in inputs.iter().zip(outputs) {
        if let Err(error) = output.and_then(|output| compose_one(&args, input, output)) {
            print_error(Some(input), &error);
            failures += 1;
        }
    }
    if failures > 0 && inputs.len() > 1 {
        eprintln!("{failures} of {} SVGs failed", inputs.len());
    }
    Ok(if failures == 0 {
        Outcome::Passed
    } else {
        Outcome::Failed
    })
}

fn compose_one(args: &ComposeArgs, input: &Path, output: Option<Output>) -> Result<()> {
    let mut asset = if args.draw {
        vdtoolkit::convert_draw_file_with_options(input, args.allow_approximate)
    } else {
        vdtoolkit::convert_file_with_options(input, args.allow_approximate)
    }
    .map_err(hint_raster_convert)?;
    if args.strict && asset.analysis.compatibility != Compatibility::Exact {
        return Err(rejected_by_strict(&asset.analysis));
    }
    apply_size(args.size, &mut asset, input)?;
    // The API level the drawn Kotlin needs is a note about this file's output,
    // and only the draw target's output can need one, so `--draw` reports it
    // where every other command leaves it to `inspect`.
    let notes: &[&str] = if args.draw {
        &[DiagnosticCode::ApiLevelRequirement.as_str()]
    } else {
        &[]
    };
    print_diagnostics(input, &asset.analysis.diagnostics, notes);
    print_size_hint(args.size, &asset);
    if args.optimize {
        asset.optimize();
    }
    let name = match &args.name {
        Some(name) => name.clone(),
        // The file was planned under its Kotlin name, so the property is named
        // after the file it is written in; to stdout, after the SVG.
        None => kotlin_name(&stem_of(output.as_ref().map(|output| &output.path), input))?,
    };
    let kotlin = if args.draw {
        asset.to_draw_kotlin(&name, args.package.as_deref())
    } else {
        asset.to_kotlin(&name, args.package.as_deref())
    };
    match output {
        Some(output) => output.write(input, &kotlin)?,
        None => print!("{kotlin}"),
    }
    Ok(())
}

/// The file name a single output derives its Kotlin name from: the file that
/// is written, or the SVG when the Kotlin goes to stdout.
fn stem_of(output: Option<&PathBuf>, input: &Path) -> String {
    output
        .map_or(input, PathBuf::as_path)
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The error `--strict` raises for a file that converts only after
/// normalization, naming what `VDT011` says would be rewritten, or only
/// approximately.
fn rejected_by_strict(analysis: &Analysis) -> Error {
    if analysis.compatibility == Compatibility::Approximate {
        // The only approximation is a warning that says what this target
        // would change, so name it rather than send the user to `inspect`,
        // which describes the drawable target.
        let approximated = analysis
            .diagnostics
            .iter()
            .find(|diagnostic| {
                diagnostic.code == DiagnosticCode::UnsupportedGradient
                    && matches!(diagnostic.severity, Severity::Warning)
            })
            .map(|diagnostic| format!(" ({})", diagnostic.message))
            .unwrap_or_default();
        return Error::InvalidInput(format!(
            "converts only approximately and was rejected by --strict{approximated}"
        ));
    }
    let rewritten = analysis
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == DiagnosticCode::NormalizationRequired)
        .map(|diagnostic| format!(" ({})", diagnostic.message))
        .unwrap_or_default();
    Error::InvalidInput(format!(
        "requires normalization and was rejected by --strict{rewritten}"
    ))
}

/// Print a converted file's warnings, and the flattening note a notification
/// icon carries, with their codes. Normalization notes are left to `inspect`
/// and `check`, which print them in text only under `--strict`.
fn print_findings(input: &Path, analysis: &Analysis) {
    print_diagnostics(input, &analysis.diagnostics, &[]);
}

/// Print the warnings and the notes that name something vdt changed or chose,
/// for findings that do not come from converting a file.
///
/// `notes` are the Info codes this command reports besides the ones that always
/// describe the icon being generated. `compose --draw` reports the API level
/// its output needs, which every other command leaves to `inspect`.
fn print_diagnostics(input: &Path, diagnostics: &[Diagnostic], notes: &[&str]) {
    for diagnostic in diagnostics {
        // Notes about the icon being generated are printed: what the generator
        // changed about the artwork, and artwork close enough to the mask edge
        // that some launchers clip it. Notes that describe the source SVG in
        // general are left to inspect.
        let about_this_icon = [
            DiagnosticCode::PaintFlattened.as_str(),
            DiagnosticCode::BackgroundCropped.as_str(),
            DiagnosticCode::OutsideSafeZone.as_str(),
            DiagnosticCode::OffCenterContent.as_str(),
        ]
        .contains(&diagnostic.code.as_str())
            || notes.contains(&diagnostic.code.as_str());
        let label = match diagnostic.severity {
            Severity::Warning => "warning",
            Severity::Info if about_this_icon => "note",
            Severity::Info | Severity::Error => continue,
        };
        eprintln!(
            "{label}: {}: {}  {}",
            input.display(),
            diagnostic.code.as_str(),
            diagnostic.message
        );
    }
}

fn adaptive(args: AdaptiveArgs) -> Result<Outcome> {
    validate_resource_name(&args.name)?;
    let fit = foreground_fit(
        args.fit,
        args.fit_to,
        args.foreground.is_some() || args.monochrome.is_some(),
        args.foreground_image.is_some() || args.monochrome_image.is_some(),
    )?;
    check_background_fit(args.background_fit, args.background.as_deref())?;
    if args.foreground_image.is_some() && args.legacy {
        return Err(Error::InvalidInput(
            "--legacy composes the foreground into a vector icon, which it cannot do for \
             --foreground-image; use --foreground, or drop --legacy"
                .to_owned(),
        ));
    }
    if args.background_image.is_some() && args.legacy {
        // The legacy icon is one vector composed from both layers, and vdt
        // cannot draw a bitmap into a vector.
        return Err(Error::InvalidInput(
            "--legacy composes the background into a vector icon, which it cannot do for \
             --background-image; use --background or --background-color, or drop --legacy"
                .to_owned(),
        ));
    }
    let color = args
        .background_color
        .as_deref()
        .map(normalize_color)
        .transpose()?;
    let conversion = Conversion {
        strict: args.strict,
        allow_approximate: args.allow_approximate,
    };
    let drawable_dir = args.output.join("drawable-anydpi");
    let mipmap_dir = args.output.join("mipmap-anydpi-v26");

    let foreground_name = format!("{}_foreground", args.name);
    let background_name = format!("{}_background", args.name);
    let monochrome_name = format!("{}_monochrome", args.name);

    let raster_dir = args.output.join("mipmap-nodpi");
    let mut files: Vec<(PathBuf, String)> = Vec::new();
    let mut images: Vec<(PathBuf, Vec<u8>)> = Vec::new();

    // Every layer is read before anything is written, so a failing layer
    // leaves the resource directory untouched. The foreground and monochrome
    // SVGs are converted before either is placed, because under
    // --fit-to content and optical they share one placement.
    let foreground_svg = match &args.foreground {
        Some(path) => match convert_layer(conversion, path, "--foreground-image") {
            Some(asset) => Some((path, asset)),
            None => return Ok(Outcome::Failed),
        },
        None => None,
    };
    let monochrome_svg = match &args.monochrome {
        Some(path) => match convert_layer(conversion, path, "--monochrome-image") {
            Some(asset) => Some((path, asset)),
            None => return Ok(Outcome::Failed),
        },
        None => None,
    };
    let layer_fit = shared_fit(
        Fit::contain(fit),
        args.fit_to.map_or(FitTo::ViewBox, FitTo::from),
        foreground_svg
            .iter()
            .chain(&monochrome_svg)
            .map(|(_, asset)| asset),
    );
    let (foreground, foreground_reference) = match (foreground_svg, &args.foreground_image) {
        (Some((path, asset)), _) => {
            let Some(layer) = place_layer(path, asset, layer_fit, IconKind::AdaptiveForeground)
            else {
                return Ok(Outcome::Failed);
            };
            files.push((
                drawable_dir.join(&foreground_name).with_extension("xml"),
                drawable_xml(&layer, args.optimize, args.pretty),
            ));
            (Some(layer), format!("@drawable/{foreground_name}"))
        }
        (None, Some(path)) => {
            images.push(raster_layer(
                path,
                &raster_dir,
                &foreground_name,
                vdtoolkit::LayerKind::Foreground,
            )?);
            (None, format!("@mipmap/{foreground_name}"))
        }
        (None, None) => unreachable!("clap requires a foreground layer"),
    };
    let (background, background_reference) = match (&args.background, &args.background_image, color)
    {
        (Some(path), _, _) => {
            let Some(layer) = adaptive_layer(
                conversion,
                path,
                background_fit(args.background_fit),
                IconKind::AdaptiveBackground,
                "--background-image",
            ) else {
                return Ok(Outcome::Failed);
            };
            files.push((
                drawable_dir.join(&background_name).with_extension("xml"),
                drawable_xml(&layer, args.optimize, args.pretty),
            ));
            (Some(layer), format!("@drawable/{background_name}"))
        }
        // The image is copied, never resampled, so what is written is the
        // source byte for byte; decoding it only reports what the layer
        // will look like on a device.
        (None, Some(path), _) => {
            images.push(raster_layer(
                path,
                &raster_dir,
                &background_name,
                vdtoolkit::LayerKind::Background,
            )?);
            (None, format!("@mipmap/{background_name}"))
        }
        (None, None, Some(color)) => {
            files.push((
                args.output
                    .join("values")
                    .join(&background_name)
                    .with_extension("xml"),
                format_xml(
                    vdtoolkit::color_resource_xml(&background_name, &color),
                    args.pretty,
                ),
            ));
            (
                Some(vdtoolkit::Asset::solid_adaptive_layer(&color)?),
                format!("@color/{background_name}"),
            )
        }
        (None, None, None) => unreachable!("clap requires a background layer"),
    };
    let monochrome_reference = match (monochrome_svg, &args.monochrome_image) {
        (Some((path, asset)), _) => {
            let Some(layer) = place_layer(path, asset, layer_fit, IconKind::AdaptiveForeground)
            else {
                return Ok(Outcome::Failed);
            };
            files.push((
                drawable_dir.join(&monochrome_name).with_extension("xml"),
                drawable_xml(&layer, args.optimize, args.pretty),
            ));
            Some(format!("@drawable/{monochrome_name}"))
        }
        (None, Some(path)) => {
            images.push(raster_layer(
                path,
                &raster_dir,
                &monochrome_name,
                vdtoolkit::LayerKind::Foreground,
            )?);
            Some(format!("@mipmap/{monochrome_name}"))
        }
        (None, None) => None,
    };
    let icon = format_xml(
        vdtoolkit::adaptive_icon_xml(
            &background_reference,
            &foreground_reference,
            monochrome_reference.as_deref(),
        ),
        args.pretty,
    );
    let round_name = format!("{}_round", args.name);
    files.push((
        mipmap_dir.join(&args.name).with_extension("xml"),
        icon.clone(),
    ));
    files.push((mipmap_dir.join(&round_name).with_extension("xml"), icon));
    // The two legacy layouts are exclusive, and a qualified resource left
    // behind by an earlier run would outrank the new one on API 24 and 25, so
    // whichever layout is not written this time is removed.
    let written: Vec<&PathBuf> = files
        .iter()
        .map(|(path, _)| path)
        .chain(images.iter().map(|(path, _)| path))
        .collect();
    // A file an earlier run left behind is removed only when keeping it would
    // break the build or show the wrong icon. Anything else is merely unused,
    // and vdt cannot tell whether the rest of the project refers to it, so it
    // is named and left alone: deleting a resource something still uses would
    // break the build itself.
    let mut stale: Vec<PathBuf> = Vec::new();
    let mut unused: Vec<PathBuf> = Vec::new();
    let mipmap_dirs = mipmap_dirs(&args.output);
    let drawable_dirs = resource_dirs(&args.output, "drawable");
    for name in [&foreground_name, &background_name, &monochrome_name] {
        // Every file named for the layer in any mipmap folder is a version of
        // the one @mipmap resource a raster layer is written as.
        let alternatives = resource_files(&mipmap_dirs, name);
        // When this run writes that resource into mipmap-nodpi, every other
        // version breaks the icon: one in the same folder is the same resource
        // twice, which aapt2 refuses to build, and one in a density folder,
        // which Android Studio writes for every density, is chosen over
        // mipmap-nodpi on a device of that density, so the old layer keeps
        // showing. They are versions of the resource vdt writes, so nothing
        // else can be using them.
        let wrote_raster = images
            .iter()
            .any(|(path, _)| android_resource_name(path) == Some(name));
        for path in alternatives
            .into_iter()
            .filter(|path| !written.contains(&path))
        {
            if wrote_raster {
                stale.push(path);
            } else {
                unused.push(path);
            }
        }
        // A vector layer is a @drawable and a raster one a @mipmap, so one left
        // behind by the other form never collides with it.
        for path in resource_files(&drawable_dirs, name)
            .into_iter()
            .filter(|path| !written.contains(&path))
        {
            unused.push(path);
        }
    }
    // A color background is a @color, which nothing else vdt writes collides
    // with, and a values file can hold any number of other resources besides.
    let background_values = args
        .output
        .join("values")
        .join(&background_name)
        .with_extension("xml");
    if !written.contains(&&background_values) {
        unused.push(background_values);
    }
    // These adaptive XML resources are always written. Another file with the
    // same resource name beside either one makes aapt2 reject the project,
    // whether or not this run also writes a legacy icon.
    for name in [&args.name, &round_name] {
        stale.extend(
            resource_files(std::slice::from_ref(&mipmap_dir), name)
                .into_iter()
                .filter(|path| !written.contains(&path)),
        );
    }
    if let (true, Some(background), Some(foreground)) = (args.legacy, &background, &foreground) {
        let legacy = vdtoolkit::Asset::legacy_launcher_icon(background, foreground);
        let xml = drawable_xml(&legacy, args.optimize, args.pretty);
        let names = [args.name.as_str(), round_name.as_str()];
        let plain: Vec<PathBuf> = names
            .iter()
            .map(|name| args.output.join("mipmap").join(name).with_extension("xml"))
            .collect();
        let mut split: Vec<PathBuf> = names
            .iter()
            .map(|name| {
                args.output
                    .join("mipmap-anydpi-v24")
                    .join(name)
                    .with_extension("xml")
            })
            .collect();
        for (density, _) in vdtoolkit::LEGACY_ICON_DENSITIES {
            for name in names {
                split.push(
                    args.output
                        .join(format!("mipmap-{density}"))
                        .join(name)
                        .with_extension("webp"),
                );
            }
        }
        if legacy.analysis.minimum_api == Some(21) {
            for path in plain {
                files.push((path, xml.clone()));
            }
        } else {
            // Gradients, even-odd fills, or a second clip need API 24. The exact
            // vector serves API 24 and 25 from an anydpi folder, which outranks
            // density folders, and lossless WebPs rendered from it serve API
            // 21 to 23.
            for path in &split[..2] {
                files.push((path.clone(), xml.clone()));
            }
            for ((density, pixels), pair) in vdtoolkit::LEGACY_ICON_DENSITIES
                .iter()
                .zip(split[2..].chunks(2))
            {
                debug_assert!(pair[0].to_string_lossy().contains(density));
                let webp = legacy.to_webp(*pixels, *pixels)?;
                images.push((pair[0].clone(), webp.clone()));
                images.push((pair[1].clone(), webp));
            }
        }
        // Every other file named for the legacy icon in any mipmap folder is a
        // version of the resource this run writes, and it breaks the icon: in
        // a folder vdt writes to it is the same resource twice, which aapt2
        // refuses to build, and anywhere else it is chosen over vdt's version on
        // some device. Android Studio writes the legacy icon as .webp into every
        // density folder, so a Studio project hits both cases. The adaptive
        // icon directory is owned by the adaptive resources handled above.
        let written: Vec<&PathBuf> = files
            .iter()
            .map(|(path, _)| path)
            .chain(images.iter().map(|(path, _)| path))
            .collect();
        for name in names {
            stale.extend(
                mipmap_dirs
                    .iter()
                    .filter(|dir| *dir != &mipmap_dir)
                    .flat_map(|dir| resource_files(std::slice::from_ref(dir), name))
                    .filter(|path| !written.contains(&path)),
            );
        }
    }
    let unused: Vec<PathBuf> = unused.into_iter().filter(|path| path.is_file()).collect();
    // Planned before anything is written, so the search reads the old files.
    let plan = args.replace.then(|| {
        let written: Vec<&PathBuf> = files
            .iter()
            .map(|(path, _)| path)
            .chain(images.iter().map(|(path, _)| path))
            .collect();
        plan_replace(&args.output, &unused, &written, &stale)
    });

    for (path, contents) in &files {
        write_file(path, contents)?;
        println!("{}", path.display());
    }
    for (path, contents) in &images {
        write_file(path, contents)?;
        println!("{}", path.display());
    }
    for path in stale.iter().filter(|path| path.is_file()) {
        std::fs::remove_file(path).map_err(|source| Error::Write {
            path: path.clone(),
            source,
        })?;
        eprintln!("removed stale resource {}", path.display());
    }
    let Some(mut plan) = plan else {
        for path in &unused {
            eprintln!(
                "note: the icon no longer uses {}; remove it if nothing else in the project \
                 refers to it, or rerun with --replace",
                path.display()
            );
        }
        return Ok(Outcome::Passed);
    };
    plan.sort_by_key(|(_, delete, _)| *delete);
    for (path, delete, reason) in &plan {
        if *delete {
            std::fs::remove_file(path).map_err(|source| Error::Write {
                path: path.clone(),
                source,
            })?;
            eprintln!("removed unused resource {}: {reason}", path.display());
        } else {
            eprintln!(
                "note: kept {}, which the icon no longer uses, because {reason}",
                path.display()
            );
        }
    }
    Ok(Outcome::Passed)
}

/// Decide which unused files `--replace` deletes, each with the reason it
/// goes or stays. A plain text search that keeps anything it is unsure of.
fn plan_replace(
    res: &Path,
    unused: &[PathBuf],
    written: &[&PathBuf],
    stale: &[PathBuf],
) -> Vec<(PathBuf, bool, String)> {
    let skipped = |path: &Path| {
        written.iter().any(|known| *known == path) || stale.iter().any(|known| known == path)
    };
    let read =
        |path: &Path| std::fs::read(path).map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    // Beside `res` as given, so a linked `res/` still finds its own manifest.
    let named = match res.file_name() {
        Some(_) => res.to_owned(),
        None => std::fs::canonicalize(res).unwrap_or_default(),
    };
    let manifest = named
        .parent()
        .map(|module| module.join("AndroidManifest.xml"));
    let manifest = manifest.filter(|path| path.is_file());
    let no_manifest = manifest.is_none();
    let mut sources = Vec::new();
    let mut unreadable = None;
    for entry in WalkDir::new(res).follow_links(true) {
        match entry.map(walkdir::DirEntry::into_path) {
            Err(error) => unreadable = Some(error.path().unwrap_or(res).to_owned()),
            Ok(path) if path.extension().is_some_and(|ext| ext == "xml") => {
                if path.is_file() && !skipped(&path) {
                    sources.push(path);
                }
            }
            Ok(_) => {}
        }
    }
    let sources: Vec<(PathBuf, String)> = sources
        .into_iter()
        .chain(manifest)
        .filter_map(|path| match read(&path) {
            Ok(text) => Some((path, text)),
            Err(_) => {
                unreadable = Some(path);
                None
            }
        })
        .collect();

    let mut plan: Vec<(PathBuf, bool, String)> = unused
        .iter()
        .map(|path| {
            let reference = resource_reference(path);
            let name = android_resource_name(path).unwrap_or_default();
            let linked =
                |path: &Path| std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_symlink());
            let keep = if linked(path) || path.parent().is_some_and(linked) {
                Some("it is or lies in a symbolic link".to_owned())
            } else if let Some(file) = &unreadable {
                Some(format!("vdt could not read {} to check it", file.display()))
            } else if no_manifest {
                Some(format!(
                    "vdt found no AndroidManifest.xml beside {}",
                    res.display()
                ))
            } else if reference.starts_with("@color/")
                && read(path).map_or(true, |text| {
                    text.matches("name").count() != 1
                        || !text.contains(&format!("<color name=\"{name}\">"))
                })
            {
                Some(format!("it may hold other resources besides {reference}"))
            } else {
                sources
                    .iter()
                    .find(|(source, text)| source != path && refers_to(text, &reference))
                    .map(|(source, _)| format!("{} refers to {reference}", source.display()))
            };
            let reason = keep.clone().unwrap_or_else(|| {
                format!("nothing in the res directory or its manifest refers to {reference}")
            });
            (path.clone(), keep.is_none(), reason)
        })
        .collect();

    // Another version of a resource that stays keeps the one beside it: a
    // device that matches none of the others' qualifiers would otherwise
    // have none, which the build does not catch.
    let written: Vec<String> = written
        .iter()
        .map(|path| resource_reference(path))
        .collect();
    while let Some((index, other, reference)) =
        plan.iter().enumerate().find_map(|(index, entry)| {
            let reference = resource_reference(&entry.0);
            let (kind, name) = reference.trim_start_matches('@').split_once('/')?;
            if !entry.1 || written.contains(&reference) {
                return None;
            }
            // Every file in every folder, following links; a values file
            // counts when it quotes the name anywhere.
            let other = std::fs::read_dir(res)
                .into_iter()
                .flatten()
                .flatten()
                .map(|dir| dir.path())
                .filter(|dir| dir.is_dir())
                .flat_map(|dir| std::fs::read_dir(dir).into_iter().flatten().flatten())
                .map(|file| file.path())
                .find(|other| {
                    let folder = folder_type(other);
                    let defines = (folder == kind && android_resource_name(other) == Some(name))
                        || (folder == "values"
                            && read(other).map_or(true, |text| {
                                text.contains(&format!("\"{name}\""))
                                    || text.contains(&format!("'{name}'"))
                            }));
                    defines
                        && other.is_file()
                        && *other != entry.0
                        && !skipped(other)
                        && !plan
                            .iter()
                            .any(|(path, delete, _)| *delete && path == other)
                })?;
            Some((index, other, reference))
        })
    {
        plan[index].1 = false;
        plan[index].2 = format!(
            "{} also defines {reference}, and removing one version can leave some devices \
             without it",
            other.display()
        );
    }
    plan
}

/// How XML refers to the resource a file in `res/<type>[-qualifiers]/`
/// defines. The only values file vdt treats as its own holds a color.
fn resource_reference(path: &Path) -> String {
    let kind = match folder_type(path) {
        "values" => "color",
        other => other,
    };
    format!(
        "@{kind}/{}",
        android_resource_name(path).unwrap_or_default()
    )
}

/// The resource type of the `res/<type>[-qualifiers]/` folder `path` is in.
fn folder_type(path: &Path) -> &str {
    let folder = path
        .parent()
        .and_then(Path::file_name)
        .and_then(OsStr::to_str);
    folder
        .and_then(|folder| folder.split('-').next())
        .unwrap_or_default()
}

/// Whether `text` names `reference` as `type/name`, which covers `@type/name`
/// and `@package:type/name`, or as `type.name`, which covers an `R.type.name`
/// field, and not as part of a longer name.
fn refers_to(text: &str, reference: &str) -> bool {
    let Some((kind, name)) = reference.trim_start_matches('@').split_once('/') else {
        return false;
    };
    let identifier = |c: char| c.is_ascii_alphanumeric() || c == '_';
    [format!("{kind}/{name}"), format!("{kind}.{name}")]
        .iter()
        .any(|needle| {
            text.match_indices(needle.as_str()).any(|(start, _)| {
                !text[..start].ends_with(identifier)
                    && !text[start + needle.len()..].starts_with(identifier)
            })
        })
}

/// The `--fit` foreground and monochrome vector artwork is placed with,
/// after checking it and `--fit-to` against the layers given: `vector` when
/// a foreground or monochrome SVG is given, `raster` when such an image is.
fn foreground_fit(
    fit: Option<f32>,
    fit_to: Option<FitToArg>,
    vector: bool,
    raster: bool,
) -> Result<f32> {
    let moved = match fit_to {
        Some(FitToArg::Content) => Some("content"),
        Some(FitToArg::Optical) => Some("optical"),
        Some(FitToArg::Viewbox) | None => None,
    };
    let to_content = moved.is_some();
    // --fit places vector artwork. A raster layer is copied, never resampled,
    // so there is nothing for it to place.
    if (fit.is_some() || to_content) && !vector {
        let (flag, remedy) = if fit.is_some() {
            ("--fit", "inside the 66dp safe zone")
        } else {
            ("--fit-to", "centered")
        };
        return Err(Error::InvalidInput(format!(
            "{flag} places vector artwork, and vdt cannot scale a raster layer without resampling \
             it; draw the image with its artwork already {remedy}"
        )));
    }
    let fit = fit.unwrap_or(vdtoolkit::ADAPTIVE_ICON_SIZE);
    if !(fit > 0.0 && fit <= vdtoolkit::ADAPTIVE_ICON_SIZE) {
        return Err(Error::InvalidInput(format!(
            "--fit must be between 0 and {} dp, got {fit}",
            vdtoolkit::ADAPTIVE_ICON_SIZE
        )));
    }
    if let Some(target) = moved.filter(|_| raster) {
        // A raster layer is copied unchanged, so it cannot follow the SVG
        // layer that --fit-to content moves, and the two would stop lining up.
        return Err(Error::InvalidInput(format!(
            "--fit-to {target} moves the SVG layers, and vdt cannot move a raster layer to \
             match; pass the foreground and monochrome both as SVGs, or keep --fit-to viewbox"
        )));
    }
    Ok(fit)
}

fn check_background_fit(mode: Option<FitModeArg>, background: Option<&Path>) -> Result<()> {
    if mode.is_some() && background.is_none() {
        return Err(Error::InvalidInput(
            "--background-fit applies to --background, which is the only background vdt places"
                .to_owned(),
        ));
    }
    Ok(())
}

/// The fit a background SVG is placed with.
fn background_fit(mode: Option<FitModeArg>) -> Fit {
    Fit {
        mode: mode.map_or(
            IconKind::AdaptiveBackground.default_fit().mode,
            FitMode::from,
        ),
        ..IconKind::AdaptiveBackground.default_fit()
    }
}

/// Render an adaptive icon, from layer files or from a `res/` directory, to a
/// PNG contact sheet.
fn preview(args: PreviewArgs) -> Result<Outcome> {
    let icon = match &args.res {
        Some(res) => {
            let name = args.name.as_deref().unwrap_or("ic_launcher");
            validate_resource_name(name)?;
            vdtoolkit::AdaptiveIcon::read(res, name)?
        }
        None => match preview_layers(&args)? {
            Some(icon) => icon,
            None => return Ok(Outcome::Failed),
        },
    };
    if icon.monochrome.is_none() {
        eprintln!(
            "note: no monochrome layer, so themed launchers show the icon untinted; the sheet \
             has no themed tile"
        );
    }
    write_file(&args.output, icon.preview_png(args.size, args.safe_zone)?)?;
    println!("{}", args.output.display());
    Ok(Outcome::Passed)
}

/// Convert and place the layers given as files, as `adaptive` would, printing
/// their findings. `None` when a layer SVG failed, which is reported.
fn preview_layers(args: &PreviewArgs) -> Result<Option<vdtoolkit::AdaptiveIcon>> {
    use vdtoolkit::{LayerKind, PreviewLayer};
    if args.foreground.is_none() && args.foreground_image.is_none() {
        return Err(Error::InvalidInput(
            "preview needs --foreground or --foreground-image, or --res to read an icon already \
             in a res/ directory"
                .to_owned(),
        ));
    }
    if args.background.is_none()
        && args.background_color.is_none()
        && args.background_image.is_none()
    {
        return Err(Error::InvalidInput(
            "preview needs --background, --background-color, or --background-image".to_owned(),
        ));
    }
    let fit = foreground_fit(
        args.fit,
        args.fit_to,
        args.foreground.is_some() || args.monochrome.is_some(),
        args.foreground_image.is_some() || args.monochrome_image.is_some(),
    )?;
    check_background_fit(args.background_fit, args.background.as_deref())?;
    let conversion = Conversion {
        strict: args.strict,
        allow_approximate: args.allow_approximate,
    };
    let vector = |path: &Path, fit: Fit, kind: IconKind, image_flag: &str| {
        adaptive_layer(conversion, path, fit, kind, image_flag)
            .map(|asset| PreviewLayer::vector(&asset))
    };
    let image = |path: &Path, kind: LayerKind| -> Result<PreviewLayer> {
        let data = std::fs::read(path).map_err(|source| Error::Read {
            path: path.to_owned(),
            source,
        })?;
        let (_, diagnostics) = vdtoolkit::analyze_layer_image(&data, kind)?;
        print_diagnostics(path, &diagnostics, &[]);
        PreviewLayer::image(&data)
    };
    // The foreground and monochrome SVGs are converted before either is
    // placed, because under --fit-to content they share one placement, as
    // in `adaptive`.
    let foreground_svg = args
        .foreground
        .as_ref()
        .map(|path| (path, convert_layer(conversion, path, "--foreground-image")));
    let monochrome_svg = args
        .monochrome
        .as_ref()
        .map(|path| (path, convert_layer(conversion, path, "--monochrome-image")));
    let layer_fit = shared_fit(
        Fit::contain(fit),
        args.fit_to.map_or(FitTo::ViewBox, FitTo::from),
        foreground_svg
            .iter()
            .chain(&monochrome_svg)
            .filter_map(|(_, asset)| asset.as_ref()),
    );
    // When either failed there is no shared placement to report findings
    // against, so neither is placed, as `adaptive` stops at the failure.
    let converted = foreground_svg
        .iter()
        .chain(&monochrome_svg)
        .all(|(_, asset)| asset.is_some());
    let placed = |(path, asset): (&PathBuf, Option<Asset>)| {
        if !converted {
            return None;
        }
        place_layer(path, asset?, layer_fit, IconKind::AdaptiveForeground)
            .map(|asset| PreviewLayer::vector(&asset))
    };
    let foreground = match (foreground_svg, &args.foreground_image) {
        (Some(svg), _) => placed(svg),
        (None, Some(path)) => Some(image(path, LayerKind::Foreground)?),
        (None, None) => unreachable!("checked above"),
    };
    let background = match (
        &args.background,
        &args.background_image,
        &args.background_color,
    ) {
        (Some(path), _, _) => vector(
            path,
            background_fit(args.background_fit),
            IconKind::AdaptiveBackground,
            "--background-image",
        ),
        (None, Some(path), _) => Some(image(path, LayerKind::Background)?),
        (None, None, Some(color)) => Some(PreviewLayer::vector(
            &vdtoolkit::Asset::solid_adaptive_layer(&normalize_color(color)?)?,
        )),
        (None, None, None) => unreachable!("checked above"),
    };
    let monochrome = match (monochrome_svg, &args.monochrome_image) {
        (Some(svg), _) => placed(svg).map(Some),
        (None, Some(path)) => Some(Some(image(path, LayerKind::Foreground)?)),
        (None, None) => Some(None),
    };
    let (Some(foreground), Some(background), Some(monochrome)) =
        (foreground, background, monochrome)
    else {
        return Ok(None);
    };
    Ok(Some(vdtoolkit::AdaptiveIcon {
        background,
        foreground,
        monochrome,
    }))
}

/// Serialize a drawable, shortening its numbers first when asked.
///
/// The asset itself stays exact: the legacy icon is composed from the fitted
/// layers and would otherwise be rounded twice, and the WebPs are rendered
/// from whichever vector is written.
fn drawable_xml(asset: &Asset, optimize: bool, pretty: bool) -> String {
    if optimize {
        let mut asset = asset.clone();
        asset.optimize();
        asset_xml(&asset, pretty)
    } else {
        asset_xml(asset, pretty)
    }
}

fn asset_xml(asset: &Asset, pretty: bool) -> String {
    if pretty {
        asset.to_xml()
    } else {
        asset.to_compact_xml()
    }
}

fn format_xml(xml: String, pretty: bool) -> String {
    if pretty {
        xml
    } else {
        vdtoolkit::compact_xml(&xml)
    }
}

/// Every mipmap folder in a resource directory, qualified or not, in a stable
/// order.
fn mipmap_dirs(res: &Path) -> Vec<PathBuf> {
    let mut dirs = resource_dirs(res, "mipmap");
    // mipmap-nodpi is where this run writes, and may not exist yet.
    let nodpi = res.join("mipmap-nodpi");
    if !dirs.contains(&nodpi) {
        dirs.push(nodpi);
    }
    dirs.sort();
    dirs
}

/// Every folder for one Android resource type, qualified or not, in a stable
/// order.
fn resource_dirs(res: &Path, resource_type: &str) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(res)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name == resource_type
                || name
                    .strip_prefix(resource_type)
                    .is_some_and(|qualifiers| qualifiers.starts_with('-'))
        })
        .map(|entry| entry.path())
        .collect();
    dirs.sort();
    dirs
}

/// Existing files in `dirs` whose Android resource name exactly matches
/// `name`. Android derives a file resource's name from everything before its
/// first dot, so this includes compound extensions such as `.9.png` without
/// treating similarly prefixed resources as alternatives.
fn resource_files(dirs: &[PathBuf], name: &str) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = dirs
        .iter()
        .flat_map(|dir| std::fs::read_dir(dir).into_iter().flatten().flatten())
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .filter(|path| android_resource_name(path) == Some(name))
        .collect();
    files.sort();
    files
}

fn android_resource_name(path: &Path) -> Option<&str> {
    path.file_name()?.to_str()?.split('.').next()
}

/// Read a raster layer, report what it will look like, and return the file to
/// write with the extension the image's own header calls for.
///
/// The bytes are the source's, unchanged: vdt places the image and never
/// resamples it.
fn raster_layer(
    input: &Path,
    dir: &Path,
    name: &str,
    layer: vdtoolkit::LayerKind,
) -> Result<(PathBuf, Vec<u8>)> {
    let data = std::fs::read(input).map_err(|source| Error::Read {
        path: input.to_owned(),
        source,
    })?;
    let (image, diagnostics) = vdtoolkit::analyze_layer_image(&data, layer)?;
    print_diagnostics(input, &diagnostics, &[]);
    Ok((
        dir.join(name).with_extension(image.format.extension()),
        data,
    ))
}

/// How strictly `adaptive` and `preview` convert their layer SVGs.
#[derive(Clone, Copy)]
struct Conversion {
    strict: bool,
    allow_approximate: bool,
}

/// Convert and fit one layer as `kind`, printing its findings, or report the
/// failure with its path and return `None`.
fn adaptive_layer(
    args: Conversion,
    input: &Path,
    fit: Fit,
    kind: IconKind,
    image_flag: &str,
) -> Option<Asset> {
    place_layer(input, convert_layer(args, input, image_flag)?, fit, kind)
}

/// Convert one layer SVG, or report the failure with its path and return
/// `None`.
fn convert_layer(args: Conversion, input: &Path, image_flag: &str) -> Option<Asset> {
    let layer = || -> Result<Asset> {
        let asset = vdtoolkit::convert_file_with_options(input, args.allow_approximate).map_err(
            |error| match error {
                Error::InvalidInput(message) if message == "this is a raster image, not an SVG" => {
                    Error::InvalidInput(format!(
                        "{message}; use {image_flag} for a raster adaptive layer"
                    ))
                }
                error => error,
            },
        )?;
        if args.strict && asset.analysis.compatibility != Compatibility::Exact {
            return Err(rejected_by_strict(&asset.analysis));
        }
        Ok(asset)
    };
    layer()
        .map_err(|error| print_error(Some(input), &error))
        .ok()
}

/// Fit a converted layer as `kind`, printing its findings, or report the
/// failure with its path and return `None`.
fn place_layer(input: &Path, mut asset: Asset, fit: Fit, kind: IconKind) -> Option<Asset> {
    match asset.to_icon(kind, fit) {
        Ok(()) => {
            print_findings(input, &asset.analysis);
            Some(asset)
        }
        Err(error) => {
            print_error(Some(input), &error);
            None
        }
    }
}

/// The fit for layers that must line up, such as a foreground and its
/// monochrome version. Under [`FitTo::Content`] they are centered on the
/// union of their content, so each keeps its position relative to the other.
/// Under [`FitTo::Optical`] that union is centered optically, toward the mean
/// of the layers' painted centers: each layer counts once, so a foreground
/// that paints more than its monochrome version does not outweigh it.
fn shared_fit<'a>(fit: Fit, to: FitTo, layers: impl Iterator<Item = &'a Asset>) -> Fit {
    if !matches!(to, FitTo::Content | FitTo::Optical) {
        return Fit { to, ..fit };
    }
    let layers: Vec<&Asset> = layers.collect();
    let region = layers
        .iter()
        .filter_map(|layer| layer.content_region(fit))
        .reduce(|a, b| Bounds {
            left: a.left.min(b.left),
            top: a.top.min(b.top),
            right: a.right.max(b.right),
            bottom: a.bottom.max(b.bottom),
        });
    let centers: Vec<(f32, f32)> = if to == FitTo::Optical {
        layers
            .iter()
            .filter_map(|layer| layer.content_center(fit))
            .collect()
    } else {
        Vec::new()
    };
    let to = match (region, centers.len()) {
        (None, _) => FitTo::ViewBox,
        (Some(region), 0) => FitTo::Region(region),
        (Some(region), count) => {
            let (x, y) = centers
                .iter()
                .fold((0.0, 0.0), |(x, y), center| (x + center.0, y + center.1));
            FitTo::OpticalRegion {
                region,
                center: (x / count as f32, y / count as f32),
            }
        }
    };
    Fit { to, ..fit }
}

fn validate_resource_name(name: &str) -> Result<()> {
    if vdtoolkit::is_resource_name(name) {
        Ok(())
    } else {
        Err(Error::InvalidInput(format!(
            "resource name must match [a-z_][a-z0-9_]* and not be a Java keyword, got {name:?}"
        )))
    }
}

/// [`vdtoolkit::resource_name`], failing when the name has no letters or
/// digits to keep.
fn resource_name(stem: &str) -> Result<String> {
    vdtoolkit::resource_name(stem).ok_or_else(|| {
        Error::InvalidInput(format!(
            "cannot make an Android resource name from {stem:?}; use letters or digits in the file name"
        ))
    })
}

/// [`vdtoolkit::kotlin_name`], failing when the name has no letters or digits
/// to keep.
fn kotlin_name(stem: &str) -> Result<String> {
    vdtoolkit::kotlin_name(stem).ok_or_else(|| {
        Error::InvalidInput(format!(
            "cannot make a Kotlin name from {stem:?}; use letters or digits in the file name"
        ))
    })
}

fn normalize_color(color: &str) -> Result<String> {
    let digits = color.strip_prefix('#').unwrap_or(color);
    if matches!(digits.len(), 6 | 8) && digits.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(format!("#{}", digits.to_ascii_uppercase()))
    } else {
        Err(Error::InvalidInput(format!(
            "background color must be #RRGGBB or #AARRGGBB, got {color:?}"
        )))
    }
}

fn write_file(path: &Path, contents: impl AsRef<[u8]>) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|source| Error::Write {
            path: parent.to_owned(),
            source,
        })?;
    }
    std::fs::write(path, contents).map_err(|source| Error::Write {
        path: path.to_owned(),
        source,
    })
}

fn convert(args: ConvertArgs, optimize: bool) -> Result<Outcome> {
    let inputs = inputs(&args.input)?;
    if args.input.is_dir() && args.output.is_none() {
        return Err(Error::InvalidInput(
            "directory conversion requires an output directory".to_owned(),
        ));
    }
    if let Some(size) = args.size.filter(|size| !(size.is_finite() && *size > 0.0)) {
        return Err(Error::InvalidInput(format!(
            "--size must be a positive number of dp, got {size}"
        )));
    }
    let outputs = plan_outputs(
        &args.input,
        &inputs,
        args.output.as_deref(),
        RESOURCE_NAMING,
        None,
    );
    let mut failures = 0;
    for (input, output) in inputs.iter().zip(outputs) {
        if let Err(error) = output.and_then(|output| convert_one(&args, input, output, optimize)) {
            print_error(Some(input), &error);
            failures += 1;
        }
    }
    if failures > 0 && inputs.len() > 1 {
        eprintln!("{failures} of {} SVGs failed", inputs.len());
    }
    Ok(if failures == 0 {
        Outcome::Passed
    } else {
        Outcome::Failed
    })
}

fn convert_one(
    args: &ConvertArgs,
    input: &Path,
    output: Option<Output>,
    optimize: bool,
) -> Result<()> {
    let mut asset = vdtoolkit::convert_file_with_options(input, args.allow_approximate)
        .map_err(hint_raster_convert)?;
    if args.strict && asset.analysis.compatibility != Compatibility::Exact {
        return Err(rejected_by_strict(&asset.analysis));
    }
    apply_size(args.size, &mut asset, input)?;
    for diagnostic in &asset.analysis.diagnostics {
        if matches!(diagnostic.severity, Severity::Warning) {
            eprintln!(
                "warning: {}: {}  {}",
                input.display(),
                diagnostic.code.as_str(),
                diagnostic.message
            );
        }
    }
    print_size_hint(args.size, &asset);
    let mut xml = asset_xml(&asset, args.pretty);
    if optimize {
        let generated_bytes = xml.len();
        asset.optimize();
        xml = asset_xml(&asset, args.pretty);
        let original_bytes = std::fs::metadata(input)
            .map(|metadata| metadata.len())
            .unwrap_or_default();
        let reduction = if generated_bytes == 0 {
            0.0
        } else {
            100.0 * (generated_bytes.saturating_sub(xml.len())) as f64 / generated_bytes as f64
        };
        eprintln!("{}", input.display());
        eprintln!("Original SVG: {original_bytes} bytes");
        eprintln!("Generated drawable: {generated_bytes} bytes");
        eprintln!("Optimized drawable: {} bytes", xml.len());
        eprintln!("Reduction: {reduction:.1}%");
    }
    match output {
        Some(output) => output.write(input, &xml)?,
        None => print!("{xml}"),
    }
    Ok(())
}

/// Size in dp of a Material icon, used for an SVG whose only size is a large
/// viewBox.
const DEFAULT_ICON_SIZE: f32 = 24.0;

/// Apply `--size`, or draw an SVG whose only size is a large viewBox at
/// [`DEFAULT_ICON_SIZE`], and report what that chose.
///
/// Without width and height the viewBox units become dp, and a viewBox this
/// large is a drawing grid, such as Material Symbols' 960, rather than an
/// intended size.
fn apply_size(size: Option<f32>, asset: &mut Asset, input: &Path) -> Result<()> {
    if let Some(size) = size {
        return asset.set_size(size);
    }
    if asset.has_declared_size() || !is_large(&asset.analysis) {
        return Ok(());
    }
    let metrics = &asset.analysis.metrics;
    let viewbox = (metrics.viewport_width, metrics.viewport_height);
    asset.set_size(DEFAULT_ICON_SIZE)?;
    let metrics = &asset.analysis.metrics;
    eprintln!(
        "note: {}: no width or height and a {}×{} viewBox, so it is drawn at {}×{}dp; pass --size to choose",
        input.display(),
        viewbox.0,
        viewbox.1,
        metrics.width,
        metrics.height
    );
    Ok(())
}

/// Tell the user the drawing is large and how to draw it smaller, which
/// changes the size it is drawn at and not the drawing itself.
fn print_size_hint(size: Option<f32>, asset: &Asset) {
    if size.is_none() && is_large(&asset.analysis) {
        eprintln!(
            "hint: pass --size {DEFAULT_ICON_SIZE} to draw it at {DEFAULT_ICON_SIZE}dp; the drawing is unchanged"
        );
    }
}

/// Whether the analysis carries the warning for a drawable larger than
/// Android recommends.
fn is_large(analysis: &Analysis) -> bool {
    analysis
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.code.as_str() == DiagnosticCode::LargeDimensions.as_str())
}

fn report(args: ReportArgs, inspect: bool) -> Result<Outcome> {
    let adaptive_layer = matches!(
        args.as_kind,
        Some(IconKindArg::AdaptiveForeground | IconKindArg::AdaptiveBackground)
    );
    let inputs = collect_inputs(
        &args.input,
        |path| {
            is_svg(path)
                || (adaptive_layer
                    && is_layer_image(path)
                    && !(matches!(args.as_kind, Some(IconKindArg::AdaptiveForeground))
                        && is_jpeg(path)))
        },
        if adaptive_layer {
            "SVG or layer image files"
        } else {
            "SVG files"
        },
    )?;
    if args.background_fit.is_some()
        && !matches!(args.as_kind, Some(IconKindArg::AdaptiveBackground))
    {
        return Err(Error::InvalidInput(
            "--background-fit applies to --as adaptive-background".to_owned(),
        ));
    }
    if args.fit_to.is_some() && !matches!(args.as_kind, Some(IconKindArg::AdaptiveForeground)) {
        return Err(Error::InvalidInput(
            "--fit-to applies to --as adaptive-foreground, the layer it centers".to_owned(),
        ));
    }
    let icon = args.as_kind.map(|kind| {
        let default = IconKind::from(kind).default_fit();
        IconTarget {
            kind: kind.into(),
            fit: args.fit.unwrap_or(default.size),
            fit_mode: args.background_fit.map_or(default.mode, FitMode::from),
            fit_to: matches!(kind, IconKindArg::AdaptiveForeground)
                .then(|| args.fit_to.map_or(FitTo::ViewBox, FitTo::from)),
        }
    });
    if let Some(icon) = icon.filter(|icon| !(icon.fit > 0.0 && icon.fit <= icon.kind.canvas())) {
        return Err(Error::InvalidInput(format!(
            "--fit must be between 0 and {} dp, got {}",
            icon.kind.canvas(),
            icon.fit
        )));
    }
    let mut reports = Vec::new();
    let mut passed = true;
    let mut failed = 0;
    for input in &inputs {
        let result = match icon {
            Some(icon) => vdtoolkit::analyze_file_as_with_options(
                input,
                icon.kind,
                icon.placement(),
                args.allow_approximate,
            ),
            None => vdtoolkit::analyze_file_with_options(input, args.allow_approximate)
                .map_err(hint_raster_inspect),
        };
        match &result {
            Ok(analysis) => {
                if analysis.image.is_none() {
                    passed &= if args.strict {
                        analysis.compatibility == Compatibility::Exact
                    } else {
                        analysis
                            .compatibility
                            .is_convertible(args.allow_approximate)
                    };
                }
            }
            Err(_) => failed += 1,
        }
        reports.push((input, result));
    }
    match args.format {
        Format::Json => {
            let values: Vec<_> = reports
                .iter()
                .map(|(path, result)| match result {
                    Ok(analysis) => ReportEntry::Analysis(FileAnalysis::new(
                        path.display().to_string(),
                        icon,
                        analysis,
                    )),
                    Err(error) => ReportEntry::Failed(FileFailure {
                        path: path.display().to_string(),
                        error: error.to_string(),
                    }),
                })
                .collect();
            println!("{}", serde_json::to_string_pretty(&values).unwrap());
            for (path, result) in &reports {
                if let Err(error) = result {
                    print_error(Some(path.as_path()), error);
                }
            }
        }
        Format::Human => {
            for (index, (path, result)) in reports.iter().enumerate() {
                if reports.len() > 1 {
                    if index > 0 {
                        println!();
                    }
                    println!("{}", path.display());
                }
                match result {
                    Ok(analysis) => print_human(analysis, inspect, &args),
                    Err(error) => println!("✗ Could not analyze: {error}"),
                }
            }
            if reports.len() > 1 {
                print_summary(&reports, &args);
            }
        }
    }
    Ok(if failed > 0 {
        Outcome::Failed
    } else if passed {
        Outcome::Passed
    } else {
        Outcome::Incompatible
    })
}

fn print_human(analysis: &AnalysisReport, inspect: bool, args: &ReportArgs) {
    let raster = analysis.image.is_some();
    let compatible = analysis
        .compatibility
        .is_convertible(args.allow_approximate);
    let rejected_by_strict = args.strict && analysis.compatibility != Compatibility::Exact;
    // Normalization is the reason --strict rejects a file only when nothing
    // else stands between it and exact conversion.
    let normalization_blocks =
        args.strict && analysis.compatibility == Compatibility::ExactWithNormalization;
    let verdict = if raster {
        "Adaptive layer image"
    } else if !compatible {
        "Not exactly representable as VectorDrawable"
    } else if normalization_blocks {
        "Rejected by --strict: needs normalization"
    } else if rejected_by_strict {
        "Rejected by --strict: converts only approximately"
    } else if analysis.compatibility == Compatibility::Approximate {
        "VectorDrawable compatible with --allow-approximate"
    } else {
        "VectorDrawable compatible"
    };
    println!(
        "{} {}",
        if raster || (compatible && !rejected_by_strict) {
            "✓"
        } else {
            "✗"
        },
        verdict
    );
    for diagnostic in &analysis.diagnostics {
        // Normalization changes nothing that is drawn and blocks only
        // --strict, and the compatibility line below already says it applies,
        // so the list of what is rewritten is printed only when it is the
        // reason --strict fails. JSON always carries it.
        if diagnostic.code == DiagnosticCode::NormalizationRequired && !normalization_blocks {
            continue;
        }
        let location = diagnostic
            .location
            .as_ref()
            .map(|value| {
                // VDT011 lists every construct but locates only the first.
                let first = if diagnostic.code == DiagnosticCode::NormalizationRequired {
                    "first at "
                } else {
                    ""
                };
                format!(
                    " ({first}{}:{}:{})",
                    value.element, value.line, value.column
                )
            })
            .unwrap_or_default();
        println!(
            "{}  {}{}",
            diagnostic.code.as_str(),
            diagnostic.message,
            location
        );
        if let Some(suggestion) = &diagnostic.suggestion {
            println!("  → {suggestion}");
        }
    }
    if inspect {
        let metrics = &analysis.metrics;
        if raster {
            println!(
                "Dimensions: {} × {} px",
                metrics.width as u32, metrics.height as u32
            );
            println!(
                "Layer: {} × {} dp",
                metrics.viewport_width, metrics.viewport_height
            );
        } else {
            println!("Dimensions: {} × {}", metrics.width, metrics.height);
            println!(
                "Viewport: {} × {}",
                metrics.viewport_width, metrics.viewport_height
            );
            println!("Paths: {}", metrics.paths);
            println!("Path commands: {}", metrics.path_commands);
            println!("Groups: {}", metrics.groups);
            println!("Clip paths: {}", metrics.clip_paths);
            println!("Gradients: {}", metrics.gradients);
        }
        match metrics.content_bounds {
            Some(bounds) => println!(
                "Content bounds: left {}, top {}, right {}, bottom {}{}",
                bounds.left,
                bounds.top,
                bounds.right,
                bounds.bottom,
                if raster { " dp" } else { "" }
            ),
            None => println!("Content bounds: none"),
        }
        if let Some(zone) = analysis.safe_zone {
            print_safe_zone(zone);
        }
        if !raster {
            println!(
                "Estimated XML size: {} bytes",
                analysis.estimated_xml_bytes()
            );
        }
    }
    if raster {
        if let Some(format) = analysis.image {
            println!("Format: {}", format.extension());
        }
    } else {
        println!("Compatibility: {:?}", analysis.compatibility);
        match analysis.minimum_api {
            Some(api) => println!("Minimum API for exact rendering: {api}"),
            None => println!("Minimum API for exact rendering: n/a"),
        }
    }
}

/// How far an adaptive foreground's content reaches, and the fits that keep
/// it inside the safe circle.
fn print_safe_zone(zone: SafeZone) {
    let safe = vdtoolkit::ADAPTIVE_ICON_SAFE_RADIUS;
    println!(
        "Safe zone: content reaches {:.1}dp from the centre, {:.1}dp {} the {safe}dp safe radius",
        zone.reach,
        zone.margin.abs(),
        if zone.margin < 0.0 { "past" } else { "inside" }
    );
    match (zone.max_fit, zone.recommended_fit) {
        (Some(max), Some(recommended)) => println!(
            "Fit: --fit {} is the largest without VDT019; --fit {} is recommended \
             (a heuristic: content within {}dp of the centre)",
            max, recommended, zone.recommended_reach
        ),
        (Some(max), None) => println!("Fit: --fit {max} is the largest without VDT019"),
        (None, _) => {}
    }
}

fn print_summary(reports: &[(&PathBuf, Result<AnalysisReport>)], args: &ReportArgs) {
    let rasters = reports
        .iter()
        .filter(|(_, result)| {
            result
                .as_ref()
                .is_ok_and(|analysis| analysis.image.is_some())
        })
        .count();
    let count = |compatibility: Compatibility| {
        reports
            .iter()
            .filter(|(_, result)| {
                result.as_ref().is_ok_and(|analysis| {
                    analysis.image.is_none() && analysis.compatibility == compatibility
                })
            })
            .count()
    };
    let failed = reports.iter().filter(|(_, result)| result.is_err()).count();
    println!("\n{} files checked", reports.len());
    println!("{} exact", count(Compatibility::Exact));
    println!(
        "{} exact with normalization",
        count(Compatibility::ExactWithNormalization)
    );
    println!("{} approximate", count(Compatibility::Approximate));
    println!("{} unsupported", count(Compatibility::Unsupported));
    if args.strict {
        // Files that convert but not exactly, which --strict counts as
        // incompatible.
        let rejected = reports
            .iter()
            .filter(|(_, result)| {
                result.as_ref().is_ok_and(|analysis| {
                    analysis.image.is_none()
                        && analysis.compatibility != Compatibility::Exact
                        && analysis
                            .compatibility
                            .is_convertible(args.allow_approximate)
                })
            })
            .count();
        println!("{rejected} rejected by --strict");
    }
    if rasters > 0 {
        println!("{rasters} adaptive layer images");
    }
    if failed > 0 {
        println!("{failed} could not be analyzed");
    }
}

fn inputs(path: &Path) -> Result<Vec<PathBuf>> {
    collect_inputs(path, is_svg, "SVG files")
}

fn collect_inputs(path: &Path, keep: impl Fn(&Path) -> bool, what: &str) -> Result<Vec<PathBuf>> {
    if path.is_file() {
        return Ok(vec![path.to_owned()]);
    }
    if !path.is_dir() {
        return Err(Error::InvalidInput(format!(
            "input does not exist: {}",
            path.display()
        )));
    }
    let mut files: Vec<_> = WalkDir::new(path)
        .into_iter()
        .filter_map(std::result::Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| entry.into_path())
        .filter(|path| keep(path))
        .collect();
    files.sort();
    if files.is_empty() {
        return Err(Error::InvalidInput(format!(
            "no {what} found in {}",
            path.display()
        )));
    }
    Ok(files)
}

/// Point inspect/check at `--as` when a raster file is given without a kind.
fn hint_raster_inspect(error: Error) -> Error {
    match error {
        Error::InvalidInput(message) if message == "this is a raster image, not an SVG" => {
            Error::InvalidInput(format!(
                "{message}; pass --as adaptive-foreground or --as adaptive-background to inspect \
                 it as an adaptive layer"
            ))
        }
        error => error,
    }
}

/// Point conversion commands at the adaptive image options and at inspect.
fn hint_raster_convert(error: Error) -> Error {
    match error {
        Error::InvalidInput(message) if message == "this is a raster image, not an SVG" => {
            Error::InvalidInput(format!(
                "{message}; pass it to adaptive with --foreground-image or --background-image, \
                 or use inspect --as adaptive-foreground or --as adaptive-background"
            ))
        }
        error => error,
    }
}

fn is_svg(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("svg"))
}

fn is_layer_image(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        ["png", "webp", "jpg", "jpeg"]
            .iter()
            .any(|name| extension.eq_ignore_ascii_case(name))
    })
}

fn is_jpeg(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        extension.eq_ignore_ascii_case("jpg") || extension.eq_ignore_ascii_case("jpeg")
    })
}

/// Where a converted file is written, and the name it would have had when
/// that is not a valid name for the target.
struct Output {
    path: PathBuf,
    /// The requested stem and the kind of name it had to become, printed
    /// after the file is written.
    renamed_from: Option<(String, &'static str)>,
}

impl Output {
    fn write(&self, input: &Path, contents: &str) -> Result<()> {
        write_file(&self.path, contents)?;
        if let Some((requested, what)) = &self.renamed_from {
            eprintln!(
                "note: {}: written as {} because {requested:?} is not a valid {what}",
                input.display(),
                self.path.display()
            );
        }
        Ok(())
    }
}

/// How a conversion target names the files it writes.
#[derive(Clone, Copy)]
struct Naming {
    /// The name a source file stem becomes, which is also the name inside the
    /// file: an Android resource name, or a Kotlin name.
    name: fn(&str) -> Result<String>,
    /// Whether a stem is already a valid name for this target, which decides
    /// whether a name that changed is worth reporting.
    valid: fn(&str) -> bool,
    /// Extension of the files written, unless `-o` names one.
    extension: &'static str,
    /// What the name has to be, named in the note about a renamed file.
    what: &'static str,
}

/// Android resource naming, for `convert`, `optimize`, and `notification`.
const RESOURCE_NAMING: Naming = Naming {
    name: resource_name,
    valid: vdtoolkit::is_resource_name,
    extension: "xml",
    what: "Android resource name",
};

/// Kotlin naming, for `compose`.
const KOTLIN_NAMING: Naming = Naming {
    name: kotlin_name,
    valid: vdtoolkit::is_kotlin_name,
    extension: "kt",
    what: "Kotlin name",
};

/// Plan every input's output up front with a valid target name, so an input
/// whose name is already taken fails instead of overwriting the earlier file.
/// `None` writes to stdout.
fn plan_outputs(
    root: &Path,
    inputs: &[PathBuf],
    output: Option<&Path>,
    naming: Naming,
    stem_override: Option<&str>,
) -> Vec<Result<Option<Output>>> {
    let mut taken: HashMap<PathBuf, &Path> = HashMap::new();
    inputs
        .iter()
        .map(|input| {
            let Some(output) = output else {
                return Ok(None);
            };
            let (directory, stem, extension) = if root.is_file() && !names_directory(output) {
                (
                    output.parent().unwrap_or(Path::new("")).to_owned(),
                    output.file_stem(),
                    output.extension(),
                )
            } else if root.is_file() {
                (
                    output.to_owned(),
                    stem_override.map(OsStr::new).or_else(|| input.file_stem()),
                    Some(OsStr::new(naming.extension)),
                )
            } else {
                let relative = input.strip_prefix(root).unwrap_or(input);
                let destination = output.join(relative);
                (
                    destination.parent().unwrap_or(output).to_owned(),
                    input.file_stem(),
                    Some(OsStr::new(naming.extension)),
                )
            };
            let requested = stem
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default();
            let name = (naming.name)(&requested)?;
            let mut path = directory.join(&name);
            if let Some(extension) = extension {
                path.set_extension(extension);
            }
            if let Some(first) = taken.get(&path) {
                return Err(Error::InvalidInput(format!(
                    "{} is already the output of {}; rename one of them",
                    path.display(),
                    first.display()
                )));
            }
            taken.insert(path.clone(), input);
            Ok(Some(Output {
                renamed_from: (name != requested && !(naming.valid)(&requested))
                    .then_some((requested, naming.what)),
                path,
            }))
        })
        .collect()
}

/// Whether `-o` names a directory for a single input: one that exists, or a
/// path ending in a separator. `Path` drops the trailing separator, so without
/// this `-o res/drawable/` would be read as a file named `drawable`.
fn names_directory(output: &Path) -> bool {
    output.is_dir()
        || output
            .as_os_str()
            .as_encoded_bytes()
            .last()
            .is_some_and(|&byte| std::path::is_separator(char::from(byte)))
}

fn print_error(path: Option<&Path>, error: &Error) {
    match path {
        Some(path) => eprintln!("error: {}: {error}", path.display()),
        None => eprintln!("error: {error}"),
    }
    if let Error::Incompatible(analysis) = error {
        // What normalization would rewrite is no reason the file failed.
        for diagnostic in analysis
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.code != DiagnosticCode::NormalizationRequired)
        {
            eprintln!("{}  {}", diagnostic.code.as_str(), diagnostic.message);
        }
    }
}
