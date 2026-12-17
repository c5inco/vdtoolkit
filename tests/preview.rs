//! `vdt preview`: the contact sheet it renders from layer files, and from a
//! `res/` directory `adaptive` or Android Studio wrote.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use resvg::tiny_skia::Pixmap;

fn vdt(args: &[&str], dir: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_vdt"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
}

fn succeeds(args: &[&str], dir: &Path) -> String {
    let output = vdt(args, dir);
    assert!(output.status.success(), "vdt {args:?}: {output:?}");
    String::from_utf8(output.stderr).unwrap()
}

const LOGO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 20">
    <path fill="#FFFFFF" d="M12 0 L24 20 H0 Z"/>
    <circle cx="12" cy="13" r="3" fill="#1B5E20" fill-opacity="0.8"/></svg>"##;

const BACKGROUND: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 108 54">
    <defs><radialGradient id="g" cx="0.3" cy="0.3" r="0.8">
    <stop offset="0" stop-color="#43A047"/><stop offset="1" stop-color="#0D47A1"/>
    </radialGradient></defs>
    <rect width="108" height="54" fill="url(#g)"/>
    <path d="M0 0L108 54" stroke="#FFFFFF" stroke-width="3" stroke-linecap="round"/></svg>"##;

#[test]
fn previewing_svgs_and_the_res_adaptive_wrote_from_them_draws_the_same_sheet() {
    // The sheet drawn from the SVGs is the one drawn by reading back what
    // `adaptive` wrote, which checks that `--res` reads every attribute the
    // writer uses: a non-square background covered and cropped, a radial
    // gradient, a stroke, a fill alpha, and the --fit placement.
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(dir.join("logo.svg"), LOGO).unwrap();
    fs::write(dir.join("bg.svg"), BACKGROUND).unwrap();
    let layers = [
        "--foreground",
        "logo.svg",
        "--background",
        "bg.svg",
        "--monochrome",
        "logo.svg",
        "--fit",
        "60",
    ];
    succeeds(&[&["adaptive"], &layers[..], &["-o", "res"]].concat(), dir);
    for pretty in [false, true] {
        if pretty {
            succeeds(
                &[&["adaptive"], &layers[..], &["-o", "res", "--pretty"]].concat(),
                dir,
            );
        }
        succeeds(
            &[
                &["preview"],
                &layers[..],
                &["--safe-zone", "-o", "svgs.png"],
            ]
            .concat(),
            dir,
        );
        succeeds(
            &["preview", "--res", "res", "--safe-zone", "-o", "res.png"],
            dir,
        );
        let from_svgs = fs::read(dir.join("svgs.png")).unwrap();
        assert_eq!(from_svgs, fs::read(dir.join("res.png")).unwrap());
    }
    // ic_launcher_round holds the same icon.
    succeeds(
        &[
            "preview",
            "--res",
            "res",
            "--name",
            "ic_launcher_round",
            "--safe-zone",
            "-o",
            "round.png",
        ],
        dir,
    );
    assert_eq!(
        fs::read(dir.join("svgs.png")).unwrap(),
        fs::read(dir.join("round.png")).unwrap()
    );
}

