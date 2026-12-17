use std::fs;
use std::process::Command;
use std::time::{Duration, Instant};

use vdtoolkit::{Compatibility, DiagnosticCode, Error, Severity};

fn decode_webp(data: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut decoder = image_webp::WebPDecoder::new(std::io::Cursor::new(data)).unwrap();
    let dimensions = decoder.dimensions();
    assert!(decoder.has_alpha());
    let mut pixels = vec![0; decoder.output_buffer_size().unwrap()];
    decoder.read_image(&mut pixels).unwrap();
    (dimensions.0, dimensions.1, pixels)
}

#[test]
fn converts_viewbox_geometry_colors_and_fill_rule() {
    let source =
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10" viewBox="10 20 10 5">
        <path d="M10 20 L20 20 L20 25 Z" fill="#123456" fill-opacity=".25" fill-rule="evenodd"/>
    </svg>"##;

    let asset = vdtoolkit::convert(source).unwrap();
    let xml = asset.to_xml();

    assert_eq!(asset.analysis.compatibility, Compatibility::Exact);
    assert!(xml.contains("android:width=\"20dp\""));
    assert!(xml.contains("android:viewportHeight=\"10\""));
    assert!(xml.contains("android:pathData=\"M0,0 L20,0 L20,10 Z\""));
    assert!(xml.contains("android:fillColor=\"#123456\""));
    assert!(xml.contains("android:fillAlpha=\"0.25\""));
    assert!(xml.contains("android:fillType=\"evenOdd\""));
    assert_eq!(asset.analysis.minimum_api, Some(24));
    let [note] = asset.analysis.diagnostics.as_slice() else {
        panic!("expected one diagnostic: {:?}", asset.analysis.diagnostics);
    };
    assert_eq!(
        note.code.as_str(),
        DiagnosticCode::ApiLevelRequirement.as_str()
    );
    assert!(matches!(note.severity, Severity::Info));
    assert_eq!(
        note.message,
        "needs API 24 for even-odd fills (android:fillType)"
    );
}

#[test]
fn convert_refuses_raster_formats_before_parsing_them_as_svg() {
    for source in [
        &b"\x89PNG\r\n\x1a\n"[..],
        &b"\xff\xd8\xff"[..],
        &b"RIFF\0\0\0\0WEBP"[..],
    ] {
        assert!(matches!(
            vdtoolkit::convert(source),
            Err(Error::InvalidInput(message)) if message == "this is a raster image, not an SVG"
        ));
    }
}

#[test]
fn cli_conversion_commands_refuse_rasters_with_cli_only_guidance() {
    let temp = tempfile::tempdir().unwrap();
    let formats: [(&str, &[u8]); 3] = [
        ("png", b"\x89PNG\r\n\x1a\n"),
        ("jpg", b"\xff\xd8\xff"),
        ("webp", b"RIFF\0\0\0\0WEBP"),
    ];

    for (extension, bytes) in formats {
        let input = temp.path().join(format!("logo.{extension}"));
        fs::write(&input, bytes).unwrap();
        for command in ["convert", "optimize", "notification"] {
            let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
                .arg(command)
                .arg(&input)
                .output()
                .unwrap();
            assert_eq!(output.status.code(), Some(1), "{command} {extension}");
            assert!(output.stdout.is_empty(), "{command} {extension}");
            let stderr = String::from_utf8(output.stderr).unwrap();
            assert!(
                stderr.contains("this is a raster image, not an SVG"),
                "{command} {extension}: {stderr}"
            );
            assert!(
                stderr.contains("--foreground-image")
                    && stderr.contains("--background-image")
                    && stderr.contains("inspect --as adaptive-foreground"),
                "{command} {extension}: {stderr}"
            );
        }
    }

    let png = temp.path().join("logo.png");
    let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .arg(&png)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains("this is a raster image, not an SVG")
            && stderr.contains("--foreground-image")
            && stderr.contains("inspect --as adaptive-foreground"),
        "{stderr}"
    );
}

#[test]
fn cli_adaptive_redirects_rasters_from_vector_to_image_flags() {
    let temp = tempfile::tempdir().unwrap();
    let raster = temp.path().join("logo.png");
    fs::write(&raster, b"\x89PNG\r\n\x1a\n").unwrap();
    let vector = temp.path().join("logo.svg");
    fs::write(
        &vector,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M2 2H22V22H2Z"/></svg>"##,
    )
    .unwrap();

    for (flag, image_flag, extra) in [
        ("--foreground", "--foreground-image", None),
        ("--background", "--background-image", Some("--foreground")),
        ("--monochrome", "--monochrome-image", Some("--foreground")),
    ] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_vdt"));
        command.arg("adaptive").arg(flag).arg(&raster);
        if let Some(extra) = extra {
            command.arg(extra).arg(&vector);
        }
        if flag == "--background" {
            command.arg("-o").arg(temp.path().join("background-res"));
        } else {
            command
                .args(["--background-color", "#FFFFFF", "-o"])
                .arg(temp.path().join(format!("{}-res", &flag[2..])));
        }
        let output = command.output().unwrap();
        assert_eq!(output.status.code(), Some(1), "{flag}: {output:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(
            stderr.contains("this is a raster image, not an SVG") && stderr.contains(image_flag),
            "{flag}: {stderr}"
        );
    }
}

#[test]
fn api_level_note_names_every_api_24_feature_without_changing_exit_codes() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs>
            <linearGradient id="g" x1="0" y1="0" x2="24" y2="0" gradientUnits="userSpaceOnUse">
                <stop offset="0" stop-color="#123456"/><stop offset="1" stop-color="#ABCDEF"/>
            </linearGradient>
            <clipPath id="a"><path d="M0 0H20V20H0Z"/></clipPath>
            <clipPath id="b"><path d="M4 4H24V24H4Z"/></clipPath>
        </defs>
        <g clip-path="url(#a)"><g clip-path="url(#b)">
            <path d="M0 0H24V24H0Z M6 6V18H18V6Z" fill="url(#g)" fill-rule="evenodd"/>
        </g></g>
    </svg>"##;

    let asset = vdtoolkit::convert(source).unwrap();
    assert_eq!(asset.analysis.minimum_api, Some(24));
    let note = asset
        .analysis
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code.as_str() == "VDT004")
        .expect("API level note");
    assert!(matches!(note.severity, Severity::Info));
    assert_eq!(
        note.message,
        "needs API 24 for gradients, even-odd fills (android:fillType), more than one clip path"
    );
    assert_eq!(
        note.suggestion.as_deref(),
        Some(
            "Use it with minSdk 24 or higher; to support API 21, use solid colors instead of \
             gradients; draw holes with reversed path direction under the nonzero fill \
             rule; combine the clips into a single clip path."
        )
    );

    let plain = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <path d="M2 2H22V22H2Z" fill="#123456"/>
    </svg>"##;
    assert!(
        vdtoolkit::convert(plain)
            .unwrap()
            .analysis
            .diagnostics
            .is_empty()
    );

    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("gradient.svg");
    fs::write(&input, source).unwrap();
    let vdt = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_vdt"))
            .args(args)
            .arg(&input)
            .output()
            .unwrap()
    };
    for args in [&["check"][..], &["inspect", "--format", "json"]] {
        let output = vdt(args);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(String::from_utf8_lossy(&output.stdout).contains("VDT004"));
    }
    let converted = vdt(&["convert"]);
    assert!(converted.status.success(), "{converted:?}");
    assert!(!String::from_utf8_lossy(&converted.stderr).contains("VDT004"));
}

#[test]
fn normalizes_shapes_nested_transforms_and_uniform_strokes() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="30">
        <g transform="translate(3 5)"><g transform="scale(2)">
            <rect x="1" y="2" width="4" height="3" fill="none" stroke="#ABCDEF"
                  stroke-width="2" stroke-linecap="round" stroke-linejoin="bevel"/>
        </g></g>
    </svg>"##;

    let asset = vdtoolkit::convert(source).unwrap();
    let xml = asset.to_xml();

    assert_eq!(
        asset.analysis.compatibility,
        Compatibility::ExactWithNormalization
    );
    assert!(xml.contains("android:pathData=\"M5,9 L13,9 L13,15 L5,15 Z\""));
    assert!(xml.contains("android:strokeWidth=\"4\""));
    assert!(xml.contains("android:strokeLineCap=\"round\""));
    assert!(xml.contains("android:strokeLineJoin=\"bevel\""));
    assert!(!xml.contains("android:fillColor"));
}

#[test]
fn normalizes_every_core_shape_and_local_use() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40">
        <defs><path id="tick" d="M1 1L3 3"/></defs>
        <rect x="1" y="2" width="3" height="4"/>
        <circle cx="10" cy="10" r="2"/>
        <ellipse cx="16" cy="10" rx="3" ry="2"/>
        <line x1="1" y1="20" x2="8" y2="20" stroke="#000"/>
        <polygon points="10,20 14,20 12,24"/>
        <polyline points="16,20 18,24 20,20" fill="none" stroke="#000"/>
        <use href="#tick" transform="translate(24 20)"/>
    </svg>"##;

    let asset = vdtoolkit::convert(source).unwrap();
    assert_eq!(
        asset.analysis.compatibility,
        Compatibility::ExactWithNormalization
    );
    assert_eq!(asset.analysis.metrics.paths, 7);
    let xml = asset.to_xml();
    assert_eq!(xml.matches("<path").count(), 7);
    assert!(!xml.contains("android:pathData=\"\""));
}

#[test]
fn resolves_inherited_paint_and_flattens_rotation() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <g fill="#102030" stroke="#405060" stroke-width="2" stroke-opacity=".4"
           transform="rotate(90)">
            <path d="M1 2L3 2"/>
        </g>
    </svg>"##;

    let asset = vdtoolkit::convert(source).unwrap();
    let xml = asset.to_xml();
    assert!(xml.contains("android:pathData=\"M-2,1 L-2,3\""));
    assert!(xml.contains("android:fillColor=\"#102030\""));
    assert!(xml.contains("android:strokeColor=\"#405060\""));
    assert!(xml.contains("android:strokeAlpha=\"0.4\""));
    assert!(xml.contains("android:strokeWidth=\"2\""));
}

#[test]
fn lowers_single_path_opacity_without_changing_compositing() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <path d="M2 2H22V22H2Z" fill="#102030" style="opacity: .3"/>
    </svg>"##;

    let asset = vdtoolkit::convert(source).unwrap();
    let xml = asset.to_xml();
    assert_eq!(
        asset.analysis.compatibility,
        Compatibility::ExactWithNormalization
    );
    assert!(xml.contains("android:fillAlpha=\"0.3\""));
}

#[test]
fn rejects_opacity_when_painted_content_can_overlap() {
    for content in [
        r##"<path d="M2 2H22V22H2Z" fill="#102030" stroke="#405060" opacity=".3"/>"##,
        r##"<g opacity=".3"><rect x="2" y="2" width="12" height="12"/><rect x="8" y="8" width="12" height="12"/></g>"##,
    ] {
        let source = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">{content}</svg>"#
        );
        let analysis = vdtoolkit::analyze(source.as_bytes()).unwrap();
        assert_eq!(analysis.compatibility, Compatibility::Unsupported);
        assert!(analysis.diagnostics.iter().any(|diagnostic| {
            matches!(diagnostic.code, DiagnosticCode::UnsupportedPaint)
                && diagnostic.message.contains("group opacity")
        }));
    }
}

#[test]
fn normalizes_arc_geometry_and_emits_parseable_xml() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <path d="M2 12A10 10 0 0 1 22 12" fill="none" stroke="#000"/>
    </svg>"##;

    let xml = vdtoolkit::convert(source).unwrap().to_xml();
    assert!(xml.contains(" C"), "arc should normalize to cubic geometry");
    assert!(xml.contains("22,12"));
    roxmltree::Document::parse(&xml).unwrap();
}

#[test]
fn malformed_svg_is_a_structured_error_not_a_panic() {
    let result = vdtoolkit::convert(br#"<svg><path d="M0 0"></svg>"#);
    assert!(matches!(result, Err(Error::Xml(_))));
}

#[test]
fn deeply_nested_svg_is_an_input_error_not_a_stack_overflow() {
    // `depth` counts the root `<svg>` and the leaf path. Nested `<svg>` with a
    // position and a viewBox costs the most stack per level in a debug build,
    // so the accepted case uses it.
    let nested = |tag: &str, attributes: &str, depth: usize| {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">{}<path d="M1 1h2v2z"/>{}</svg>"#,
            format!("<{tag}{attributes}>").repeat(depth - 2),
            format!("</{tag}>").repeat(depth - 2),
        )
    };
    let svg = r#" x="0" y="0" width="24" height="24" viewBox="0 0 24 24""#;
    let xml = vdtoolkit::convert(nested("svg", svg, 200).as_bytes())
        .unwrap()
        .to_xml();
    assert!(xml.contains("M1,1 L3,1 L3,3 Z"), "{xml}");
    for source in [nested("g", "", 201), nested("g", "", 20_000)] {
        match vdtoolkit::convert(source.as_bytes()) {
            Err(Error::InvalidInput(message)) => {
                assert!(message.contains("nested more than 200"), "{message}")
            }
            other => panic!("expected a nesting error, got {other:?}"),
        }
    }
}