#[test]
fn fit_to_content_previews_what_adaptive_writes_with_one_shared_placement() {
    // Art in the top-left of its viewBox, and a monochrome holding only part
    // of it. Placed on its own, the monochrome's dot would be centred; on the
    // shared placement it stays where it sits in the foreground.
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(
        dir.join("fg.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
        <rect x="10" y="10" width="30" height="30" fill="#FFFFFF"/>
        <rect x="30" y="30" width="10" height="10" fill="#1B5E20"/></svg>"##,
    )
    .unwrap();
    fs::write(
        dir.join("mono.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
        <rect x="30" y="30" width="10" height="10" fill="#000000"/></svg>"##,
    )
    .unwrap();
    let layers = |to: &'static str| {
        [
            "--foreground",
            "fg.svg",
            "--background-color",
            "#0D47A1",
            "--monochrome",
            "mono.svg",
            "--fit",
            "60",
            "--fit-to",
            to,
        ]
    };
    // Under optical the monochrome's off-centre dot pulls the shared
    // placement toward it, so that sheet differs from the content one too.
    let sheets: Vec<Vec<u8>> = ["content", "optical"]
        .into_iter()
        .map(|to| {
            let (res, svgs, from_res) = (
                format!("res-{to}"),
                format!("svgs-{to}.png"),
                format!("res-{to}.png"),
            );
            succeeds(
                &[&["adaptive"], &layers(to)[..], &["-o", res.as_str()]].concat(),
                dir,
            );
            let notes = succeeds(
                &[&["preview"], &layers(to)[..], &["-o", svgs.as_str()]].concat(),
                dir,
            );
            assert_eq!(
                notes.matches("VDT029").count(),
                usize::from(to == "content"),
                "{notes}"
            );
            if to == "content" {
                assert!(
                    notes.contains("bottom-right-heavy") && notes.contains("--fit "),
                    "{notes}"
                );
            }
            succeeds(&["preview", "--res", &res, "-o", &from_res], dir);
            let from_svgs = fs::read(dir.join(&svgs)).unwrap();
            assert_eq!(from_svgs, fs::read(dir.join(&from_res)).unwrap(), "{to}");
            from_svgs
        })
        .collect();
    assert_ne!(sheets[0], sheets[1]);
    let from_svgs = &sheets[0];
    // And --fit-to reaches preview: the viewBox placement draws another sheet.
    succeeds(
        &[&["preview"], &layers("viewbox")[..], &["-o", "box.png"]].concat(),
        dir,
    );
    assert_ne!(*from_svgs, fs::read(dir.join("box.png")).unwrap());
    // A raster layer cannot follow the move, as adaptive says.
    let output = vdt(
        &[
            "preview",
            "--foreground-image",
            "fg.png",
            "--background-color",
            "#000",
            "--fit-to",
            "content",
            "-o",
            "x.png",
        ],
        dir,
    );
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains("--fit-to places vector artwork"),
        "{stderr}"
    );
    // When the foreground fails, the monochrome is not placed on its own
    // and reported against a placement a working run would not use.
    fs::write(dir.join("broken.svg"), "<svg").unwrap();
    let output = vdt(
        &[
            "preview",
            "--foreground",
            "broken.svg",
            "--monochrome",
            "mono.svg",
            "--background-color",
            "#000000",
            "--fit-to",
            "content",
            "-o",
            "x.png",
        ],
        dir,
    );
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("broken.svg"), "{stderr}");
    assert!(!stderr.contains("mono.svg"), "{stderr}");
}

#[test]
fn reads_a_studio_icon_with_an_inset_bitmap_and_a_color_reference() {
    let temp = tempfile::tempdir().unwrap();
    let res = temp.path().join("res");
    let write = |path: &str, contents: &[u8]| {
        let path = res.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    };
    write(
        "mipmap-anydpi-v26/ic_launcher.xml",
        br#"<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
            <background android:drawable="@color/ic_launcher_background"/>
            <foreground><inset android:drawable="@mipmap/ic_launcher_foreground"
                android:inset="25%"/></foreground>
        </adaptive-icon>"#,
    );
    // A recent device reads brand from values-v31, never from the night
    // folder.
    write(
        "values/colors.xml",
        br#"<resources><color name="brand">#000000</color>
            <color name="ic_launcher_background">@color/brand</color></resources>"#,
    );
    // An <item type="color"> declares a color as <color> does.
    write(
        "values-v31/colors.xml",
        br#"<resources><item type="color" name="brand">#FF6D00</item></resources>"#,
    );
    write(
        "values-night-v31/colors.xml",
        br#"<resources><color name="brand">#00FF00</color></resources>"#,
    );
    // An opaque white square: inset by a quarter on each side, it covers the
    // middle 54dp of the layer.
    let mut white = Pixmap::new(64, 64).unwrap();
    white.fill(resvg::tiny_skia::Color::WHITE);
    write(
        "mipmap-xxxhdpi/ic_launcher_foreground.png",
        &white.encode_png().unwrap(),
    );
    // A lower density holds a broken file that must not be the one chosen.
    write("mipmap-mdpi/ic_launcher_foreground.png", b"not a png");

    let stderr = succeeds(
        &[
            "preview",
            "--res",
            "res",
            "--size",
            "144",
            "-o",
            "sheet.png",
        ],
        temp.path(),
    );
    assert!(stderr.contains("no monochrome layer"), "{stderr}");
    let sheet = Pixmap::load_png(temp.path().join("sheet.png")).unwrap();
    // The circle tile is the second, after the 216px whole-layer tile, with
    // 24px of padding around each.
    let (left, top) = (24 + 216 + 24, 24 + (216 - 144) / 2);
    let pixel = |dx: i32, dy: i32| {
        let (x, y) = ((left + 72 + dx) as u32, (top + 72 + dy) as u32);
        let p = sheet.pixel(x, y).unwrap();
        (p.red(), p.green(), p.blue(), p.alpha())
    };
    // 2px per dp: the white square spans 27dp from the centre.
    assert_eq!(pixel(0, 0), (255, 255, 255, 255));
    assert_eq!(pixel(50, 0), (255, 255, 255, 255));
    assert_eq!(pixel(60, 0), (0xFF, 0x6D, 0x00, 255));
}

#[test]
fn draws_a_zero_width_stroke_as_a_hairline() {
    let temp = tempfile::tempdir().unwrap();
    let res = temp.path().join("res");
    let write = |path: &str, contents: &str| {
        let path = res.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    };
    write(
        "mipmap-anydpi-v26/ic_launcher.xml",
        r##"<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
            <background android:drawable="@android:color/white"/>
            <foreground android:drawable="@drawable/line"/></adaptive-icon>"##,
    );
    // Editor backups beside the real files, which aapt skips.
    write("mipmap-anydpi-v26/ic_launcher.xml~", "not xml");
    write("drawable/line.xml~", "not xml");
    // No strokeWidth: Android's default of 0 draws a one-pixel line.
    write(
        "drawable/line.xml",
        r##"<vector xmlns:android="http://schemas.android.com/apk/res/android"
            android:width="108dp" android:height="108dp"
            android:viewportWidth="108" android:viewportHeight="108">
            <path android:pathData="M54,0V108" android:strokeColor="#000000"/></vector>"##,
    );
    succeeds(
        &[
            "preview",
            "--res",
            "res",
            "--size",
            "144",
            "-o",
            "sheet.png",
        ],
        temp.path(),
    );
    let sheet = Pixmap::load_png(temp.path().join("sheet.png")).unwrap();
    // The centre row of the circle tile, as in the Studio icon test above.
    let (left, y) = (24 + 216 + 24, 24 + (216 - 144) / 2 + 72);
    let darkest = (left + 60..left + 84)
        .map(|x| sheet.pixel(x, y).unwrap().red())
        .min()
        .unwrap();
    assert!(darkest < 128, "no line drawn: darkest red {darkest}");
    // One pixel wide, not a stroke scaled with the layer.
    let dark = (left + 60..left + 84)
        .filter(|&x| sheet.pixel(x, y).unwrap().red() < 200)
        .count();
    assert!(dark <= 2, "{dark} dark pixels");
}

#[test]
fn needs_a_foreground_and_a_background_unless_reading_res() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("logo.svg"), LOGO).unwrap();
    let output = vdt(
        &["preview", "--foreground", "logo.svg", "-o", "a.png"],
        temp.path(),
    );
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("--background-color"), "{stderr}");
    let output = vdt(&["preview", "--res", "missing", "-o", "a.png"], temp.path());
    assert_eq!(output.status.code(), Some(1));
    assert!(!temp.path().join("a.png").exists());
}