/// A document of `levels` definitions in which each refers `width` times to the
/// one before it, so the last expands to `width^(levels - 1)` copies of the
/// first. `kind` picks the reference that does it.
fn chained_references(kind: &str, levels: usize, width: usize) -> String {
    let rect = r##"<rect width="24" height="24" fill="#808080"/>"##;
    let mut definitions = String::new();
    let mut styles = String::new();
    for level in 0..levels {
        let Some(below) = level.checked_sub(1) else {
            definitions += &match kind {
                "use" | "duplicated use id" | "feImage" | "filter alias" => {
                    format!(r#"<g id="d0">{rect}</g>"#)
                }
                "clip-path" | "style attribute" => {
                    r#"<clipPath id="d0" clipPathUnits="objectBoundingBox"><rect width="1" height="1"/></clipPath>"#.to_owned()
                }
                "pattern" => format!(
                    r#"<pattern id="d0" width="4" height="4" patternUnits="userSpaceOnUse">{rect}</pattern>"#
                ),
                _ => format!(r#"<mask id="d0">{rect}</mask>"#),
            };
            continue;
        };
        let repeated = |one: String| one.repeat(width);
        definitions += &match kind {
            "use" => format!(
                r##"<g id="d{level}">{}</g>"##,
                repeated(format!(r##"<use href="#d{below}"/>"##))
            ),
            // `<use>` takes the first element with the id, so the empty one
            // after it is the decoy.
            "duplicated use id" => format!(
                r##"<g id="d{level}">{}</g><g id="d{level}"/>"##,
                repeated(format!(r##"<use href="#d{below}"/>"##))
            ),
            "feImage" => format!(
                r##"<filter id="f{level}"><feImage href="#d{below}"/></filter><g id="d{level}">{}</g>"##,
                repeated(format!(
                    r##"<rect width="24" height="24" filter="url(#f{level})"/>"##
                ))
            ),
            // The filter that is applied has no primitives of its own and takes
            // them from the one its `href` names.
            "filter alias" => format!(
                r##"<filter id="f{level}"><feImage href="#d{below}"/></filter><filter id="a{level}" href="#f{level}"/><g id="d{level}">{}</g>"##,
                repeated(format!(
                    r##"<rect width="24" height="24" filter="url(#a{level})"/>"##
                ))
            ),
            "clip-path" => format!(
                r##"<clipPath id="d{level}" clipPathUnits="objectBoundingBox">{}</clipPath>"##,
                repeated(format!(
                    r##"<rect width="1" height="1" clip-path="url(#d{below})"/>"##
                ))
            ),
            "style attribute" => format!(
                r##"<clipPath id="d{level}" clipPathUnits="objectBoundingBox">{}</clipPath>"##,
                repeated(format!(
                    r##"<rect width="1" height="1" style="clip-path:url(#d{below})"/>"##
                ))
            ),
            "pattern" => format!(
                r##"<pattern id="d{level}" width="4" height="4" patternUnits="userSpaceOnUse">{}</pattern>"##,
                repeated(format!(
                    r##"<rect width="4" height="4" fill="url(#d{below})"/>"##
                ))
            ),
            "mask" => format!(
                r##"<mask id="d{level}">{}</mask>"##,
                repeated(format!(r##"<g mask="url(#d{below})">{rect}</g>"##))
            ),
            // `url()` takes the last element with the id, so the empty one
            // before it is the decoy.
            "duplicated mask id" => format!(
                r##"<mask id="d{level}"/><mask id="d{level}">{}</mask>"##,
                repeated(format!(r##"<g mask="url(#d{below})">{rect}</g>"##))
            ),
            "stylesheet" => {
                styles += &format!(".c{below}{{mask:url(#d{below})}}");
                format!(
                    r##"<mask id="d{level}">{}</mask>"##,
                    repeated(format!(r##"<g class="c{below}">{rect}</g>"##))
                )
            }
            other => panic!("unknown kind of reference: {other}"),
        };
    }
    let last = levels - 1;
    let content = match kind {
        "use" | "duplicated use id" | "feImage" | "filter alias" => {
            format!(r##"<use href="#d{last}"/>"##)
        }
        "clip-path" => format!(r##"<g clip-path="url(#d{last})">{rect}</g>"##),
        "style attribute" => format!(r##"<g style="clip-path:url(#d{last})">{rect}</g>"##),
        "pattern" => format!(r##"<rect width="24" height="24" fill="url(#d{last})"/>"##),
        "stylesheet" => {
            styles += &format!(".c{last}{{mask:url(#d{last})}}");
            format!(r##"<g class="c{last}">{rect}</g>"##)
        }
        _ => format!(r##"<g mask="url(#d{last})">{rect}</g>"##),
    };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><style>{styles}</style><defs>{definitions}</defs>{content}</svg>"#
    )
}

#[test]
fn references_that_multiply_their_content_are_rejected_before_they_expand() {
    // Each level holds two references to the one below, so sixteen levels ask
    // for 32,768 copies of the first: a file under 4 KB that took up to 224 MB
    // to expand, and sixteen times that at twenty levels. Sixteen is enough to
    // pass the limit, and few enough that losing the check fails this test in
    // seconds rather than exhausting the machine that runs it.
    for kind in [
        "use",
        "mask",
        "clip-path",
        "feImage",
        "filter alias",
        "stylesheet",
        "style attribute",
        "duplicated use id",
        "duplicated mask id",
    ] {
        let source = chained_references(kind, 16, 2);
        assert!(source.len() < 4_000, "{kind}: {} bytes", source.len());
        match vdtoolkit::convert(source.as_bytes()) {
            Err(Error::InvalidInput(message)) => {
                assert!(
                    message.contains("expands to more than"),
                    "{kind}: {message}"
                )
            }
            other => panic!("{kind}: expected an expansion error, got {other:?}"),
        }
    }
}

#[test]
fn a_stylesheet_value_repeated_on_every_element_is_rejected_before_it_is_copied() {
    // A rule's values are copied onto each element it matches, so 100 KB of one
    // value on a thousand elements is 100 MB that the source never wrote.
    let source = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><style>*{{font-family:{}}}</style>{}<path d="M1 1h2v2z"/></svg>"#,
        "a".repeat(100_000),
        "<g/>".repeat(1_000),
    );
    match vdtoolkit::convert(source.as_bytes()) {
        Err(Error::InvalidInput(message)) => {
            assert!(message.contains("expands to more than"), "{message}")
        }
        other => panic!("expected an expansion error, got {other:?}"),
    }
}

#[test]
fn artwork_that_reuses_its_content_heavily_still_converts() {
    let paths = |xml: &str| xml.matches("<path").count();
    // Eight levels of doubling are 128 copies, far more reuse than a drawing
    // makes and far less than the limit.
    let xml = vdtoolkit::convert(chained_references("use", 8, 2).as_bytes())
        .unwrap()
        .to_xml();
    assert_eq!(paths(&xml), 128, "{xml}");
    // A sprite sheet: one ten-path symbol drawn two thousand times.
    let source = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><defs><g id="glyph">{}</g></defs>{}</svg>"##,
        r##"<path d="M1 1h2v2H1z" fill="#123456"/>"##.repeat(10),
        r##"<use href="#glyph"/>"##.repeat(2_000),
    );
    let xml = vdtoolkit::convert(source.as_bytes()).unwrap().to_xml();
    assert_eq!(paths(&xml), 20_000);
    // A stylesheet that paints every one of a few thousand shapes.
    let source = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><style>.a{{fill:#123456;stroke:#654321;stroke-width:2}}</style>{}</svg>"##,
        r##"<path class="a" d="M1 1h2v2H1z"/>"##.repeat(5_000),
    );
    let xml = vdtoolkit::convert(source.as_bytes()).unwrap().to_xml();
    assert_eq!(paths(&xml), 5_000);
    assert_eq!(
        xml.matches("android:strokeColor=\"#654321\"").count(),
        5_000
    );
}

#[test]
fn a_long_chain_of_references_is_an_input_error_not_a_stack_overflow() {
    // One reference per level multiplies nothing, but usvg recurses along the
    // chain: 150 patterns overflow a 2 MiB stack in a debug build, and 170 a
    // 1 MiB one in a release build.
    for kind in ["use", "mask", "clip-path", "pattern", "feImage"] {
        let source = chained_references(kind, 150, 1);
        match vdtoolkit::convert(source.as_bytes()) {
            Err(Error::InvalidInput(message)) => {
                assert!(message.contains("levels deep"), "{kind}: {message}")
            }
            other => panic!("{kind}: expected a nesting error, got {other:?}"),
        }
    }
    // A chain within the limit is followed to its end.
    let xml = vdtoolkit::convert(chained_references("use", 60, 1).as_bytes())
        .unwrap()
        .to_xml();
    assert_eq!(xml.matches("<path").count(), 1, "{xml}");
}

#[test]
fn a_cycle_of_references_is_an_input_error_not_a_stack_overflow() {
    // Three masks that each mask the next one's content, and a pattern whose
    // content inherits the fill that names the pattern. usvg guards against an
    // element that refers to itself, and overflowed its stack on both of these.
    let masks: String = [("a", "b"), ("b", "c"), ("c", "a")]
        .iter()
        .map(|(id, next)| {
            format!(r##"<mask id="{id}"><rect width="24" height="24" fill="#808080" mask="url(#{next})"/></mask>"##)
        })
        .collect();
    let masked = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><defs>{masks}</defs><path d="M1 1h2v2z" mask="url(#a)"/></svg>"##
    );
    let inherited = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><g fill="url(#p)">
        <pattern id="p" width="4" height="4" patternUnits="userSpaceOnUse"><rect width="4" height="4"/></pattern>
        <rect width="24" height="24"/>
    </g></svg>"##;
    for source in [masked.as_str(), inherited] {
        match vdtoolkit::convert(source.as_bytes()) {
            Err(Error::InvalidInput(message)) => {
                assert!(message.contains("form a cycle"), "{message}")
            }
            other => panic!("expected a cycle error, got {other:?}"),
        }
    }
}

#[test]
fn never_converts_known_lossy_features() {
    let source = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <image href="https://example.com/pixel.png" width="24" height="24"/>
    </svg>"#;

    let analysis = vdtoolkit::analyze(source).unwrap();
    assert_eq!(analysis.compatibility, Compatibility::Unsupported);
    assert!(
        analysis
            .diagnostics
            .iter()
            .any(|diagnostic| matches!(diagnostic.code, DiagnosticCode::ExternalImage))
    );
    assert!(matches!(
        vdtoolkit::convert(source),
        Err(Error::Incompatible(_))
    ));
}

#[test]
fn rejects_non_uniform_transforms_on_strokes() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <path transform="scale(2 3)" d="M1 1L4 1" fill="none" stroke="#000"/>
    </svg>"##;
    let analysis = vdtoolkit::analyze(source).unwrap();
    assert_eq!(analysis.compatibility, Compatibility::Unsupported);
    assert!(
        analysis.diagnostics.iter().any(|diagnostic| matches!(
            diagnostic.code,
            DiagnosticCode::UnsupportedStrokeTransform
        ))
    );
}

#[test]
fn color_functions_that_cannot_resolve_are_rejected_not_painted_black() {
    // The SVG parser drops a `color()` value it cannot read, so the fill
    // would turn black and the stroke vanish.
    for paint in [
        r#"fill="color(rec2020 1 0 0)""#,
        r#"style="fill:#FF0000;fill:color(lab 50 60 40)""#,
        r#"style="stroke:color(display-p3 1 0 0)&#59;stroke-width:2""#,
    ] {
        let source = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
                <path d="M2 2H22V22H2Z" {paint}/>
            </svg>"##
        );
        let analysis = vdtoolkit::analyze(source.as_bytes()).unwrap();
        assert_eq!(
            analysis.compatibility,
            Compatibility::Unsupported,
            "{paint}"
        );
        let diagnostic = analysis
            .diagnostics
            .iter()
            .find(|diagnostic| matches!(diagnostic.code, DiagnosticCode::UnsupportedPaint))
            .unwrap_or_else(|| panic!("{paint}: {analysis:?}"));
        assert_eq!(diagnostic.location.as_ref().unwrap().element, "path");
        assert!(matches!(
            vdtoolkit::convert(source.as_bytes()),
            Err(Error::Incompatible(_))
        ));
    }
}

#[test]
fn notification_icons_whiten_color_functions_that_cannot_resolve() {
    // A notification icon is repainted white, so the hue the parser drops
    // does not matter there.
    let source = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <path d="M2 2H22V22H2Z" fill="color(rec2020 1 0 0)"/>
    </svg>"##;
    let asset = vdtoolkit::convert_as_with_options(
        source.as_bytes(),
        vdtoolkit::IconKind::Notification,
        vdtoolkit::Fit::contain(24.0),
        false,
    )
    .unwrap();
    assert!(
        !asset
            .analysis
            .diagnostics
            .iter()
            .any(|diagnostic| matches!(diagnostic.code, DiagnosticCode::UnsupportedPaint))
    );
    let xml = asset.to_xml();
    assert!(xml.contains(r##"android:fillColor="#FFFFFF""##), "{xml}");
    // A stroke that would vanish, or an opacity that would be lost, is not
    // whitened back.
    for paint in [
        r#"fill="none" stroke="color(rec2020 1 0 0)" stroke-width="2""#,
        r#"fill="color(rec2020 1 0 0 / 0.5)""#,
    ] {
        let source = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
                <path d="M2 2H22V22H2Z" {paint}/>
            </svg>"##
        );
        assert!(
            matches!(
                vdtoolkit::convert_as_with_options(
                    source.as_bytes(),
                    vdtoolkit::IconKind::Notification,
                    vdtoolkit::Fit::contain(24.0),
                    false,
                ),
                Err(Error::Incompatible(_))
            ),
            "{paint}"
        );
    }
}

#[test]
fn stroke_transform_checks_hold_when_a_large_viewbox_is_scaled_down() {
    // A 960-unit viewBox drawn at 24dp scales everything by 0.025, which
    // shrinks the skew and uneven scale below any absolute tolerance.
    for (transform, uniform) in [
        ("skewX(5)", false),
        ("scale(1 1.003)", false),
        ("rotate(30)", true),
        ("scale(3)", true),
    ] {
        let source = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 960 960" width="24" height="24">
                <path transform="{transform}" d="M100 100L800 800" fill="none" stroke="#000" stroke-width="40"/>
            </svg>"##
        );
        let analysis = vdtoolkit::analyze(source.as_bytes()).unwrap();
        let rejected = analysis.diagnostics.iter().any(|diagnostic| {
            matches!(diagnostic.code, DiagnosticCode::UnsupportedStrokeTransform)
        });
        assert_eq!(rejected, !uniform, "{transform}: {analysis:?}");
        assert_eq!(
            analysis.compatibility.is_convertible(false),
            uniform,
            "{transform}"
        );
    }
}

#[test]
fn rejects_stroke_features_vector_drawable_cannot_express() {
    for extra in [
        r#"stroke-dasharray="2 1""#,
        r#"paint-order="stroke fill""#,
        r#"vector-effect="non-scaling-stroke""#,
    ] {
        let source = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
                <path d="M1 1L20 20" fill="#fff" stroke="#000" {extra}/>
            </svg>"##
        );
        let analysis = vdtoolkit::analyze(source.as_bytes()).unwrap();
        assert_eq!(
            analysis.compatibility,
            Compatibility::Unsupported,
            "feature was silently accepted: {extra}"
        );
    }
}

#[test]
fn aosp_edge_fixtures_have_stable_conversion_outcomes() {
    let convertible = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 8">
        <g transform="matrix(0 -1 1 0 0 8)" fill="#123456">
            <path d="M1 1H7V4H1Z"/>
        </g>
    </svg>"##;
    let asset = vdtoolkit::convert(convertible).unwrap();
    assert_eq!(
        asset.analysis.compatibility,
        Compatibility::ExactWithNormalization
    );
    assert_eq!(asset.analysis.metrics.width, 12.0);
    assert_eq!(asset.analysis.metrics.height, 8.0);

    let unsupported = [
        (
            "percentage dimensions",
            DiagnosticCode::UnsupportedDimensions,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="100%" height="24"><path d="M0 0H1V1Z"/></svg>"##,
        ),
        (
            "focal radial gradient",
            DiagnosticCode::UnsupportedGradient,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><defs><radialGradient id="g" fx=".2"><stop stop-color="#fff"/><stop offset="1"/></radialGradient></defs><path d="M0 0H24V24H0Z" fill="url(#g)"/></svg>"##,
        ),
        (
            "multi-path clip union",
            DiagnosticCode::UnsupportedClipPath,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><defs><clipPath id="c"><path d="M0 0H8V24H0Z"/><path d="M16 0H24V24H16Z"/></clipPath></defs><path d="M0 0H24V24H0Z" clip-path="url(#c)"/></svg>"##,
        ),
        (
            "mask",
            DiagnosticCode::UnsupportedMask,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><mask id="m"><path d="M0 0H12V24H0Z"/></mask><path d="M0 0H24V24H0Z" mask="url(#m)"/></svg>"##,
        ),
        (
            "pattern paint",
            DiagnosticCode::UnsupportedPattern,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><defs><pattern id="p" width="2" height="2"><path d="M0 0H1V1H0Z"/></pattern></defs><path d="M0 0H24V24H0Z" fill="url(#p)"/></svg>"##,
        ),
        (
            "animation",
            DiagnosticCode::UnsupportedAnimation,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M0 0H1V1Z"><animate attributeName="opacity" values="0;1"/></path></svg>"##,
        ),
    ];

    for (name, expected_code, source) in unsupported {
        let analysis = vdtoolkit::analyze(source.as_bytes()).unwrap();
        assert_eq!(analysis.compatibility, Compatibility::Unsupported, "{name}");
        assert!(
            analysis
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code.as_str() == expected_code.as_str()),
            "{name} did not report {}",
            expected_code.as_str()
        );
    }
}

#[test]
fn lowers_transformed_single_path_clips_with_api_21_ordering() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><clipPath id="c"><rect x="2" y="3" width="8" height="9"/></clipPath></defs>
        <g transform="translate(4 5)" clip-path="url(#c)">
            <path d="M0 0H20V20H0Z" fill="#123456"/>
        </g>
    </svg>"##;

    let asset = vdtoolkit::convert(source).unwrap();
    let xml = asset.to_xml();
    let clip = xml.find("<clip-path").unwrap();
    let path = xml.find("<path").unwrap();
    assert!(clip < path, "clip must precede the content it affects");
    assert!(xml.contains("android:pathData=\"M6,8 L14,8 L14,17 L6,17 Z\""));
    assert!(xml.contains("android:pathData=\"M4,5 L24,5 L24,25 L4,25 Z\""));
    assert_eq!(asset.analysis.minimum_api, Some(21));
    roxmltree::Document::parse(&xml).unwrap();
}

#[test]
fn lowers_object_bounding_box_clips_to_viewport_geometry() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><clipPath id="c" clipPathUnits="objectBoundingBox">
            <rect x="0" y="0" width=".5" height="1"/>
        </clipPath></defs>
        <rect x="4" y="6" width="8" height="10" fill="#123456" clip-path="url(#c)"/>
    </svg>"##;

    let asset = vdtoolkit::convert(source).unwrap();
    let xml = asset.to_xml();
    assert!(xml.contains("android:pathData=\"M4,6 L8,6 L8,16 L4,16 Z\""));
    assert!(xml.contains("android:pathData=\"M4,6 L12,6 L12,16 L4,16 Z\""));
    assert_eq!(asset.analysis.minimum_api, Some(21));
}

#[test]
fn lowers_opaque_white_masks_to_scoped_clips() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="20" height="18" fill="#fff">
            <rect x="2" y="3" width="8" height="9"/>
        </mask></defs>
        <g transform="translate(4 5)">
            <path d="M0 0H20V20H0Z" fill="#123456" mask="url(#m)"/>
        </g>
    </svg>"##;

    let asset = vdtoolkit::convert(source).unwrap();
    let xml = asset.to_xml();
    assert_eq!(xml.matches("<clip-path").count(), 2);
    let region = xml.find("M4,5 L24,5 L24,23 L4,23 Z").unwrap();
    let mask = xml.find("M6,8 L14,8 L14,17 L6,17 Z").unwrap();
    let path = xml.find("M4,5 L24,5 L24,25 L4,25 Z").unwrap();
    assert!(region < mask && mask < path);
    assert_eq!(asset.analysis.minimum_api, Some(24));
    assert_eq!(
        normalized(&asset.analysis),
        Some("<mask>, <rect>, transform")
    );
}

/// The constructs `VDT011` lists, or `None` when the analysis has no `VDT011`.
fn normalized(analysis: &vdtoolkit::Analysis) -> Option<&str> {
    analysis
        .diagnostics
        .iter()
        .find(|diagnostic| matches!(diagnostic.code, DiagnosticCode::NormalizationRequired))
        .map(|diagnostic| {
            diagnostic
                .message
                .strip_prefix("uses constructs vdt rewrites without changing the drawing: ")
                .expect("the VDT011 message keeps its lead-in")
        })
}

#[test]
fn a_nested_svg_with_a_size_is_normalized() {
    // The nested viewport is drawn at (4, 4) and scaled by two, inside a clip.
    let source =
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">
  <svg x="4" y="4" width="8" height="8" viewBox="0 0 4 4"><path d="M0 0h4v4H0z" fill="#f00"/></svg>
</svg>"##;
    let asset = vdtoolkit::convert(source).unwrap();
    assert!(
        asset
            .to_xml()
            .contains("android:pathData=\"M4,4 L12,4 L12,12 L4,12 Z\""),
        "{}",
        asset.to_xml()
    );
    assert_eq!(
        asset.analysis.compatibility,
        Compatibility::ExactWithNormalization
    );
    assert_eq!(normalized(&asset.analysis), Some("nested <svg>"));
    let location = asset.analysis.diagnostics[0].location.as_ref().unwrap();
    assert_eq!(
        (location.element.as_str(), location.line, location.column),
        ("svg", 2, 3)
    );
    // The draw target places and scales it the same way.
    let drawn = vdtoolkit::convert_draw(source).unwrap();
    assert_eq!(normalized(&drawn.analysis), Some("nested <svg>"));
}

#[test]
fn elements_in_a_foreign_namespace_are_not_svg_elements() {
    // Editors keep their own data in the file: Illustrator's XMP thumbnail is
    // an `<xmpGImg:image>`, and Inkscape's grid carries an `opacity`. The
    // parser reads none of it, so none of it is an image, text, or a rewrite.
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:c="http://example.com/custom"
    xmlns:xmpGImg="http://ns.adobe.com/xap/1.0/g/img/" width="24" height="24">
  <metadata><c:rect/><xmpGImg:image>/9j/4AAQSkZJRg</xmpGImg:image><c:text>note</c:text></metadata>
  <c:grid opacity="0.5" transform="scale(2)" filter="url(#f)"><c:mask/><c:animate/></c:grid>
  <path d="M0 0h24v24H0z" fill="#f00"/>
</svg>"##;
    let analysis = vdtoolkit::analyze(source).unwrap();
    assert_eq!(analysis.compatibility, Compatibility::Exact);
    assert!(
        analysis.diagnostics.is_empty(),
        "{:?}",
        analysis.diagnostics
    );

    // The SVG namespace under a prefix is still SVG.
    let prefixed = br##"<s:svg xmlns:s="http://www.w3.org/2000/svg" width="24" height="24">
  <s:rect width="24" height="24" fill="#f00"/>
</s:svg>"##;
    let analysis = vdtoolkit::analyze(prefixed).unwrap();
    assert_eq!(normalized(&analysis), Some("<rect>"));

    // The parser applies a stylesheet whatever namespace its element is in,
    // so one in a foreign namespace is still rewritten into the paths.
    let styled = br##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:c="http://example.com/custom" width="24" height="24">
  <c:style>path { fill: #00f }</c:style>
  <path d="M0 0h24v24H0z" fill="#f00"/>
</svg>"##;
    let asset = vdtoolkit::convert(styled).unwrap();
    assert!(asset.to_xml().contains(r##"android:fillColor="#0000FF""##));
    assert_eq!(normalized(&asset.analysis), Some("<style>"));

    // It reads only CSS, so another stylesheet is not rewritten either, and
    // like any foreign element it hides what it holds.
    let data = br##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:c="http://example.com/custom" width="24" height="24">
  <c:style type="application/json">{}<rect width="4" height="4"/></c:style>
  <path d="M0 0h24v24H0z" fill="#f00"/>
</svg>"##;
    assert_eq!(normalized(&vdtoolkit::analyze(data).unwrap()), None);

    // The parser skips everything inside a foreign element too, and reads
    // on after it, so an SVG element there is listed nowhere.
    let wrapped = br##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:c="http://example.com/custom" width="24" height="24">
  <c:wrap><rect width="24" height="24" fill="#00f" transform="scale(2)"/></c:wrap>
  <circle cx="12" cy="12" r="4" fill="#f00"/>
</svg>"##;
    let asset = vdtoolkit::convert(wrapped).unwrap();
    assert_eq!(asset.to_xml().matches("<path").count(), 1);
    assert_eq!(normalized(&asset.analysis), Some("<circle>"));

    // But a `<use>` draws an element wherever it is, so what cannot be
    // converted there is still reported.
    let used = br##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:c="http://example.com/custom" width="24" height="24">
  <c:wrap><text id="t">Hi</text></c:wrap>
  <use href="#t"/>
</svg>"##;
    let analysis = vdtoolkit::analyze(used).unwrap();
    assert_eq!(analysis.compatibility, Compatibility::Unsupported);
    assert!(
        analysis
            .diagnostics
            .iter()
            .any(|diagnostic| matches!(diagnostic.code, DiagnosticCode::TextNotOutlined)),
        "{:?}",
        analysis.diagnostics
    );
}

#[test]
fn lowers_object_bounding_box_mask_content() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><mask id="m" maskContentUnits="objectBoundingBox" fill="white">
            <rect x="0" y="0" width=".5" height="1"/>
        </mask></defs>
        <rect x="4" y="6" width="8" height="10" fill="#123456" mask="url(#m)"/>
    </svg>"##;

    let asset = vdtoolkit::convert(source).unwrap();
    let xml = asset.to_xml();
    assert_eq!(xml.matches("<clip-path").count(), 2);
    assert!(xml.contains("android:pathData=\"M4,6 L8,6 L8,16 L4,16 Z\""));
    assert!(xml.contains("android:pathData=\"M4,6 L12,6 L12,16 L4,16 Z\""));
    assert_eq!(asset.analysis.minimum_api, Some(24));
}

#[test]
fn rejects_masks_that_are_not_hard_white_geometry() {
    for source in [
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><mask id="m"><path fill="#888" d="M0 0H12V24H0Z"/></mask><path d="M0 0H24V24H0Z" mask="url(#m)"/></svg>"##.as_slice(),
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><mask id="m"><path fill="#fff" fill-opacity=".5" d="M0 0H12V24H0Z"/></mask><path d="M0 0H24V24H0Z" mask="url(#m)"/></svg>"##.as_slice(),
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><mask id="m"><path fill="#fff" fill-rule="evenodd" d="M0 0H24V24H0ZM4 4V20H20V4Z"/></mask><path d="M0 0H24V24H0Z" mask="url(#m)"/></svg>"##.as_slice(),
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><mask id="m" fill="#000"><path fill="#fff" d="M0 0H24V24H0Z"/><path d="M4 4H20V20H4Z"/></mask><path d="M0 0H24V24H0Z" mask="url(#m)"/></svg>"##.as_slice(),
    ] {
        let analysis = vdtoolkit::analyze(source).unwrap();
        assert_eq!(analysis.compatibility, Compatibility::Unsupported);
        assert!(analysis
            .diagnostics
            .iter()
            .any(|diagnostic| matches!(diagnostic.code, DiagnosticCode::UnsupportedMask)));
        // A mask that is rejected is not rewritten, so `VDT011` does not list
        // it. The even-odd mask is the one the source alone looks fine for.
        assert!(
            !analysis
                .diagnostics
                .iter()
                .any(|diagnostic| matches!(diagnostic.code, DiagnosticCode::NormalizationRequired)),
            "{:?}",
            analysis.diagnostics
        );
    }
}

#[test]
fn preserves_nested_clip_intersection_and_scope() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs>
            <clipPath id="outer"><rect x="0" y="0" width="20" height="20"/></clipPath>
            <clipPath id="inner"><rect x="2" y="2" width="10" height="10"/></clipPath>
        </defs>
        <g transform="translate(1 0)" clip-path="url(#outer)">
            <g transform="translate(3 0)" clip-path="url(#inner)">
                <path d="M0 0H20V20H0Z" fill="#123456"/>
            </g>
        </g>
    </svg>"##;

    let asset = vdtoolkit::convert(source).unwrap();
    let xml = asset.to_xml();
    assert_eq!(xml.matches("<group>").count(), 2);
    assert_eq!(xml.matches("<clip-path").count(), 2);
    let outer_clip = xml.find("M1,0 L21,0 L21,20 L1,20 Z").unwrap();
    let inner_group = xml[outer_clip..].find("<group>").unwrap() + outer_clip;
    let inner_clip = xml.find("M6,2 L16,2 L16,12 L6,12 Z").unwrap();
    let path = xml.find("M4,0 L24,0 L24,20 L4,20 Z").unwrap();
    assert!(outer_clip < inner_group && inner_group < inner_clip && inner_clip < path);
    assert_eq!(asset.analysis.minimum_api, Some(24));
}

#[test]
fn multiplies_the_coverage_of_a_clip_inside_a_clip() {
    // A clip path nested in another narrows the clip already in effect, and the
    // render API composites the two by multiplying their coverages, as it did
    // before the draw target could clip with paths of its own. At 53 pixels
    // across, the outer clip's diagonal edge crosses the inner clip's edge
    // inside one pixel, so that pixel is cut by both and keeps less than either
    // alone: 40, where keeping the smaller coverage would leave 63.
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs>
            <clipPath id="outer"><path d="M0 0H24L0 24Z"/></clipPath>
            <clipPath id="inner"><rect x="0" y="8" width="24" height="8"/></clipPath>
        </defs>
        <g clip-path="url(#outer)">
            <g clip-path="url(#inner)"><rect width="24" height="24" fill="#123456"/></g>
        </g>
    </svg>"##;
    let asset = vdtoolkit::convert(source).unwrap();
    let size = 53;
    let rgba = asset.render_rgba(size, size).unwrap();
    let pixel = |x: usize, y: usize| {
        let index = (y * size as usize + x) * 4;
        [
            rgba[index],
            rgba[index + 1],
            rgba[index + 2],
            rgba[index + 3],
        ]
    };
    assert_eq!(pixel(20, 20), [18, 52, 86, 255], "inside both clips");
    assert_eq!(pixel(35, 17), [19, 57, 89, 40], "cut by both clip edges");
    assert_eq!(pixel(36, 17), [0, 0, 0, 0], "outside the outer clip");
}

#[test]
fn rejects_clip_semantics_android_cannot_represent_exactly() {
    for source in [
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><defs><clipPath id="c"><path d="M0 0H8V24H0Z"/><path d="M16 0H24V24H16Z"/></clipPath></defs><path d="M0 0H24V24H0Z" clip-path="url(#c)"/></svg>"##.as_slice(),
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><defs><clipPath id="c"><path clip-rule="evenodd" d="M0 0H24V24H0ZM4 4V20H20V4Z"/></clipPath></defs><path d="M0 0H24V24H0Z" clip-path="url(#c)"/></svg>"##.as_slice(),
    ] {
        let analysis = vdtoolkit::analyze(source).unwrap();
        assert_eq!(analysis.compatibility, Compatibility::Unsupported);
        assert!(analysis.diagnostics.iter().any(|diagnostic| matches!(
            diagnostic.code,
            DiagnosticCode::UnsupportedClipPath
        )));
    }
}

#[test]
fn output_is_deterministic() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <circle cx="12" cy="12" r="8" fill="#ff0055"/>
    </svg>"##;
    let first = vdtoolkit::convert(source).unwrap().to_xml();
    let second = vdtoolkit::convert(source).unwrap().to_xml();
    assert_eq!(first.as_bytes(), second.as_bytes());
}

#[test]
fn compact_xml_preserves_the_pretty_drawable_structure() {
    const ANDROID: &str = "http://schemas.android.com/apk/res/android";
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <path d="M1 2H23V22H1Z" fill="#123456" fill-opacity=".5"/>
    </svg>"##;
    let asset = vdtoolkit::convert(source).unwrap();
    let pretty = asset.to_xml();
    let compact = asset.to_compact_xml();

    assert!(compact.len() < pretty.len());
    assert!(!compact.contains('\n'));
    let pretty = roxmltree::Document::parse(&pretty).unwrap();
    let compact = roxmltree::Document::parse(&compact).unwrap();
    assert_eq!(
        pretty.root_element().attribute((ANDROID, "viewportWidth")),
        compact.root_element().attribute((ANDROID, "viewportWidth"))
    );
    let pretty_path = pretty
        .descendants()
        .find(|node| node.has_tag_name("path"))
        .unwrap();
    let compact_path = compact
        .descendants()
        .find(|node| node.has_tag_name("path"))
        .unwrap();
    for attribute in ["pathData", "fillColor", "fillAlpha"] {
        assert_eq!(
            pretty_path.attribute((ANDROID, attribute)),
            compact_path.attribute((ANDROID, attribute)),
            "android:{attribute}"
        );
    }
}

#[test]
fn embedding_api_serializes_and_optimizes_an_asset() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <path d="M1.234567 2.345678L20.987654 21.876543" fill="#123456"/>
    </svg>"##;
    let mut asset = vdtoolkit::convert(source).unwrap();
    let before = asset.to_xml();
    assert_eq!(asset.estimated_xml_bytes(), before.len());
    assert_eq!(
        vdtoolkit::analyze(source).unwrap().estimated_xml_bytes(),
        before.len()
    );

    for kind in [
        vdtoolkit::IconKind::Notification,
        vdtoolkit::IconKind::AdaptiveForeground,
        vdtoolkit::IconKind::AdaptiveBackground,
    ] {
        let icon =
            vdtoolkit::convert_as_with_options(source, kind, kind.default_fit(), false).unwrap();
        let bytes = icon.to_xml().len();
        assert_eq!(icon.estimated_xml_bytes(), bytes);
        assert_eq!(
            vdtoolkit::analyze_as(source, kind, kind.default_fit())
                .unwrap()
                .estimated_xml_bytes(),
            bytes
        );
    }

    asset.optimize();
    let after = asset.to_xml();

    assert!(after.len() < before.len());
    assert!(after.contains("M1.235 2.346"));
    assert_eq!(asset.estimated_xml_bytes(), after.len());
}

#[test]
fn cli_converts_directories_and_check_has_ci_exit_code() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("icons");
    let nested = input.join("nested");
    let output = temp.path().join("drawable");
    fs::create_dir_all(&nested).unwrap();
    fs::write(
        input.join("ok.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><path d="M0 0L1 1" fill="#000"/></svg>"##,
    )
    .unwrap();
    fs::write(
        nested.join("bad.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><text>x</text></svg>"#,
    )
    .unwrap();

    let check = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(["check", input.to_str().unwrap(), "--format", "json"])
        .output()
        .unwrap();
    assert_eq!(check.status.code(), Some(2));
    let json: serde_json::Value = serde_json::from_slice(&check.stdout).unwrap();
    assert_eq!(json.as_array().unwrap().len(), 2);

    fs::remove_file(nested.join("bad.svg")).unwrap();
    let convert = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args([input.to_str().unwrap(), "-o", output.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(convert.status.success(), "{:?}", convert.stderr);
    assert!(output.join("ok.xml").is_file());
}

#[test]
fn single_input_with_a_directory_output_is_written_inside_it() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("Arrow Left.svg");
    fs::write(
        &input,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M2 2H22V22H2Z"/></svg>"##,
    )
    .unwrap();
    let existing = temp.path().join("drawable-anydpi");
    fs::create_dir(&existing).unwrap();
    let separator = std::path::MAIN_SEPARATOR;
    // An existing directory, with and without a trailing separator, and a
    // directory that does not exist yet but is spelled as one.
    for (output, directory) in [
        (existing.display().to_string(), existing.clone()),
        (
            format!("{}{separator}", existing.display()),
            existing.clone(),
        ),
        (
            format!("{}{separator}", temp.path().join("drawable-new").display()),
            temp.path().join("drawable-new"),
        ),
    ] {
        for command in ["convert", "notification"] {
            let result = Command::new(env!("CARGO_BIN_EXE_vdt"))
                .args([command, input.to_str().unwrap(), "-o", &output])
                .output()
                .unwrap();
            assert!(result.status.success(), "{command} -o {output}: {result:?}");
            let written = directory.join("arrow_left.xml");
            assert!(written.is_file(), "{command} -o {output}");
            fs::remove_file(written).unwrap();
            let stderr = String::from_utf8(result.stderr).unwrap();
            assert!(stderr.contains("\"Arrow Left\" is not a valid"), "{stderr}");
        }
    }
    assert!(!temp.path().join("drawable_anydpi").exists());
    assert!(!temp.path().join("drawable_new").exists());
}

#[test]
fn optimize_reports_before_and_after_sizes() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("decimal.svg");
    let output = temp.path().join("decimal.xml");
    fs::write(
        &input,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
            <defs><clipPath id="c"><path d="M1.234567 2.345678L20.987654 21.876543Z"/></clipPath></defs>
            <path d="M1.234567 2.345678L20.987654 21.876543" fill="#123456" clip-path="url(#c)"/>
        </svg>"##,
    )
    .unwrap();

    for flags in [&[][..], &["--pretty"][..]] {
        let converted = Command::new(env!("CARGO_BIN_EXE_vdt"))
            .arg("convert")
            .arg(&input)
            .args(flags)
            .output()
            .unwrap();
        assert!(converted.status.success());

        let result = Command::new(env!("CARGO_BIN_EXE_vdt"))
            .arg("optimize")
            .arg(&input)
            .arg("-o")
            .arg(&output)
            .args(flags)
            .output()
            .unwrap();

        assert!(result.status.success());
        let report = String::from_utf8(result.stderr).unwrap();
        let xml = fs::read_to_string(&output).unwrap();
        assert!(converted.stdout.len() > xml.len());
        assert!(report.contains(&format!(
            "Generated drawable: {} bytes",
            converted.stdout.len()
        )));
        assert!(report.contains(&format!("Optimized drawable: {} bytes", xml.len())));
        let reduction =
            100.0 * (converted.stdout.len() - xml.len()) as f64 / converted.stdout.len() as f64;
        assert!(report.contains(&format!("Reduction: {reduction:.1}%")));
        assert!(xml.contains("<clip-path"));
        assert_eq!(xml.matches("M1.235 2.346").count(), 2);
        assert!(!xml.contains("1.234567"));
        assert!(!xml.contains("2.345678"));
    }
}

#[test]
fn cli_inspect_reports_readable_xml_size() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("icon.svg");
    fs::write(
        &input,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48">
            <path d="M8 8H40V40H8Z" fill="#FF0000" fill-opacity="0.5"/>
            <path d="M16 16H32V32H16Z" fill="none" stroke="#00FF00" stroke-width="4"/>
        </svg>"##,
    )
    .unwrap();

    for (kind, command) in [(None, "convert"), (Some("notification"), "notification")] {
        let converted = Command::new(env!("CARGO_BIN_EXE_vdt"))
            .args([command, "--pretty"])
            .arg(&input)
            .output()
            .unwrap();
        assert!(converted.status.success());
        let mut inspect_args = vec!["inspect"];
        if let Some(kind) = kind {
            inspect_args.extend(["--as", kind]);
        }
        let inspected = Command::new(env!("CARGO_BIN_EXE_vdt"))
            .args(&inspect_args)
            .arg(&input)
            .output()
            .unwrap();
        assert!(inspected.status.success());
        assert!(
            String::from_utf8(inspected.stdout)
                .unwrap()
                .contains(&format!(
                    "Estimated XML size: {} bytes",
                    converted.stdout.len()
                ))
        );
        let json = Command::new(env!("CARGO_BIN_EXE_vdt"))
            .args(&inspect_args)
            .args(["--format", "json"])
            .arg(&input)
            .output()
            .unwrap();
        assert!(json.status.success());
        let report: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
        assert_eq!(
            report[0]["metrics"]["estimated_xml_bytes"],
            converted.stdout.len()
        );
    }

    fs::write(
        &input,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><text>hello</text></svg>"#,
    )
    .unwrap();
    for kind in ["notification", "adaptive-foreground", "adaptive-background"] {
        let inspected = Command::new(env!("CARGO_BIN_EXE_vdt"))
            .args(["inspect", "--as", kind])
            .arg(&input)
            .output()
            .unwrap();
        assert_eq!(inspected.status.code(), Some(2));
        assert!(
            String::from_utf8(inspected.stdout)
                .unwrap()
                .contains("Estimated XML size: 0 bytes")
        );
        let json = Command::new(env!("CARGO_BIN_EXE_vdt"))
            .args(["inspect", "--as", kind, "--format", "json"])
            .arg(&input)
            .output()
            .unwrap();
        assert_eq!(json.status.code(), Some(2));
        let report: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
        assert_eq!(report[0]["metrics"]["estimated_xml_bytes"], 0);
    }
}

fn attribute(xml: &str, name: &str) -> f32 {
    let key = format!("android:{name}=\"");
    let start = xml
        .find(&key)
        .unwrap_or_else(|| panic!("missing android:{name} in\n{xml}"))
        + key.len();
    let end = xml[start..].find('"').unwrap() + start;
    xml[start..end].parse().unwrap()
}

fn assert_close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 1.0e-3,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn lowers_user_space_linear_gradient_with_stop_alpha_and_spread() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><linearGradient id="g" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="24" y2="0" spreadMethod="reflect">
            <stop offset="0" stop-color="#3DDC84"/>
            <stop offset="1" stop-color="#0B6E4F" stop-opacity=".5"/>
        </linearGradient></defs>
        <path d="M0 0H24V24H0Z" fill="url(#g)" fill-opacity=".8"/>
    </svg>"##;

    let asset = vdtoolkit::convert(source).unwrap();
    let xml = asset.to_xml();
    assert_eq!(asset.analysis.compatibility, Compatibility::Exact);
    assert_eq!(asset.analysis.minimum_api, Some(24));
    assert!(xml.contains(r#"xmlns:aapt="http://schemas.android.com/aapt""#));
    assert!(xml.contains(r#"<aapt:attr name="android:fillColor">"#));
    assert!(!xml.contains("android:fillColor=\""));
    assert!(xml.contains(r#"android:type="linear""#));
    assert!(xml.contains(r#"android:tileMode="mirror""#));
    assert!(xml.contains(r##"<item android:offset="0" android:color="#3DDC84"/>"##));
    assert!(xml.contains(r##"<item android:offset="1" android:color="#800B6E4F"/>"##));
    assert!(xml.contains(r#"android:fillAlpha="0.8""#));
    for (name, expected) in [
        ("startX", 0.0),
        ("startY", 0.0),
        ("endX", 24.0),
        ("endY", 0.0),
    ] {
        assert_close(attribute(&xml, name), expected);
    }
    roxmltree::Document::parse(&xml).unwrap();
}

#[test]
fn solid_drawables_do_not_declare_the_aapt_namespace() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <path d="M0 0H24V24H0Z" fill="#123456"/>
    </svg>"##;
    let asset = vdtoolkit::convert(source).unwrap();
    assert!(!asset.to_xml().contains("xmlns:aapt"));
    assert_eq!(asset.analysis.minimum_api, Some(21));
}

#[test]
fn maps_object_bounding_box_linear_gradients_to_viewport_coordinates() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><linearGradient id="g"><stop stop-color="#000"/><stop offset="1" stop-color="#fff"/></linearGradient></defs>
        <rect x="4" y="6" width="8" height="10" fill="url(#g)"/>
    </svg>"##;

    let asset = vdtoolkit::convert(source).unwrap();
    let xml = asset.to_xml();
    assert_eq!(
        asset.analysis.compatibility,
        Compatibility::ExactWithNormalization
    );
    for (name, expected) in [
        ("startX", 4.0),
        ("startY", 6.0),
        ("endX", 12.0),
        ("endY", 6.0),
    ] {
        assert_close(attribute(&xml, name), expected);
    }
}

#[test]
fn skewed_linear_gradients_follow_the_inverse_transpose() {
    // skewX keeps horizontal lines horizontal, so a vertical gradient stays
    // vertical. Mapping only the end point would tilt it to 45 degrees.
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><linearGradient id="g" gradientUnits="userSpaceOnUse" gradientTransform="skewX(45)"
            x1="0" y1="0" x2="0" y2="10"><stop stop-color="#000"/><stop offset="1" stop-color="#fff"/></linearGradient></defs>
        <path d="M0 0H10V10H0Z" fill="url(#g)"/>
    </svg>"##;

    let xml = vdtoolkit::convert(source).unwrap().to_xml();
    for (name, expected) in [
        ("startX", 0.0),
        ("startY", 0.0),
        ("endX", 0.0),
        ("endY", 10.0),
    ] {
        assert_close(attribute(&xml, name), expected);
    }
}

#[test]
fn zero_length_linear_gradients_paint_their_last_stop() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><linearGradient id="g" gradientUnits="userSpaceOnUse" x1="5" y1="5" x2="5" y2="5">
            <stop stop-color="#3DDC84"/><stop offset="1" stop-color="#0B6E4F" stop-opacity=".5"/>
        </linearGradient></defs>
        <path d="M0 0H24V24H0Z" fill="url(#g)"/>
    </svg>"##;

    let asset = vdtoolkit::convert(source).unwrap();
    let xml = asset.to_xml();
    assert!(xml.contains(r##"android:fillColor="#0B6E4F""##));
    assert!(xml.contains(r#"android:fillAlpha="0.5""#));
    assert!(!xml.contains("aapt"));
    assert_eq!(asset.analysis.minimum_api, Some(21));
}

#[test]
fn lowers_circular_radial_gradients_and_gradient_strokes_under_uniform_scale() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs>
            <radialGradient id="r" gradientUnits="userSpaceOnUse" cx="6" cy="6" r="4" spreadMethod="repeat">
                <stop stop-color="#fff"/><stop offset="1" stop-color="#000"/>
            </radialGradient>
            <linearGradient id="s" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="12" y2="0">
                <stop stop-color="#f00"/><stop offset="1" stop-color="#00f"/>
            </linearGradient>
        </defs>
        <g transform="scale(2)">
            <path d="M0 0H12V12H0Z" fill="url(#r)" stroke="url(#s)" stroke-width=".5"/>
        </g>
    </svg>"##;

    let mut asset = vdtoolkit::convert(source).unwrap();
    let xml = asset.to_xml();
    assert!(xml.contains(r#"android:type="radial""#));
    assert!(xml.contains(r#"android:tileMode="repeat""#));
    assert!(xml.contains(r#"<aapt:attr name="android:strokeColor">"#));
    assert!(xml.contains(r#"android:strokeWidth="1""#));
    assert_close(attribute(&xml, "centerX"), 12.0);
    assert_close(attribute(&xml, "centerY"), 12.0);
    assert_close(attribute(&xml, "gradientRadius"), 8.0);
    assert_close(attribute(&xml, "endX"), 24.0);
    assert_eq!(xml.matches("</path>").count(), 1);
    roxmltree::Document::parse(&xml).unwrap();

    asset.optimize();
    roxmltree::Document::parse(&asset.to_xml()).unwrap();
}

#[test]
fn rejects_radial_gradients_android_cannot_draw() {
    for (name, source, code) in [
        (
            "focal radius",
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><defs><radialGradient id="r" gradientUnits="userSpaceOnUse" cx="12" cy="12" r="10" fr="2"><stop/><stop offset="1" stop-color="#fff"/></radialGradient></defs><path d="M0 0H24V24H0Z" fill="url(#r)"/></svg>"##,
            DiagnosticCode::UnsupportedGradient,
        ),
        (
            "focal offset without --allow-approximate",
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><defs><radialGradient id="r" gradientUnits="userSpaceOnUse" cx="12" cy="12" r="10" fx="8" fy="8"><stop/><stop offset="1" stop-color="#fff"/></radialGradient></defs><path d="M0 0H24V24H0Z" fill="url(#r)"/></svg>"##,
            DiagnosticCode::UnsupportedGradient,
        ),
        (
            "stroke using an elliptical radial gradient",
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><defs><radialGradient id="r" gradientUnits="userSpaceOnUse" cx="12" cy="12" r="6" gradientTransform="scale(2 1)"><stop/><stop offset="1" stop-color="#fff"/></radialGradient></defs><path d="M0 0H24V24H0Z" stroke="url(#r)" stroke-width="2"/></svg>"##,
            DiagnosticCode::UnsupportedGradient,
        ),
    ] {
        let analysis = vdtoolkit::analyze(source.as_bytes()).unwrap();
        assert_eq!(analysis.compatibility, Compatibility::Unsupported, "{name}");
        assert!(
            analysis
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == code),
            "{name}"
        );
    }
}

#[test]
fn extreme_ellipses_survive_optimize_instead_of_collapsing_the_group() {
    // `optimize` used to round group attributes to three decimals. A ratio
    // near 2500:1 puts scaleY at about 0.0004, which rounded to zero and
    // collapsed the group, erasing the drawable. Verified on Android: before
    // the clamp the optimized drawable painted 0 of 57600 pixels.
    //
    // `cx` is pre-divided by the transform's scale so the ellipse lands on the
    // canvas, and the two hard stops make the banding assertable. The inner
    // band covers the middle of the canvas and the outer band the top and
    // bottom edges.
    let source = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><radialGradient id="r" gradientUnits="userSpaceOnUse" cx="0.0048" cy="12" r="12"
            gradientTransform="scale(2500 1)">
            <stop offset="0" stop-color="#159A55"/><stop offset=".5" stop-color="#159A55"/>
            <stop offset=".5" stop-color="#C52A54"/><stop offset="1" stop-color="#C52A54"/>
        </radialGradient></defs>
        <path d="M0 0H24V24H0Z" fill="url(#r)"/>
    </svg>"##;

    let mut asset = vdtoolkit::convert(source.as_bytes()).unwrap();
    asset.optimize();
    let xml = asset.to_xml();

    assert!(
        !xml.contains(r#"android:scaleY="0""#),
        "optimize collapsed the group to a zero scale: {xml}"
    );

    let size = 48;
    let rgba = asset.render_rgba(size, size).unwrap();
    let painted = rgba.chunks_exact(4).filter(|pixel| pixel[3] > 0).count();
    assert_eq!(
        painted,
        (size * size) as usize,
        "optimized drawable must still paint"
    );

    // Painting is not enough: clamping the scale without shrinking the radius
    // stretches the inner band over the whole canvas, which still fills every
    // pixel. Pin the banding so that geometry error cannot pass.
    let pixel = |x: u32, y: u32| {
        let i = ((y * size + x) * 4) as usize;
        (rgba[i], rgba[i + 1], rgba[i + 2])
    };
    let centre = size / 2;
    assert_eq!(pixel(centre, 2), (0xC5, 0x2A, 0x54), "top edge outer band");
    assert_eq!(
        pixel(centre, centre),
        (0x15, 0x9A, 0x55),
        "centre inner band"
    );
    assert_eq!(
        pixel(centre, size - 3),
        (0xC5, 0x2A, 0x54),
        "bottom edge outer band"
    );
}

#[test]
fn lowers_elliptical_radial_gradients_via_group_transform() {
    // 1. Non-square bounding box
    let bbox_source = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><radialGradient id="r"><stop offset="0%" stop-color="#fff"/><stop offset="100%" stop-color="#000"/></radialGradient></defs>
        <rect width="20" height="10" fill="url(#r)"/>
    </svg>"##;
    let asset = vdtoolkit::convert(bbox_source.as_bytes()).unwrap();
    assert_eq!(
        asset.analysis.compatibility,
        Compatibility::ExactWithNormalization
    );
    let xml = asset.to_xml();
    assert!(xml.contains("<group"), "XML should contain group: {xml}");
    assert!(
        xml.contains("android:scaleY="),
        "Group should scale Y: {xml}"
    );
    assert!(
        xml.contains("android:pivotX="),
        "Group should specify pivot: {xml}"
    );
    roxmltree::Document::parse(&xml).unwrap();

    // 2. Non-uniform gradient transform
    let xform_source = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><radialGradient id="r" gradientUnits="userSpaceOnUse" cx="12" cy="12" r="6" gradientTransform="scale(2 1)">
            <stop offset="0%" stop-color="#fff"/><stop offset="100%" stop-color="#000"/>
        </radialGradient></defs>
        <path d="M0 0H24V24H0Z" fill="url(#r)"/>
    </svg>"##;
    let asset = vdtoolkit::convert(xform_source.as_bytes()).unwrap();
    assert_eq!(
        asset.analysis.compatibility,
        Compatibility::ExactWithNormalization
    );
    let xml = asset.to_xml();
    assert!(xml.contains("<group"), "XML should contain group: {xml}");
    assert!(
        xml.contains("android:scaleY="),
        "Group should scale Y: {xml}"
    );
    roxmltree::Document::parse(&xml).unwrap();

    // 3. Rotated ellipse
    let rot_source = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><radialGradient id="r" gradientUnits="userSpaceOnUse" cx="12" cy="12" r="6" gradientTransform="rotate(45 12 12) scale(2 1)">
            <stop offset="0%" stop-color="#fff"/><stop offset="100%" stop-color="#000"/>
        </radialGradient></defs>
        <path d="M0 0H24V24H0Z" fill="url(#r)"/>
    </svg>"##;
    let asset = vdtoolkit::convert(rot_source.as_bytes()).unwrap();
    assert_eq!(
        asset.analysis.compatibility,
        Compatibility::ExactWithNormalization
    );
    let xml = asset.to_xml();
    assert!(
        xml.contains("android:rotation="),
        "Group should specify rotation: {xml}"
    );
    roxmltree::Document::parse(&xml).unwrap();
}

#[test]
fn radial_gradient_focal_offset_converts_with_allow_approximate() {
    let source = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><radialGradient id="r" gradientUnits="userSpaceOnUse" cx="12" cy="12" r="10" fx="8" fy="8">
            <stop offset="0%" stop-color="#fff"/><stop offset="100%" stop-color="#000"/>
        </radialGradient></defs>
        <path d="M0 0H24V24H0Z" fill="url(#r)"/>
    </svg>"##;

    // By default, rejected
    let default_analysis = vdtoolkit::analyze(source.as_bytes()).unwrap();
    assert_eq!(default_analysis.compatibility, Compatibility::Unsupported);
    assert!(
        default_analysis
            .diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::UnsupportedGradient)
    );
    assert_eq!(default_analysis.estimated_xml_bytes(), 0);
    assert!(vdtoolkit::convert(source.as_bytes()).is_err());

    // With allow_approximate, succeeds with warning and approximate compatibility
    let approx_analysis = vdtoolkit::analyze_with_options(source.as_bytes(), true).unwrap();
    assert_eq!(approx_analysis.compatibility, Compatibility::Approximate);
    assert!(
        approx_analysis
            .diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::UnsupportedGradient
                && matches!(d.severity, Severity::Warning))
    );

    let asset = vdtoolkit::convert_with_options(source.as_bytes(), true).unwrap();
    assert_eq!(asset.analysis.compatibility, Compatibility::Approximate);
    let xml = asset.to_xml();
    assert_eq!(asset.estimated_xml_bytes(), xml.len());
    assert_eq!(approx_analysis.estimated_xml_bytes(), xml.len());
    roxmltree::Document::parse(&xml).unwrap();
    assert!(xml.contains("android:gradientRadius="));
}

#[test]
fn a_dashed_stroke_is_rejected_even_with_allow_approximate() {
    // A drawable has no dash attribute and there is no approximation of a
    // pattern, so this stays an error however the conversion is asked for it.
    // That is what keeps a dash out of a drawable's model: `VectorPath::dash`
    // is only ever set for the draw target, and the XML and `ImageVector`
    // writers never see one.
    let source = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <path d="M2 12H22" stroke="#000000" stroke-width="2" stroke-dasharray="4 2"/>
    </svg>"##;

    let analysis = vdtoolkit::analyze_with_options(source.as_bytes(), true).unwrap();
    assert_eq!(analysis.compatibility, Compatibility::Unsupported);
    assert!(vdtoolkit::convert_with_options(source.as_bytes(), true).is_err());
}

#[test]
fn elliptical_radial_fill_with_stroke_splits_into_group_and_path() {
    let source = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><radialGradient id="r" gradientUnits="userSpaceOnUse" cx="12" cy="12" r="6" gradientTransform="scale(2 1)">
            <stop offset="0%" stop-color="#fff"/><stop offset="100%" stop-color="#000"/>
        </radialGradient></defs>
        <path d="M2 2H22V22H2Z" fill="url(#r)" stroke="#ff0000" stroke-width="2"/>
    </svg>"##;

    let asset = vdtoolkit::convert(source.as_bytes()).unwrap();
    let xml = asset.to_xml();
    roxmltree::Document::parse(&xml).unwrap();

    // Group wraps fill path
    assert!(xml.contains("<group"), "XML should contain group: {xml}");
    assert!(
        xml.contains("android:scaleY="),
        "Group should scale Y: {xml}"
    );
    // Sibling path contains stroke
    assert!(
        xml.contains("android:strokeColor=\"#FF0000\""),
        "Should have stroke path: {xml}"
    );
    assert!(
        xml.contains("android:strokeWidth=\"2\""),
        "Stroke width should be unscaled: {xml}"
    );
}

#[test]
fn cli_allow_approximate_converts_radial_gradient_focal_offset() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("focal.svg");
    let output = temp.path().join("focal.xml");
    fs::write(
        &input,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
            <defs><radialGradient id="r" gradientUnits="userSpaceOnUse" cx="12" cy="12" r="10" fx="8" fy="8">
                <stop offset="0%" stop-color="#fff"/><stop offset="100%" stop-color="#000"/>
            </radialGradient></defs>
            <path d="M0 0H24V24H0Z" fill="url(#r)"/>
        </svg>"##,
    )
    .unwrap();

    // Without --allow-approximate, check fails with code 2 and convert fails
    let check = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(["check", input.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(check.status.code(), Some(2));

    let convert_fail = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args([input.to_str().unwrap(), "-o", output.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!convert_fail.status.success());

    // With --allow-approximate, check succeeds (exit 0) and convert succeeds
    let check_approx = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(["check", input.to_str().unwrap(), "--allow-approximate"])
        .output()
        .unwrap();
    assert_eq!(check_approx.status.code(), Some(0));
    // The verdict line must agree with the exit code: a passing check must not
    // print the failure symbol.
    let stdout = String::from_utf8(check_approx.stdout).unwrap();
    assert!(
        stdout.starts_with("✓ VectorDrawable compatible with --allow-approximate"),
        "{stdout}"
    );

    let convert_ok = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args([
            input.to_str().unwrap(),
            "--allow-approximate",
            "-o",
            output.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(convert_ok.status.success(), "{:?}", convert_ok.stderr);
    let stderr = String::from_utf8(convert_ok.stderr).unwrap();
    assert!(stderr.contains("VDT003"));
    assert!(output.is_file());
}

#[test]
fn reports_content_bounds_including_strokes_clamped_to_the_viewport() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <rect x="4" y="6" width="8" height="10" fill="#000"/>
        <path d="M2 20H30" stroke="#000" stroke-width="2"/>
    </svg>"##;
    let bounds = vdtoolkit::analyze(source)
        .unwrap()
        .metrics
        .content_bounds
        .unwrap();
    assert_close(bounds.left, 2.0);
    assert_close(bounds.top, 6.0);
    assert_close(bounds.right, 24.0);
    assert_close(bounds.bottom, 21.0);

    let empty = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"/>"#;
    assert!(
        vdtoolkit::analyze(empty)
            .unwrap()
            .metrics
            .content_bounds
            .is_none()
    );
}

#[test]
fn cli_directory_runs_report_every_file_and_continue_past_failures() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("icons");
    let output = temp.path().join("drawable");
    fs::create_dir_all(&input).unwrap();
    let ok = r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><path d="M0 0L1 1" fill="#000"/></svg>"##;
    fs::write(input.join("a_ok.svg"), ok).unwrap();
    fs::write(input.join("b_broken.svg"), "not svg").unwrap();
    fs::write(input.join("c_ok.svg"), ok).unwrap();
    fs::write(
        input.join("d_text.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><text>x</text></svg>"#,
    )
    .unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_vdt"))
            .args(args)
            .output()
            .unwrap()
    };

    let convert = run(&[input.to_str().unwrap(), "-o", output.to_str().unwrap()]);
    assert_eq!(convert.status.code(), Some(1));
    assert!(output.join("a_ok.xml").is_file());
    assert!(output.join("c_ok.xml").is_file());
    let stderr = String::from_utf8(convert.stderr).unwrap();
    assert!(stderr.contains("b_broken.svg"), "{stderr}");
    assert!(stderr.contains("d_text.svg"), "{stderr}");
    assert!(stderr.contains("2 of 4 SVGs failed"), "{stderr}");

    let check = run(&["check", input.to_str().unwrap(), "--format", "json"]);
    assert_eq!(check.status.code(), Some(1));
    let json: serde_json::Value = serde_json::from_slice(&check.stdout).unwrap();
    let entries = json.as_array().unwrap();
    assert_eq!(entries.len(), 4);
    assert!(
        entries[1]["error"]
            .as_str()
            .unwrap()
            .contains("malformed SVG XML")
    );
    assert_eq!(entries[3]["compatibility"], "unsupported");
    assert!(entries[0]["metrics"]["content_bounds"].is_object());

    let inspect = run(&["inspect", input.to_str().unwrap()]);
    assert_eq!(inspect.status.code(), Some(1));
    let stdout = String::from_utf8(inspect.stdout).unwrap();
    assert!(
        stdout.contains("Could not analyze: malformed SVG XML"),
        "{stdout}"
    );
    assert!(stdout.contains("1 could not be analyzed"), "{stdout}");
    assert!(stdout.contains("Content bounds:"), "{stdout}");
}

#[test]
fn content_bounds_ignore_hidden_and_unpainted_geometry() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <path d="M0 0H24V24H0Z" visibility="hidden" fill="#000"/>
        <path d="M2 2H30V6H2Z" fill="none" stroke="none"/>
        <rect x="4" y="6" width="8" height="10" fill="#000"/>
    </svg>"##;
    let analysis = vdtoolkit::analyze(source).unwrap();
    assert_eq!(analysis.metrics.paths, 1);
    let bounds = analysis.metrics.content_bounds.unwrap();
    assert_close(bounds.left, 4.0);
    assert_close(bounds.top, 6.0);
    assert_close(bounds.right, 12.0);
    assert_close(bounds.bottom, 16.0);

    let only_hidden = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <path d="M0 0H24V24H0Z" visibility="hidden" fill="#000"/>
    </svg>"##;
    assert!(
        vdtoolkit::analyze(only_hidden)
            .unwrap()
            .metrics
            .content_bounds
            .is_none()
    );
}

#[test]
fn single_stop_gradients_paint_a_solid_color() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs>
            <linearGradient id="g" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="24" y2="0">
                <stop offset="0" stop-color="#3DDC84" stop-opacity=".5"/>
            </linearGradient>
            <radialGradient id="r"><stop offset="0" stop-color="#123456"/></radialGradient>
        </defs>
        <path d="M0 0H12V24H0Z" fill="url(#g)"/>
        <path d="M12 0H24V24H12Z" fill="url(#r)"/>
    </svg>"##;
    let asset = vdtoolkit::convert(source).unwrap();
    let xml = asset.to_xml();
    assert!(xml.contains(r##"android:fillColor="#3DDC84""##));
    assert!(xml.contains(r#"android:fillAlpha="0.5""#));
    assert!(xml.contains(r##"android:fillColor="#123456""##));
    assert!(
        !xml.contains("aapt"),
        "single-stop gradients must not become gradients:\n{xml}"
    );
    assert_eq!(asset.analysis.minimum_api, Some(21));
}

#[test]
fn content_bounds_ignore_fully_transparent_paint() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <path d="M0 0H24V24H0Z" fill="#000" fill-opacity="0"/>
        <path d="M0 0H24V24H0Z" fill="none" stroke="#000" stroke-width="4" stroke-opacity="0"/>
        <g opacity="0"><path d="M0 0H24V24H0Z" fill="#000"/></g>
        <path d="M0 0H24V24H0Z" fill="none" stroke="#000" stroke-width="0"/>
        <rect x="4" y="6" width="8" height="10" fill="#000" stroke="#000" stroke-width="4" stroke-opacity="0"/>
    </svg>"##;
    let analysis = vdtoolkit::analyze(source).unwrap();
    let bounds = analysis.metrics.content_bounds.unwrap();
    // Only the rect's fill paints; its transparent stroke must not widen the bounds.
    assert_close(bounds.left, 4.0);
    assert_close(bounds.top, 6.0);
    assert_close(bounds.right, 12.0);
    assert_close(bounds.bottom, 16.0);

    let nothing_visible = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <path d="M0 0H24V24H0Z" fill="#000" fill-opacity="0"/>
    </svg>"##;
    assert!(
        vdtoolkit::analyze(nothing_visible)
            .unwrap()
            .metrics
            .content_bounds
            .is_none()
    );
}

#[test]
fn content_bounds_ignore_gradients_whose_stops_are_all_transparent() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs>
            <linearGradient id="clear" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="24" y2="0">
                <stop offset="0" stop-color="#000" stop-opacity="0"/>
                <stop offset="1" stop-color="#fff" stop-opacity="0"/>
            </linearGradient>
            <radialGradient id="faint" gradientUnits="userSpaceOnUse" cx="8" cy="11" r="6">
                <stop offset="0" stop-color="#000" stop-opacity="0"/>
                <stop offset="1" stop-color="#000" stop-opacity=".5"/>
            </radialGradient>
        </defs>
        <path d="M0 0H24V24H0Z" fill="url(#clear)"/>
        <path d="M0 0H24V24H0Z" fill="none" stroke="url(#clear)" stroke-width="4"/>
        <rect x="4" y="6" width="8" height="10" fill="url(#faint)"/>
    </svg>"##;
    let analysis = vdtoolkit::analyze(source).unwrap();
    assert_eq!(
        analysis.metrics.paths, 3,
        "transparent gradients are still emitted"
    );
    let bounds = analysis.metrics.content_bounds.unwrap();
    assert_close(bounds.left, 4.0);
    assert_close(bounds.top, 6.0);
    assert_close(bounds.right, 12.0);
    assert_close(bounds.bottom, 16.0);

    let only_clear = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><linearGradient id="clear" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="24" y2="0">
            <stop offset="0" stop-color="#000" stop-opacity="0"/><stop offset="1" stop-color="#fff" stop-opacity="0"/>
        </linearGradient></defs>
        <path d="M0 0H24V24H0Z" fill="url(#clear)"/>
    </svg>"##;
    assert!(
        vdtoolkit::analyze(only_clear)
            .unwrap()
            .metrics
            .content_bounds
            .is_none()
    );
}

#[test]
fn optimize_keeps_gradient_geometry_valid() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs>
            <radialGradient id="tiny" gradientUnits="userSpaceOnUse" cx="12" cy="12" r="0.0004">
                <stop offset="0" stop-color="#fff"/><stop offset="1" stop-color="#000"/>
            </radialGradient>
            <linearGradient id="short" gradientUnits="userSpaceOnUse" x1="5" y1="5" x2="5.0004" y2="5">
                <stop offset="0" stop-color="#f00"/><stop offset="1" stop-color="#00f"/>
            </linearGradient>
        </defs>
        <path d="M0 0H12V24H0Z" fill="url(#tiny)"/>
        <path d="M12 0H24V24H12Z" fill="url(#short)"/>
    </svg>"##;
    let mut asset = vdtoolkit::convert(source).unwrap();
    asset.optimize();
    let xml = asset.to_xml();
    let radius = attribute(&xml, "gradientRadius");
    assert!(
        radius > 0.0,
        "radius must stay positive after optimize, got {radius}"
    );
    assert!(
        (attribute(&xml, "startX"), attribute(&xml, "startY"))
            != (attribute(&xml, "endX"), attribute(&xml, "endY")),
        "linear gradient axis must not collapse to a point:\n{xml}"
    );
    roxmltree::Document::parse(&xml).unwrap();
}

#[test]
fn gradient_degeneracy_is_judged_after_the_gradient_transform() {
    // A 0.0003-unit axis scaled by 100000 spans 30 viewport units.
    let scaled = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><linearGradient id="g" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="0.0003" y2="0"
            gradientTransform="scale(100000)"><stop stop-color="#000"/><stop offset="1" stop-color="#fff"/></linearGradient></defs>
        <path d="M0 0H24V24H0Z" fill="url(#g)"/>
    </svg>"##;
    let xml = vdtoolkit::convert(scaled).unwrap().to_xml();
    assert!(
        xml.contains("aapt"),
        "scaled gradient must stay a gradient:\n{xml}"
    );
    assert_close(attribute(&xml, "endX") - attribute(&xml, "startX"), 30.0);

    // A nonzero axis below the writer's resolution is a hard edge between the
    // stop colors, so it stays a gradient with distinctly serialized ends.
    let sub_resolution = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><linearGradient id="g" gradientUnits="userSpaceOnUse" x1="5" y1="5" x2="5.0000004" y2="5.0000004">
            <stop stop-color="#f00"/><stop offset="1" stop-color="#00f"/></linearGradient></defs>
        <path d="M0 0H24V24H0Z" fill="url(#g)"/>
    </svg>"##;
    let xml = vdtoolkit::convert(sub_resolution).unwrap().to_xml();
    assert!(
        xml.contains("aapt"),
        "sub-resolution axis must stay a gradient:\n{xml}"
    );
    assert!(
        attribute(&xml, "startX") != attribute(&xml, "endX")
            && attribute(&xml, "startY") != attribute(&xml, "endY"),
        "axis ends must serialize distinctly:\n{xml}"
    );
    assert!((attribute(&xml, "endX") - 5.0).abs() < 0.00001);
}

#[test]
fn gradients_f32_cannot_decompose_are_lowered_in_f64_instead_of_painting_one_stop() {
    // The axis runs from 0 to 1e25, so the artwork sees only its first stop.
    // Squaring that length leaves f32's range, which used to paint the last.
    let linear = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><linearGradient id="g" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="1e16" y2="0"
            gradientTransform="scale(1e9)"><stop stop-color="#f00"/><stop offset="1" stop-color="#00f"/></linearGradient></defs>
        <path d="M0 0H24V24H0Z" fill="url(#g)"/>
    </svg>"##;
    let asset = vdtoolkit::convert(linear).unwrap();
    let xml = asset.to_xml();
    assert!(xml.contains("aapt"), "must stay a gradient:\n{xml}");
    assert_eq!(attribute(&xml, "startX"), 0.0);
    assert!(
        (attribute(&xml, "endX") / 1.0e25 - 1.0).abs() < 1.0e-6,
        "{xml}"
    );
    assert_eq!(normalized(&asset.analysis), Some("transformed gradient"));
    let rgba = asset.render_rgba(24, 24).unwrap();
    assert!(
        rgba.chunks_exact(4)
            .all(|pixel| pixel == [0xFF, 0, 0, 0xFF]),
        "every pixel is the first stop"
    );

    // An ellipse 40000 units long and 4 units tall, centred on the canvas. In
    // f32 the short axis cancelled to zero, which painted the last stop over
    // a band that is four units tall and as wide as the canvas.
    let asset = vdtoolkit::convert(thin_ellipse("0.0012", "12").as_bytes()).unwrap();
    assert!(asset.to_xml().contains("aapt"), "{}", asset.to_xml());
    assert_eq!(
        normalized(&asset.analysis),
        Some("elliptical radial gradient")
    );
    let size = 48;
    let rgba = asset.render_rgba(size, size).unwrap();
    let pixel = |x: u32, y: u32| {
        let i = ((y * size + x) * 4) as usize;
        (rgba[i], rgba[i + 1], rgba[i + 2])
    };
    // Two pixels to a unit: the inner band is the eight rows around y = 12
    // and reaches both sides of the canvas; everything else is the outer band.
    let inner = (0x15, 0x9A, 0x55);
    let outer = (0xC5, 0x2A, 0x54);
    assert_eq!(pixel(24, 24), inner, "centre");
    assert_eq!(pixel(2, 21), inner, "left end of the band");
    assert_eq!(pixel(45, 26), inner, "right end of the band");
    assert_eq!(pixel(24, 17), outer, "three units above the centre");
    assert_eq!(pixel(24, 30), outer, "three units below the centre");
}

/// The 10000:1 ellipse, as `tools/android-renderer/fixtures/elliptical_thin.svg`
/// draws it, with its centre moved: the transform multiplies `cx` by 10000.
fn thin_ellipse(cx: &str, cy: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><radialGradient id="r" gradientUnits="userSpaceOnUse" cx="{cx}" cy="{cy}" r="4"
            gradientTransform="scale(10000 1)">
            <stop offset="0" stop-color="#159A55"/><stop offset=".5" stop-color="#159A55"/>
            <stop offset=".5" stop-color="#C52A54"/><stop offset="1" stop-color="#C52A54"/>
        </radialGradient></defs>
        <path d="M0 0H24V24H0Z" fill="url(#r)"/>
    </svg>"##
    )
}

#[test]
fn rejects_an_ellipse_a_group_scale_cannot_draw_as_the_svg_does() {
    // A group cannot scale by less than a thousandth, so beyond 1000:1 the
    // long axis is shortened. Centred 3000 units off the canvas, the true
    // ellipse still covers the canvas with its inner band; the shortened one
    // would paint it all with the outer band.
    let analysis = vdtoolkit::analyze(thin_ellipse(".3", "12").as_bytes()).unwrap();
    assert_eq!(analysis.compatibility, Compatibility::Unsupported);
    assert_eq!(
        gradient_error(&analysis),
        "radial gradient is too elongated to draw across the path it paints"
    );

    // Ten billion units away, the path counter-scaled into the group is too
    // coarse in f32 to keep any height, and would paint nothing.
    let analysis = vdtoolkit::analyze(thin_ellipse("0.0012", "1e10").as_bytes()).unwrap();
    assert_eq!(analysis.compatibility, Compatibility::Unsupported);
    assert_eq!(
        gradient_error(&analysis),
        "gradient geometry is too large or too far from the artwork to express"
    );
    // A group the path cannot be drawn in is no rewrite.
    assert_eq!(normalized(&analysis), None);

    // A stroke cannot hold the group at all, which is what it is told,
    // however elongated the ellipse.
    let analysis = vdtoolkit::analyze(
        thin_ellipse(".3", "12")
            .replace(
                r#"fill="url(#r)""#,
                r#"fill="none" stroke="url(#r)" stroke-width="2""#,
            )
            .as_bytes(),
    )
    .unwrap();
    assert_eq!(
        gradient_error(&analysis),
        "elliptical radial gradients on strokes cannot be represented by a vector drawable or an ImageVector"
    );

    // How far the path may reach along the long axis depends on the stops.
    // This one turns from red to blue within two ten-thousandths of its
    // range, which the true ellipse puts in a band across the canvas and the
    // shortened one beyond it, painting the canvas blue.
    let analysis = vdtoolkit::analyze(
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><radialGradient id="r" gradientUnits="userSpaceOnUse" cx="-1.2" cy="12" r="4000"
            gradientTransform="scale(10000 1)">
            <stop offset="0" stop-color="red"/><stop offset=".0014" stop-color="red"/>
            <stop offset=".0016" stop-color="blue"/><stop offset="1" stop-color="blue"/>
        </radialGradient></defs>
        <path d="M0 0H24V24H0Z" fill="url(#r)"/>
    </svg>"##,
    )
    .unwrap();
    assert_eq!(analysis.compatibility, Compatibility::Unsupported);
    assert_eq!(
        gradient_error(&analysis),
        "radial gradient is too elongated to draw across the path it paints"
    );
}

#[test]
fn lowers_an_ellipse_just_past_the_group_scale_limit_and_on_large_artwork() {
    // At 1001:1 the long axis is shortened by a thousandth, which moves the
    // gradient by a hundred-thousandth of its range across the canvas.
    let asset = vdtoolkit::convert(
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><radialGradient id="r" gradientUnits="userSpaceOnUse" cx="0.012" cy="12" r="1"
            gradientTransform="scale(1001 1)">
            <stop offset="0" stop-color="red"/><stop offset="1" stop-color="blue"/>
        </radialGradient></defs>
        <path d="M0 0H24V24H0Z" fill="url(#r)"/>
    </svg>"##,
    )
    .unwrap();
    assert_eq!(
        normalized(&asset.analysis),
        Some("elliptical radial gradient")
    );

    // Two thousand units across, writing the scale at six decimals moves a
    // hard stop by thousandths of a unit. That is the writer's precision, as
    // for any number it writes, not a shortened ellipse.
    let asset = vdtoolkit::convert(
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="2048" height="2048">
        <defs><radialGradient id="r" gradientUnits="userSpaceOnUse" cx="1024" cy="1024" r="1024"
            gradientTransform="translate(1024 1024) scale(1 .6180345) translate(-1024 -1024)">
            <stop offset=".8" stop-color="red"/><stop offset=".8" stop-color="blue"/>
        </radialGradient></defs>
        <path d="M0 0H2048V2048H0Z" fill="url(#r)"/>
    </svg>"##,
    )
    .unwrap();
    assert_eq!(
        normalized(&asset.analysis),
        Some("elliptical radial gradient")
    );

    // Twenty thousand units across, f32 alone is coarser than a thousandth,
    // and the path mapped back out of the group carries that much.
    let asset = vdtoolkit::convert(
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="20000" height="20000">
        <defs><radialGradient id="r" gradientUnits="userSpaceOnUse" cx="10000" cy="10000" r="5000"
            gradientTransform="rotate(30 10000 10000) translate(10000 10000) scale(1 .37) translate(-10000 -10000)">
            <stop offset="0" stop-color="red"/><stop offset="1" stop-color="blue"/>
        </radialGradient></defs>
        <path d="M0 0H20000V20000H0Z" fill="url(#r)"/>
    </svg>"##,
    )
    .unwrap();
    assert_eq!(
        normalized(&asset.analysis),
        Some("elliptical radial gradient")
    );
}

/// A 24 by 24 SVG whose path `d` is filled by a red-to-blue radial gradient
/// with the given attributes, in user space.
fn radial_fill(gradient: &str, stops: &str, d: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><radialGradient id="r" gradientUnits="userSpaceOnUse" {gradient}>{stops}</radialGradient></defs>
        <path d="{d}" fill="url(#r)"/>
    </svg>"##
    )
}

const RED_TO_BLUE: &str =
    r##"<stop offset="0" stop-color="red"/><stop offset="1" stop-color="blue"/>"##;

#[test]
fn checks_an_ellipse_group_only_where_it_can_change_the_drawing() {
    // A 3:1 ellipse with a ramp a thousandth wide, on a path entirely past
    // its radius. Both the SVG and the drawable paint it the last stop, so
    // the six-decimal rounding of the group's scale changes nothing.
    let analysis = vdtoolkit::analyze(
        radial_fill(
            r#"cx="4" cy="4" r="1" gradientTransform="translate(4 4) scale(3 1) translate(-4 -4)""#,
            r##"<stop offset=".5" stop-color="red"/><stop offset=".501" stop-color="blue"/>"##,
            "M0 4H24V24H0Z",
        )
        .as_bytes(),
    )
    .unwrap();
    assert_eq!(normalized(&analysis), Some("elliptical radial gradient"));

    // Stops a ten-thousandth apart, as an editor writes a hard stop, on a 3:1
    // ellipse. The six decimals the group's scale is written with move that
    // change by a millionth of a unit, which no colour step can show.
    let analysis = vdtoolkit::analyze(
        radial_fill(
            r#"cx="4" cy="12" r="1" gradientTransform="translate(12 0) scale(3 1) translate(-4 0)""#,
            r##"<stop offset="0" stop-color="red"/><stop offset=".4999" stop-color="red"/>
            <stop offset=".5" stop-color="blue"/><stop offset="1" stop-color="blue"/>"##,
            "M0 0H24V24H0Z",
        )
        .as_bytes(),
    )
    .unwrap();
    assert_eq!(normalized(&analysis), Some("elliptical radial gradient"));

    // A hard stop moves no colour, but it can move an edge. Shortened to a
    // thousand times its width, this ellipse would paint its first stop's
    // red band, eight units tall, blue.
    let analysis = vdtoolkit::analyze(
        radial_fill(
            r#"cx="-.8" cy="12" r="4000" gradientTransform="scale(10000 1)""#,
            r##"<stop offset="0" stop-color="red"/><stop offset=".001" stop-color="red"/>
            <stop offset=".001" stop-color="blue"/><stop offset="1" stop-color="blue"/>"##,
            "M0 0H24V24H0Z",
        )
        .as_bytes(),
    )
    .unwrap();
    assert_eq!(
        gradient_error(&analysis),
        "radial gradient is too elongated to draw across the path it paints"
    );

    // A strip a hundred million units long and one unit tall. Mapped back
    // around a pivot two hundred million units off, its two rows land on
    // one f32; the strip's length must not excuse the lost row.
    let analysis = vdtoolkit::analyze(
        radial_fill(
            r#"cx="0" cy="2e8" r="4e8" gradientTransform="scale(1 .5)""#,
            RED_TO_BLUE,
            "M0 0H100000000V1H0Z",
        )
        .as_bytes(),
    )
    .unwrap();
    assert_eq!(
        gradient_error(&analysis),
        "gradient geometry is too large or too far from the artwork to express"
    );

    // Rounding the scale to the writer's six decimals pushes a radius at the
    // top of f32 past it.
    let analysis = vdtoolkit::analyze(
        radial_fill(
            r#"cx="0" cy="0" r="3.402823e38" gradientTransform="scale(1 .5000004)""#,
            RED_TO_BLUE,
            "M0 0H24V24H0Z",
        )
        .as_bytes(),
    )
    .unwrap();
    assert_eq!(
        gradient_error(&analysis),
        "gradient geometry is too large or too far from the artwork to express"
    );
}

#[test]
fn optimize_keeps_the_rotation_of_an_ellipse_group() {
    // The group pivots two million units off the canvas. Its rotation of
    // half a thousandth of a degree, rounded to zero, moved the path drawn
    // in it down by seventeen units.
    let mut asset = vdtoolkit::convert(
        radial_fill(
            r#"cx="0" cy="0" r="3000000" gradientTransform="translate(2000000 0) rotate(.00049) scale(1 .0014)""#,
            RED_TO_BLUE,
            "M0 0H24V24H0Z",
        )
        .as_bytes(),
    )
    .unwrap();
    asset.optimize();
    let rgba = asset.render_rgba(24, 24).unwrap();
    assert!(
        rgba.chunks_exact(4).all(|pixel| pixel[3] == 0xFF),
        "{}",
        asset.to_xml()
    );
}

#[test]
fn optimize_keeps_the_scale_of_an_ellipse_group() {
    // The path in an elliptical gradient's group is counter-scaled by the
    // group's scale, here 0.0014. Rounded to 0.001, it shrank the painted
    // rectangle to rows 3.43 to 20.57 of 24.
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><radialGradient id="r" gradientUnits="userSpaceOnUse" cx="12" cy="12" r="10"
            gradientTransform="translate(12 12) scale(1 .0014) translate(-12 -12)">
            <stop offset="0" stop-color="red"/><stop offset="1" stop-color="blue"/>
        </radialGradient></defs>
        <path d="M0 0H24V24H0Z" fill="url(#r)"/>
    </svg>"##;
    let mut asset = vdtoolkit::convert(source).unwrap();
    asset.optimize();
    let rgba = asset.render_rgba(24, 24).unwrap();
    assert!(
        rgba.chunks_exact(4).all(|pixel| pixel[3] == 0xFF),
        "{}",
        asset.to_xml()
    );
}

/// The message of the `VDT003` error that rejected a file.
fn gradient_error(analysis: &vdtoolkit::Analysis) -> &str {
    &analysis
        .diagnostics
        .iter()
        .find(|diagnostic| matches!(diagnostic.code, DiagnosticCode::UnsupportedGradient))
        .unwrap_or_else(|| panic!("no VDT003: {:?}", analysis.diagnostics))
        .message
}

#[test]
fn optimize_keeps_a_gradient_near_the_top_of_f32_finite() {
    // An end point near 1e37 fits in f32, but times 1000 it does not.
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><linearGradient id="g" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="1e16" y2="0"
            gradientTransform="scale(1e21)"><stop stop-color="#f00"/><stop offset="1" stop-color="#00f"/></linearGradient></defs>
        <path d="M0 0H24V24H0Z" fill="url(#g)"/>
    </svg>"##;
    let mut asset = vdtoolkit::convert(source).unwrap();
    asset.optimize();
    let xml = asset.to_xml();
    assert!(attribute(&xml, "endX").is_finite(), "{xml}");
    assert!(!xml.contains("inf"), "{xml}");
}

#[test]
fn an_approximation_warning_does_not_hide_the_error_with_its_code() {
    // The focal point is approximated with a VDT003 warning; the radius then
    // overflows, which is a VDT003 error, and the error is what rejects it.
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><radialGradient id="r" gradientUnits="userSpaceOnUse" cx="0" cy="0" r="3e38" fx="1e38"
            gradientTransform="scale(2)"><stop stop-color="#f00"/><stop offset="1" stop-color="#00f"/></radialGradient></defs>
        <path d="M0 0H24V24H0Z" fill="url(#r)"/>
    </svg>"##;
    let analysis = vdtoolkit::analyze_with_options(source, true).unwrap();
    assert_eq!(analysis.compatibility, Compatibility::Unsupported);
    assert!(
        analysis.diagnostics.iter().any(|diagnostic| {
            matches!(diagnostic.code, DiagnosticCode::UnsupportedGradient)
                && matches!(diagnostic.severity, Severity::Error)
        }),
        "{:?}",
        analysis.diagnostics
    );
}

#[test]
fn rejects_gradients_whose_geometry_leaves_the_range_of_f32() {
    // Nothing a drawable can write places these gradients, and one stop would
    // be a guess, so they are unsupported rather than exact.
    for (name, gradient) in [
        (
            "an ellipse whose group cannot be mapped back",
            r#"<radialGradient id="g" gradientUnits="userSpaceOnUse" cx="0" cy="0" r="1e38" spreadMethod="repeat" gradientTransform="matrix(2 2 -1 1 3e38 0)">"#,
        ),
        (
            "a radius that overflows",
            r#"<radialGradient id="g" gradientUnits="userSpaceOnUse" cx="0" cy="0" r="3e38" gradientTransform="scale(2)">"#,
        ),
        (
            "an elliptical radius that overflows",
            r#"<radialGradient id="g" gradientUnits="userSpaceOnUse" cx="0" cy="0" r="3e38" gradientTransform="scale(2 1.5)">"#,
        ),
        (
            "a centre that overflows",
            r#"<radialGradient id="g" gradientUnits="userSpaceOnUse" cx="3e38" cy="0" r="1" gradientTransform="scale(2)">"#,
        ),
        (
            "a linear axis whose ends are one f32",
            r#"<linearGradient id="g" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="1" y2="0" gradientTransform="translate(1e9)">"#,
        ),
        (
            "a linear axis that overflows",
            r#"<linearGradient id="g" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="1e30" y2="0" gradientTransform="scale(1e20)">"#,
        ),
    ] {
        let end = if gradient.starts_with("<linear") {
            "</linearGradient>"
        } else {
            "</radialGradient>"
        };
        let source = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
<defs>{gradient}<stop offset="0" stop-color="#f00"/><stop offset="1" stop-color="#00f"/>{end}</defs>
<path d="M0 0h24v24H0z" fill="url(#g)"/>
</svg>"##
        );
        let analysis = vdtoolkit::analyze(source.as_bytes()).unwrap();
        assert_eq!(analysis.compatibility, Compatibility::Unsupported, "{name}");
        let [diagnostic] = analysis.diagnostics.as_slice() else {
            panic!(
                "{name}: expected one diagnostic: {:?}",
                analysis.diagnostics
            );
        };
        assert!(
            matches!(diagnostic.code, DiagnosticCode::UnsupportedGradient),
            "{name}"
        );
        assert_eq!(
            diagnostic.message,
            "gradient geometry is too large or too far from the artwork to express",
            "{name}"
        );
    }
}

#[test]
fn radial_radius_stays_positive_without_optimization() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><radialGradient id="r" gradientUnits="userSpaceOnUse" cx="12" cy="12" r="0.0000004">
            <stop stop-color="#fff"/><stop offset="1" stop-color="#000"/></radialGradient></defs>
        <path d="M0 0H24V24H0Z" fill="url(#r)"/>
    </svg>"##;
    let xml = vdtoolkit::convert(source).unwrap().to_xml();
    let radius = attribute(&xml, "gradientRadius");
    assert!(
        radius > 0.0,
        "unoptimized radius must be positive, got {radius}:\n{xml}"
    );
}

#[test]
fn content_bounds_use_the_serialized_gradient_alpha() {
    // Every stop is positive but below 0.5/255, so each item serializes with
    // alpha 00 and the gradient renders nothing.
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><linearGradient id="faint" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="24" y2="0">
            <stop offset="0" stop-color="#000" stop-opacity="0.001"/>
            <stop offset="1" stop-color="#fff" stop-opacity="0.0019"/>
        </linearGradient></defs>
        <path d="M0 0H24V24H0Z" fill="url(#faint)"/>
        <rect x="4" y="6" width="8" height="10" fill="#000"/>
    </svg>"##;
    let asset = vdtoolkit::convert(source).unwrap();
    let xml = asset.to_xml();
    assert!(xml.contains(r##"android:color="#00000000""##), "{xml}");
    assert!(xml.contains(r##"android:color="#00FFFFFF""##), "{xml}");
    let bounds = asset.analysis.metrics.content_bounds.unwrap();
    assert_close(bounds.left, 4.0);
    assert_close(bounds.top, 6.0);
    assert_close(bounds.right, 12.0);
    assert_close(bounds.bottom, 16.0);

    // The first opacity that rounds to alpha 01 counts as painted.
    let barely = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><linearGradient id="g" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="24" y2="0">
            <stop offset="0" stop-color="#000" stop-opacity="0.002"/>
            <stop offset="1" stop-color="#000" stop-opacity="0.002"/>
        </linearGradient></defs>
        <path d="M0 0H24V24H0Z" fill="url(#g)"/>
    </svg>"##;
    let asset = vdtoolkit::convert(barely).unwrap();
    assert!(asset.to_xml().contains(r##"android:color="#01000000""##));
    assert_close(asset.analysis.metrics.content_bounds.unwrap().right, 24.0);
}

#[test]
fn xml_leaves_out_a_stroke_whose_width_prints_as_zero() {
    // Android strokes a path whenever its stroke color is not transparent, and
    // Skia draws a width of zero as a hairline, one pixel wide, where the SVG
    // draws nothing. A stroke `optimize` rounds to zero, or that SVG already
    // gives a width of zero, must not reach the drawable.
    let drawing = |strokes: bool| {
        let (thin, zero, gradient) = if strokes {
            (
                r##" stroke="#FF0000" stroke-width="0.0004""##,
                r##" stroke="#00FF00" stroke-width="0""##,
                r##" stroke="url(#g)" stroke-width="0.0004""##,
            )
        } else {
            ("", "", "")
        };
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">
            <defs><linearGradient id="g" gradientUnits="userSpaceOnUse" x1="2" y1="0" x2="22" y2="0">
                <stop offset="0" stop-color="#000"/><stop offset="1" stop-color="#FFF"/>
            </linearGradient></defs>
            <path d="M2 2L22 22" fill="#123456"{thin}/>
            <path d="M2 22L22 2" fill="#654321"{zero}/>
            <path d="M2 12H22" fill="none"{gradient}/>
        </svg>"##
        )
        .into_bytes()
    };
    let mut asset = vdtoolkit::convert(&drawing(true)).unwrap();
    let plain = asset.to_xml();
    assert!(plain.contains(r#"android:strokeWidth="0.0004""#), "{plain}");
    assert!(
        plain.contains(r#"<aapt:attr name="android:strokeColor">"#),
        "{plain}"
    );
    assert!(!plain.contains("#00FF00"), "{plain}");

    asset.optimize();
    let optimized = asset.to_xml();
    for absent in ["android:strokeWidth", "android:strokeColor", "aapt"] {
        assert!(!optimized.contains(absent), "{optimized}");
    }
    let mut unstroked = vdtoolkit::convert(&drawing(false)).unwrap();
    unstroked.optimize();
    assert!(
        asset.render_rgba(48, 48).unwrap() == unstroked.render_rgba(48, 48).unwrap(),
        "the preview draws no hairline for a stroke the drawable leaves out"
    );
    for fill in ["#123456", "#654321"] {
        assert!(
            optimized.contains(&format!(r#"android:fillColor="{fill}""#)),
            "the fill stays:\n{optimized}"
        );
    }
}

#[test]
fn content_bounds_use_the_serialized_path_alpha_and_stroke_width() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <path d="M0 0H24V24H0Z" fill="#000" fill-opacity="0.0000004"/>
        <path d="M0 0H24V24H0Z" fill="none" stroke="#000" stroke-width="4" stroke-opacity="0.0000004"/>
        <path d="M0 0H24V24H0Z" fill="none" stroke="#000" stroke-width="0.0000004"/>
        <rect x="4" y="6" width="8" height="10" fill="#000"/>
    </svg>"##;
    let asset = vdtoolkit::convert(source).unwrap();
    let xml = asset.to_xml();
    assert!(xml.contains(r#"android:fillAlpha="0""#), "{xml}");
    assert!(xml.contains(r#"android:strokeAlpha="0""#), "{xml}");
    assert!(!xml.contains(r#"android:strokeWidth="0""#), "{xml}");
    let bounds = asset.analysis.metrics.content_bounds.unwrap();
    assert_close(bounds.left, 4.0);
    assert_close(bounds.top, 6.0);
    assert_close(bounds.right, 12.0);
    assert_close(bounds.bottom, 16.0);

    // The smallest alpha the writer keeps nonzero still counts as painted.
    let faint = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <path d="M0 0H24V24H0Z" fill="#000" fill-opacity="0.000001"/>
    </svg>"##;
    let asset = vdtoolkit::convert(faint).unwrap();
    assert!(asset.to_xml().contains(r#"android:fillAlpha="0.000001""#));
    assert_close(asset.analysis.metrics.content_bounds.unwrap().right, 24.0);
}

const LARGE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="480" height="320">
    <path d="M0 0H480V320Z" fill="#123456"/>
</svg>"##;

#[test]
fn large_drawables_warn_without_changing_compatibility() {
    let asset = vdtoolkit::convert(LARGE).unwrap();
    assert_eq!(asset.analysis.compatibility, Compatibility::Exact);
    let [warning] = asset.analysis.diagnostics.as_slice() else {
        panic!("expected one diagnostic: {:?}", asset.analysis.diagnostics);
    };
    assert_eq!(
        warning.code.as_str(),
        DiagnosticCode::LargeDimensions.as_str()
    );
    assert!(matches!(warning.severity, Severity::Warning));
    assert!(warning.message.contains("480×320dp"));

    let at_limit = br##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="200">
        <path d="M0 0H200V200Z" fill="#123456"/>
    </svg>"##;
    assert!(
        vdtoolkit::convert(at_limit)
            .unwrap()
            .analysis
            .diagnostics
            .is_empty()
    );
}

#[test]
fn fits_adaptive_layers_by_uniform_scale_and_centering() {
    let source =
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="12" viewBox="0 0 24 12">
        <defs><radialGradient id="g" cx="12" cy="6" r="6" gradientUnits="userSpaceOnUse">
            <stop offset="0" stop-color="#FFF"/><stop offset="1" stop-color="#000"/>
        </radialGradient></defs>
        <path d="M0 0H24V12H0Z" fill="url(#g)" stroke="#123456" stroke-width="2"/>
    </svg>"##;

    let mut asset = vdtoolkit::convert(source).unwrap();
    let api = asset.analysis.minimum_api;
    asset
        .fit_adaptive_layer(vdtoolkit::Fit::contain(vdtoolkit::ADAPTIVE_ICON_SAFE_ZONE))
        .unwrap();
    let xml = asset.to_xml();

    // 24 wide fits into 66: scale 2.75, offset (21, 37.5).
    assert!(xml.contains("android:width=\"108dp\""));
    assert!(xml.contains("android:viewportHeight=\"108\""));
    assert!(xml.contains("android:pathData=\"M21,37.5 L87,37.5 L87,70.5 L21,70.5 Z\""));
    assert!(xml.contains("android:strokeWidth=\"5.5\""));
    assert!(xml.contains("android:centerX=\"54\""));
    assert!(xml.contains("android:centerY=\"54\""));
    assert!(xml.contains("android:gradientRadius=\"16.5\""));
    assert_eq!(asset.analysis.minimum_api, api);
    let metrics = &asset.analysis.metrics;
    assert_eq!(metrics.viewport_width, 108.0);
    // Bounds are clamped to the source viewport before being moved.
    let bounds = metrics.content_bounds.unwrap();
    assert_eq!((bounds.left, bounds.top), (21.0, 37.5));
    assert_eq!((bounds.right, bounds.bottom), (87.0, 70.5));
    assert_eq!(asset.estimated_xml_bytes(), xml.len());

    assert!(matches!(
        asset.fit_adaptive_layer(vdtoolkit::Fit::contain(0.0)),
        Err(Error::InvalidInput(_))
    ));
    assert!(matches!(
        asset.fit_adaptive_layer(vdtoolkit::Fit::contain(109.0)),
        Err(Error::InvalidInput(_))
    ));
}

#[test]
fn fitting_an_adaptive_layer_drops_the_large_dimensions_warning() {
    let mut asset = vdtoolkit::convert(LARGE).unwrap();
    assert_eq!(asset.analysis.diagnostics.len(), 1);
    asset
        .fit_adaptive_layer(vdtoolkit::Fit::contain(vdtoolkit::ADAPTIVE_ICON_SIZE))
        .unwrap();
    assert!(asset.analysis.diagnostics.is_empty());
    assert_eq!(asset.analysis.metrics.width, 108.0);
}

#[test]
fn measures_how_far_a_foreground_reaches_from_the_centre() {
    // A launcher mask is a circle, so what matters is distance from the
    // centre, not a bounding box: the corners of a box sit further out than
    // the artwork inside it.
    let square = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M2 2H22V22H2Z" fill="#000"/></svg>"##;
    let round = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><circle cx="12" cy="12" r="12" fill="#000"/></svg>"##;
    let reach = |svg: &[u8], fit: f32| {
        let mut asset = vdtoolkit::convert(svg).unwrap();
        asset
            .fit_adaptive_layer(vdtoolkit::Fit::contain(fit))
            .unwrap();
        asset.painted_reach().unwrap()
    };

    // The same fit, two shapes: the square's corners reach much further.
    let square_66 = reach(square, 66.0);
    let round_66 = reach(round, 66.0);
    assert!((square_66 - 38.9).abs() < 0.3, "{square_66}");
    assert!((round_66 - 33.0).abs() < 0.3, "{round_66}");
    assert!(round_66 < vdtoolkit::ADAPTIVE_ICON_MASK_RADIUS);
    assert!(square_66 > vdtoolkit::ADAPTIVE_ICON_MASK_RADIUS);

    let codes = |svg: &[u8], fit: f32| -> Vec<(String, String)> {
        let mut asset = vdtoolkit::convert(svg).unwrap();
        asset
            .to_icon(
                vdtoolkit::IconKind::AdaptiveForeground,
                vdtoolkit::Fit::contain(fit),
            )
            .unwrap();
        asset
            .analysis
            .diagnostics
            .iter()
            .filter(|d| d.code.as_str() == "VDT019")
            .map(|d| {
                (
                    format!("{:?}", d.severity),
                    d.suggestion.clone().unwrap_or_default(),
                )
            })
            .collect()
    };

    // A round logo filling the 66dp box is fine, and is exactly the false
    // positive a bounding-box test against the circle would have produced.
    assert!(codes(round, 66.0).is_empty());
    // A square one at the same fit is clipped, and the remedy names the fit
    // that would bring it inside the circle.
    let square_finding = codes(square, 66.0);
    assert_eq!(square_finding.len(), 1);
    assert_eq!(square_finding[0].0, "Warning");
    assert!(
        square_finding[0]
            .1
            .contains("--fit 57 or smaller; --fit 44 leaves"),
        "{}",
        square_finding[0].1
    );
    // Taking that advice clears it, and it is the largest fit that does: the
    // finding tolerates half a dp of antialiasing, so a suggestion aimed at
    // exactly 33dp would undersell the fit by one.
    assert!(codes(square, 57.0).is_empty());
    assert!(!codes(square, 58.0).is_empty());

    // Inside the circle there is no finding, but the layer still reports how
    // far it reaches, the fit that would reach the limit, and a smaller
    // recommended fit that leaves room.
    let zone = |svg: &[u8], fit: f32| {
        let mut asset = vdtoolkit::convert(svg).unwrap();
        asset
            .to_icon(
                vdtoolkit::IconKind::AdaptiveForeground,
                vdtoolkit::Fit::contain(fit),
            )
            .unwrap();
        asset.analysis.safe_zone.expect("painted foreground")
    };
    let small = zone(square, 40.0);
    assert!(codes(square, 40.0).is_empty());
    assert!((small.reach - 23.6).abs() < 0.3, "{small:?}");
    assert!(
        (small.margin + small.reach - 33.0).abs() < 1e-4,
        "{small:?}"
    );
    assert_eq!(small.max_fit, Some(57.0));
    assert_eq!(small.recommended_fit, Some(44.0));
    assert_eq!(small.recommended_reach, 26.0);
    // The recommendation is measured too: its reach is within 26dp, one more
    // dp is not.
    assert!(reach(square, 44.0) <= 26.0);
    assert!(reach(square, 45.0) > 26.0);
    // The advice does not depend on the fit it was measured at.
    assert_eq!(zone(square, 66.0).max_fit, Some(57.0));
    // The fit clips paint past the viewBox, so through the CLI the content
    // always shrinks into the circle. A library region fit centred on the
    // viewBox's bottom-right corner is what can keep it out. Scaling half a
    // viewBox unit into the square covers the layer at every fit, so there
    // is no fit to suggest, rather than a fit of 1 that fails too.
    let corner = |units: f32| {
        let at = |unit: f32| 53.5 + unit / 24.0;
        let full = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect width="24" height="24"/></svg>"##;
        let mut asset = vdtoolkit::convert(full).unwrap();
        let region = vdtoolkit::Bounds {
            left: at(24.0 - units),
            top: at(24.0 - units),
            right: at(24.0),
            bottom: at(24.0),
        };
        let fit = vdtoolkit::Fit {
            to: vdtoolkit::FitTo::Region(region),
            ..vdtoolkit::Fit::contain(1.0)
        };
        asset
            .to_icon(vdtoolkit::IconKind::AdaptiveForeground, fit)
            .unwrap();
        asset
    };
    let flooded = corner(0.5);
    let nothing = flooded.analysis.safe_zone.unwrap();
    assert_eq!((nothing.max_fit, nothing.recommended_fit), (None, None));
    let finding = flooded
        .analysis
        .diagnostics
        .iter()
        .find(|d| d.code.as_str() == "VDT019")
        .unwrap();
    assert!(
        finding
            .suggestion
            .as_deref()
            .unwrap()
            .starts_with("No --fit"),
        "{finding:?}"
    );
    // A slightly larger region puts the content about 31.6dp out at --fit 1:
    // inside VDT019's limit, past the recommendation's 26dp, and past both
    // at --fit 2, so the ceiling stands alone.
    let lone = corner(1.05).analysis.safe_zone.unwrap();
    assert!((30.5..32.5).contains(&lone.reach), "{lone:?}");
    assert_eq!((lone.max_fit, lone.recommended_fit), (Some(1.0), None));

    // Placing the layer again invalidates what was measured at the old fit.
    let mut asset = vdtoolkit::convert(square).unwrap();
    let foreground = vdtoolkit::IconKind::AdaptiveForeground;
    asset
        .to_icon(foreground, vdtoolkit::Fit::contain(66.0))
        .unwrap();
    assert!(!asset.analysis.diagnostics.is_empty());
    // The layer is already 108dp, so this halves it: the art lands at about
    // 33dp across, well inside, yet nothing is re-measured.
    asset
        .fit_adaptive_layer(vdtoolkit::Fit::contain(54.0))
        .unwrap();
    assert!(asset.analysis.safe_zone.is_none());
    assert!(asset.analysis.diagnostics.is_empty());
    assert_eq!(zone(round, 66.0).max_fit, Some(66.0));

    // Between the mask and the safe zone the finding is a note, not a warning:
    // a circular mask still shows it, another mask may not.
    let note = codes(square, 61.0);
    assert_eq!(note.len(), 1);
    assert_eq!(note[0].0, "Info");

    // Nothing painted, nothing to measure.
    let blank = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"></svg>"##;
    let mut empty = vdtoolkit::convert(blank).unwrap();
    empty
        .fit_adaptive_layer(vdtoolkit::Fit::contain(66.0))
        .unwrap();
    assert!(empty.painted_reach().is_none());
}

#[test]
fn fitted_layers_keep_the_svg_clip_at_the_viewbox() {
    // A browser clips an SVG at its viewBox, so paint past it never shows;
    // a fit that puts the viewBox inside a larger layer must not reveal it.
    let fitted = |content: &str, view_box: &str, fit: f32| {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{view_box}">{content}</svg>"#
        );
        let mut asset = vdtoolkit::convert(svg.as_bytes()).unwrap();
        asset
            .to_icon(
                vdtoolkit::IconKind::AdaptiveForeground,
                vdtoolkit::Fit::contain(fit),
            )
            .unwrap();
        asset
    };
    // The first painted column and row at `pixels` per 108dp edge.
    let first_painted = |asset: &vdtoolkit::Asset, pixels: usize| {
        let rgba = asset.render_rgba(pixels as u32, pixels as u32).unwrap();
        let painted: Vec<(usize, usize)> = (0..pixels * pixels)
            .filter(|index| rgba[index * 4 + 3] > 0)
            .map(|index| (index % pixels, index / pixels))
            .collect();
        (
            painted.iter().map(|&(x, _)| x).min().unwrap(),
            painted.iter().map(|&(_, y)| y).min().unwrap(),
        )
    };
    let view_box = "30 27.5 50 50";

    // At 52dp the viewBox lands on 28..80dp of the layer. The stroke's top
    // sits at y=27, half a unit above the viewBox.
    let circle = fitted(
        r##"<circle cx="71" cy="33" r="4.5" stroke-width="3" stroke="#000" fill="none"/>"##,
        view_box,
        52.0,
    );
    assert_eq!(first_painted(&circle, 108).1, 28);
    // A round cap reaches x=29, one unit left of the viewBox.
    let cap = fitted(
        r##"<path d="M31 60H50" stroke="#000" stroke-width="4" stroke-linecap="round"/>"##,
        view_box,
        52.0,
    );
    assert_eq!(first_painted(&cap, 108).0, 28);
    // Overflow of a fifth of a dp still paints most of a pixel at 4px per
    // dp, where the viewBox starts at pixel 108.
    let shallow = fitted(
        r##"<rect x="-0.4" y="40" width="20" height="20" fill="#000"/>"##,
        "0 0 108 108",
        54.0,
    );
    assert_eq!(first_painted(&shallow, 432).0, 108);
    // A fit that leaves a strip narrower than a pixel still shows paint
    // there, so it still takes the clip.
    let bleed = r##"<rect x="-10" y="-10" width="128" height="128" fill="#000"/>"##;
    let narrow = fitted(bleed, "0 0 108 108", 107.8);
    assert_eq!(narrow.analysis.metrics.clip_paths, 1);
    // At 10px per dp the viewBox starts at pixel 1.
    assert_eq!(first_painted(&narrow, 1080), (1, 1));
    // Paint is measured, not sampled: the gradient paints only a tenth of a
    // dp at 26.5dp, between the pixel centres of a 432px render, but its
    // shape crosses the edge, so it takes the clip. A tiny fit costs no more
    // than a large one.
    let band = r##"<defs><linearGradient id="b" gradientUnits="userSpaceOnUse" x1="-2" x2="0">
        <stop offset="0.45" stop-opacity="0"/><stop offset="0.5"/><stop offset="0.55" stop-opacity="0"/>
        </linearGradient></defs><rect x="-2" y="40" width="22" height="20" fill="url(#b)"/>"##;
    assert_eq!(
        fitted(band, "0 0 108 108", 54.0)
            .analysis
            .metrics
            .clip_paths,
        1
    );
    assert_eq!(
        fitted(
            r##"<rect x="-1e5" y="-1e5" width="2e5" height="2e5" fill="#000"/>"##,
            "0 0 108 108",
            0.005
        )
        .analysis
        .metrics
        .clip_paths,
        1
    );
    // Paint past the canvas is hidden by the canvas, so a sliver of it
    // beside the viewBox needs no clip.
    let sliver = fitted(
        r##"<rect x="-0.24" y="40" width="0.13" height="20" fill="#000"/>
        <rect x="10" y="10" width="20" height="20" fill="#000"/>"##,
        "0 0 108 108",
        107.8,
    );
    assert_eq!(sliver.analysis.metrics.clip_paths, 0);
    // Nor does paint that ends exactly at the canvas edge.
    let touching = fitted(
        r##"<rect x="-64" y="40" width="10" height="20" fill="#000"/>
        <rect x="10" y="10" width="20" height="20" fill="#000"/>"##,
        "0 0 108 108",
        54.0,
    );
    assert_eq!(touching.analysis.metrics.clip_paths, 0);
    // A background letterboxed inside the layer used to fill it with paint
    // from past its viewport; clipped, it leaves the gaps VDT020 reports.
    let mut letterboxed = vdtoolkit::convert(
        br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 24">
        <rect x="-40" y="-40" width="128" height="104" fill="#000"/></svg>"##,
    )
    .unwrap();
    letterboxed
        .to_icon(
            vdtoolkit::IconKind::AdaptiveBackground,
            vdtoolkit::Fit::contain(108.0),
        )
        .unwrap();
    assert!(
        letterboxed
            .analysis
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code.as_str() == "VDT020")
    );
    // A dash's square cap reaches past the viewBox where the solid stroke,
    // beveled at the corner, would not, so dashes are measured as drawn.
    let mut dashed = vdtoolkit::convert_draw(
        br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 80 80">
        <path d="M20 24L40 4L60 24" fill="none" stroke="#000" stroke-width="10"
            stroke-linejoin="bevel" stroke-linecap="square" stroke-dasharray="27 100"/></svg>"##,
    )
    .unwrap();
    dashed
        .fit_adaptive_layer(vdtoolkit::Fit::contain(52.0))
        .unwrap();
    assert_eq!(dashed.analysis.metrics.clip_paths, 1);
    assert_eq!(first_painted(&dashed, 108).1, 28);
    // A cover fit below the canvas insets only the shorter side: at 72dp a
    // 2:1 viewBox spans the whole width and rows 18..90, so paint above it
    // is clipped at row 18 while the canvas crops the sides.
    let cover = {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 24">
            <rect x="-4" y="-2" width="56" height="10" fill="#000"/></svg>"##;
        let mut asset = vdtoolkit::convert(svg).unwrap();
        asset
            .fit_adaptive_layer(vdtoolkit::Fit::cover(72.0))
            .unwrap();
        asset
    };
    assert_eq!(cover.analysis.metrics.clip_paths, 1);
    assert_eq!(first_painted(&cover, 108), (0, 18));
    // Over a solid background the legacy icon folds the foreground's clip
    // into its keyline circle, so it keeps the single clip API 21 draws.
    let background = vdtoolkit::Asset::solid_adaptive_layer("#3DDC84").unwrap();
    let legacy = vdtoolkit::Asset::legacy_launcher_icon(&background, &circle);
    assert_eq!(legacy.analysis.minimum_api, Some(21));
    assert_eq!(legacy.to_xml().matches("<clip-path").count(), 1);
    assert_eq!(legacy.analysis.metrics.clip_paths, 1);
    let written = |xml: &str| {
        xml.split("android:pathData=\"")
            .skip(1)
            .map(|rest| {
                rest[..rest.find('"').unwrap()]
                    .chars()
                    .filter(char::is_ascii_alphabetic)
                    .count()
            })
            .sum::<usize>()
    };
    assert_eq!(
        legacy.analysis.metrics.path_commands,
        written(&legacy.to_xml())
    );
    // Both Kotlin writers need a clip before everything it scopes, which the
    // fold keeps by putting the clip and the foreground in a group.
    assert!(legacy.to_kotlin("Legacy", None).contains("clipPathData"));
    assert!(legacy.to_draw_kotlin("Legacy", None).contains("clipPath"));
    // The fold's group is counted with the layers' own.
    assert_eq!(
        legacy.analysis.metrics.groups,
        background.analysis.metrics.groups + circle.analysis.metrics.groups + 1
    );
    // Over a background of more than one color the keyline must clip both
    // layers, so the foreground's clip is a second one, which needs API 24.
    let mut striped = vdtoolkit::convert(
        br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 2 2">
        <rect width="1" height="2" fill="#000"/><rect x="1" width="1" height="2" fill="#fff"/></svg>"##,
    )
    .unwrap();
    striped
        .fit_adaptive_layer(vdtoolkit::Fit::cover(108.0))
        .unwrap();
    let legacy = vdtoolkit::Asset::legacy_launcher_icon(&striped, &circle);
    assert_eq!(legacy.analysis.minimum_api, Some(24));
    // A notification icon fitted inside its canvas keeps the clip too: at
    // 20dp the viewBox lands on 2..22dp, pixels 8..88 at 4px per dp.
    let mut notification = vdtoolkit::convert(
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 108 108">{bleed}</svg>"#)
            .as_bytes(),
    )
    .unwrap();
    notification
        .to_icon(
            vdtoolkit::IconKind::Notification,
            vdtoolkit::Fit::contain(20.0),
        )
        .unwrap();
    assert_eq!(first_painted(&notification, 96), (8, 8));

    // A clip of the artwork's own that already hides the overflow needs no
    // second one, so the layer keeps API 21, and transparent paint across
    // the edge does not count.
    let clip = |rect: &str| {
        format!(
            r##"<defs><clipPath id="c"><rect {rect}/></clipPath></defs>
            <g clip-path="url(#c)"><circle cx="30" cy="50" r="6" fill="#000"/></g>
            <rect x="25" y="70" width="10" height="5" fill="#000" fill-opacity="0"/>"##
        )
    };
    let hidden = fitted(
        &clip(r#"x="30" y="27.5" width="50" height="50""#),
        view_box,
        52.0,
    );
    assert_eq!(hidden.analysis.metrics.clip_paths, 1);
    assert_eq!(hidden.analysis.minimum_api, Some(21));
    // The same holds when the overflow is one subpath of a path whose other
    // subpath stays inside.
    let subpath = fitted(
        r##"<defs><clipPath id="c"><rect x="-20" width="120" height="50"/></clipPath></defs>
        <path clip-path="url(#c)" d="M10 10H20V20H10Z M-20 60H-10V70H-20Z" fill="#000"/>"##,
        "0 0 100 100",
        52.0,
    );
    assert_eq!(subpath.analysis.metrics.clip_paths, 1);
    assert_eq!(subpath.analysis.minimum_api, Some(21));
    // Clipped paint is what VDT019 measures. At 66dp the middle of the top
    // edge is 33dp from the centre, inside the safe zone, but the dot over it
    // reaches 35.75dp until the viewBox clips it.
    let dot = fitted(
        r##"<circle cx="12" cy="0" r="1" fill="#000"/>"##,
        "0 0 24 24",
        66.0,
    );
    assert!(
        dot.analysis
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code.as_str() != "VDT019"),
        "{:?}",
        dot.analysis.diagnostics
    );
    // One that does not hide it, and cuts the circle at its centre instead,
    // takes the viewBox clip beside it, which keeps both cuts. Two clips need
    // API 24, which the fit reports.
    let cut = clip(r#"x="20" y="27.5" width="60" height="22.5""#);
    let shown = fitted(&cut, view_box, 52.0);
    assert_eq!(first_painted(&shown, 108).0, 28);
    let rgba = shown.render_rgba(108, 108).unwrap();
    let last_row = (0..108 * 108)
        .filter(|index| rgba[index * 4 + 3] > 0)
        .map(|index| index / 108)
        .max();
    assert_eq!(last_row, Some(51));
    assert_eq!(shown.to_xml().matches("<clip-path").count(), 2);
    assert_eq!(shown.analysis.metrics.clip_paths, 2);
    let source =
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{view_box}">{cut}</svg>"#);
    let unfitted = vdtoolkit::convert(source.as_bytes()).unwrap();
    assert_eq!(
        shown.analysis.metrics.path_commands,
        unfitted.analysis.metrics.path_commands + 5
    );
    // The viewBox clip goes beside the artwork's own clip, with no group
    // around the artwork, so the groups counted are the groups written.
    assert_eq!(
        shown.analysis.metrics.groups,
        unfitted.analysis.metrics.groups
    );
    assert_eq!(
        shown.to_xml().matches("<group").count(),
        unfitted.to_xml().matches("<group").count()
    );
    assert_eq!(shown.analysis.minimum_api, Some(24));
    assert!(
        shown
            .analysis
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code.as_str() == "VDT004")
    );
    // A notification icon fitted inside its canvas takes the same clip, and
    // the same API.
    let mut notification = vdtoolkit::convert(source.as_bytes()).unwrap();
    notification
        .to_icon(
            vdtoolkit::IconKind::Notification,
            vdtoolkit::Fit::contain(20.0),
        )
        .unwrap();
    assert_eq!(notification.analysis.metrics.clip_paths, 2);
    assert_eq!(notification.analysis.minimum_api, Some(24));
}

#[test]
fn detects_backgrounds_that_do_not_fill_the_layer() {
    let fitted = |svg: &str| {
        let mut asset = vdtoolkit::convert(svg.as_bytes()).unwrap();
        asset
            .fit_adaptive_layer(vdtoolkit::Fit::contain(vdtoolkit::ADAPTIVE_ICON_SIZE))
            .unwrap();
        asset
    };
    let svg = |size: &str, content: &str| {
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" {size}>{content}</svg>"#)
    };

    // Full bleed fills the layer at any square size, including overscan.
    assert!(
        fitted(&svg(
            r#"width="24" height="24""#,
            r##"<rect width="24" height="24" fill="#3DDC84"/>"##
        ))
        .fills_adaptive_layer()
    );
    assert!(
        fitted(&svg(
            r#"width="48" height="48""#,
            r##"<rect x="-10" y="-10" width="68" height="68" fill="#3DDC84"/>"##
        ))
        .fills_adaptive_layer()
    );

    // Full bleed 16:9 artwork is letterboxed into a band.
    let wide = fitted(&svg(
        r#"width="160" height="90""#,
        r##"<rect width="160" height="90" fill="#3DDC84"/>"##,
    ));
    assert!(!wide.fills_adaptive_layer());
    let bounds = wide.analysis.metrics.content_bounds.unwrap();
    for (actual, expected) in [
        (bounds.left, 0.0),
        (bounds.right, 108.0),
        (bounds.top, 23.625),
        (bounds.bottom, 84.375),
    ] {
        assert!((actual - expected).abs() < 1e-3, "{bounds:?}");
    }

    // Full-bleed paint under an inset clip, and a hole, are not filling
    // either, even though their bounding boxes reach every edge.
    assert!(
        !fitted(&svg(
            r#"width="108" height="108""#,
            r##"<defs><clipPath id="c"><rect x="4" y="4" width="100" height="100"/></clipPath></defs>
                <rect width="108" height="108" fill="#3DDC84" clip-path="url(#c)"/>"##
        ))
        .fills_adaptive_layer()
    );
    assert!(
        !fitted(&svg(
            r#"width="108" height="108""#,
            r##"<path d="M0 0H108V108H0Z M40 40H68V68H40Z" fill="#3DDC84" fill-rule="evenodd"/>"##
        ))
        .fills_adaptive_layer()
    );
    // Semi-transparent paint still covers; only unpainted pixels count.
    assert!(
        fitted(&svg(
            r#"width="108" height="108""#,
            r##"<rect width="108" height="108" fill="#3DDC84" fill-opacity=".4"/>"##
        ))
        .fills_adaptive_layer()
    );

    // Inset content, and a background that paints nothing.
    assert!(
        !fitted(&svg(
            r#"width="108" height="108""#,
            r##"<rect x="4" width="104" height="108" fill="#3DDC84"/>"##
        ))
        .fills_adaptive_layer()
    );
    assert!(
        !fitted(&svg(
            r#"width="108" height="108""#,
            r#"<rect width="108" height="108" fill="none"/>"#
        ))
        .fills_adaptive_layer()
    );
}

#[test]
fn fits_full_bleed_gradient_backgrounds() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48">
        <defs><linearGradient id="g" x1="0" y1="0" x2="24" y2="12"
                gradientUnits="userSpaceOnUse" spreadMethod="reflect">
            <stop offset="0" stop-color="#1267D6"/>
            <stop offset=".5" stop-color="#E37A19" stop-opacity=".6"/>
            <stop offset="1" stop-color="#159A55"/>
        </linearGradient></defs>
        <rect width="48" height="48" fill="url(#g)"/>
    </svg>"##;

    let mut asset = vdtoolkit::convert(source).unwrap();
    asset
        .fit_adaptive_layer(vdtoolkit::Fit::contain(vdtoolkit::ADAPTIVE_ICON_SIZE))
        .unwrap();
    assert!(asset.fills_adaptive_layer());
    assert_eq!(asset.analysis.minimum_api, Some(24));
    let xml = asset.to_xml();

    // Scale 2.25 with no offset: the axis (0,0)-(24,12) becomes (0,0)-(54,27).
    assert!(xml.contains("android:pathData=\"M0,0 L108,0 L108,108 L0,108 Z\""));
    assert!(xml.contains("android:tileMode=\"mirror\""));
    let attribute = |name: &str| -> f32 {
        let key = format!("android:{name}=\"");
        let start = xml.find(&key).unwrap_or_else(|| panic!("{name}\n{xml}")) + key.len();
        xml[start..start + xml[start..].find('"').unwrap()]
            .parse()
            .unwrap()
    };
    for (name, expected) in [
        ("startX", 0.0),
        ("startY", 0.0),
        ("endX", 54.0),
        ("endY", 27.0),
    ] {
        assert!((attribute(name) - expected).abs() < 1e-4, "{name}\n{xml}");
    }
    assert!(xml.contains("<item android:offset=\"0.5\" android:color=\"#99E37A19\"/>"));
}

#[test]
fn cli_adaptive_places_a_raster_foreground_and_judges_it_as_a_foreground() {
    let temp = tempfile::tempdir().unwrap();
    let res = temp.path().join("res");

    // Circles of known radius on a 432px layer: the 66dp safe zone is the
    // middle 264px, so r=120 sits inside it and r=200 runs past it.
    let disc = |radius: f32, alpha: u8| {
        let size = 432u32;
        let mut pixels = vec![0u8; (size * size * 4) as usize];
        let center = size as f32 / 2.0;
        for y in 0..size {
            for x in 0..size {
                let (dx, dy) = (x as f32 + 0.5 - center, y as f32 + 0.5 - center);
                if dx * dx + dy * dy <= radius * radius {
                    let at = ((y * size + x) * 4) as usize;
                    pixels[at..at + 4].copy_from_slice(&[0xFF, 0xFF, 0xFF, alpha]);
                }
            }
        }
        let mut out = Vec::new();
        image_webp::WebPEncoder::new(std::io::Cursor::new(&mut out))
            .encode(&pixels, size, size, image_webp::ColorType::Rgba8)
            .unwrap();
        out
    };
    let write = |name: &str, bytes: &[u8]| {
        let path = temp.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    };
    let inside = write("inside.webp", &disc(120.0, 0xFF));
    let outside = write("outside.webp", &disc(200.0, 0xFF));
    let opaque = write("opaque.webp", &disc(1000.0, 0xFF));
    let empty = write("empty.webp", &disc(0.0, 0xFF));

    let run = |args: &[&str], out: &std::path::Path| {
        Command::new(env!("CARGO_BIN_EXE_vdt"))
            .arg("adaptive")
            .args(args)
            .args(["--background-color", "#3DDC84", "-o"])
            .arg(out)
            .output()
            .unwrap()
    };
    let codes = |output: &std::process::Output| -> Vec<String> {
        String::from_utf8(output.stderr.clone())
            .unwrap()
            .lines()
            .filter_map(|line| line.split_whitespace().find(|word| word.starts_with("VDT")))
            .map(str::to_owned)
            .collect()
    };

    // Artwork inside the safe zone, with transparency around it, is what a
    // foreground should be.
    let output = run(&["--foreground-image", inside.to_str().unwrap()], &res);
    assert!(output.status.success(), "{output:?}");
    assert!(codes(&output).is_empty(), "{:?}", codes(&output));
    let icon = fs::read_to_string(res.join("mipmap-anydpi-v26/ic_launcher.xml")).unwrap();
    assert!(
        icon.contains("<foreground android:drawable=\"@mipmap/ic_launcher_foreground\"/>"),
        "{icon}"
    );
    assert_eq!(
        fs::read(res.join("mipmap-nodpi/ic_launcher_foreground.webp")).unwrap(),
        fs::read(&inside).unwrap()
    );
    assert!(
        !res.join("drawable-anydpi/ic_launcher_foreground.xml")
            .exists()
    );

    // A foreground is judged the opposite way round to a background.
    assert_eq!(
        codes(&run(
            &["--foreground-image", outside.to_str().unwrap()],
            &temp.path().join("a")
        )),
        ["VDT019"]
    );
    assert_eq!(
        codes(&run(
            &["--foreground-image", opaque.to_str().unwrap()],
            &temp.path().join("b")
        )),
        ["VDT026"]
    );
    assert_eq!(
        codes(&run(
            &["--foreground-image", empty.to_str().unwrap()],
            &temp.path().join("c")
        )),
        ["VDT018"]
    );

    // A JPEG has no alpha, so as a foreground it would hide the background.
    let jpeg = write("fg.jpg", include_bytes!("fixtures/background_square.jpg"));
    let output = run(
        &["--foreground-image", jpeg.to_str().unwrap()],
        &temp.path().join("d"),
    );
    assert!(!output.status.success());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("a JPEG has no alpha channel"),
    );

    // --fit places vector artwork; there is none to place here.
    let output = run(
        &[
            "--foreground-image",
            inside.to_str().unwrap(),
            "--fit",
            "66",
        ],
        &temp.path().join("e"),
    );
    assert!(!output.status.success());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("--fit places vector artwork"),
    );
    let output = run(
        &[
            "--foreground-image",
            inside.to_str().unwrap(),
            "--fit-to",
            "content",
        ],
        &temp.path().join("e2"),
    );
    assert!(!output.status.success());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("--fit-to places vector artwork"),
    );

    // ...but it still applies when a vector monochrome layer is also given.
    let svg = temp.path().join("mono.svg");
    fs::write(
        &svg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M12 7L7 17h10z"/></svg>"##,
    )
    .unwrap();
    let output = run(
        &[
            "--foreground-image",
            inside.to_str().unwrap(),
            "--monochrome",
            svg.to_str().unwrap(),
            "--fit",
            "66",
        ],
        &temp.path().join("f"),
    );
    assert!(output.status.success(), "{output:?}");

    // A raster monochrome follows the foreground rules and lands beside it.
    let mono = temp.path().join("g");
    let output = run(
        &[
            "--foreground-image",
            inside.to_str().unwrap(),
            "--monochrome-image",
            outside.to_str().unwrap(),
        ],
        &mono,
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(codes(&output), ["VDT019"]);
    assert!(
        mono.join("mipmap-nodpi/ic_launcher_monochrome.webp")
            .is_file()
    );
    let icon = fs::read_to_string(mono.join("mipmap-anydpi-v26/ic_launcher.xml")).unwrap();
    assert!(
        icon.contains("<monochrome android:drawable=\"@mipmap/ic_launcher_monochrome\"/>"),
        "{icon}"
    );

    // A bitmap cannot be composed into the legacy vector icon.
    let output = run(
        &["--foreground-image", inside.to_str().unwrap(), "--legacy"],
        &temp.path().join("h"),
    );
    assert!(!output.status.success());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("--legacy composes the foreground into a vector icon"),
    );
}

#[test]
fn cli_adaptive_never_removes_resources_it_did_not_write() {
    let temp = tempfile::tempdir().unwrap();
    let fg = temp.path().join("fg.svg");
    let bg = temp.path().join("bg.svg");
    fs::write(
        &fg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M12 7L7 17h10z"/></svg>"##,
    )
    .unwrap();
    fs::write(
        &bg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="108" height="108"><rect width="108" height="108" fill="#3DDC84"/></svg>"##,
    )
    .unwrap();
    let res = temp.path().join("res");
    let values = res.join("values");
    fs::create_dir_all(&values).unwrap();
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
            .args(["adaptive", "--foreground"])
            .arg(&fg)
            .args(args)
            .args(["--fit", "56", "-o"])
            .arg(&res)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    };

    // A values file is a container for any resources, so one that merely
    // shares a layer's name is the project's, not vdt's. A foreground or
    // monochrome layer is never written as a values file at all.
    let foreground_values = values.join("ic_launcher_foreground.xml");
    let monochrome_values = values.join("ic_launcher_monochrome.xml");
    let unrelated = "<resources><string name=\"app_name\">Mine</string></resources>\n";
    fs::write(&foreground_values, unrelated).unwrap();
    fs::write(&monochrome_values, unrelated).unwrap();
    // A background values file that holds more than the icon's color is also
    // the project's, even though vdt could have written one of that name.
    let background_values = values.join("ic_launcher_background.xml");
    let mixed = "<resources>\n    <color name=\"ic_launcher_background\">#FFFFFF</color>\n    \
                 <string name=\"tagline\">Kept</string>\n</resources>\n";
    fs::write(&background_values, mixed).unwrap();

    run(&["--background", bg.to_str().unwrap()]);
    assert_eq!(fs::read_to_string(&foreground_values).unwrap(), unrelated);
    assert_eq!(fs::read_to_string(&monochrome_values).unwrap(), unrelated);
    assert_eq!(fs::read_to_string(&background_values).unwrap(), mixed);

    // Even the file Android Studio's Image Asset wizard writes, which holds
    // nothing but the background color, is left in place: vdt cannot tell
    // whether anything else in the project uses that color.
    let studio = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<resources>\n    \
                  <color name=\"ic_launcher_background\">#3DDC84</color>\n</resources>\n";
    fs::write(&background_values, studio).unwrap();
    run(&["--background", bg.to_str().unwrap()]);
    assert_eq!(fs::read_to_string(&background_values).unwrap(), studio);
}

#[test]
fn cli_adaptive_clears_mipmap_versions_that_would_shadow_a_raster_layer() {
    let temp = tempfile::tempdir().unwrap();
    let fg = temp.path().join("fg.svg");
    let bg = temp.path().join("bg.svg");
    fs::write(
        &fg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M12 7L7 17h10z"/></svg>"##,
    )
    .unwrap();
    fs::write(
        &bg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="108" height="108"><rect width="108" height="108" fill="#3DDC84"/></svg>"##,
    )
    .unwrap();
    let image = temp.path().join("bg.png");
    fs::write(
        &image,
        vdtoolkit::convert(fs::read(&bg).unwrap().as_slice())
            .unwrap()
            .to_png(432, 432)
            .unwrap(),
    )
    .unwrap();
    let res = temp.path().join("res");
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
            .args(["adaptive", "--foreground"])
            .arg(&fg)
            .args(args)
            .args(["--fit", "56", "-o"])
            .arg(&res)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stderr).unwrap()
    };
    // What Android Studio's Image Asset wizard leaves for an image background:
    // one version per density, all chosen over mipmap-nodpi on a device of
    // that density, plus a qualified one that wins in dark mode.
    let studio = [
        "mipmap-mdpi/ic_launcher_background.png",
        "mipmap-hdpi/ic_launcher_background.webp",
        "mipmap-xxhdpi/ic_launcher_background.png",
        "mipmap-xxxhdpi/ic_launcher_background.webp",
        "mipmap-night-xhdpi/ic_launcher_background.png",
    ];
    // Things in those folders that are not versions of the layer stay.
    let bystanders = [
        "mipmap-xxhdpi/ic_launcher.png",
        "mipmap-xxhdpi/ic_launcher_foreground_old.png",
        "drawable-xxhdpi/ic_launcher_background.png",
    ];
    let plant = |files: &[&str]| {
        for relative in files {
            let path = res.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"stale").unwrap();
        }
    };
    plant(&studio);
    plant(&bystanders);

    // An image background is @mipmap/ic_launcher_background, so every other
    // version of that resource would show instead of it, and is removed.
    let stderr = run(&["--background-image", image.to_str().unwrap()]);
    assert!(
        res.join("mipmap-nodpi/ic_launcher_background.png")
            .is_file()
    );
    for relative in studio {
        assert!(
            !res.join(relative).exists(),
            "{relative} survived\n{stderr}"
        );
        assert!(stderr.contains(relative), "{relative}\n{stderr}");
    }
    for relative in bystanders {
        assert!(res.join(relative).is_file(), "{relative} was removed");
    }

    // A vector background is @drawable/ic_launcher_background, which a
    // mipmap never shadows, so versions left in mipmap folders are only named.
    plant(&studio);
    let stderr = run(&["--background", bg.to_str().unwrap()]);
    for relative in studio {
        assert!(res.join(relative).is_file(), "{relative} was removed");
        assert!(
            stderr.contains(&format!("{relative}; remove it")),
            "{relative}\n{stderr}"
        );
    }
}

#[test]
fn cli_adaptive_removes_nine_patch_resource_collisions() {
    let temp = tempfile::tempdir().unwrap();
    let foreground = temp.path().join("foreground.svg");
    let background = temp.path().join("background.svg");
    fs::write(
        &foreground,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M8 8H16V16H8Z"/></svg>"##,
    )
    .unwrap();
    fs::write(
        &background,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="108" height="108"><rect width="108" height="108" fill="#3DDC84"/></svg>"##,
    )
    .unwrap();
    let plant = |res: &std::path::Path, relative: &str| {
        let path = res.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"stale").unwrap();
    };

    // A nine-patch has a compound extension but the same Android resource
    // name as the raster layer vdt writes.
    let raster_res = temp.path().join("raster-res");
    for relative in [
        "mipmap-nodpi/ic_launcher_background.9.png",
        "mipmap-nodpi/ic_launcher_background_old.9.png",
    ] {
        plant(&raster_res, relative);
    }
    let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(["adaptive", "--foreground"])
        .arg(&foreground)
        .args([
            "--background-image",
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/background_square.jpg"
            ),
            "-o",
        ])
        .arg(&raster_res)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        !raster_res
            .join("mipmap-nodpi/ic_launcher_background.9.png")
            .exists(),
        "{stderr}"
    );
    assert!(
        raster_res
            .join("mipmap-nodpi/ic_launcher_background_old.9.png")
            .is_file()
    );

    // The same resource-name rule applies to legacy launcher icons in every
    // mipmap directory and does not catch similarly prefixed resources.
    let legacy_res = temp.path().join("legacy-res");
    for relative in [
        "mipmap-hdpi/ic_launcher.9.png",
        "mipmap-hdpi/ic_launcher_round.9.png",
        "mipmap-hdpi/ic_launcher_old.9.png",
    ] {
        plant(&legacy_res, relative);
    }
    let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(["adaptive", "--foreground"])
        .arg(&foreground)
        .args(["--background"])
        .arg(&background)
        .args(["--legacy", "-o"])
        .arg(&legacy_res)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    for relative in [
        "mipmap-hdpi/ic_launcher.9.png",
        "mipmap-hdpi/ic_launcher_round.9.png",
    ] {
        assert!(!legacy_res.join(relative).exists(), "{relative}\n{stderr}");
    }
    assert!(
        legacy_res
            .join("mipmap-hdpi/ic_launcher_old.9.png")
            .is_file()
    );
}

#[test]
fn cli_adaptive_without_legacy_removes_only_same_folder_icon_collisions() {
    let temp = tempfile::tempdir().unwrap();
    let foreground = temp.path().join("foreground.svg");
    fs::write(
        &foreground,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M8 8H16V16H8Z"/></svg>"##,
    )
    .unwrap();
    let res = temp.path().join("res");
    for relative in [
        "mipmap-anydpi-v26/ic_launcher.png",
        "mipmap-anydpi-v26/ic_launcher_round.webp",
        "mipmap-anydpi-v26/ic_launcher_old.png",
        "mipmap-hdpi/ic_launcher.9.png",
    ] {
        let path = res.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"stale").unwrap();
    }

    let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(["adaptive", "--foreground"])
        .arg(&foreground)
        .args(["--background-color", "#3DDC84", "-o"])
        .arg(&res)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    for relative in [
        "mipmap-anydpi-v26/ic_launcher.png",
        "mipmap-anydpi-v26/ic_launcher_round.webp",
    ] {
        assert!(!res.join(relative).exists(), "{relative}\n{stderr}");
    }
    for relative in [
        "mipmap-anydpi-v26/ic_launcher_old.png",
        "mipmap-hdpi/ic_launcher.9.png",
    ] {
        assert!(res.join(relative).is_file(), "{relative} was removed");
    }
}

#[test]
fn cli_adaptive_notes_qualified_drawable_layer_leftovers() {
    let temp = tempfile::tempdir().unwrap();
    let foreground = temp.path().join("foreground.svg");
    let background = temp.path().join("background.svg");
    fs::write(
        &foreground,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M8 8H16V16H8Z"/></svg>"##,
    )
    .unwrap();
    fs::write(
        &background,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="108" height="108"><rect width="108" height="108" fill="#3DDC84"/></svg>"##,
    )
    .unwrap();
    let res = temp.path().join("res");
    for relative in [
        "drawable/ic_launcher_background.xml",
        "drawable-v24/ic_launcher_foreground.xml",
        "drawable-v24/ic_launcher_foreground_old.xml",
    ] {
        let path = res.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"project resource").unwrap();
    }

    let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(["adaptive", "--foreground"])
        .arg(&foreground)
        .args(["--background"])
        .arg(&background)
        .args(["-o"])
        .arg(&res)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    for relative in [
        "drawable/ic_launcher_background.xml",
        "drawable-v24/ic_launcher_foreground.xml",
    ] {
        assert!(res.join(relative).is_file(), "{relative} was removed");
        assert!(
            stderr.contains(&format!("{relative}; remove it")),
            "{relative}\n{stderr}"
        );
    }
    let bystander = "drawable-v24/ic_launcher_foreground_old.xml";
    assert!(res.join(bystander).is_file());
    assert!(!stderr.contains(bystander), "{stderr}");
}

/// Writes Android Studio's template layers and launcher icon into a fresh
/// `res/`, plus `extra` files, then runs `vdt adaptive` with SVG layers.
fn adaptive_over_template(
    extra: &[(&str, &str)],
    flags: &[&str],
) -> (tempfile::TempDir, std::path::PathBuf, String) {
    let temp = tempfile::tempdir().unwrap();
    let foreground = temp.path().join("foreground.svg");
    let background = temp.path().join("background.svg");
    fs::write(
        &foreground,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M8 8H16V16H8Z"/></svg>"##,
    )
    .unwrap();
    fs::write(
        &background,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="108" height="108"><rect width="108" height="108" fill="#3DDC84"/></svg>"##,
    )
    .unwrap();
    let res = temp.path().join("main/res");
    let template = [
        ("drawable/ic_launcher_foreground.xml", "<vector/>"),
        ("drawable/ic_launcher_background.xml", "<vector/>"),
        (
            "mipmap-anydpi-v26/ic_launcher.xml",
            r#"<adaptive-icon><background android:drawable="@drawable/ic_launcher_background"/><foreground android:drawable="@drawable/ic_launcher_foreground"/></adaptive-icon>"#,
        ),
        (
            "../AndroidManifest.xml",
            r#"<manifest><application android:icon="@mipmap/ic_launcher"/></manifest>"#,
        ),
    ];
    for (relative, contents) in template.iter().chain(extra) {
        let path = res.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(["adaptive", "--foreground"])
        .arg(&foreground)
        .args(["--background"])
        .arg(&background)
        .args(flags)
        .args(["-o"])
        .arg(&res)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    (temp, res, String::from_utf8(output.stderr).unwrap())
}

#[test]
fn cli_adaptive_replace_removes_the_template_layers() {
    let (_temp, res, stderr) = adaptive_over_template(&[], &["--replace"]);
    for name in ["ic_launcher_foreground", "ic_launcher_background"] {
        assert!(
            !res.join(format!("drawable/{name}.xml")).exists(),
            "{stderr}"
        );
        assert!(res.join(format!("drawable-anydpi/{name}.xml")).is_file());
        assert!(
            stderr.contains(&format!(
                "drawable/{name}.xml: nothing in the res directory or its manifest refers to \
                 @drawable/{name}"
            )),
            "{stderr}"
        );
    }
}

#[test]
fn cli_adaptive_without_replace_deletes_nothing() {
    let (_temp, res, stderr) = adaptive_over_template(&[], &[]);
    for name in ["ic_launcher_foreground", "ic_launcher_background"] {
        assert!(res.join(format!("drawable/{name}.xml")).is_file());
    }
    assert!(stderr.contains("or rerun with --replace"), "{stderr}");
    assert!(!stderr.contains("removed"), "{stderr}");
}

#[test]
fn cli_adaptive_replace_keeps_layers_something_else_refers_to() {
    let (_temp, res, stderr) = adaptive_over_template(
        &[
            (
                "layout/splash.xml",
                r#"<ImageView android:src="@drawable/ic_launcher_foreground"/>"#,
            ),
            (
                "../AndroidManifest.xml",
                r#"<manifest><application android:logo="@drawable/ic_launcher_background"/></manifest>"#,
            ),
        ],
        &["--replace"],
    );
    for (name, referrer) in [
        ("ic_launcher_foreground", "layout/splash.xml"),
        ("ic_launcher_background", "AndroidManifest.xml"),
    ] {
        assert!(
            res.join(format!("drawable/{name}.xml")).is_file(),
            "{stderr}"
        );
        assert!(
            stderr.contains(&format!(
                "note: kept {}, which the icon no longer uses, because ",
                res.join(format!("drawable/{name}.xml")).display()
            )) && stderr.contains(&format!("{referrer} refers to @drawable/{name}")),
            "{name}\n{stderr}"
        );
    }
}

#[test]
fn cli_adaptive_replace_keeps_a_default_color_that_has_a_night_version() {
    let color = |value| {
        format!(r#"<resources><color name="ic_launcher_background">{value}</color></resources>"#)
    };
    let (day, night) = (color("#FFFFFF"), color("#000000"));
    let (_temp, res, stderr) = adaptive_over_template(
        &[
            ("values/ic_launcher_background.xml", &day),
            ("values-night/ic_launcher_background.xml", &night),
        ],
        &["--replace"],
    );
    assert!(
        res.join("values/ic_launcher_background.xml").is_file(),
        "{stderr}"
    );
    assert!(
        stderr.contains(
            "values-night/ic_launcher_background.xml also defines \
             @color/ic_launcher_background, and removing one version can leave some devices \
             without it"
        ),
        "{stderr}"
    );
}

#[test]
fn cli_legacy_replaces_the_icon_android_studio_left_behind() {
    let temp = tempfile::tempdir().unwrap();
    // Flat art needs API 21 and gets a vector in mipmap/; a gradient needs
    // API 24 and gets lossless WebPs in every density folder.
    let flat = temp.path().join("flat.svg");
    let gradient = temp.path().join("gradient.svg");
    fs::write(
        &flat,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M8 8H16V16H8Z" fill="#102030"/></svg>"##,
    )
    .unwrap();
    fs::write(
        &gradient,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><defs><linearGradient id="g"><stop offset="0" stop-color="#000"/><stop offset="1" stop-color="#fff"/></linearGradient></defs><path d="M8 8H16V16H8Z" fill="url(#g)"/></svg>"##,
    )
    .unwrap();
    let densities = ["mdpi", "hdpi", "xhdpi", "xxhdpi", "xxxhdpi"];
    // What Android Studio writes for a new project: the legacy icon as WebP in
    // every density folder. Old vdt versions wrote PNGs beside them. With
    // minSdk 26 or higher, Studio also puts the adaptive icon in an unversioned
    // anydpi folder. Include a file that is not the icon too.
    let studio = |res: &std::path::Path| {
        for density in densities {
            let dir = res.join(format!("mipmap-{density}"));
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("ic_launcher.webp"), b"studio").unwrap();
            fs::write(dir.join("ic_launcher_round.webp"), b"studio").unwrap();
            fs::write(dir.join("ic_launcher.png"), b"old vdt").unwrap();
            fs::write(dir.join("ic_launcher_round.png"), b"old vdt").unwrap();
            fs::write(dir.join("ic_launcher_old.webp"), b"keep").unwrap();
        }
        fs::create_dir_all(res.join("mipmap-anydpi")).unwrap();
        fs::write(res.join("mipmap-anydpi/ic_launcher.xml"), b"studio").unwrap();
    };
    let run = |art: &std::path::Path, res: &std::path::Path, legacy: bool| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_vdt"));
        command
            .args(["adaptive", "--foreground"])
            .arg(art)
            .args(["--background-color", "#FFFFFF", "--fit", "56", "-o"])
            .arg(res);
        if legacy {
            command.arg("--legacy");
        }
        let output = command.output().unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stderr).unwrap()
    };
    let studio_left = |res: &std::path::Path| -> Vec<String> {
        let mut left = Vec::new();
        for density in densities {
            for name in ["ic_launcher.webp", "ic_launcher_round.webp"] {
                let relative = format!("mipmap-{density}/{name}");
                if res.join(&relative).exists() {
                    left.push(relative);
                }
            }
        }
        if res.join("mipmap-anydpi/ic_launcher.xml").exists() {
            left.push("mipmap-anydpi/ic_launcher.xml".to_owned());
        }
        left
    };

    for (art, writes, expected_webps) in [
        (
            &flat,
            vec!["mipmap/ic_launcher.xml", "mipmap/ic_launcher_round.xml"],
            0,
        ),
        (
            &gradient,
            vec![
                "mipmap-anydpi-v24/ic_launcher.xml",
                "mipmap-mdpi/ic_launcher.webp",
                "mipmap-xxxhdpi/ic_launcher_round.webp",
            ],
            10,
        ),
    ] {
        let res = temp.path().join(art.file_stem().unwrap());
        studio(&res);
        let stderr = run(art, &res, true);
        // Left in place, Studio's copies and the old PNGs are the same resource
        // as vdt's: beside the gradient's WebPs they fail the build, and beside
        // the flat art's vector they are chosen over it on older devices.
        let webps = studio_left(&res);
        assert_eq!(webps.len(), expected_webps, "{webps:?}\n{stderr}");
        for relative in webps {
            assert_ne!(
                fs::read(res.join(&relative)).unwrap(),
                b"studio",
                "{relative}"
            );
        }
        for relative in writes {
            assert!(res.join(relative).is_file(), "{relative}");
        }
        assert!(res.join("mipmap-anydpi-v26/ic_launcher.xml").is_file());
        for density in densities {
            for name in ["ic_launcher.png", "ic_launcher_round.png"] {
                let old = format!("mipmap-{density}/{name}");
                assert!(!res.join(&old).exists(), "{old} survived\n{stderr}");
                assert!(stderr.contains(&old), "{old}\n{stderr}");
            }
            let other = format!("mipmap-{density}/ic_launcher_old.webp");
            assert!(res.join(&other).is_file(), "{other} was removed");
        }
    }

    // Without --legacy, vdt writes no legacy icon, so Studio's is still the
    // project's icon for older devices and is left alone.
    let res = temp.path().join("no-legacy");
    studio(&res);
    let stderr = run(&flat, &res, false);
    assert_eq!(studio_left(&res).len(), 11, "{stderr}");
    assert!(!stderr.contains("removed stale resource"), "{stderr}");
}

#[test]
fn cli_adaptive_prints_the_safe_zone_note() {
    let temp = tempfile::tempdir().unwrap();
    let round = temp.path().join("round.svg");
    fs::write(
        &round,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><circle cx="12" cy="12" r="12" fill="#fff"/></svg>"##,
    )
    .unwrap();
    // At --fit 72 the round logo reaches about 36dp: a circular mask still
    // shows it, but it is past the 33dp Android asks for, which is a note.
    // The generator is the command people run, so it has to print it.
    let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(["adaptive", "--foreground"])
        .arg(&round)
        .args(["--background-color", "#3DDC84", "--fit", "72", "-o"])
        .arg(temp.path().join("res"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    let note = stderr
        .lines()
        .find(|line| line.contains("VDT019"))
        .unwrap_or_else(|| panic!("no safe-zone finding printed:\n{stderr}"));
    assert!(note.starts_with("note:"), "{note}");
    assert!(note.contains("past the 33dp Android asks"), "{note}");
}

/// The coordinates of every `android:pathData` in `xml`, one list per path.
fn path_numbers(xml: &str) -> Vec<Vec<f32>> {
    xml.split("android:pathData=\"")
        .skip(1)
        .map(|rest| {
            rest[..rest.find('"').unwrap()]
                .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
                .filter(|token| !token.is_empty())
                .map(|token| token.parse().unwrap())
                .collect()
        })
        .collect()
}

fn assert_all_close(actual: &[f32], expected: &[f32]) {
    assert_eq!(actual.len(), expected.len(), "{actual:?}");
    for (a, e) in actual.iter().zip(expected) {
        assert!((a - e).abs() < 1e-3, "{actual:?} is not {expected:?}");
    }
}

#[test]
fn safe_zone_fits_are_content_fits_under_fit_to_content() {
    // The same off-centre bar as below. Under a content fit it is centred,
    // `fit` wide and half as tall, so its corners reach about 0.559 × fit:
    // VDT019's 33.5dp allows about 59, the 26dp recommendation about 46. A
    // viewBox fit leaves it off-centre, which gives different fits.
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><rect x="10" y="50" width="20" height="10"/></svg>"##;
    let content = |size: f32| vdtoolkit::Fit {
        to: vdtoolkit::FitTo::Content,
        ..vdtoolkit::Fit::contain(size)
    };
    let placed = |fit: vdtoolkit::Fit| {
        let mut asset = vdtoolkit::convert(source).unwrap();
        asset
            .to_icon(vdtoolkit::IconKind::AdaptiveForeground, fit)
            .unwrap();
        asset
    };
    let zone = placed(content(40.0)).analysis.safe_zone.unwrap();
    let (max, recommended) = (zone.max_fit.unwrap(), zone.recommended_fit.unwrap());
    assert!((58.0..=60.0).contains(&max), "{zone:?}");
    assert!((45.0..=47.0).contains(&recommended), "{zone:?}");
    // Checked against content fits made directly at those sizes.
    let flagged = |size: f32| {
        placed(content(size))
            .analysis
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code.as_str() == "VDT019")
    };
    assert!(!flagged(max) && flagged(max + 1.0), "{zone:?}");
    let reach = |size: f32| placed(content(size)).painted_reach().unwrap();
    assert!(reach(recommended) <= 26.0 && reach(recommended + 1.0) > 26.0);
    // The advice is the content's, not the viewBox's.
    let viewbox = placed(vdtoolkit::Fit::contain(40.0))
        .analysis
        .safe_zone
        .unwrap();
    assert_ne!(viewbox.max_fit, zone.max_fit, "{viewbox:?}");

    // Placing the layer again drops the off-centre note made for the old
    // placement, along with the safe zone.
    let mut asset = placed(vdtoolkit::Fit::contain(66.0));
    let has = |asset: &vdtoolkit::Asset, code: &str| {
        asset
            .analysis
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code.as_str() == code)
    };
    assert!(has(&asset, "VDT028"));
    asset.fit_adaptive_layer(content(54.0)).unwrap();
    assert!(!has(&asset, "VDT028") && asset.analysis.safe_zone.is_none());
}

#[test]
fn fit_to_content_centers_off_center_artwork_on_the_layer() {
    // A 20 × 10 bar in the lower left of its viewBox. A viewBox fit keeps it
    // there; a content fit scales the bar itself into the 66dp square and
    // centers it: 66 wide, 33 tall, about the layer's center at 54.
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><rect x="10" y="50" width="20" height="10"/></svg>"##;
    let fit = vdtoolkit::Fit {
        to: vdtoolkit::FitTo::Content,
        ..vdtoolkit::Fit::contain(66.0)
    };
    let mut asset = vdtoolkit::convert(source).unwrap();
    asset
        .to_icon(vdtoolkit::IconKind::AdaptiveForeground, fit)
        .unwrap();
    assert_all_close(
        &path_numbers(&asset.to_xml())[0],
        &[21.0, 37.5, 87.0, 37.5, 87.0, 70.5, 21.0, 70.5],
    );
    let codes = |asset: &vdtoolkit::Asset| -> Vec<&str> {
        asset
            .analysis
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code.as_str())
            .collect()
    };
    assert!(!codes(&asset).contains(&"VDT028"));

    // What a clip hides is not content: a full-viewBox square clipped to its
    // top-left fifth is placed as that fifth, so the clip lands on 21..87.
    let clipped = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><clipPath id="c"><rect width="20" height="20"/></clipPath><rect width="100" height="100" clip-path="url(#c)"/></svg>"##;
    let mut asset = vdtoolkit::convert(clipped).unwrap();
    asset
        .to_icon(vdtoolkit::IconKind::AdaptiveForeground, fit)
        .unwrap();
    let clip = &path_numbers(&asset.to_xml())[0];
    assert_eq!(clip.len(), 8, "{clip:?}");
    for (actual, expected) in clip
        .iter()
        .zip([21.0, 21.0, 87.0, 21.0, 87.0, 87.0, 21.0, 87.0])
    {
        assert!((actual - expected).abs() < 0.2, "{clip:?}");
    }

    // Paint past a short side of the viewBox is not content either: in a
    // 100 × 20 viewBox, a 10 × 10 square shares a path with a bar below the
    // viewBox, and only the square is placed, filling the 66dp square.
    let wide = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 20"><path d="M10 5h10v10h-10zM0 30h100v10h-100z"/></svg>"##;
    let mut asset = vdtoolkit::convert(wide).unwrap();
    asset
        .to_icon(vdtoolkit::IconKind::AdaptiveForeground, fit)
        .unwrap();
    let square = &path_numbers(&asset.to_xml())[0];
    for (actual, expected) in square[..8]
        .iter()
        .zip([21.0, 21.0, 87.0, 21.0, 87.0, 87.0, 21.0, 87.0])
    {
        assert!((actual - expected).abs() < 0.2, "{square:?}");
    }

    // A background is always placed by its viewBox, so the bar stays where
    // the viewBox puts it and VDT023 describes the crop of that placement.
    let background = |to| {
        let mut asset = vdtoolkit::convert(source).unwrap();
        asset
            .to_icon(
                vdtoolkit::IconKind::AdaptiveBackground,
                vdtoolkit::Fit {
                    to,
                    ..vdtoolkit::Fit::cover(vdtoolkit::ADAPTIVE_ICON_SIZE)
                },
            )
            .unwrap();
        asset.to_xml()
    };
    assert_eq!(
        background(vdtoolkit::FitTo::Content),
        background(vdtoolkit::FitTo::ViewBox)
    );

    // Under the viewBox fit the same artwork is noted as off-center.
    let mut asset = vdtoolkit::convert(source).unwrap();
    asset
        .to_icon(
            vdtoolkit::IconKind::AdaptiveForeground,
            vdtoolkit::Fit::contain(66.0),
        )
        .unwrap();
    let note = asset
        .analysis
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code.as_str() == "VDT028")
        .expect("off-center content is noted");
    assert!(matches!(note.severity, Severity::Info));
    assert!(note.message.contains("left of"), "{}", note.message);
    assert!(
        note.suggestion
            .as_deref()
            .unwrap()
            .contains("--fit-to content")
    );
}

#[test]
fn adaptive_optical_advice_accounts_for_padding_weight_and_shared_placement() {
    use vdtoolkit::{Fit, FitTo, IconKind};
    let bars =
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">
      <g fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round">
        <path d="M2 4h20M2 8h20M8 8v13M12 8v13M16 8v13"/>
      </g>
    </svg>"##;
    let placed = |size, to| {
        let mut asset = vdtoolkit::convert(bars).unwrap();
        asset
            .to_icon(
                IconKind::AdaptiveForeground,
                Fit {
                    to,
                    ..Fit::contain(size)
                },
            )
            .unwrap();
        asset
    };
    let viewbox = placed(66.0, FitTo::ViewBox);
    for (code, detail) in [("VDT028", "1.4dp below"), ("VDT029", "3.2dp down")] {
        assert!(viewbox.analysis.diagnostics.iter().any(|d| {
            d.code.as_str() == code
                && d.message.contains(detail)
                && d.suggestion
                    .as_deref()
                    .unwrap()
                    .contains("--fit-to optical")
        }));
    }
    let mut content = placed(40.0, FitTo::Content);
    assert_eq!(content.analysis.diagnostics.len(), 1);
    let note = &content.analysis.diagnostics[0];
    assert_eq!(note.code.as_str(), "VDT029");
    assert!(matches!(note.severity, Severity::Info));
    assert!(note.message.contains("top-heavy") && note.message.contains("1.9dp down"));
    content.fit_adaptive_layer(Fit::contain(40.0)).unwrap();
    assert!(content.analysis.diagnostics.is_empty());
    assert!(placed(20.0, FitTo::Content).analysis.diagnostics.is_empty());
    let mut covered = vdtoolkit::convert(bars).unwrap();
    covered
        .to_icon(IconKind::AdaptiveForeground, Fit::cover(108.0))
        .unwrap();
    assert!(
        !covered
            .analysis
            .diagnostics
            .iter()
            .any(|d| d.code.as_str() == "VDT029")
    );
    let optical = placed(40.0, FitTo::Optical);
    assert!(optical.analysis.diagnostics.is_empty());
    assert_eq!(
        optical.analysis.safe_zone.unwrap().recommended_fit,
        Some(42.0)
    );

    // A right-pointing triangle's optical anchor is 5/12 of its width
    // from the left. Here the SVG already places that point at x=12.
    let play = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M7 4L19 12L7 20Z"/></svg>"#;
    let mut asset = vdtoolkit::convert(play).unwrap();
    asset
        .to_icon(IconKind::AdaptiveForeground, Fit::contain(40.0))
        .unwrap();
    assert_eq!(asset.analysis.diagnostics.len(), 1);
    assert_eq!(asset.analysis.diagnostics[0].code.as_str(), "VDT028");

    // Mirrored layers cancel each other's weight; neither needs a nudge.
    let back = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M17 4L5 12L17 20Z"/></svg>"#;
    let mut foreground = vdtoolkit::convert(play).unwrap();
    let mut mono = vdtoolkit::convert(back).unwrap();
    foreground
        .to_adaptive_foreground(
            Fit {
                to: FitTo::Content,
                ..Fit::contain(40.0)
            },
            Some(&mut mono),
        )
        .unwrap();
    assert!(foreground.analysis.diagnostics.is_empty() && mono.analysis.diagnostics.is_empty());

    let mut foreground = vdtoolkit::convert(play).unwrap();
    let mut mono = vdtoolkit::convert(back).unwrap();
    foreground
        .to_adaptive_foreground(Fit::contain(40.0), Some(&mut mono))
        .unwrap();
    for layer in [foreground, mono] {
        assert!(
            layer.analysis.diagnostics[0]
                .suggestion
                .as_deref()
                .unwrap()
                .contains("already centered")
        );
    }

    let mut empty = vdtoolkit::convert(br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M0 0H24V24Z" opacity="0"/></svg>"#).unwrap();
    let mut mono = vdtoolkit::convert(bars).unwrap();
    empty
        .to_adaptive_foreground(Fit::contain(66.0), Some(&mut mono))
        .unwrap();
    let has_note = |layer: &vdtoolkit::Asset| {
        layer
            .analysis
            .diagnostics
            .iter()
            .any(|d| d.code.as_str() == "VDT029")
    };
    assert!(!has_note(&empty) && has_note(&mono));
}

#[test]
fn fit_to_optical_centers_halfway_toward_the_painted_area() {
    let optical = |size: f32| vdtoolkit::Fit {
        to: vdtoolkit::FitTo::Optical,
        ..vdtoolkit::Fit::contain(size)
    };
    let placed = |source: &[u8], fit: vdtoolkit::Fit| {
        let mut asset = vdtoolkit::convert(source).unwrap();
        asset
            .to_icon(vdtoolkit::IconKind::AdaptiveForeground, fit)
            .unwrap();
        asset
    };
    let near = |actual: &[f32], expected: &[f32]| {
        assert_eq!(actual.len(), expected.len(), "{actual:?}");
        for (a, e) in actual.iter().zip(expected) {
            assert!((a - e).abs() < 0.2, "{actual:?} is not {expected:?}");
        }
    };

    // An apex-up triangle filling 10..90 × 10..90. Its painted area centers
    // at y = 63.33, so halfway from its bounds' center is y = 56.67, which
    // goes on the layer center. Below that point the triangle reaches 33.33,
    // above it 46.67, so it scales by 66 / 93.33 to keep the apex in the 66dp
    // square: apex at 21, base at 77.57.
    let triangle = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><path d="M50 10L90 90H10Z"/></svg>"##;
    near(
        &path_numbers(&placed(triangle, optical(66.0)).to_xml())[0],
        &[54.0, 21.0, 82.284, 77.57, 25.716, 77.57],
    );

    // A play triangle, 60 × 80, is narrower than the square along the axis
    // it shifts on, so it moves 5 units left of its bounds' center at the
    // content fit's scale of 66 / 80 and does not shrink.
    let play = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><path d="M30 10L90 50L30 90Z"/></svg>"##;
    near(
        &path_numbers(&placed(play, optical(66.0)).to_xml())[0],
        &[33.375, 21.0, 82.875, 54.0, 33.375, 87.0],
    );

    // Alpha weighs: of two equal squares the quarter-opaque one counts a
    // quarter, so the area centers at x = 68, the anchor at 59, and the
    // pair scales by 66 / 98 with the faint square's left edge at 21.
    let faded = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><rect x="10" y="40" width="20" height="20" fill-opacity="0.25"/><rect x="70" y="40" width="20" height="20"/></svg>"##;
    let paths = path_numbers(&placed(faded, optical(66.0)).to_xml());
    near(&paths[0][..2], &[21.0, 47.265]);
    near(&paths[1][..2], &[61.408, 47.265]);
    near(&paths[1][4..6], &[74.878, 60.735]);

    // Symmetric art drawn off-center in its viewBox is placed exactly as a
    // content fit places it, and so is a bar too thin for the probe to
    // sample, rather than falling back to its viewBox.
    let symmetric = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><circle cx="30" cy="35" r="20" fill="none" stroke="#fff" stroke-width="4"/><path d="M27 23h6v9h9v6h-9v9h-6v-9h-9v-6h9z" fill="#fff"/></svg>"##;
    let hairline = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><rect x="20" y="10" width="0.1" height="80"/></svg>"##;
    for source in [&symmetric[..], &hairline[..]] {
        assert_eq!(
            placed(source, optical(52.0)).to_xml(),
            placed(
                source,
                vdtoolkit::Fit {
                    to: vdtoolkit::FitTo::Content,
                    ..vdtoolkit::Fit::contain(52.0)
                }
            )
            .to_xml()
        );
    }

    // VDT019 and its fits measure the shifted art: a fit made directly at
    // the largest fit it names passes, and one dp more does not.
    let zone = placed(triangle, optical(40.0)).analysis.safe_zone.unwrap();
    let max = zone.max_fit.unwrap();
    let flagged = |size: f32| {
        placed(triangle, optical(size))
            .analysis
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code.as_str() == "VDT019")
    };
    assert!(!flagged(max) && flagged(max + 1.0), "{zone:?}");
}

#[test]
fn fit_to_content_changes_nothing_for_artwork_that_fills_its_viewbox() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><circle cx="12" cy="12" r="12" fill="#fff"/></svg>"##;
    let fitted = |to| {
        let mut asset = vdtoolkit::convert(source).unwrap();
        asset
            .to_icon(
                vdtoolkit::IconKind::AdaptiveForeground,
                vdtoolkit::Fit {
                    to,
                    ..vdtoolkit::Fit::contain(66.0)
                },
            )
            .unwrap();
        asset
    };
    let viewbox = fitted(vdtoolkit::FitTo::ViewBox);
    assert_eq!(fitted(vdtoolkit::FitTo::Content).to_xml(), viewbox.to_xml());
    // A region with no usable extent places the viewBox.
    let broken = vdtoolkit::FitTo::Region(vdtoolkit::Bounds {
        left: 40.0,
        top: 40.0,
        right: f32::NAN,
        bottom: 60.0,
    });
    assert_eq!(fitted(broken).to_xml(), viewbox.to_xml());
    // Centered artwork with padding is not noted as off-center either.
    let padded = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><circle cx="12" cy="12" r="8"/></svg>"##;
    let mut asset = vdtoolkit::convert(padded).unwrap();
    asset
        .to_icon(
            vdtoolkit::IconKind::AdaptiveForeground,
            vdtoolkit::Fit::contain(66.0),
        )
        .unwrap();
    for asset in [&viewbox, &asset] {
        assert!(
            asset
                .analysis
                .diagnostics
                .iter()
                .all(|diagnostic| diagnostic.code.as_str() != "VDT028")
        );
    }
}

#[test]
fn cli_adaptive_fit_to_content_keeps_foreground_and_monochrome_aligned() {
    let temp = tempfile::tempdir().unwrap();
    // The monochrome layer, drawn on a viewBox half the size, adds a second
    // bar to the right of the foreground's bar. Centering each on its own content would move the shared bar; one
    // placement for both, centered on their union, keeps it in one place.
    let foreground = temp.path().join("foreground.svg");
    fs::write(
        &foreground,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><rect x="10" y="50" width="20" height="10"/></svg>"##,
    )
    .unwrap();
    let monochrome = temp.path().join("monochrome.svg");
    fs::write(
        &monochrome,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 50 50"><rect x="5" y="25" width="10" height="5"/><rect x="35" y="25" width="10" height="5"/></svg>"##,
    )
    .unwrap();
    let res = temp.path().join("res");
    let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(["adaptive", "--foreground"])
        .arg(&foreground)
        .arg("--monochrome")
        .arg(&monochrome)
        .args([
            "--background-color",
            "#3DDC84",
            "--fit",
            "66",
            "--fit-to",
            "content",
            "-o",
        ])
        .arg(&res)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    // The union spans 10..90 × 50..60, so it scales by 66/80 into 21..87 ×
    // 49.875..58.125, and the shared bar lands at 21..37.5.
    let layer = |name: &str| {
        path_numbers(
            &fs::read_to_string(res.join(format!("drawable-anydpi/ic_launcher_{name}.xml")))
                .unwrap(),
        )
    };
    let (foreground_paths, monochrome_paths) = (layer("foreground"), layer("monochrome"));
    let bar = [21.0, 49.875, 37.5, 49.875, 37.5, 58.125, 21.0, 58.125];
    assert_all_close(&foreground_paths[0], &bar);
    assert_eq!(monochrome_paths[0], foreground_paths[0]);
    assert_all_close(
        &monochrome_paths[1],
        &[70.5, 49.875, 87.0, 49.875, 87.0, 58.125, 70.5, 58.125],
    );
    // The shared placement centres the content, so there is no offset to note.
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(!stderr.contains("VDT028"), "{stderr}");

    // Under the default viewBox fit the generator points at the option.
    let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(["adaptive", "--foreground"])
        .arg(&foreground)
        .args(["--background-color", "#3DDC84", "--fit", "66", "-o"])
        .arg(temp.path().join("viewbox"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    let note = stderr
        .lines()
        .find(|line| line.contains("VDT028"))
        .unwrap_or_else(|| panic!("no off-center note printed:\n{stderr}"));
    assert!(note.starts_with("note:"), "{note}");
    assert!(note.contains("--fit-to content"), "{note}");
}

#[test]
fn cli_adaptive_fit_to_optical_places_foreground_and_monochrome_together() {
    let temp = tempfile::tempdir().unwrap();
    // The foreground is an apex-up triangle, whose painted area centers 2/3
    // of the way down its bounds. The monochrome layer is the same triangle
    // as two halves split down the middle, so its painted center is the
    // same. One shared placement keeps them aligned, and inspecting the
    // foreground alone with the same options places it the same way.
    let foreground = temp.path().join("foreground.svg");
    fs::write(
        &foreground,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><path d="M50 10L90 90H10Z"/></svg>"##,
    )
    .unwrap();
    let monochrome = temp.path().join("monochrome.svg");
    fs::write(
        &monochrome,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><path d="M50 10V90H10Z"/><path d="M50 10L90 90H50Z"/></svg>"##,
    )
    .unwrap();
    let res = temp.path().join("res");
    let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(["adaptive", "--foreground"])
        .arg(&foreground)
        .arg("--monochrome")
        .arg(&monochrome)
        .args([
            "--background-color",
            "#3DDC84",
            "--fit",
            "66",
            "--fit-to",
            "optical",
            "-o",
        ])
        .arg(&res)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let layer = |name: &str| {
        path_numbers(
            &fs::read_to_string(res.join(format!("drawable-anydpi/ic_launcher_{name}.xml")))
                .unwrap(),
        )
    };
    let (foreground_paths, monochrome_paths) = (layer("foreground"), layer("monochrome"));
    // The apex sits at the top of the 66dp square and the base 33.33 / 46.67
    // of the way as far below the center, not at the bottom of the square.
    let apex = &foreground_paths[0][..2];
    assert!(
        (apex[0] - 54.0).abs() < 0.2 && (apex[1] - 21.0).abs() < 0.2,
        "{apex:?}"
    );
    assert!(
        (foreground_paths[0][3] - 77.57).abs() < 0.2,
        "{foreground_paths:?}"
    );
    // Both halves of the monochrome triangle share the foreground's apex.
    for half in &monochrome_paths {
        assert!((half[0] - apex[0]).abs() < 1e-3 && (half[1] - apex[1]).abs() < 1e-3);
    }

    let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(["inspect", "--as", "adaptive-foreground", "--fit", "66"])
        .args(["--fit-to", "optical", "--format", "json"])
        .arg(&foreground)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report[0]["icon"]["fit_to"], "optical");
    // Its reach is measured where the shift put the art: the base corners,
    // 28.28dp across and 23.57dp below the center, reach 36.8dp. Under a
    // content fit they would sit at the square's corners, 46.7dp out.
    let reach = report[0]["safe_zone"]["reach"].as_f64().unwrap();
    assert!((reach - 36.8).abs() < 0.3, "{reach}");
}

#[test]
fn cli_inspect_fit_to_content_keeps_hidden_paint_out_of_the_placement() {
    let temp = tempfile::tempdir().unwrap();
    // A centered 20 × 20 mark, a stroke crossing the right edge of the
    // viewBox, and a rect wholly past it. The SVG shows only the mark and the
    // stroke up to x = 100, so that is what the content fit centers.
    let logo = temp.path().join("logo.svg");
    fs::write(
        &logo,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><rect x="40" y="40" width="20" height="20"/><path d="M80 50H120" stroke="#000" stroke-width="4"/><rect x="110" y="40" width="10" height="20"/></svg>"##,
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(["inspect", "--as", "adaptive-foreground", "--fit", "66"])
        .args(["--fit-to", "content", "--format", "json"])
        .arg(&logo)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let entry = &report[0];
    assert_eq!(entry["icon"]["fit_to"], "content");
    // Content spans 40..100 × 40..60, scaled by 66/60 about the center.
    let bounds = &entry["metrics"]["content_bounds"];
    for (key, expected) in [
        ("left", 21.0),
        ("right", 87.0),
        ("top", 43.0),
        ("bottom", 65.0),
    ] {
        let actual = bounds[key].as_f64().unwrap();
        assert!((actual - expected).abs() < 0.2, "{key}: {bounds}");
    }
    // The square's corner at (21, 43) reaches 34.8dp: past 33 but inside
    // 36, so a note. The rect past the viewBox would push it to a warning.
    let reach = entry["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|diagnostic| diagnostic["code"] == "VDT019")
        .expect("reach is reported");
    assert_eq!(reach["severity"], "info", "{reach}");
    // The stroke reaches past the placed viewBox, so the layer clips it there.
    assert_eq!(entry["metrics"]["clip_paths"], 1);

    // --fit-to centres a foreground only, and JSON reports it only there.
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_vdt"))
            .args(args)
            .arg(&logo)
            .output()
            .unwrap()
    };
    for kind in ["adaptive-background", "notification"] {
        let output = run(&["inspect", "--as", kind, "--fit-to", "content"]);
        assert!(!output.status.success());
        assert!(
            String::from_utf8(output.stderr)
                .unwrap()
                .contains("--fit-to applies to")
        );
    }
    let output = run(&["inspect", "--as", "adaptive-foreground", "--format", "json"]);
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report[0]["icon"]["fit_to"], "viewbox");
    let output = run(&["inspect", "--as", "notification", "--format", "json"]);
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(report[0]["icon"].get("fit_to").is_none());

    // A raster layer is copied unchanged, so it cannot follow a content fit.
    let image = temp.path().join("layer.webp");
    let mut webp = Vec::new();
    image_webp::WebPEncoder::new(std::io::Cursor::new(&mut webp))
        .encode(&[0; 4 * 4 * 4], 4, 4, image_webp::ColorType::Rgba8)
        .unwrap();
    fs::write(&image, webp).unwrap();
    for (flag, svg_flag, target) in [
        ("--foreground-image", "--monochrome", "content"),
        ("--monochrome-image", "--foreground", "content"),
        ("--foreground-image", "--monochrome", "optical"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
            .args(["adaptive", flag])
            .arg(&image)
            .arg(svg_flag)
            .arg(&logo)
            .args(["--background-color", "#000000", "--fit-to", target, "-o"])
            .arg(temp.path().join("res"))
            .output()
            .unwrap();
        assert!(!output.status.success(), "{flag} {target}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(
            stderr.contains(&format!("--fit-to {target} moves"))
                && stderr.contains("cannot move a raster layer"),
            "{stderr}"
        );
    }
    assert!(!temp.path().join("res").exists());

    // With a raster companion, keep the offset but never suggest an option
    // the two layers cannot use together.
    fs::write(&logo, r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M2 2H20L11 15Z"/></svg>"#).unwrap();
    for (command, output, svg_flag, image_flag) in [
        ("adaptive", "res", "--foreground", "--monochrome-image"),
        (
            "preview",
            "preview.png",
            "--monochrome",
            "--foreground-image",
        ),
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_vdt"))
            .args([command, svg_flag])
            .arg(&logo)
            .arg(image_flag)
            .arg(&image)
            .args(["--background-color", "#000000", "--fit", "40", "-o"])
            .arg(temp.path().join(output))
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        let stderr = String::from_utf8(result.stderr).unwrap();
        assert!(
            stderr.contains("VDT028") && stderr.contains("raster layer"),
            "{stderr}"
        );
        assert!(
            !stderr.contains("VDT029") && !stderr.contains("--fit-to"),
            "{stderr}"
        );
    }
}

#[test]
fn cli_adaptive_rejects_raster_layers_with_corrupt_image_data() {
    let temp = tempfile::tempdir().unwrap();
    let fg = temp.path().join("fg.svg");
    fs::write(
        &fg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M12 7L7 17h10z"/></svg>"##,
    )
    .unwrap();
    let res = temp.path().join("res");
    let run = |image: &std::path::Path| {
        Command::new(env!("CARGO_BIN_EXE_vdt"))
            .args(["adaptive", "--foreground"])
            .arg(&fg)
            .args(["--fit", "56", "--background-image"])
            .arg(image)
            .arg("-o")
            .arg(&res)
            .output()
            .unwrap()
    };

    // A valid opaque WebP. No alpha channel, which is the path that used to
    // skip decoding the image data entirely.
    let mut opaque = Vec::new();
    image_webp::WebPEncoder::new(std::io::Cursor::new(&mut opaque))
        .encode(
            &[0x3D, 0xDC, 0x84].repeat(432 * 432),
            432,
            432,
            image_webp::ColorType::Rgb8,
        )
        .unwrap();
    assert!(
        !image_webp::WebPDecoder::new(std::io::Cursor::new(&opaque))
            .unwrap()
            .has_alpha(),
        "the fixture must exercise the opaque path"
    );
    let good = temp.path().join("good.webp");
    fs::write(&good, &opaque).unwrap();
    assert!(run(&good).status.success());
    let placed = res.join("mipmap-nodpi/ic_launcher_background.webp");
    assert!(placed.is_file());

    // Headers intact, image data cut short: each format's header still reads.
    let jpeg = include_bytes!("fixtures/background_square.jpg");
    let scan = jpeg
        .windows(2)
        .position(|pair| pair == [0xFF, 0xDA])
        .unwrap();
    let broken_jpeg = temp.path().join("broken.jpg");
    fs::write(&broken_jpeg, &jpeg[..scan + 40]).unwrap();
    let broken_webp = temp.path().join("broken.webp");
    fs::write(&broken_webp, &opaque[..opaque.len() / 2]).unwrap();

    for broken in [&broken_jpeg, &broken_webp] {
        let output = run(broken);
        assert!(!output.status.success(), "{broken:?} was accepted");
        assert!(
            String::from_utf8(output.stderr)
                .unwrap()
                .contains("cannot decode"),
            "{broken:?}"
        );
        // Refusing before anything is written also keeps the working layer:
        // it is not cleared away as stale by a run that did not replace it.
        assert_eq!(fs::read(&placed).unwrap(), opaque, "{broken:?}");
        assert!(!res.join("mipmap-nodpi/ic_launcher_background.jpg").exists());
    }
}

#[test]
fn cli_adaptive_places_a_bitmap_background_without_resampling_it() {
    let temp = tempfile::tempdir().unwrap();
    let foreground = temp.path().join("fg.svg");
    fs::write(
        &foreground,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><circle cx="12" cy="12" r="5"/></svg>"##,
    )
    .unwrap();

    // Build the PNGs with vdt's own renderer so the fixtures are exact.
    let png = |svg: &[u8], w: u32, h: u32| vdtoolkit::convert(svg).unwrap().to_png(w, h).unwrap();
    let solid = br##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><rect width="100" height="100" fill="#3DDC84"/></svg>"##;
    let holed = br##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><circle cx="50" cy="50" r="50" fill="#3DDC84"/></svg>"##;

    let write = |name: &str, bytes: &[u8]| {
        let path = temp.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    };
    // Lossless WebP, so the pixels round-trip and the alpha check is exact.
    let webp = |rgba: &[u8], w: u32, h: u32| {
        let mut out = Vec::new();
        image_webp::WebPEncoder::new(std::io::Cursor::new(&mut out))
            .encode(rgba, w, h, image_webp::ColorType::Rgba8)
            .unwrap();
        out
    };
    let fill = |w: u32, h: u32, alpha: u8| [0x3D, 0xDC, 0x84, alpha].repeat((w * h) as usize);

    let sharp = write("sharp.png", &png(solid, 432, 432));
    let soft = write("soft.png", &png(solid, 108, 108));
    let wide = write("wide.png", &png(solid, 600, 400));
    let holes = write("holes.png", &png(holed, 432, 432));

    let run = |image: &std::path::Path, extra: &[&str], out: &std::path::Path| {
        Command::new(env!("CARGO_BIN_EXE_vdt"))
            .args(["adaptive", "--foreground"])
            .arg(&foreground)
            .arg("--background-image")
            .arg(image)
            .args(["--fit", "66"])
            .args(extra)
            .arg("-o")
            .arg(out)
            .output()
            .unwrap()
    };
    let codes = |output: &std::process::Output| -> Vec<String> {
        String::from_utf8(output.stderr.clone())
            .unwrap()
            .lines()
            .filter_map(|line| line.split_whitespace().find(|word| word.starts_with("VDT")))
            .map(str::to_owned)
            .collect()
    };

    // A square, opaque, 432px image is exactly what the layer wants.
    let res = temp.path().join("res");
    let output = run(&sharp, &[], &res);
    assert!(output.status.success(), "{output:?}");
    assert!(codes(&output).is_empty(), "{:?}", codes(&output));
    let icon = fs::read_to_string(res.join("mipmap-anydpi-v26/ic_launcher.xml")).unwrap();
    assert!(
        icon.contains("<background android:drawable=\"@mipmap/ic_launcher_background\"/>"),
        "{icon}"
    );
    // Copied, not resampled: the bytes written are the bytes given.
    assert_eq!(
        fs::read(res.join("mipmap-nodpi/ic_launcher_background.png")).unwrap(),
        fs::read(&sharp).unwrap()
    );
    assert!(!res.join("values").exists());
    assert!(
        !res.join("drawable-anydpi/ic_launcher_background.xml")
            .exists()
    );

    // What vdt can see about an image it never converts.
    assert_eq!(codes(&run(&soft, &[], &temp.path().join("a"))), ["VDT025"]);
    assert_eq!(
        codes(&run(&wide, &[], &temp.path().join("b"))),
        ["VDT024", "VDT025"]
    );
    assert_eq!(codes(&run(&holes, &[], &temp.path().join("c"))), ["VDT020"]);

    // WebP reaches the same findings, and lands under its own extension.
    let webp_sharp = write("sharp.webp", &webp(&fill(432, 432, 0xFF), 432, 432));
    let webp_clear = write("clear.webp", &webp(&fill(432, 432, 0x80), 432, 432));
    let webp_wide = write("wide.webp", &webp(&fill(600, 400, 0xFF), 600, 400));
    let res_webp = temp.path().join("webp");
    let output = run(&webp_sharp, &[], &res_webp);
    assert!(output.status.success(), "{output:?}");
    assert!(codes(&output).is_empty(), "{:?}", codes(&output));
    assert_eq!(
        fs::read(res_webp.join("mipmap-nodpi/ic_launcher_background.webp")).unwrap(),
        fs::read(&webp_sharp).unwrap()
    );
    assert!(
        !res_webp
            .join("mipmap-nodpi/ic_launcher_background.png")
            .exists()
    );
    assert_eq!(
        codes(&run(&webp_clear, &[], &temp.path().join("f"))),
        ["VDT020"]
    );
    assert_eq!(
        codes(&run(&webp_wide, &[], &temp.path().join("g"))),
        ["VDT024", "VDT025"]
    );

    // JPEG carries no alpha, so it can only ever be an opaque background; only
    // its size is in question. `.jpeg` is normalized to the `.jpg` extension.
    let jpeg_sharp = write(
        "sharp.jpeg",
        include_bytes!("fixtures/background_square.jpg"),
    );
    let jpeg_wide = write("wide.jpg", include_bytes!("fixtures/background_wide.jpg"));
    let res_jpeg = temp.path().join("jpeg");
    let output = run(&jpeg_sharp, &[], &res_jpeg);
    assert!(output.status.success(), "{output:?}");
    assert!(codes(&output).is_empty(), "{:?}", codes(&output));
    assert_eq!(
        fs::read(res_jpeg.join("mipmap-nodpi/ic_launcher_background.jpg")).unwrap(),
        fs::read(&jpeg_sharp).unwrap()
    );
    assert_eq!(
        codes(&run(&jpeg_wide, &[], &temp.path().join("h"))),
        ["VDT024", "VDT025"]
    );

    // The format comes from the file's header, not its name, so a WebP saved
    // as .png is still written as a WebP resource.
    let mislabeled = write("mislabeled.png", &fs::read(&webp_sharp).unwrap());
    let res_sniff = temp.path().join("sniff");
    assert!(run(&mislabeled, &[], &res_sniff).status.success());
    assert!(
        res_sniff
            .join("mipmap-nodpi/ic_launcher_background.webp")
            .is_file()
    );

    // Switching raster format clears the other extension.
    assert!(run(&sharp, &[], &res_sniff).status.success());
    assert!(
        res_sniff
            .join("mipmap-nodpi/ic_launcher_background.png")
            .is_file()
    );
    assert!(
        !res_sniff
            .join("mipmap-nodpi/ic_launcher_background.webp")
            .exists()
    );

    // A bitmap cannot be composed into the legacy vector icon.
    let output = run(&sharp, &["--legacy"], &temp.path().join("d"));
    assert!(!output.status.success());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("--legacy composes the background into a vector icon"),
    );

    // A file in none of the formats is refused rather than copied unseen.
    let fake = write("fake.png", b"GIF89a not an icon");
    let output = run(&fake, &[], &temp.path().join("e"));
    assert!(!output.status.success());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("must be a PNG, a WebP, or a JPEG"),
    );

    // Switching to a color leaves the image in place and names it: a @mipmap
    // and a @color never collide, so keeping it breaks nothing.
    let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(["adaptive", "--foreground"])
        .arg(&foreground)
        .args(["--background-color", "#3DDC84", "--fit", "66", "-o"])
        .arg(&res)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        res.join("mipmap-nodpi/ic_launcher_background.png")
            .is_file()
    );
    assert!(res.join("values/ic_launcher_background.xml").is_file());
    assert!(!stderr.contains("removed stale resource"), "{stderr}");
    assert!(
        stderr.contains("mipmap-nodpi/ic_launcher_background.png; remove it"),
        "{stderr}"
    );
}

#[test]
fn cli_adaptive_covers_the_layer_with_a_non_square_background() {
    let temp = tempfile::tempdir().unwrap();
    let foreground = temp.path().join("fg.svg");
    let background = temp.path().join("wide.svg");
    fs::write(
        &foreground,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><circle cx="12" cy="12" r="5"/></svg>"##,
    )
    .unwrap();
    fs::write(
        &background,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="160" height="90"><rect width="160" height="90" fill="#3DDC84"/></svg>"##,
    )
    .unwrap();
    let res = temp.path().join("res");

    // Cover is the default: the wide background reaches every edge, so there
    // is no gap to warn about, only a note naming what the layer cropped.
    let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(["adaptive", "--foreground"])
        .arg(&foreground)
        .arg("--background")
        .arg(&background)
        .args(["--fit", "66", "-o"])
        .arg(&res)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
    assert!(stderr.contains("VDT023"), "{stderr}");
    assert!(
        stderr.contains(
            "scaled the background to cover the 108dp layer, which cropped 44% of the artwork"
        ),
        "{stderr}"
    );
    assert!(!stderr.contains("VDT020"), "{stderr}");

    // The layer is 108dp of paint with nothing left transparent.
    let xml = fs::read_to_string(res.join("drawable-anydpi/ic_launcher_background.xml")).unwrap();
    assert!(xml.contains("android:viewportWidth=\"108\""), "{xml}");
    let mut layer = vdtoolkit::convert(
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="160" height="90"><rect width="160" height="90" fill="#3DDC84"/></svg>"##,
    )
    .unwrap();
    layer
        .fit_adaptive_layer(vdtoolkit::Fit::cover(vdtoolkit::ADAPTIVE_ICON_SIZE))
        .unwrap();
    assert!(layer.fills_adaptive_layer());

    // A square background is unchanged by cover, so it gets no note at all.
    let square = temp.path().join("square.svg");
    fs::write(
        &square,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="108" height="108"><rect width="108" height="108" fill="#3DDC84"/></svg>"##,
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(["adaptive", "--foreground"])
        .arg(&foreground)
        .arg("--background")
        .arg(&square)
        .args(["--fit", "66", "-o"])
        .arg(&res)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
}

#[test]
fn cli_adaptive_warns_when_background_does_not_fill_the_layer() {
    let temp = tempfile::tempdir().unwrap();
    let foreground = temp.path().join("fg.svg");
    let background = temp.path().join("wide.svg");
    fs::write(
        &foreground,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><circle cx="12" cy="12" r="5"/></svg>"##,
    )
    .unwrap();
    fs::write(
        &background,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="160" height="90"><rect width="160" height="90" fill="#3DDC84"/></svg>"##,
    )
    .unwrap();
    let res = temp.path().join("res");

    let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(["adaptive", "--foreground"])
        .arg(&foreground)
        .arg("--background")
        .arg(&background)
        .args(["--fit", "66", "--background-fit", "contain", "-o"])
        .arg(&res)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
    assert!(
        stderr.contains(
            "background content spans 0..108 × 23.6..84.4dp and does not fill the 108dp layer"
        ),
        "{stderr}"
    );
    assert!(
        res.join("drawable-anydpi/ic_launcher_background.xml")
            .is_file()
    );
}

#[test]
fn composes_a_masked_legacy_icon() {
    let logo = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M2 2H22V22H2Z" fill="#102030"/></svg>"##;
    let mut foreground = vdtoolkit::convert(logo).unwrap();
    foreground
        .fit_adaptive_layer(vdtoolkit::Fit::contain(66.0))
        .unwrap();
    let background = vdtoolkit::Asset::solid_adaptive_layer("#803DDC84").unwrap();
    assert!(
        background
            .to_xml()
            .contains("android:fillAlpha=\"0.501961\"")
    );
    assert!(matches!(
        vdtoolkit::Asset::solid_adaptive_layer("#fff"),
        Err(Error::InvalidInput(_))
    ));

    let legacy = vdtoolkit::Asset::legacy_launcher_icon(&background, &foreground);
    let xml = legacy.to_xml();
    // The 72dp visible circle lands on the 44dp keyline centered in 48dp.
    assert!(xml.contains("android:width=\"48dp\""));
    assert!(xml.contains("android:viewportWidth=\"48\""));
    assert!(xml.contains("<clip-path\n        android:pathData=\"M24,2 C"));
    // Layers without clips of their own are not wrapped in groups.
    assert!(!xml.contains("<group>"));
    assert_eq!(legacy.analysis.minimum_api, Some(21));
    assert_eq!(legacy.analysis.compatibility, Compatibility::Exact);
    let metrics = &legacy.analysis.metrics;
    assert_eq!((metrics.paths, metrics.clip_paths), (2, 1));
    assert_eq!(legacy.estimated_xml_bytes(), xml.len());
    // The foreground spans layer 26.5..81.5, which maps to 7.2..40.8.
    let bounds = metrics.content_bounds.unwrap();
    assert_eq!((bounds.left, bounds.right), (0.0, 48.0));

    let rgba = legacy.render_rgba(48, 48).unwrap();
    let pixel = |x: usize, y: usize| {
        let index = (y * 48 + x) * 4;
        [
            rgba[index],
            rgba[index + 1],
            rgba[index + 2],
            rgba[index + 3],
        ]
    };
    assert_eq!(pixel(24, 24), [0x10, 0x20, 0x30, 255]);
    // Above the foreground, inside the mask: the half-transparent background.
    let [red, green, blue, alpha] = pixel(24, 4);
    assert!(alpha.abs_diff(128) <= 1, "{:?}", pixel(24, 4));
    assert!(red.abs_diff(0x3D) <= 2 && green.abs_diff(0xDC) <= 2 && blue.abs_diff(0x84) <= 2);
    // Outside the mask.
    assert_eq!(pixel(24, 0)[3], 0);
    assert_eq!(pixel(1, 1)[3], 0);

    // A gradient background lifts the legacy icon to API 24.
    let gradient = br##"<svg xmlns="http://www.w3.org/2000/svg" width="108" height="108">
        <defs><linearGradient id="g" x1="0" y1="0" x2="108" y2="0" gradientUnits="userSpaceOnUse">
            <stop offset="0" stop-color="#000"/><stop offset="1" stop-color="#FFF"/>
        </linearGradient></defs>
        <rect width="108" height="108" fill="url(#g)"/>
    </svg>"##;
    let mut background = vdtoolkit::convert(gradient).unwrap();
    background
        .fit_adaptive_layer(vdtoolkit::Fit::contain(108.0))
        .unwrap();
    let legacy = vdtoolkit::Asset::legacy_launcher_icon(&background, &foreground);
    assert_eq!(legacy.analysis.minimum_api, Some(24));
}

/// Mirrored blue to orange gradient every 54 units, full bleed on the layer.
const MIRRORED_GRADIENT_BACKGROUND: &[u8] =
    br##"<svg xmlns="http://www.w3.org/2000/svg" width="108" height="108">
    <defs><linearGradient id="g" x1="0" y1="0" x2="54" y2="0"
            gradientUnits="userSpaceOnUse" spreadMethod="reflect">
        <stop offset="0" stop-color="#1267D6"/><stop offset="1" stop-color="#E37A19"/>
    </linearGradient></defs>
    <rect width="108" height="108" fill="url(#g)"/>
</svg>"##;

/// Expected color of the mirrored gradient at layer x.
fn mirrored_gradient_at(x: f32) -> [f32; 3] {
    let t = if x <= 54.0 { x / 54.0 } else { 2.0 - x / 54.0 }.clamp(0.0, 1.0);
    let mix = |a: f32, b: f32| a + (b - a) * t;
    [
        mix(0x12 as f32, 0xE3 as f32),
        mix(0x67 as f32, 0x7A as f32),
        mix(0xD6 as f32, 0x19 as f32),
    ]
}

#[test]
fn renders_legacy_gradients_like_the_vector() {
    let logo = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M2 2H22V22H2Z" fill="#102030"/></svg>"##;
    let mut foreground = vdtoolkit::convert(logo).unwrap();
    foreground
        .fit_adaptive_layer(vdtoolkit::Fit::contain(66.0))
        .unwrap();
    let mut background = vdtoolkit::convert(MIRRORED_GRADIENT_BACKGROUND).unwrap();
    background
        .fit_adaptive_layer(vdtoolkit::Fit::contain(108.0))
        .unwrap();
    let legacy = vdtoolkit::Asset::legacy_launcher_icon(&background, &foreground);
    assert_eq!(legacy.analysis.minimum_api, Some(24));

    let size = 192;
    let rgba = legacy.render_rgba(size, size).unwrap();
    let (scale, offset) = (44.0 / 72.0, -9.0);
    let sample = |layer_x: f32, layer_y: f32| {
        let per_unit = size as f32 / 48.0;
        let x = ((layer_x * scale + offset) * per_unit) as usize;
        let y = ((layer_y * scale + offset) * per_unit) as usize;
        let index = (y * size as usize + x) * 4;
        // Layer coordinate of the pixel center actually sampled.
        let center_x = ((x as f32 + 0.5) / per_unit - offset) / scale;
        (&rgba[index..index + 4], center_x)
    };
    // Above the foreground and inside the mask, on both sides of the mirror
    // axis and at the axis itself.
    for layer_x in [40.0, 54.0, 68.0] {
        let (pixel, center_x) = sample(layer_x, 26.0);
        let expected = mirrored_gradient_at(center_x);
        assert_eq!(pixel[3], 255, "x {layer_x}");
        for channel in 0..3 {
            assert!(
                (pixel[channel] as f32 - expected[channel]).abs() <= 3.0,
                "x {layer_x}: {pixel:?} vs {expected:?}"
            );
        }
    }
    // Reflect, not clamp: equal distances from the axis match.
    let (left, _) = sample(40.0, 26.0);
    let (right, _) = sample(68.0 + 0.5 * 72.0 / 44.0 / 4.0, 26.0);
    assert!(
        left.iter().zip(right).all(|(a, b)| a.abs_diff(*b) <= 2),
        "{left:?} {right:?}"
    );

    let webp = legacy.to_webp(size, size).unwrap();
    assert!(webp.starts_with(b"RIFF"));
    assert_eq!(&webp[8..16], b"WEBPVP8L");
    assert_eq!(webp, legacy.to_webp(size, size).unwrap());
    let (width, height, decoded) = decode_webp(&webp);
    assert_eq!((width, height), (size, size));
    assert_eq!(decoded, rgba);
    assert!(matches!(legacy.to_webp(0, 48), Err(Error::InvalidInput(_))));
}

#[test]
fn cli_legacy_removes_the_other_layout_when_art_changes() {
    let temp = tempfile::tempdir().unwrap();
    let foreground = temp.path().join("fg.svg");
    let gradient = temp.path().join("gradient.svg");
    fs::write(
        &foreground,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M2 2H22V22H2Z" fill="#102030"/></svg>"##,
    )
    .unwrap();
    fs::write(&gradient, MIRRORED_GRADIENT_BACKGROUND).unwrap();
    let res = temp.path().join("res");
    let run = |background: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
            .args(["adaptive", "--foreground"])
            .arg(&foreground)
            .args(background)
            .args(["--fit", "66", "--legacy", "-o"])
            .arg(&res)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stderr).unwrap()
    };
    let split = [
        "mipmap-anydpi-v24/ic_launcher.xml",
        "mipmap-anydpi-v24/ic_launcher_round.xml",
        "mipmap-mdpi/ic_launcher.webp",
        "mipmap-xxxhdpi/ic_launcher_round.webp",
    ];
    let plain = ["mipmap/ic_launcher.xml", "mipmap/ic_launcher_round.xml"];

    // API 24 art, then API 21 art with the same name: the qualified files
    // that Android 24 and 25 would still prefer are removed.
    let stderr = run(&["--background", gradient.to_str().unwrap()]);
    assert!(!stderr.contains("removed"), "{stderr}");
    let stderr = run(&["--background-color", "#3DDC84"]);
    // The twelve legacy files would outrank the new icon, so they go. The
    // drawable the SVG background wrote is a @drawable and the new background
    // a @color, so it collides with nothing: it is named, not deleted.
    assert_eq!(
        stderr.matches("removed stale resource").count(),
        12,
        "{stderr}"
    );
    assert!(
        stderr.contains("drawable-anydpi/ic_launcher_background.xml; remove it"),
        "{stderr}"
    );
    assert!(
        res.join("drawable-anydpi/ic_launcher_background.xml")
            .is_file()
    );
    for relative in split {
        assert!(!res.join(relative).exists(), "{relative} should be gone");
    }
    for relative in plain {
        assert!(res.join(relative).is_file(), "{relative}");
    }

    // And back again.
    let stderr = run(&["--background", gradient.to_str().unwrap()]);
    // The two plain legacy files go; the color resource is named, not deleted.
    assert_eq!(
        stderr.matches("removed stale resource").count(),
        2,
        "{stderr}"
    );
    assert!(
        stderr.contains("values/ic_launcher_background.xml; remove it"),
        "{stderr}"
    );
    assert!(res.join("values/ic_launcher_background.xml").is_file());
    for relative in plain {
        assert!(!res.join(relative).exists(), "{relative} should be gone");
    }
    for relative in split {
        assert!(res.join(relative).is_file(), "{relative}");
    }
}

#[test]
fn cli_legacy_splits_vector_and_webps_when_art_needs_api_24() {
    let temp = tempfile::tempdir().unwrap();
    let foreground = temp.path().join("fg.svg");
    let background = temp.path().join("gradient.svg");
    fs::write(
        &foreground,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M2 2H22V22H2Z" fill="#102030"/></svg>"##,
    )
    .unwrap();
    fs::write(&background, MIRRORED_GRADIENT_BACKGROUND).unwrap();
    let run = |res: &std::path::Path| {
        let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
            .args(["adaptive", "--foreground"])
            .arg(&foreground)
            .arg("--background")
            .arg(&background)
            .args(["--fit", "56", "--legacy", "-o"])
            .arg(res)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let (first, second) = (temp.path().join("a"), temp.path().join("b"));
    let listed = run(&first);
    run(&second);

    let mut foreground_asset = vdtoolkit::convert(&fs::read(&foreground).unwrap()).unwrap();
    foreground_asset
        .fit_adaptive_layer(vdtoolkit::Fit::contain(56.0))
        .unwrap();
    let mut background_asset = vdtoolkit::convert(&fs::read(&background).unwrap()).unwrap();
    background_asset
        .fit_adaptive_layer(vdtoolkit::Fit::cover(vdtoolkit::ADAPTIVE_ICON_SIZE))
        .unwrap();
    let legacy = vdtoolkit::Asset::legacy_launcher_icon(&background_asset, &foreground_asset);

    assert!(!first.join("mipmap").exists());
    let vector = fs::read_to_string(first.join("mipmap-anydpi-v24/ic_launcher.xml")).unwrap();
    assert!(vector.contains("<gradient"));
    assert_eq!(
        fs::read_to_string(first.join("mipmap-anydpi-v24/ic_launcher_round.xml")).unwrap(),
        vector
    );
    for (density, pixels) in vdtoolkit::LEGACY_ICON_DENSITIES {
        for name in ["ic_launcher", "ic_launcher_round"] {
            let relative = format!("mipmap-{density}/{name}.webp");
            assert!(listed.contains(&relative), "{listed}");
            let webp = fs::read(first.join(&relative)).unwrap();
            assert!(webp.starts_with(b"RIFF"), "{relative}");
            assert_eq!(&webp[8..16], b"WEBPVP8L", "{relative}");
            let (width, height, decoded) = decode_webp(&webp);
            assert_eq!((width, height), (pixels, pixels), "{relative}");
            assert_eq!(
                decoded,
                legacy.render_rgba(pixels, pixels).unwrap(),
                "{relative}"
            );
            assert_eq!(
                webp,
                fs::read(second.join(&relative)).unwrap(),
                "{relative}"
            );
        }
    }
}

#[test]
fn writes_adaptive_icon_resources() {
    assert_eq!(
        vdtoolkit::adaptive_icon_xml("@color/bg", "@drawable/fg", Some("@drawable/mono")),
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <adaptive-icon xmlns:android=\"http://schemas.android.com/apk/res/android\">\n\
         \x20   <background android:drawable=\"@color/bg\"/>\n\
         \x20   <foreground android:drawable=\"@drawable/fg\"/>\n\
         \x20   <monochrome android:drawable=\"@drawable/mono\"/>\n\
         </adaptive-icon>\n"
    );
    assert!(
        !vdtoolkit::adaptive_icon_xml("@color/bg", "@drawable/fg", None).contains("monochrome")
    );
    assert_eq!(
        vdtoolkit::color_resource_xml("ic_launcher_background", "#3DDC84"),
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<resources>\n\
         \x20   <color name=\"ic_launcher_background\">#3DDC84</color>\n</resources>\n"
    );
}

#[test]
fn fit_within_scales_size_but_keeps_the_viewport() {
    let mut asset = vdtoolkit::convert(LARGE).unwrap();
    assert!(!asset.fit_within(500.0));
    assert!(asset.fit_within(200.0));
    let xml = asset.to_xml();
    assert!(xml.contains("android:width=\"200dp\""));
    assert!(xml.contains("android:height=\"133dp\""));
    assert!(xml.contains("android:viewportWidth=\"480\""));
    assert!(xml.contains("android:viewportHeight=\"320\""));
    assert_eq!(asset.analysis.metrics.width, 200.0);
    assert_eq!(asset.analysis.metrics.height, 133.0);
    assert_eq!(asset.estimated_xml_bytes(), xml.len());
    assert!(asset.analysis.diagnostics.is_empty());

    let tall = br##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="600">
        <path d="M0 0H100V600Z" fill="#123456"/>
    </svg>"##;
    let mut asset = vdtoolkit::convert(tall).unwrap();
    assert!(asset.fit_within(300.0));
    let xml = asset.to_xml();
    assert!(xml.contains("android:width=\"50dp\""));
    assert!(xml.contains("android:height=\"300dp\""));
    assert!(
        asset
            .analysis
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code.as_str() == "VDT016")
    );
}

#[test]
fn convert_prints_large_dimension_warnings_to_stderr() {
    let dir = std::env::temp_dir().join(format!("vdtoolkit-large-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let input = dir.join("large.svg");
    fs::write(&input, LARGE).unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(["convert", input.to_str().unwrap()])
        .output()
        .unwrap();
    fs::remove_dir_all(&dir).unwrap();

    assert!(output.status.success());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("warning: "));
    assert!(stderr.contains("VDT016"));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("android:width=\"480dp\""));
}

#[test]
fn cli_adaptive_writes_layers_icon_and_color_resource() {
    let temp = tempfile::tempdir().unwrap();
    let foreground = temp.path().join("fg.svg");
    let background = temp.path().join("bg.svg");
    fs::write(
        &foreground,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M12 7L7 17h10z" fill="#3DDC84"/></svg>"##,
    )
    .unwrap();
    fs::write(
        &background,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="108" height="108"><rect width="108" height="108" fill="#FFFFFF"/></svg>"##,
    )
    .unwrap();
    let res = temp.path().join("res");

    let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(["adaptive", "--foreground"])
        .arg(&foreground)
        .arg("--background")
        .arg(&background)
        .arg("--monochrome")
        .arg(&foreground)
        .args(["--fit", "66", "-o"])
        .arg(&res)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(stdout.lines().count(), 5);
    let stderr = String::from_utf8(output.stderr).unwrap();
    // One shared optical note for the pair, and no safe-zone finding.
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
    assert!(
        stderr.contains("VDT029")
            && stderr.contains("4.7dp up")
            && stderr.contains("viewBox padding"),
        "{stderr}"
    );

    let foreground_xml =
        fs::read_to_string(res.join("drawable-anydpi/ic_launcher_foreground.xml")).unwrap();
    assert!(foreground_xml.contains("android:width=\"108dp\""));
    assert!(foreground_xml.contains("android:pathData=\"M54,40.25 L40.25,67.75 L67.75,67.75 Z\""));
    let background_xml =
        fs::read_to_string(res.join("drawable-anydpi/ic_launcher_background.xml")).unwrap();
    assert!(background_xml.contains("android:pathData=\"M0,0 L108,0 L108,108 L0,108 Z\""));
    assert_eq!(
        fs::read_to_string(res.join("drawable-anydpi/ic_launcher_monochrome.xml")).unwrap(),
        foreground_xml
    );
    let icon = fs::read_to_string(res.join("mipmap-anydpi-v26/ic_launcher.xml")).unwrap();
    assert!(icon.contains("<background android:drawable=\"@drawable/ic_launcher_background\"/>"));
    assert!(icon.contains("<foreground android:drawable=\"@drawable/ic_launcher_foreground\"/>"));
    assert!(icon.contains("<monochrome android:drawable=\"@drawable/ic_launcher_monochrome\"/>"));
    assert_eq!(
        fs::read_to_string(res.join("mipmap-anydpi-v26/ic_launcher_round.xml")).unwrap(),
        icon
    );

    // A solid background becomes a color resource, and --name renames everything.
    let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(["adaptive", "--foreground"])
        .arg(&foreground)
        .args(["--background-color", "3ddc84", "--name", "ic_app", "-o"])
        .arg(&res)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        fs::read_to_string(res.join("values/ic_app_background.xml")).unwrap(),
        vdtoolkit::compact_xml(&vdtoolkit::color_resource_xml(
            "ic_app_background",
            "#3DDC84"
        ))
    );
    let icon = fs::read_to_string(res.join("mipmap-anydpi-v26/ic_app.xml")).unwrap();
    assert!(icon.contains("<background android:drawable=\"@color/ic_app_background\"/>"));
    assert!(icon.contains("<foreground android:drawable=\"@drawable/ic_app_foreground\"/>"));
    assert!(!icon.contains("monochrome"));
    assert!(res.join("drawable-anydpi/ic_app_foreground.xml").is_file());
    assert!(!res.join("drawable-anydpi/ic_app_background.xml").exists());
    assert!(!res.join("mipmap").exists());

    // The default fit leaves a plain logo outside the safe zone; --legacy
    // adds the masked fallback icon.
    // Drawn edge to edge, so the run also shows the CLI printing the finding.
    let edge = temp.path().join("edge.svg");
    fs::write(
        &edge,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M12 2L2 22h20z" fill="#3DDC84"/></svg>"##,
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(["adaptive", "--foreground"])
        .arg(&edge)
        .args([
            "--background-color",
            "#3DDC84",
            "--name",
            "ic_old",
            "--legacy",
            "-o",
        ])
        .arg(&res)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("warning:"), "{stderr}");
    assert!(
        stderr.contains("past the 36dp a circular launcher mask shows"),
        "{stderr}"
    );
    let legacy = fs::read_to_string(res.join("mipmap/ic_old.xml")).unwrap();
    assert!(legacy.contains("android:width=\"48dp\""));
    assert!(legacy.contains("<clip-path"));
    assert!(legacy.contains("android:fillColor=\"#3DDC84\""));
    assert_eq!(
        fs::read_to_string(res.join("mipmap/ic_old_round.xml")).unwrap(),
        legacy
    );
}

#[test]
fn cli_adaptive_rejects_bad_input_without_writing() {
    let temp = tempfile::tempdir().unwrap();
    let foreground = temp.path().join("fg.svg");
    let text = temp.path().join("text.svg");
    fs::write(
        &foreground,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M12 7L7 17h10z"/></svg>"##,
    )
    .unwrap();
    fs::write(
        &text,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><text>x</text></svg>"##,
    )
    .unwrap();
    let res = temp.path().join("res");
    let run = |extra: &[&str], layer: &std::path::Path| {
        Command::new(env!("CARGO_BIN_EXE_vdt"))
            .args(["adaptive", "--foreground"])
            .arg(layer)
            .args(extra)
            .arg("-o")
            .arg(&res)
            .output()
            .unwrap()
    };

    let cases: [(&[&str], &std::path::Path, &str); 6] = [
        (&[], &foreground, "--background"),
        (&["--background-color", "#fff"], &foreground, "#RRGGBB"),
        (
            &["--background-color", "#ffffff", "--name", "Icon"],
            &foreground,
            "resource name",
        ),
        (
            &["--background-color", "#ffffff", "--fit", "0"],
            &foreground,
            "--fit",
        ),
        (&["--background-color", "#ffffff"], &text, "VDT006"),
        (
            &["--background", text.to_str().unwrap()],
            &foreground,
            "not exactly representable",
        ),
    ];
    for (extra, layer, message) in cases {
        let output = run(extra, layer);
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(!output.status.success(), "{extra:?}");
        assert!(stderr.contains(message), "{extra:?}: {stderr}");
    }
    assert!(!res.exists());
}

#[test]
fn notification_icons_flatten_paint_to_white_and_keep_opacity() {
    let source =
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 48 48">
        <path d="M8 8H40V40H8Z" fill="#FF0000" fill-opacity="0.5"/>
        <path d="M16 16H32V32H16Z" fill="none" stroke="#00FF00" stroke-width="4"/>
    </svg>"##;

    let mut asset = vdtoolkit::convert(source).unwrap();
    let flattening = asset
        .to_notification_icon(vdtoolkit::Fit::contain(vdtoolkit::NOTIFICATION_ICON_SIZE))
        .unwrap();
    let xml = asset.to_xml();

    assert_eq!(flattening.colors, 2);
    assert_eq!(flattening.gradients, 0);
    assert!(!flattening.is_empty());
    assert!(xml.contains("android:width=\"24dp\""));
    assert!(xml.contains("android:height=\"24dp\""));
    assert!(xml.contains("android:viewportWidth=\"24\""));
    assert!(!xml.contains("#FF0000"));
    assert!(!xml.contains("#00FF00"));
    assert_eq!(xml.matches("\"#FFFFFF\"").count(), 2);
    assert!(xml.contains("android:fillAlpha=\"0.5\""));
    // 48 units fit into 24dp: scale 0.5, no offset. Stroke width scales too.
    assert!(xml.contains("android:pathData=\"M4,4 L20,4 L20,20 L4,20 Z\""));
    assert!(xml.contains("android:strokeWidth=\"2\""));
    assert_eq!(asset.estimated_xml_bytes(), xml.len());
    assert_eq!(asset.analysis.minimum_api, Some(21));
}

#[test]
fn notification_icons_fit_smaller_squares_and_reject_other_sizes() {
    let source = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <path d="M0 0H24V24H0Z" fill="#000000"/>
    </svg>"##;

    let mut asset = vdtoolkit::convert(source).unwrap();
    asset
        .to_notification_icon(vdtoolkit::Fit::contain(
            vdtoolkit::NOTIFICATION_ICON_LIVE_AREA,
        ))
        .unwrap();

    // 24 units into a centered 20dp square: scale 0.833, offset 2 on each side.
    assert!(
        asset
            .to_xml()
            .contains("android:pathData=\"M2,2 L22,2 L22,22 L2,22 Z\"")
    );
    let bounds = asset.analysis.metrics.content_bounds.unwrap();
    assert_eq!((bounds.left, bounds.right), (2.0, 22.0));

    assert!(matches!(
        asset.to_notification_icon(vdtoolkit::Fit::contain(0.0)),
        Err(Error::InvalidInput(_))
    ));
    assert!(matches!(
        asset.to_notification_icon(vdtoolkit::Fit::contain(25.0)),
        Err(Error::InvalidInput(_))
    ));
}

#[test]
fn notification_icons_flatten_gradients_and_keep_varying_opacity() {
    let uniform = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><linearGradient id="g" x1="0" y1="0" x2="24" y2="0" gradientUnits="userSpaceOnUse">
            <stop offset="0" stop-color="#123456"/><stop offset="1" stop-color="#ABCDEF"/>
        </linearGradient></defs>
        <path d="M4 4H20V20H4Z" fill="url(#g)" fill-opacity="0.5"/>
    </svg>"##;

    let mut asset = vdtoolkit::convert(uniform).unwrap();
    assert_eq!(asset.analysis.minimum_api, Some(24));
    let flattening = asset
        .to_notification_icon(vdtoolkit::Fit::contain(vdtoolkit::NOTIFICATION_ICON_SIZE))
        .unwrap();
    let xml = asset.to_xml();

    // Every stop is opaque, so the gradient is only color: it becomes solid
    // white, and the drawable no longer needs API 24.
    assert_eq!((flattening.colors, flattening.gradients), (2, 1));
    assert!(!xml.contains("aapt:attr"));
    assert!(xml.contains("android:fillColor=\"#FFFFFF\""));
    assert!(xml.contains("android:fillAlpha=\"0.5\""));
    assert_eq!(asset.analysis.minimum_api, Some(21));
    assert!(
        !asset
            .analysis
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code.as_str() == "VDT004"),
        "{:?}",
        asset.analysis.diagnostics
    );

    let fading = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><linearGradient id="g" x1="0" y1="0" x2="24" y2="0" gradientUnits="userSpaceOnUse">
            <stop offset="0" stop-color="#123456" stop-opacity="1"/>
            <stop offset="1" stop-color="#123456" stop-opacity="0"/>
        </linearGradient></defs>
        <path d="M4 4H20V20H4Z" fill="url(#g)"/>
    </svg>"##;

    let mut asset = vdtoolkit::convert(fading).unwrap();
    asset
        .to_notification_icon(vdtoolkit::Fit::contain(vdtoolkit::NOTIFICATION_ICON_SIZE))
        .unwrap();
    let xml = asset.to_xml();

    // The opacity ramp is what the icon is made of, so the gradient stays,
    // with white stops.
    assert!(xml.contains("aapt:attr"));
    assert!(!xml.contains("#123456"));
    assert!(xml.contains("android:color=\"#FFFFFF\""));
    assert!(xml.contains("android:color=\"#00FFFFFF\""));
    assert_eq!(asset.analysis.minimum_api, Some(24));
    let notes: Vec<&str> = asset
        .analysis
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code.as_str() == "VDT004")
        .map(|diagnostic| diagnostic.message.as_str())
        .collect();
    assert_eq!(notes, ["needs API 24 for gradients"]);
}

#[test]
fn notification_lowering_ignores_only_uniform_alpha_gradient_geometry() {
    use vdtoolkit::{Fit, IconKind};
    let temp = tempfile::tempdir().unwrap();
    for (name, tag, geometry, ordinary_supported) in [
        (
            "focal",
            "radialGradient",
            r#"cx="12" cy="12" r="8" fx="8""#,
            false,
        ),
        (
            "focal-radius",
            "radialGradient",
            r#"cx="12" cy="12" r="8" fr="2""#,
            false,
        ),
        (
            "ellipse",
            "radialGradient",
            r#"cx="6" cy="12" r="8" gradientTransform="scale(2 1)""#,
            false,
        ),
        (
            "skew",
            "radialGradient",
            r#"cx="6" cy="12" r="8" gradientTransform="skewX(30)""#,
            false,
        ),
        (
            "singular-linear",
            "linearGradient",
            r#"x2="24" gradientTransform="matrix(1 1 1 1 0 0)""#,
            false,
        ),
        (
            "singular-radial",
            "radialGradient",
            r#"cx="12" cy="12" r="8" gradientTransform="matrix(1 1 1 1 0 0)""#,
            true,
        ),
    ] {
        // Different floats on the same side of the alpha-byte boundary must
        // collapse; crossing it must retain the gradient's geometry checks.
        for (end_opacity, uniform) in [("0.5001", true), ("0.4999", false)] {
            let source = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
                <defs><{tag} id="g" gradientUnits="userSpaceOnUse" {geometry}>
                    <stop stop-color="#123456" stop-opacity="0.5"/>
                    <stop offset="1" stop-color="#ABCDEF" stop-opacity="{end_opacity}"/>
                </{tag}></defs>
                <path d="M4 4H20V20H4Z" fill="url(#g)" fill-opacity="0.6"
                    stroke="url(#g)" stroke-opacity="0.3" stroke-width="2"/>
                <path d="M9 9H11V11H9Z" fill="#123456"/>
            </svg>"##
            );
            let bytes = source.as_bytes();
            assert_eq!(
                vdtoolkit::convert(bytes).is_ok(),
                ordinary_supported,
                "{name}"
            );
            for kind in [IconKind::AdaptiveForeground, IconKind::AdaptiveBackground] {
                assert_eq!(
                    vdtoolkit::analyze_as(bytes, kind, kind.default_fit())
                        .unwrap()
                        .compatibility
                        .is_convertible(false),
                    ordinary_supported,
                    "{name}"
                );
            }
            let analysis =
                vdtoolkit::analyze_as(bytes, IconKind::Notification, Fit::contain(24.0)).unwrap();
            let converted = vdtoolkit::convert_as_with_options(
                bytes,
                IconKind::Notification,
                Fit::contain(24.0),
                false,
            );
            assert_eq!(converted.is_ok(), uniform, "{name}: {analysis:?}");
            assert_eq!(
                analysis.compatibility.is_convertible(false),
                uniform,
                "{name}"
            );
            let approximate = vdtoolkit::analyze_as_with_options(
                bytes,
                IconKind::Notification,
                Fit::contain(24.0),
                true,
            )
            .unwrap();
            let focal = name.starts_with("focal");
            assert_eq!(
                approximate.compatibility.is_convertible(true),
                uniform || focal,
                "{name}"
            );
            if !uniform && focal {
                assert_eq!(approximate.compatibility, Compatibility::Approximate);
                assert_eq!(approximate.minimum_api, Some(24));
            }
            if let Ok(asset) = converted {
                assert_eq!(
                    serde_json::to_value(asset.clone().into_analysis()).unwrap(),
                    serde_json::to_value(&analysis).unwrap()
                );
                let xml = asset.to_xml();
                assert!(!xml.contains("<gradient"), "{name}: {xml}");
                assert!(xml.contains(r#"android:fillAlpha="0.3""#), "{xml}");
                assert!(xml.contains(r#"android:strokeAlpha="0.15""#), "{xml}");
                assert_eq!(analysis.minimum_api, Some(21));
                assert!(analysis.diagnostics.iter().any(|d| d.code == DiagnosticCode::PaintFlattened
                    && d.message == "flattened 2 colors and 2 gradients to white; Android tints the alpha channel only"), "{analysis:?}");
                let rgba = asset.render_rgba(24, 24).unwrap();
                assert_eq!(
                    &rgba[(7 * 24 + 7) * 4..(7 * 24 + 7) * 4 + 4],
                    &[255, 255, 255, 77]
                );
            } else {
                assert_eq!(analysis.minimum_api, None);
                assert!(
                    analysis
                        .diagnostics
                        .iter()
                        .any(|d| d.code == DiagnosticCode::UnsupportedGradient)
                );
            }
            let input = temp.path().join(format!("{name}-{uniform}.svg"));
            fs::write(&input, bytes).unwrap();
            for args in [
                vec!["notification"],
                vec!["check", "--as", "notification"],
                vec!["inspect", "--as", "notification", "--format", "json"],
            ] {
                let result = Command::new(env!("CARGO_BIN_EXE_vdt"))
                    .args(&args)
                    .arg(&input)
                    .output()
                    .unwrap();
                assert_eq!(
                    result.status.success(),
                    uniform,
                    "{name} {args:?}: {}",
                    String::from_utf8_lossy(&result.stderr)
                );
                if args[0] == "inspect" {
                    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
                    assert_eq!(
                        report[0]["minimum_api"],
                        if uniform {
                            serde_json::json!(21)
                        } else {
                            serde_json::Value::Null
                        }
                    );
                }
            }
        }
    }
}

#[test]
fn notification_lowering_keeps_group_alpha_and_remaining_api_requirements() {
    let source = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><radialGradient id="g" fx="0.2" gradientTransform="skewX(30)">
            <stop stop-color="#123456" stop-opacity="0.4"/>
            <stop offset="1" stop-color="#ABCDEF" stop-opacity="0.4"/>
        </radialGradient></defs>
        <g opacity="0.5"><path d="M4 4H20V20H4Z" fill="url(#g)" fill-opacity="0.6"/></g>
    </svg>"##;
    for (rule, api) in [("nonzero", 21), ("evenodd", 24)] {
        let source = source.replace("<path ", &format!(r#"<path fill-rule="{rule}" "#));
        let asset = vdtoolkit::convert_as_with_options(
            source.as_bytes(),
            vdtoolkit::IconKind::Notification,
            vdtoolkit::Fit::contain(24.0),
            false,
        )
        .unwrap();
        assert_eq!(asset.analysis.minimum_api, Some(api));
        let xml = asset.to_xml();
        assert!(!xml.contains("<gradient"));
        assert!(xml.contains(r#"android:fillAlpha="0.12""#), "{xml}");
        let api_notes: Vec<_> = asset
            .analysis
            .diagnostics
            .iter()
            .filter(|d| d.code == DiagnosticCode::ApiLevelRequirement)
            .collect();
        if api == 24 {
            assert_eq!(api_notes.len(), 1);
            assert!(api_notes[0].message.contains("even-odd"));
            assert!(!api_notes[0].message.contains("gradients"));
        } else {
            assert!(api_notes.is_empty());
        }
    }
}

#[test]
fn painted_coverage_separates_silhouettes_from_plates() {
    let plate = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <path d="M0 0H24V24H0Z" fill="#101010"/>
    </svg>"##;
    let silhouette = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <path d="M10 10H14V14H10Z" fill="#101010"/>
    </svg>"##;
    let empty = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"></svg>"##;

    assert_eq!(vdtoolkit::convert(plate).unwrap().painted_coverage(), 1.0);
    let coverage = vdtoolkit::convert(silhouette).unwrap().painted_coverage();
    assert!((coverage - 16.0 / 576.0).abs() < 1e-6, "{coverage}");
    assert_eq!(vdtoolkit::convert(empty).unwrap().painted_coverage(), 0.0);
}

#[test]
fn cli_notification_writes_white_icons_and_warns_about_plates() {
    let temp = tempfile::tempdir().unwrap();
    let icons = temp.path().join("icons");
    fs::create_dir(&icons).unwrap();
    fs::write(
        icons.join("bell.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M12 7L7 17h10z" fill="#3DDC84"/></svg>"##,
    )
    .unwrap();
    fs::write(
        icons.join("plate.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><rect width="24" height="24" fill="#101010"/></svg>"##,
    )
    .unwrap();
    let drawable = temp.path().join("res/drawable");

    let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .arg("notification")
        .arg(&icons)
        .arg("-o")
        .arg(&drawable)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains("note: ")
            && stderr.contains("bell.svg: VDT021  flattened 1 color to white"),
        "{stderr}"
    );
    assert!(
        stderr.contains("warning: ")
            && stderr.contains("plate.svg: VDT017  artwork paints 100% of the 24dp canvas"),
        "{stderr}"
    );
    assert!(!stderr.contains("bell.svg: VDT017"), "{stderr}");

    let bell = fs::read_to_string(drawable.join("bell.xml")).unwrap();
    assert!(bell.contains("android:width=\"24dp\""));
    assert!(bell.contains("android:fillColor=\"#FFFFFF\""));
    assert!(!bell.contains("#3DDC84"));

    // A directory of icons needs somewhere to write them.
    let missing = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .arg("notification")
        .arg(&icons)
        .output()
        .unwrap();
    assert_eq!(missing.status.code(), Some(1));
    assert!(
        String::from_utf8(missing.stderr)
            .unwrap()
            .contains("directory conversion requires an output directory")
    );
}

#[test]
fn cli_notification_warns_about_the_output_not_the_source() {
    let temp = tempfile::tempdir().unwrap();
    // Content bounds come before clipping, so only rendering sees that this
    // square is clipped away entirely.
    let clipped = temp.path().join("clipped.svg");
    fs::write(
        &clipped,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><clipPath id="c"><rect x="40" y="40" width="4" height="4"/></clipPath><rect width="24" height="24" fill="#3DDC84" clip-path="url(#c)"/></svg>"##,
    )
    .unwrap();
    // 500dp draws slowly as a source, but the icon is written at 24dp.
    let large = temp.path().join("large.svg");
    fs::write(
        &large,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="500" height="500"><path d="M100 100H400V400H100Z" fill="#101010"/></svg>"##,
    )
    .unwrap();

    let stderr = |icon: &std::path::Path| {
        let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
            .arg("notification")
            .arg(icon)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stderr).unwrap()
    };
    let clipped = stderr(&clipped);
    assert!(
        clipped.contains("no painted content, so the notification icon is invisible"),
        "{clipped}"
    );
    let large = stderr(&large);
    assert!(!large.contains("VDT016"), "{large}");
}

#[test]
fn cli_notification_optimize_shortens_numbers_without_moving_the_artwork() {
    let temp = tempfile::tempdir().unwrap();
    let icon = temp.path().join("bell.svg");
    fs::write(
        &icon,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 48 48"><path d="M24.00001 4.333333L4.6666 43.99999h38.66666z" fill="#3DDC84"/></svg>"##,
    )
    .unwrap();

    let run = |extra: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
            .arg("notification")
            .arg(&icon)
            .args(extra)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let plain = run(&[]);
    let optimized = run(&["--optimize"]);
    let pretty = run(&["--pretty"]);

    assert!(!plain.contains('\n'));
    assert!(pretty.contains('\n'));
    assert!(
        plain.contains("android:pathData=\"M12.000005,2.166667"),
        "{plain}"
    );
    assert!(
        optimized.contains("android:pathData=\"M12 2.167L2.333 22H21.667Z\""),
        "{optimized}"
    );
    assert!(optimized.len() < plain.len());
    // Optimizing runs after the fit, so the canvas and the white paint stand.
    assert!(optimized.contains("android:width=\"24dp\""));
    assert!(optimized.contains("android:fillColor=\"#FFFFFF\""));
}

#[test]
fn cli_adaptive_optimize_shortens_every_drawable_and_keeps_webps_identical() {
    let temp = tempfile::tempdir().unwrap();
    let foreground = temp.path().join("fg.svg");
    let background = temp.path().join("bg.svg");
    // Fitting 48 units into 66dp scales by 1.375, which turns these
    // coordinates into long decimals in every layer.
    fs::write(
        &foreground,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 48 48"><path d="M24.00001 4.333333L4.6666 43.99999h38.66666z" fill="#3DDC84"/></svg>"##,
    )
    .unwrap();
    // A gradient needs API 24, so --legacy renders lossless WebPs from the
    // vector.
    fs::write(
        &background,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
        <defs><linearGradient id="g" x1="0.3333" y1="0" x2="99.6667" y2="100" gradientUnits="userSpaceOnUse">
            <stop offset="0" stop-color="#123456"/><stop offset="1" stop-color="#ABCDEF"/>
        </linearGradient></defs>
        <rect width="100" height="100" fill="url(#g)"/></svg>"##,
    )
    .unwrap();

    let run = |res: &std::path::Path, extra: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
            .args(["adaptive", "--foreground"])
            .arg(&foreground)
            .arg("--background")
            .arg(&background)
            .arg("--monochrome")
            .arg(&foreground)
            .args(["--fit", "66", "--legacy"])
            .args(extra)
            .arg("-o")
            .arg(res)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let plain = temp.path().join("plain");
    let optimized = temp.path().join("optimized");
    let again = temp.path().join("again");
    run(&plain, &[]);
    run(&optimized, &["--optimize"]);
    run(&again, &["--optimize"]);

    let read =
        |res: &std::path::Path, relative: &str| fs::read_to_string(res.join(relative)).unwrap();
    let plain_foreground = read(&plain, "drawable-anydpi/ic_launcher_foreground.xml");
    let foreground_xml = read(&optimized, "drawable-anydpi/ic_launcher_foreground.xml");
    assert!(
        plain_foreground.contains("android:pathData=\"M54.00001,26.958332"),
        "{plain_foreground}"
    );
    assert!(
        foreground_xml.contains("android:pathData=\"M54 26.958L27.417 81.5H80.583Z\""),
        "{foreground_xml}"
    );
    assert!(foreground_xml.contains("android:width=\"108dp\""));
    assert!(foreground_xml.len() < plain_foreground.len());
    assert_eq!(
        read(&optimized, "drawable-anydpi/ic_launcher_monochrome.xml"),
        foreground_xml
    );
    let background_xml = read(&optimized, "drawable-anydpi/ic_launcher_background.xml");
    assert!(
        background_xml.contains("android:startX=\"0.36\""),
        "{background_xml}"
    );
    assert!(
        background_xml.contains("android:endX=\"107.64\""),
        "{background_xml}"
    );
    assert!(background_xml.contains("android:pathData=\"M0 0H108V108H0Z\""));
    let legacy = read(&optimized, "mipmap-anydpi-v24/ic_launcher.xml");
    let plain_legacy = read(&plain, "mipmap-anydpi-v24/ic_launcher.xml");
    assert!(
        plain_legacy.contains("M24.000008,7.474537"),
        "{plain_legacy}"
    );
    assert!(
        plain_legacy.contains("M-9.000002,-9.000002"),
        "{plain_legacy}"
    );
    assert!(legacy.contains("M-9-9H57V57H-9Z"), "{legacy}");
    assert!(
        legacy.contains("M24 7.475L7.755 40.806H40.245Z"),
        "{legacy}"
    );
    assert!(legacy.len() < plain_legacy.len());

    // The WebPs are rendered from the exact legacy vector, so they come out
    // byte-identical with and without --optimize, and the whole run is
    // deterministic.
    for (density, _) in vdtoolkit::LEGACY_ICON_DENSITIES {
        for name in ["ic_launcher.webp", "ic_launcher_round.webp"] {
            let relative = format!("mipmap-{density}/{name}");
            let bytes = fs::read(optimized.join(&relative)).unwrap();
            assert_eq!(
                bytes,
                fs::read(plain.join(&relative)).unwrap(),
                "{relative}"
            );
            assert_eq!(
                bytes,
                fs::read(again.join(&relative)).unwrap(),
                "{relative}"
            );
        }
    }
    for relative in [
        "drawable-anydpi/ic_launcher_foreground.xml",
        "drawable-anydpi/ic_launcher_background.xml",
        "drawable-anydpi/ic_launcher_monochrome.xml",
        "mipmap-anydpi-v24/ic_launcher.xml",
        "mipmap-anydpi-v24/ic_launcher_round.xml",
        "mipmap-anydpi-v26/ic_launcher.xml",
    ] {
        assert_eq!(
            read(&optimized, relative),
            read(&again, relative),
            "{relative}"
        );
    }
    assert_eq!(
        read(&optimized, "mipmap-anydpi-v26/ic_launcher.xml"),
        read(&plain, "mipmap-anydpi-v26/ic_launcher.xml")
    );
}

#[test]
fn optimizing_a_legacy_icon_only_moves_edge_pixels_by_one_coverage_step() {
    let foreground = br##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 48 48">
        <path d="M24.00001 4.333333L4.6666 43.99999h38.66666z" fill="#3DDC84" fill-opacity="0.7"/>
        <circle cx="24.3333" cy="27.6667" r="6.1111" fill="none" stroke="#123456" stroke-width="1.3333"/>
    </svg>"##;
    let background = br##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
        <defs><radialGradient id="g" cx="33.3333" cy="66.6667" r="70.7107" gradientUnits="userSpaceOnUse">
            <stop offset="0" stop-color="#FFFFFF"/><stop offset="1" stop-color="#ABCDEF"/>
        </radialGradient></defs>
        <rect width="100" height="100" fill="url(#g)"/></svg>"##;

    let mut foreground = vdtoolkit::convert(foreground).unwrap();
    foreground
        .fit_adaptive_layer(vdtoolkit::Fit::contain(vdtoolkit::ADAPTIVE_ICON_SAFE_ZONE))
        .unwrap();
    let mut background = vdtoolkit::convert(background).unwrap();
    background
        .fit_adaptive_layer(vdtoolkit::Fit::contain(vdtoolkit::ADAPTIVE_ICON_SIZE))
        .unwrap();
    let exact = vdtoolkit::Asset::legacy_launcher_icon(&background, &foreground);
    let mut optimized = exact.clone();
    optimized.optimize();
    assert_ne!(exact.to_xml(), optimized.to_xml());

    // Rounding to a thousandth of a dp is invisible, but it is not nothing at
    // the raster level: from 96px up, an edge that lands within a rounding
    // step of a supersample boundary can move by one coverage step. This is
    // why `adaptive --optimize` renders its WebPs from the exact vector and
    // optimizes only the XML it writes.
    for (_, pixels) in vdtoolkit::LEGACY_ICON_DENSITIES {
        let exact_pixels = exact.render_rgba(pixels, pixels).unwrap();
        let optimized_pixels = optimized.render_rgba(pixels, pixels).unwrap();
        let differences: Vec<i32> = exact_pixels
            .iter()
            .zip(&optimized_pixels)
            .map(|(a, b)| (i32::from(*a) - i32::from(*b)).abs())
            .filter(|difference| *difference != 0)
            .collect();
        let largest = differences.iter().copied().max().unwrap_or(0);
        assert!(largest <= 16, "{pixels}px: a channel moved by {largest}");
        assert!(
            differences.len() * 1000 <= exact_pixels.len(),
            "{pixels}px: {} channels differ",
            differences.len()
        );
    }
}

#[test]
fn icon_kinds_add_coded_findings_without_changing_compatibility() {
    let plate = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <path d="M0 0H24V24H0Z" fill="#101010"/>
    </svg>"##;
    let mut asset = vdtoolkit::convert(plate).unwrap();
    asset
        .to_icon(
            vdtoolkit::IconKind::Notification,
            vdtoolkit::Fit::contain(24.0),
        )
        .unwrap();
    let codes: Vec<&str> = asset
        .analysis
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code.as_str())
        .collect();
    assert_eq!(codes, ["VDT021", "VDT017"], "{codes:?}");
    let plate_warning = &asset.analysis.diagnostics[1];
    assert!(matches!(plate_warning.severity, Severity::Warning));
    assert!(
        plate_warning
            .message
            .starts_with("artwork paints 100% of the 24dp canvas")
    );
    assert!(plate_warning.suggestion.is_some());
    let note = &asset.analysis.diagnostics[0];
    assert!(matches!(note.severity, Severity::Info));
    assert_eq!(
        note.message,
        "flattened 1 color to white; Android tints the alpha channel only"
    );
    assert_eq!(asset.analysis.compatibility, Compatibility::Exact);
    assert_eq!(asset.analysis.minimum_api, Some(21));
    assert!(asset.to_xml().contains("android:fillColor=\"#FFFFFF\""));

    let empty = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"></svg>"##;
    let mut asset = vdtoolkit::convert(empty).unwrap();
    asset
        .to_icon(
            vdtoolkit::IconKind::Notification,
            vdtoolkit::Fit::contain(24.0),
        )
        .unwrap();
    assert!(asset.analysis.diagnostics.iter().any(|diagnostic| {
        diagnostic.code.as_str() == "VDT018" && diagnostic.message.contains("no painted content")
    }));

    // A plain logo fitted to the full layer is clipped by a circular mask.
    // --fit 66 is not enough for artwork drawn edge to edge, because the
    // corners of a 66dp box sit 46.7dp out and the mask shows 36dp; the fit
    // the finding suggests is what clears it.
    let logo = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M12 2L2 22h20z" fill="#3DDC84"/></svg>"##;
    let mut asset = vdtoolkit::convert(logo).unwrap();
    asset
        .to_icon(
            vdtoolkit::IconKind::AdaptiveForeground,
            vdtoolkit::Fit::contain(108.0),
        )
        .unwrap();
    let outside = asset
        .analysis
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code.as_str() == "VDT019")
        .expect("safe zone warning");
    assert_eq!(
        outside.message,
        "content reaches 63.5dp from the centre, past the 36dp a circular launcher mask shows, \
         so it is clipped"
    );
    assert_eq!(
        outside.suggestion.as_deref(),
        Some(
            "Scale the artwork into the circle with --fit 57 or smaller; --fit 44 leaves it \
             comfortable room (a heuristic: content within 26dp of the centre)."
        )
    );
    let mut asset = vdtoolkit::convert(logo).unwrap();
    asset
        .to_icon(
            vdtoolkit::IconKind::AdaptiveForeground,
            vdtoolkit::Fit::contain(57.0),
        )
        .unwrap();
    assert_eq!(asset.analysis.diagnostics.len(), 1);
    assert_eq!(asset.analysis.diagnostics[0].code.as_str(), "VDT029");

    // A non-square background leaves bands; a full square background is fine.
    let wide = br##"<svg xmlns="http://www.w3.org/2000/svg" width="108" height="54"><path d="M0 0H108V54H0Z" fill="#FFFFFF"/></svg>"##;
    let mut asset = vdtoolkit::convert(wide).unwrap();
    asset
        .to_icon(
            vdtoolkit::IconKind::AdaptiveBackground,
            vdtoolkit::Fit::contain(108.0),
        )
        .unwrap();
    let gap = asset
        .analysis
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code.as_str() == "VDT020")
        .expect("background warning");
    assert_eq!(
        gap.message,
        "background content spans 0..108 × 27..81dp and does not fill the 108dp layer; \
         uncovered areas show through launcher masks and parallax"
    );
    assert!(
        gap.suggestion
            .as_deref()
            .unwrap()
            .starts_with("Use --background-fit cover to fill the layer"),
        "{:?}",
        gap.suggestion
    );

    // Covering the same artwork fills the layer and reports the crop instead.
    let mut asset = vdtoolkit::convert(wide).unwrap();
    asset
        .to_icon(
            vdtoolkit::IconKind::AdaptiveBackground,
            vdtoolkit::Fit::cover(108.0),
        )
        .unwrap();
    let codes: Vec<&str> = asset
        .analysis
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code.as_str())
        .collect();
    assert_eq!(codes, ["VDT023"]);
    assert_eq!(
        asset.analysis.diagnostics[0].message,
        "scaled the background to cover the 108dp layer, which cropped 50% of the artwork"
    );
    assert!(matches!(
        asset.analysis.diagnostics[0].severity,
        Severity::Info
    ));
    let square = br##"<svg xmlns="http://www.w3.org/2000/svg" width="108" height="108"><path d="M0 0H108V108H0Z" fill="#FFFFFF"/></svg>"##;
    let mut asset = vdtoolkit::convert(square).unwrap();
    asset
        .to_icon(
            vdtoolkit::IconKind::AdaptiveBackground,
            vdtoolkit::Fit::contain(108.0),
        )
        .unwrap();
    assert!(asset.analysis.diagnostics.is_empty());

    // The kinds carry their canvas, and the fit is validated against it.
    assert_eq!(vdtoolkit::IconKind::Notification.canvas(), 24.0);
    assert_eq!(
        vdtoolkit::IconKind::AdaptiveBackground.default_fit(),
        vdtoolkit::Fit::cover(108.0)
    );
    assert_eq!(
        vdtoolkit::IconKind::AdaptiveForeground.default_fit(),
        vdtoolkit::Fit::contain(108.0)
    );
    assert!(matches!(
        asset.to_icon(
            vdtoolkit::IconKind::Notification,
            vdtoolkit::Fit::contain(25.0)
        ),
        Err(Error::InvalidInput(_))
    ));
    assert_eq!(
        serde_json::to_string(&vdtoolkit::IconKind::AdaptiveForeground).unwrap(),
        "\"adaptive-foreground\""
    );
}

#[test]
fn analyze_as_reports_icon_findings_without_a_drawable() {
    let plate = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <path d="M0 0H24V24H0Z" fill="#101010"/>
    </svg>"##;
    let analysis = vdtoolkit::analyze_as(
        plate,
        vdtoolkit::IconKind::Notification,
        vdtoolkit::Fit::contain(24.0),
    )
    .unwrap();
    assert!(
        analysis
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code.as_str() == "VDT017")
    );
    assert_eq!(analysis.metrics.width, 24.0);

    // An SVG that cannot be converted still gets its compatibility analysis.
    let masked = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
        <defs><mask id="m"><rect width="24" height="24" fill="url(#g)"/></mask>
        <linearGradient id="g"><stop offset="0" stop-color="#fff"/><stop offset="1" stop-color="#000"/></linearGradient></defs>
        <rect width="24" height="24" fill="#f00" mask="url(#m)"/>
    </svg>"##;
    let analysis = vdtoolkit::analyze_as(
        masked,
        vdtoolkit::IconKind::Notification,
        vdtoolkit::Fit::contain(24.0),
    )
    .unwrap();
    assert!(!analysis.compatibility.convertible());
    assert!(
        analysis
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code.as_str() != "VDT017")
    );
}

#[test]
fn cli_reports_what_normalization_rewrites_only_where_it_matters() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("shapes.svg");
    // Two transformed rects: each construct is listed once, in source order,
    // and the first element that needs normalization is the location.
    fs::write(
        &input,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
<path d="M0 0h2v2z"/>
<rect x="1" width="4" height="4" transform="rotate(10)"/>
<rect x="6" width="4" height="4" transform="rotate(20)"/>
<circle cx="12" cy="12" r="3" opacity="0.5"/>
</svg>"##,
    )
    .unwrap();
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
            .args(args)
            .arg(&input)
            .output()
            .unwrap();
        (
            output.status.code(),
            String::from_utf8(output.stdout).unwrap(),
            String::from_utf8(output.stderr).unwrap(),
        )
    };
    let listed = "uses constructs vdt rewrites without changing the drawing: <rect>, transform, <circle>, opacity";

    // It converts, so the default text report leaves the note out.
    for command in ["inspect", "check"] {
        let (code, stdout, _) = run(&[command]);
        assert_eq!(code, Some(0));
        assert!(
            stdout.starts_with("✓ VectorDrawable compatible"),
            "{stdout}"
        );
        assert!(!stdout.contains("VDT011"), "{stdout}");
        assert!(
            stdout.contains("Compatibility: ExactWithNormalization"),
            "{stdout}"
        );
    }

    // --strict rejects it, so the note says what to rewrite.
    for command in ["inspect", "check"] {
        let (code, stdout, _) = run(&[command, "--strict"]);
        assert_eq!(code, Some(2));
        assert!(
            stdout.starts_with("✗ Rejected by --strict: needs normalization"),
            "{stdout}"
        );
        assert!(
            stdout.contains(&format!("VDT011  {listed} (first at rect:3:1)")),
            "{stdout}"
        );
    }

    // JSON always carries it.
    let (code, stdout, _) = run(&["inspect", "--format", "json"]);
    assert_eq!(code, Some(0));
    let entries: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    let diagnostic = &entries[0]["diagnostics"][0];
    assert_eq!(diagnostic["code"], "VDT011");
    assert_eq!(diagnostic["severity"], "info");
    assert_eq!(diagnostic["message"], listed);

    // A converting command's --strict error names the same constructs.
    let (code, stdout, stderr) = run(&["convert", "--strict"]);
    assert_eq!(code, Some(1));
    assert!(stdout.is_empty(), "{stdout}");
    assert!(
        stderr.contains(&format!("rejected by --strict ({listed})")),
        "{stderr}"
    );
    for command in [&["compose", "--strict"][..], &["notification", "--strict"]] {
        let (code, _, stderr) = run(command);
        assert_eq!(code, Some(1), "{command:?}");
        assert!(
            stderr.contains(&format!("rejected by --strict ({listed})")),
            "{command:?}: {stderr}"
        );
    }

    // A directory summary counts what --strict rejects.
    fs::write(
        temp.path().join("plain.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M0 0h2v2z"/></svg>"#,
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(["check", "--strict"])
        .arg(temp.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("1 exact\n"), "{stdout}");
    assert!(stdout.contains("1 rejected by --strict\n"), "{stdout}");

    // When something else blocks exact conversion, rewriting the listed
    // constructs would not satisfy --strict, so the note stays out of text.
    fs::write(
        &input,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
<filter id="f"><feGaussianBlur stdDeviation="1"/></filter>
<rect width="4" height="4" filter="url(#f)"/>
</svg>"##,
    )
    .unwrap();
    let (code, stdout, _) = run(&["inspect", "--strict"]);
    assert_eq!(code, Some(2));
    assert!(stdout.contains("VDT002"), "{stdout}");
    assert!(!stdout.contains("VDT011"), "{stdout}");

    // An approximate file is rejected for being approximate, even when it
    // also needs normalization: rewriting the <rect> would not satisfy
    // --strict, so the note stays in JSON only.
    fs::write(
        &input,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
<defs><radialGradient id="g" gradientUnits="userSpaceOnUse" cx="12" cy="12" r="10" fx="8" fy="12">
<stop offset="0" stop-color="#f00"/><stop offset="1" stop-color="#00f"/></radialGradient></defs>
<rect x="2" y="2" width="20" height="20" fill="url(#g)"/>
</svg>"##,
    )
    .unwrap();
    let (_, stdout, _) = run(&["inspect", "--allow-approximate", "--format", "json"]);
    assert!(stdout.contains("\"VDT011\""), "{stdout}");
    let (code, stdout, _) = run(&["check", "--strict", "--allow-approximate"]);
    assert_eq!(code, Some(2));
    assert!(
        stdout.starts_with("✗ Rejected by --strict: converts only approximately"),
        "{stdout}"
    );
    assert!(!stdout.contains("VDT011"), "{stdout}");
    let (code, _, stderr) = run(&["convert", "--strict", "--allow-approximate"]);
    assert_eq!(code, Some(1));
    assert!(
        stderr.contains(
            "converts only approximately and was rejected by --strict (radial gradient focal point"
        ),
        "{stderr}"
    );

    // A stroke cannot hold an elliptical radial gradient, so VDT011 does not
    // claim it was rewritten.
    fs::write(
        &input,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
<defs><radialGradient id="g" gradientTransform="scale(1 0.5)">
<stop offset="0" stop-color="#f00"/><stop offset="1" stop-color="#00f"/></radialGradient></defs>
<path d="M2 2h20v20H2z" fill="none" stroke="url(#g)" stroke-width="2"/>
</svg>"##,
    )
    .unwrap();
    let (code, stdout, _) = run(&["inspect", "--format", "json"]);
    assert_eq!(code, Some(2));
    assert!(
        stdout.contains("elliptical radial gradients on strokes"),
        "{stdout}"
    );
    assert!(!stdout.contains("VDT011"), "{stdout}");

    // Gradient rewrites found while lowering are listed by name: a
    // translated linear gradient, and a radial gradient scaled unevenly.
    for (gradient, label) in [
        (
            r#"<linearGradient id="g" gradientUnits="userSpaceOnUse" x1="0" x2="10" gradientTransform="translate(2 0)">"#,
            "transformed gradient",
        ),
        (
            r#"<radialGradient id="g" gradientUnits="userSpaceOnUse" cx="12" cy="12" r="8" gradientTransform="translate(12 12) scale(1 0.5) translate(-12 -12)">"#,
            "elliptical radial gradient",
        ),
    ] {
        let end = if gradient.starts_with("<linear") {
            "</linearGradient>"
        } else {
            "</radialGradient>"
        };
        fs::write(
            &input,
            format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
<defs>{gradient}<stop offset="0" stop-color="#f00"/><stop offset="1" stop-color="#00f"/>{end}</defs>
<path d="M2 2h20v20H2z" fill="url(#g)"/>
</svg>"##
            ),
        )
        .unwrap();
        let (code, stdout, _) = run(&["inspect", "--format", "json"]);
        assert_eq!(code, Some(0));
        let entries: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(
            entries[0]["diagnostics"][0]["message"],
            format!("uses constructs vdt rewrites without changing the drawing: {label}"),
            "{stdout}"
        );
        // Lowering has no source location to give.
        let (code, stdout, _) = run(&["check", "--strict"]);
        assert_eq!(code, Some(2));
        assert!(
            stdout.contains(&format!(
                "VDT011  uses constructs vdt rewrites without changing the drawing: {label}\n"
            )),
            "{stdout}"
        );
    }

    // An ellipse too elongated for f32 to decompose is lowered like any
    // other, on a path narrow enough along its long axis, and one whose group
    // cannot be mapped back is unsupported. --strict accepts neither as exact.
    for (gradient, reported) in [
        (
            r#"cx="0.0012" cy="12" r="1" gradientTransform="scale(10000 1)""#,
            "VDT011  uses constructs vdt rewrites without changing the drawing: elliptical radial gradient\n",
        ),
        (
            r#"cx="0" cy="0" r="1e38" spreadMethod="repeat" gradientTransform="matrix(2 2 -1 1 3e38 0)""#,
            "VDT003  gradient geometry is too large or too far from the artwork to express\n",
        ),
    ] {
        fs::write(
            &input,
            format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
<defs><radialGradient id="g" gradientUnits="userSpaceOnUse" {gradient}>
<stop offset="0" stop-color="#f00"/><stop offset="1" stop-color="#00f"/></radialGradient></defs>
<path d="M10 2h4v20h-4z" fill="url(#g)"/>
</svg>"##
            ),
        )
        .unwrap();
        let (code, stdout, _) = run(&["check", "--strict"]);
        assert_eq!(code, Some(2), "{gradient}: {stdout}");
        assert!(stdout.contains(reported), "{gradient}: {stdout}");
    }
}

#[test]
fn cli_inspect_as_reports_icon_findings_without_writing() {
    let temp = tempfile::tempdir().unwrap();
    let icons = temp.path().join("icons");
    fs::create_dir(&icons).unwrap();
    let logo = icons.join("logo.svg");
    fs::write(
        &logo,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M12 2L2 22h20z" fill="#3DDC84"/></svg>"##,
    )
    .unwrap();
    fs::write(
        icons.join("plate.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><rect width="24" height="24" fill="#101010"/></svg>"##,
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(["inspect", "--as", "notification", "--format", "json"])
        .arg(&icons)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let entries = report.as_array().unwrap();
    assert_eq!(entries.len(), 2);
    let codes = |entry: &serde_json::Value| -> Vec<String> {
        entry["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .map(|diagnostic| diagnostic["code"].as_str().unwrap().to_owned())
            .collect()
    };
    let (logo_entry, plate_entry) = (&entries[0], &entries[1]);
    assert!(logo_entry["path"].as_str().unwrap().ends_with("logo.svg"));
    assert_eq!(
        logo_entry["icon"],
        serde_json::json!({"kind": "notification", "fit": 24.0, "fit_mode": "contain"})
    );
    assert!(logo_entry["metrics"].get("paths").is_some());
    assert!(logo_entry["metrics"].get("estimated_xml_bytes").is_some());
    assert_eq!(codes(logo_entry), ["VDT021"]);
    assert_eq!(codes(plate_entry), ["VDT011", "VDT021", "VDT017"]);
    assert_eq!(plate_entry["diagnostics"][2]["severity"], "warning");
    assert_eq!(plate_entry["metrics"]["width"], 24.0);
    assert_eq!(plate_entry["compatibility"], "exact_with_normalization");
    // Nothing was written next to the inputs.
    assert_eq!(fs::read_dir(&icons).unwrap().count(), 2);

    // The adaptive kinds take the generator's --fit; a plain report has no
    // icon field and no icon findings.
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
            .args(args)
            .arg(&logo)
            .output()
            .unwrap();
        (
            output.status.code(),
            String::from_utf8(output.stdout).unwrap(),
            String::from_utf8(output.stderr).unwrap(),
        )
    };
    let (code, stdout, _) = run(&["inspect", "--as", "adaptive-foreground"]);
    assert_eq!(code, Some(0));
    assert!(
        stdout.contains("VDT019  content reaches 63.5dp from the centre"),
        "{stdout}"
    );
    assert!(stdout.contains("Viewport: 108 × 108"), "{stdout}");
    let (code, stdout, _) = run(&["check", "--as", "adaptive-foreground", "--fit", "57"]);
    assert_eq!(code, Some(0));
    assert!(!stdout.contains("VDT019"), "{stdout}");
    // Well inside the circle there is no finding, but inspect still says how
    // far the content reaches and which fits to use, in text and JSON.
    let (code, stdout, _) = run(&["inspect", "--as", "adaptive-foreground", "--fit", "40"]);
    assert_eq!(code, Some(0));
    assert!(!stdout.contains("VDT019  "), "{stdout}");
    assert!(
        stdout.contains("Safe zone: content reaches 23.") && stdout.contains("dp inside the 33dp"),
        "{stdout}"
    );
    assert!(
        stdout.contains(
            "Fit: --fit 57 is the largest without VDT019; --fit 44 is recommended (a heuristic: \
             content within 26dp of the centre)"
        ),
        "{stdout}"
    );
    let (_, stdout, _) = run(&[
        "inspect",
        "--as",
        "adaptive-foreground",
        "--fit",
        "40",
        "--format",
        "json",
    ]);
    let report: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    let zone = &report[0]["safe_zone"];
    let reach = zone["reach"].as_f64().unwrap();
    assert!((23.0..24.0).contains(&reach), "{zone}");
    assert!(
        (zone["margin"].as_f64().unwrap() - (33.0 - reach)).abs() < 0.05,
        "{zone}"
    );
    assert_eq!(zone["max_fit"], 57.0);
    assert_eq!(zone["recommended_fit"], 44.0);
    assert_eq!(zone["recommended_reach"], 26.0);
    let weight = report[0]["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["code"] == "VDT029")
        .unwrap();
    assert_eq!(weight["severity"], "info");
    assert!(
        weight["suggestion"]
            .as_str()
            .unwrap()
            .contains("viewBox padding")
    );
    let (_, stdout, _) = run(&["inspect", "--format", "json"]);
    assert!(!stdout.contains("\"icon\""), "{stdout}");
    assert!(!stdout.contains("VDT02"), "{stdout}");
    assert!(!stdout.contains("safe_zone"), "{stdout}");
    let (_, stdout, _) = run(&["inspect", "--as", "adaptive-background", "--format", "json"]);
    assert!(!stdout.contains("safe_zone"), "{stdout}");

    // --fit needs a kind, and must fit the kind's canvas.
    let (code, _, stderr) = run(&["inspect", "--fit", "20"]);
    assert_eq!(code, Some(2));
    assert!(stderr.contains("--as"), "{stderr}");
    let (code, _, stderr) = run(&["inspect", "--as", "notification", "--fit", "30"]);
    assert_eq!(code, Some(1));
    assert!(
        stderr.contains("--fit must be between 0 and 24 dp, got 30"),
        "{stderr}"
    );
}

#[test]
fn cli_inspect_as_reports_raster_foreground_findings_without_writing() {
    let temp = tempfile::tempdir().unwrap();
    // Circles of known radius on a 432px layer: the 66dp safe zone is the
    // middle 264px, so r=120 sits inside it and r=200 runs past it.
    let disc = |radius: f32, alpha: u8| {
        let size = 432u32;
        let mut pixels = vec![0u8; (size * size * 4) as usize];
        let center = size as f32 / 2.0;
        for y in 0..size {
            for x in 0..size {
                let (dx, dy) = (x as f32 + 0.5 - center, y as f32 + 0.5 - center);
                if dx * dx + dy * dy <= radius * radius {
                    let at = ((y * size + x) * 4) as usize;
                    pixels[at..at + 4].copy_from_slice(&[0xFF, 0xFF, 0xFF, alpha]);
                }
            }
        }
        let mut out = Vec::new();
        image_webp::WebPEncoder::new(std::io::Cursor::new(&mut out))
            .encode(&pixels, size, size, image_webp::ColorType::Rgba8)
            .unwrap();
        out
    };
    let write = |name: &str, bytes: &[u8]| {
        let path = temp.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    };
    let inside = write("inside.webp", &disc(120.0, 0xFF));
    let outside = write("outside.webp", &disc(200.0, 0xFF));
    let opaque = write("opaque.webp", &disc(1000.0, 0xFF));
    let empty = write("empty.webp", &disc(0.0, 0xFF));
    let jpeg = write("fg.jpg", include_bytes!("fixtures/background_square.jpg"));

    let raster_analysis = vdtoolkit::analyze_as(
        &fs::read(&inside).unwrap(),
        vdtoolkit::IconKind::AdaptiveForeground,
        vdtoolkit::IconKind::AdaptiveForeground.default_fit(),
    )
    .unwrap();
    let raster_report = serde_json::to_value(raster_analysis).unwrap();
    assert_eq!(raster_report["image"], "webp");
    assert_eq!(raster_report["metrics"]["estimated_xml_bytes"], 0);

    let inspect = |args: &[&str], input: &std::path::Path| {
        let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
            .args(args)
            .arg(input)
            .output()
            .unwrap();
        (
            output.status.code(),
            String::from_utf8(output.stdout).unwrap(),
            String::from_utf8(output.stderr).unwrap(),
        )
    };
    let json_codes = |stdout: &str| -> Vec<String> {
        let report: serde_json::Value = serde_json::from_str(stdout).unwrap();
        report[0]["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .map(|diagnostic| diagnostic["code"].as_str().unwrap().to_owned())
            .collect()
    };

    // Artwork inside the safe zone, with transparency around it, is what a
    // foreground should be. --fit is ignored: a raster layer is placed, never
    // resampled.
    let (code, stdout, _) = inspect(
        &[
            "inspect",
            "--as",
            "adaptive-foreground",
            "--fit",
            "66",
            "--format",
            "json",
        ],
        &inside,
    );
    assert_eq!(code, Some(0), "{stdout}");
    let report: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report[0]["image"], "webp");
    assert_eq!(
        report[0]["icon"],
        serde_json::json!({"kind": "adaptive-foreground"})
    );
    assert!(json_codes(&stdout).is_empty(), "{stdout}");
    assert_eq!(report[0]["metrics"]["width"], 432.0);
    assert_eq!(report[0]["metrics"]["height"], 432.0);
    assert_eq!(report[0]["metrics"]["viewport_width"], 108.0);
    assert_eq!(report[0]["metrics"]["viewport_height"], 108.0);
    for vector_metric in [
        "paths",
        "path_commands",
        "groups",
        "gradients",
        "clip_paths",
        "estimated_xml_bytes",
    ] {
        assert!(
            report[0]["metrics"].get(vector_metric).is_none(),
            "{vector_metric} in {stdout}"
        );
    }
    assert_eq!(report[0]["compatibility"], "not_applicable");
    assert!(report[0]["minimum_api"].is_null());
    let bounds = &report[0]["metrics"]["content_bounds"];
    // r=120px on a 432px layer is 30dp, so the disc sits at 24..84 dp.
    assert!(
        (bounds["left"].as_f64().unwrap() - 24.0).abs() < 0.5,
        "{bounds}"
    );
    assert!(
        (bounds["right"].as_f64().unwrap() - 84.0).abs() < 0.5,
        "{bounds}"
    );
    assert!(!inside.with_extension("xml").exists());

    // PNG is the same findings path, with image: png.
    let png = write(
        "inside.png",
        &vdtoolkit::convert(
            br##"<svg xmlns="http://www.w3.org/2000/svg" width="108" height="108"><circle cx="54" cy="54" r="30" fill="#fff"/></svg>"##,
        )
        .unwrap()
        .to_png(432, 432)
        .unwrap(),
    );
    let (code, stdout, _) = inspect(
        &["inspect", "--as", "adaptive-foreground", "--format", "json"],
        &png,
    );
    assert_eq!(code, Some(0), "{stdout}");
    let report: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report[0]["image"], "png");
    assert_eq!(report[0]["compatibility"], "not_applicable");
    assert!(json_codes(&stdout).is_empty(), "{stdout}");
    // A raster layer reports how far it reaches, the 30dp disc 3dp inside the
    // safe circle, but no fit: vdt never rescales it.
    let zone = &report[0]["safe_zone"];
    assert!(
        (zone["reach"].as_f64().unwrap() - 30.0).abs() < 0.5,
        "{zone}"
    );
    assert!(
        (zone["margin"].as_f64().unwrap() - 3.0).abs() < 0.5,
        "{zone}"
    );
    assert!(zone.get("max_fit").is_none(), "{zone}");
    assert!(zone.get("recommended_fit").is_none(), "{zone}");
    let (_, stdout, _) = inspect(&["inspect", "--as", "adaptive-foreground"], &png);
    assert!(stdout.contains("Safe zone: content reaches"), "{stdout}");
    assert!(!stdout.contains("Fit: --fit"), "{stdout}");

    let (code, stdout, _) = inspect(&["inspect", "--as", "adaptive-foreground"], &outside);
    assert_eq!(code, Some(0), "{stdout}");
    assert!(stdout.contains("Adaptive layer image"), "{stdout}");
    assert!(stdout.contains("VDT019"), "{stdout}");
    assert!(stdout.contains("Format: webp"), "{stdout}");
    assert!(stdout.contains("Dimensions: 432 × 432 px"), "{stdout}");
    assert!(stdout.contains("Layer: 108 × 108 dp"), "{stdout}");
    assert!(
        stdout.contains("Content bounds:") && stdout.contains(" dp"),
        "{stdout}"
    );
    assert!(!stdout.contains("VectorDrawable compatible"), "{stdout}");
    assert!(!stdout.contains("Estimated XML size"), "{stdout}");

    let (code, stdout, _) = inspect(
        &["inspect", "--as", "adaptive-foreground", "--format", "json"],
        &opaque,
    );
    assert_eq!(code, Some(0), "{stdout}");
    assert_eq!(json_codes(&stdout), ["VDT026"]);

    let (code, stdout, _) = inspect(
        &["inspect", "--as", "adaptive-foreground", "--format", "json"],
        &empty,
    );
    assert_eq!(code, Some(0), "{stdout}");
    assert_eq!(json_codes(&stdout), ["VDT018"]);

    // A JPEG has no alpha, so as a foreground it would hide the background.
    let (code, stdout, stderr) = inspect(
        &["inspect", "--as", "adaptive-foreground", "--format", "json"],
        &jpeg,
    );
    assert_eq!(code, Some(1), "{stdout}\n{stderr}");
    assert!(
        stderr.contains("a JPEG has no alpha channel"),
        "{stdout}\n{stderr}"
    );

    // The same JPEG is a valid opaque background. A non-square JPEG still
    // reports the shape and resolution findings a background image gets.
    let wide = write("wide.jpg", include_bytes!("fixtures/background_wide.jpg"));
    let (code, stdout, _) = inspect(
        &["inspect", "--as", "adaptive-background", "--format", "json"],
        &wide,
    );
    assert_eq!(code, Some(0), "{stdout}");
    assert_eq!(json_codes(&stdout), ["VDT024", "VDT025"]);
    let report: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report[0]["image"], "jpg");
    assert_eq!(
        report[0]["icon"],
        serde_json::json!({"kind": "adaptive-background"})
    );

    // Without --as, a raster file is not an SVG. The --as hint is CLI-only:
    // analyze() itself does not name flags the WASM binding cannot pass.
    assert!(matches!(
        vdtoolkit::analyze(&fs::read(&inside).unwrap()),
        Err(Error::InvalidInput(message)) if message == "this is a raster image, not an SVG"
    ));
    let (code, stdout, stderr) = inspect(&["inspect", "--format", "json"], &inside);
    assert_eq!(code, Some(1), "{stdout}\n{stderr}");
    assert!(
        stderr.contains("this is a raster image, not an SVG"),
        "{stdout}\n{stderr}"
    );
    assert!(
        stderr.contains("--as adaptive-foreground"),
        "{stdout}\n{stderr}"
    );

    // A notification icon is always a vector drawable.
    let (code, stdout, stderr) = inspect(
        &["inspect", "--as", "notification", "--format", "json"],
        &inside,
    );
    assert_eq!(code, Some(1), "{stdout}\n{stderr}");
    assert!(
        stderr.contains("notification icons are vector drawables"),
        "{stdout}\n{stderr}"
    );

    // A directory with --as adaptive-foreground keeps both SVGs and layer images.
    let mixed = temp.path().join("mixed");
    fs::create_dir(&mixed).unwrap();
    fs::write(
        mixed.join("logo.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M12 2L2 22h20z" fill="#3DDC84"/></svg>"##,
    )
    .unwrap();
    fs::copy(&outside, mixed.join("outside.webp")).unwrap();
    fs::copy(&jpeg, mixed.join("photo.jpg")).unwrap();
    let (code, stdout, _) = inspect(
        &["inspect", "--as", "adaptive-foreground", "--format", "json"],
        &mixed,
    );
    assert_eq!(code, Some(0), "{stdout}");
    let report: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    let entries = report.as_array().unwrap();
    assert_eq!(entries.len(), 2, "{stdout}");
    assert!(entries[0]["path"].as_str().unwrap().ends_with("logo.svg"));
    assert!(entries[0].get("image").is_none());
    assert_eq!(entries[1]["image"], "webp");
    assert!(
        !entries
            .iter()
            .any(|entry| entry["path"].as_str().unwrap().ends_with("photo.jpg")),
        "{stdout}"
    );
    assert!(
        entries[1]["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|diagnostic| diagnostic["code"] == "VDT019")
    );

    // --as notification on a directory still keeps only SVGs; the WebP is not
    // refused, it is skipped.
    let (code, stdout, _) = inspect(
        &["inspect", "--as", "notification", "--format", "json"],
        &mixed,
    );
    assert_eq!(code, Some(0), "{stdout}");
    let report: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    let entries = report.as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert!(entries[0]["path"].as_str().unwrap().ends_with("logo.svg"));

    // An empty tree with --as adaptive-foreground names layer images, not SVGs.
    let empty_dir = temp.path().join("empty");
    fs::create_dir(&empty_dir).unwrap();
    let (code, _, stderr) = inspect(&["inspect", "--as", "adaptive-foreground"], &empty_dir);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(
        stderr.contains("no SVG or layer image files found"),
        "{stderr}"
    );
}

fn icon_svg(size: u32) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}"><path d="M0 0H{size}V{size}Z" fill="#000"/></svg>"##
    )
}

#[test]
fn cli_writes_valid_android_resource_names() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("icons");
    let output = temp.path().join("drawable");
    fs::create_dir_all(&input).unwrap();
    for name in [
        "Arrow-Left",
        "HTTPServer",
        "2x",
        "switch",
        "_private",
        "ic_ok",
        "c++",
        "c#",
        "Café",
        "100%",
    ] {
        fs::write(input.join(name).with_extension("svg"), icon_svg(24)).unwrap();
    }
    // Sorts after `Arrow-Left` and would overwrite its output.
    fs::write(input.join("arrow_left.svg"), icon_svg(48)).unwrap();

    let result = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args([input.to_str().unwrap(), "-o", output.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    let stderr = String::from_utf8(result.stderr).unwrap();
    assert!(stderr.contains("arrow_left.svg"), "{stderr}");
    assert!(stderr.contains("rename one of them"), "{stderr}");
    assert!(stderr.contains("written as"), "{stderr}");
    assert!(
        !stderr.contains("ic_ok"),
        "valid names are not renamed: {stderr}"
    );

    let mut written: Vec<String> = fs::read_dir(&output)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    written.sort();
    assert_eq!(
        written,
        [
            "_private.xml",
            "arrow_left.xml",
            "c_plus_plus.xml",
            "c_sharp.xml",
            "cafe.xml",
            "http_server.xml",
            "ic_100_percent.xml",
            "ic_2x.xml",
            "ic_ok.xml",
            "ic_switch.xml",
        ]
    );
    let kept = fs::read_to_string(output.join("arrow_left.xml")).unwrap();
    assert_eq!(dimension(&kept, "width"), 24.0);

    let single = temp.path().join("My Icon.xml");
    let result = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args([
            "convert",
            input.join("2x.svg").to_str().unwrap(),
            "-o",
            single.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(result.status.success(), "{:?}", result.stderr);
    assert!(temp.path().join("my_icon.xml").is_file());
    assert!(!single.exists());

    let adaptive = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args([
            "adaptive",
            "--foreground",
            input.join("2x.svg").to_str().unwrap(),
            "--background-color",
            "#000000",
            "--name",
            "switch",
            "-o",
            temp.path().join("res").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(adaptive.status.code(), Some(1));
}

#[test]
fn cli_size_sets_the_longer_side_and_keeps_the_viewport() {
    let temp = tempfile::tempdir().unwrap();
    let convert = |source: &[u8], extra: &[&str]| {
        let input = temp.path().join("in.svg");
        let output = temp.path().join("out.xml");
        fs::write(&input, source).unwrap();
        let _ = fs::remove_file(&output);
        let result = Command::new(env!("CARGO_BIN_EXE_vdt"))
            .args([
                "convert",
                input.to_str().unwrap(),
                "-o",
                output.to_str().unwrap(),
            ])
            .args(extra)
            .output()
            .unwrap();
        let xml = fs::read_to_string(&output).unwrap_or_default();
        (result, xml)
    };

    let (result, xml) = convert(LARGE, &["--size", "24"]);
    assert!(result.status.success());
    assert_eq!(dimension(&xml, "width"), 24.0);
    assert_eq!(dimension(&xml, "height"), 16.0);
    assert_eq!(attribute(&xml, "viewportWidth"), 480.0);
    assert!(!String::from_utf8(result.stderr).unwrap().contains("VDT016"));

    let (result, xml) = convert(LARGE, &[]);
    assert!(result.status.success());
    assert_eq!(dimension(&xml, "width"), 480.0);
    let stderr = String::from_utf8(result.stderr).unwrap();
    assert!(
        stderr.contains("VDT016") && stderr.contains("--size 24"),
        "{stderr}"
    );

    let symbols = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 -960 960 960"><path d="M80 -80H880V-880Z"/></svg>"##;
    let (result, xml) = convert(symbols, &[]);
    assert!(result.status.success());
    assert_eq!(dimension(&xml, "width"), 24.0);
    assert_eq!(dimension(&xml, "height"), 24.0);
    let stderr = String::from_utf8(result.stderr).unwrap();
    assert!(
        stderr.contains("note:") && !stderr.contains("VDT016"),
        "{stderr}"
    );

    let small = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48"><path d="M0 0H48V48Z"/></svg>"##;
    let (result, xml) = convert(small, &[]);
    assert!(result.status.success());
    assert_eq!(dimension(&xml, "width"), 48.0);
    assert!(result.stderr.is_empty());

    let (result, _) = convert(small, &["--size", "0"]);
    assert_eq!(result.status.code(), Some(1));
}

#[test]
fn set_size_scales_both_ways_and_updates_the_warning() {
    let mut asset = vdtoolkit::convert(LARGE).unwrap();
    assert!(asset.has_declared_size());
    asset.set_size(24.0).unwrap();
    assert_eq!(
        (asset.analysis.metrics.width, asset.analysis.metrics.height),
        (24.0, 16.0)
    );
    assert!(asset.analysis.diagnostics.is_empty());
    asset.set_size(300.0).unwrap();
    assert_eq!(asset.analysis.metrics.height, 200.0);
    assert_eq!(asset.analysis.diagnostics[0].code.as_str(), "VDT016");
    assert!(asset.set_size(0.0).is_err());
    assert!(asset.set_size(f32::NAN).is_err());

    let viewbox_only = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M0 0H24V24Z"/></svg>"##;
    assert!(
        !vdtoolkit::convert(viewbox_only)
            .unwrap()
            .has_declared_size()
    );
}

fn dimension(xml: &str, name: &str) -> f32 {
    let key = format!("android:{name}=\"");
    let start = xml
        .find(&key)
        .unwrap_or_else(|| panic!("missing android:{name} in\n{xml}"))
        + key.len();
    let end = xml[start..].find("dp\"").unwrap() + start;
    xml[start..end].parse().unwrap()
}

#[test]
fn every_error_suggests_a_fix() {
    let inputs: [(&str, &str); 10] = [
        (
            "filter",
            r##"<defs><filter id="f"><feGaussianBlur stdDeviation="1"/></filter></defs><path d="M0 0H24V24Z" filter="url(#f)"/>"##,
        ),
        (
            "pattern",
            r##"<defs><pattern id="p" width="4" height="4"><path d="M0 0H2V2Z"/></pattern></defs><path d="M0 0H24V24Z" fill="url(#p)"/>"##,
        ),
        (
            "dashes",
            r##"<path d="M2 12H22" stroke="#000" stroke-dasharray="2 2"/>"##,
        ),
        (
            "animation",
            r##"<path d="M0 0H24V24Z"><animate attributeName="opacity" from="1" to="0" dur="1s"/></path>"##,
        ),
        ("external", r##"<use href="other.svg#a"/>"##),
        (
            "focal",
            r##"<defs><radialGradient id="g" fx="0.2"><stop offset="0" stop-color="#000"/><stop offset="1" stop-color="#fff"/></radialGradient></defs><path d="M0 0H24V24Z" fill="url(#g)"/>"##,
        ),
        (
            "non_scaling",
            r##"<path d="M2 12H22" stroke="#000" vector-effect="non-scaling-stroke"/>"##,
        ),
        (
            "blend",
            r##"<path d="M0 0H24V24Z" style="mix-blend-mode:multiply"/>"##,
        ),
        (
            "group_opacity",
            r##"<g opacity="0.5"><path d="M0 0H12V12Z"/><path d="M6 6H18V18Z"/></g>"##,
        ),
        ("text", r##"<text x="2" y="12">hi</text>"##),
    ];
    let directory = tempfile::tempdir().unwrap();
    for (name, body) in inputs {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">{body}</svg>"#
        );
        fs::write(directory.path().join(format!("{name}.svg")), svg).unwrap();
    }

    let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(["inspect", "--format", "json"])
        .arg(directory.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let entries = report.as_array().unwrap();
    assert_eq!(entries.len(), inputs.len());
    for entry in entries {
        let errors: Vec<_> = entry["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|diagnostic| diagnostic["severity"] == "error")
            .collect();
        assert!(!errors.is_empty(), "{entry}");
        for error in errors {
            assert!(error["suggestion"].is_string(), "{error}");
        }
    }

    let output = Command::new(env!("CARGO_BIN_EXE_vdt"))
        .arg("check")
        .arg(directory.path().join("dashes.svg"))
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        stdout.contains(
            "dashed strokes cannot be represented by a vector drawable or an ImageVector\n  → Convert the dashed stroke to filled outlines.\n"
        ),
        "{stdout}"
    );
}

#[test]
fn wide_gamut_colors_keep_their_paint_instead_of_vanishing_or_turning_black() {
    // Figma writes the sRGB fallback first and the wide-gamut color after it,
    // both in the style attribute, which outranks the presentation attribute.
    // Dropping the color() function it cannot read used to take the stroke
    // with it, leaving a 24dp notification icon with nothing painted.
    let stroked = br##"<svg width="20" height="20" viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
        <path d="M2 2H18V18H2Z" stroke="#6C707E" style="stroke:#6C707E;stroke:color(display-p3 0.4235 0.4392 0.4941);stroke-opacity:1;" stroke-width="1.5"/>
    </svg>"##;
    let filled = br##"<svg width="20" height="20" viewBox="0 0 20 20" xmlns="http://www.w3.org/2000/svg">
        <path d="M2 2H18V18H2Z" fill="#6C707E" style="fill:#6C707E;fill:color(display-p3 0.4235 0.4392 0.4941);fill-opacity:1;"/>
    </svg>"##;

    let asset = vdtoolkit::convert(stroked).unwrap();
    assert!(
        asset.to_xml().contains("android:strokeColor=\"#6B707F\""),
        "{}",
        asset.to_xml()
    );
    assert!(asset.painted_coverage() > 0.0);

    // An unreadable fill used to fall back to black, the SVG initial value,
    // rather than to the sRGB the design tool wrote beside it.
    let asset = vdtoolkit::convert(filled).unwrap();
    assert!(
        asset.to_xml().contains("android:fillColor=\"#6B707F\""),
        "{}",
        asset.to_xml()
    );

    let mut icon = vdtoolkit::convert(stroked).unwrap();
    icon.to_icon(
        vdtoolkit::IconKind::Notification,
        vdtoolkit::Fit::contain(24.0),
    )
    .unwrap();
    assert!(
        !icon
            .analysis
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code.as_str() == "VDT018"),
        "{:?}",
        icon.analysis.diagnostics
    );
}

#[test]
fn resolving_a_wide_gamut_color_is_reported_as_an_informational_note() {
    let source = br##"<svg width="20" height="20" viewBox="0 0 20 20" xmlns="http://www.w3.org/2000/svg">
        <path d="M2 2H18V18H2Z" fill="#6C707E" style="fill:color(display-p3 0.4235 0.4392 0.4941);"/>
        <path d="M4 4H8V8H4Z" stroke="#6C707E" style="stroke:color(display-p3 0.4235 0.4392 0.4941);"/>
    </svg>"##;

    let asset = vdtoolkit::convert(source).unwrap();
    let [note] = asset
        .analysis
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code.as_str() == "VDT022")
        .collect::<Vec<_>>()[..]
    else {
        panic!("expected one note: {:?}", asset.analysis.diagnostics);
    };
    assert!(matches!(note.severity, Severity::Info));
    assert_eq!(
        note.message,
        "resolved 2 wide-gamut colors to sRGB; a vector drawable has no wide-gamut color"
    );
    // A note never moves a drawable out of exact conversion.
    assert_eq!(asset.analysis.compatibility, Compatibility::Exact);

    // One color reads as a singular.
    let single = br##"<svg width="20" height="20" viewBox="0 0 20 20" xmlns="http://www.w3.org/2000/svg">
        <path d="M2 2H18V18H2Z" fill="#6C707E" style="fill:color(display-p3 0.4235 0.4392 0.4941);"/>
    </svg>"##;
    assert!(
        vdtoolkit::convert(single)
            .unwrap()
            .analysis
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic
                .message
                .starts_with("resolved 1 wide-gamut color to")),
    );

    // An SVG with no color() function says nothing.
    let plain =
        br##"<svg width="20" height="20" viewBox="0 0 20 20" xmlns="http://www.w3.org/2000/svg">
        <path d="M2 2H18V18H2Z" fill="#6C707E"/>
    </svg>"##;
    assert!(
        !vdtoolkit::convert(plain)
            .unwrap()
            .analysis
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code.as_str() == "VDT022"),
    );
}

/// A document that reports on every element stays linear in its size.
///
/// Preflight asks for a diagnostic location once per element, and the position
/// lookup used to rescan the text from its start on each call: quadratic, so
/// this document spent nine seconds in a release build and minutes in a debug
/// one, which a sweep reads as a hang. The bound is loose because it only has
/// to catch that regression, not measure the fix, which runs well inside it.
#[test]
fn reports_on_a_large_document_in_linear_time() {
    let prefix = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\" viewBox=\"0 0 24 24\">";
    let groups = "<g transform=\"translate(1 1)\"><path d=\"M1 1h2v2z\"/></g>".repeat(20_000);
    let source = format!("{prefix}{groups}</svg>");

    let started = Instant::now();
    let converted = vdtoolkit::convert_draw(source.as_bytes());
    let elapsed = started.elapsed();

    let Err(Error::Incompatible(analysis)) = converted else {
        panic!("expected the transformed groups to require normalization");
    };
    let normalization = analysis
        .diagnostics
        .iter()
        .find(|diagnostic| matches!(diagnostic.code, DiagnosticCode::NormalizationRequired))
        .expect("a transformed group requires normalization");
    let location = normalization
        .location
        .as_ref()
        .expect("a normalization diagnostic is located");
    // The location is the first transformed group, on the only line.
    assert_eq!(
        (location.line, location.column),
        (1, prefix.len() as u32 + 1)
    );
    assert!(
        elapsed < Duration::from_secs(10),
        "took {elapsed:?} to report on {} bytes",
        source.len()
    );
}