#[test]
fn refuses_references_that_leave_res_or_loop() {
    let temp = tempfile::tempdir().unwrap();
    let res = temp.path().join("res");
    let write = |path: &str, contents: &str| {
        let path = res.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    };
    let icon = |foreground: &str| {
        format!(
            r##"<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
            <background android:drawable="#FFFFFF"/>
            <foreground android:drawable="{foreground}"/></adaptive-icon>"##
        )
    };
    // A vector outside res/ that a path in the reference would reach.
    fs::write(
        temp.path().join("outside.xml"),
        r##"<vector xmlns:android="http://schemas.android.com/apk/res/android"
            android:viewportWidth="1" android:viewportHeight="1"/>"##,
    )
    .unwrap();
    write(
        "mipmap-anydpi-v26/escape.xml",
        &icon("@drawable/../../outside"),
    );
    write("mipmap-anydpi-v26/loop.xml", &icon("@drawable/loop_inset"));
    write(
        "drawable/loop_inset.xml",
        r#"<inset xmlns:android="http://schemas.android.com/apk/res/android"
            android:drawable="@drawable/loop_inset" android:inset="1%"/>"#,
    );
    // A nine-patch at the density a device picks is refused, not passed over
    // for another density's plain PNG.
    write("mipmap-anydpi-v26/patch.xml", &icon("@mipmap/mark"));
    write("mipmap-xxxhdpi/mark.9.png", "");
    write("mipmap-mdpi/mark.png", "");
    // A styled inset and a color state list could change the icon in ways
    // preview cannot read.
    write(
        "mipmap-anydpi-v26/styled.xml",
        &icon("@drawable/styled_inset"),
    );
    write(
        "drawable/styled_inset.xml",
        r#"<inset xmlns:android="http://schemas.android.com/apk/res/android"
            style="@style/Inset" android:drawable="@drawable/loop_inset"/>"#,
    );
    write("mipmap-anydpi-v26/listed.xml", &icon("@color/brand"));
    write(
        "values/colors.xml",
        r#"<resources><color name="brand">#000000</color></resources>"#,
    );
    write(
        "color-v31/brand.xml",
        r#"<selector xmlns:android="http://schemas.android.com/apk/res/android"/>"#,
    );
    // Android keeps the last of a repeated layer element.
    write(
        "mipmap-anydpi-v26/repeated.xml",
        r##"<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
            <background android:drawable="#FFFFFF"/>
            <foreground android:drawable="@drawable/missing"/>
            <foreground android:drawable="#FF0000"/></adaptive-icon>"##,
    );
    assert!(
        vdt(
            &[
                "preview", "--res", "res", "--name", "repeated", "-o", "a.png"
            ],
            temp.path()
        )
        .status
        .success()
    );
    fs::remove_file(temp.path().join("a.png")).unwrap();
    // A state list that a values-v35 literal outranks is never read.
    write("mipmap-anydpi-v26/outranked.xml", &icon("@color/accent"));
    write(
        "values-v35/colors.xml",
        r#"<resources><color name="accent">#00FF00</color></resources>"#,
    );
    write(
        "color/accent.xml",
        r#"<selector xmlns:android="http://schemas.android.com/apk/res/android"/>"#,
    );
    assert!(
        vdt(
            &[
                "preview",
                "--res",
                "res",
                "--name",
                "outranked",
                "-o",
                "a.png"
            ],
            temp.path()
        )
        .status
        .success()
    );
    fs::remove_file(temp.path().join("a.png")).unwrap();
    // A square vector in a left-only inset is stretched, so Android draws
    // its stroke at a width the renderer would not.
    write(
        "mipmap-anydpi-v26/lopsided.xml",
        &icon("@drawable/lopsided_inset"),
    );
    write(
        "drawable/lopsided_inset.xml",
        r#"<inset xmlns:android="http://schemas.android.com/apk/res/android"
            android:insetLeft="20%" android:drawable="@drawable/stroked"/>"#,
    );
    write(
        "drawable/stroked.xml",
        r##"<vector xmlns:android="http://schemas.android.com/apk/res/android"
            android:width="24dp" android:height="24dp"
            android:viewportWidth="24" android:viewportHeight="24">
            <path android:pathData="M0,0V24" android:strokeColor="#000"
                android:strokeWidth="2"/></vector>"##,
    );
    write("mipmap-anydpi-v26/probe.xml", &icon("@color/../../outside"));
    // A GIF at the density a device picks is refused, not passed over.
    write("mipmap-anydpi-v26/gif.xml", &icon("@mipmap/animated"));
    write("mipmap-xxxhdpi/animated.gif", "");
    // So is a format preview cannot read at all, such as AVIF.
    write("mipmap-anydpi-v26/avif.xml", &icon("@mipmap/modern"));
    write("mipmap-xxxhdpi/modern.avif", "");
    write("mipmap-mdpi/modern.png", "");
    write("mipmap-mdpi/animated.png", "");
    // A values file preview cannot parse, in a folder that outranks the one
    // declaring the color, may hold the color a device would use.
    write(
        "../shaded/mipmap-anydpi-v26/shaded.xml",
        &icon("@color/shade"),
    );
    write(
        "../shaded/values/shade.xml",
        r#"<resources><color name="shade">#123456</color></resources>"#,
    );
    write(
        "../shaded/values-v31/strings.xml",
        r#"<!DOCTYPE resources [<!ENTITY app "App">]><resources/>"#,
    );
    let output = vdt(
        &[
            "preview", "--res", "shaded", "--name", "shaded", "-o", "a.png",
        ],
        temp.path(),
    );
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains("may declare @color/shade"),
        "shaded: {stderr}"
    );
    write("mipmap-anydpi-v26/nulled.xml", &icon("@null"));
    for (name, expected) in [
        ("nulled", "cannot preview \"@null\""),
        ("gif", "GIF"),
        ("avif", "a .avif layer is not supported"),
        ("lopsided", "scaled more along one axis"),
        ("probe", "cannot preview color"),
        ("escape", "cannot preview"),
        ("loop", "nest more than"),
        ("patch", "nine-patch"),
        ("styled", "style"),
        ("listed", "color state list"),
    ] {
        let output = vdt(
            &["preview", "--res", "res", "--name", name, "-o", "a.png"],
            temp.path(),
        );
        assert_eq!(output.status.code(), Some(1), "{name}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains(expected), "{name}: {stderr}");
    }
}
