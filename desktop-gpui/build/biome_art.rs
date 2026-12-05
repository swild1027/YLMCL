//! Render the launcher's miniature CSS landscapes into native geometry.
//! In particular, the Nether pillar and End light are not generic tree icons.
use std::{collections::BTreeMap, path::Path};
type Style<'a> = BTreeMap<&'a str, &'a str>;
fn rule<'a>(css: &'a str, selector: &str) -> Option<Style<'a>> {
    let marker = format!("\n{selector} {{");
    Some(
        css.split_once(&marker)?
            .1
            .split_once('}')?
            .0
            .split(';')
            .filter_map(|v| v.split_once(':'))
            .map(|(k, v)| (k.trim(), v.trim()))
            .collect(),
    )
}
fn coord(v: &str, span: f32) -> f32 {
    if let Some(n) = v.strip_suffix('%') {
        n.parse::<f32>().expect("biome percent") * span / 100.
    } else {
        v.trim_end_matches("px").parse().expect("biome length")
    }
}
pub(super) fn generate(out: &Path) {
    const FILE: &str = "../frontend/src/pages/secondary.css";
    println!("cargo:rerun-if-changed={FILE}");
    let css = std::fs::read_to_string(FILE).expect("biome picker artwork");
    let mut src = String::from("const SCENES:[Scene;6]=[");
    for name in ["forest", "cherry", "desert", "snow", "nether", "end"] {
        let parent = format!(".biome-preview-{name}");
        let colors = rule(&css, &parent).expect("biome palette");
        let color = |k: &str| {
            colors[format!("--biome-{k}").as_str()]
                .strip_prefix('#')
                .unwrap()
        };
        src.push_str(&format!("Scene{{sky:0x{},layers:[", color("sky")));
        for (part, ink) in [
            ("horizon", "far"),
            ("ground", "near"),
            ("landmark", "leaf"),
            ("light", "leaf"),
        ] {
            let class = format!(".biome-{part}");
            let mut s = rule(&css, &class).expect("biome geometry");
            if let Some(over) = rule(&css, &format!("{parent} {class}")) {
                s.extend(over)
            }
            let rect = if let Some(inset) = s.get("inset") {
                let y = coord(inset.split_whitespace().next().unwrap(), 1.);
                format!("Frame::Band({y:?})")
            } else {
                let w = coord(s["width"], 1.);
                let h = coord(s["height"], 1.);
                let right = s.contains_key("right");
                let bottom = s.get("top").is_none_or(|v| *v == "auto");
                let x = coord(s[if right { "right" } else { "left" }], 1.);
                let y = coord(s[if bottom { "bottom" } else { "top" }], 1.);
                format!(
                    "Frame::Mark{{w:{w:?},h:{h:?},x:{x:?},y:{y:?},right:{right},bottom:{bottom}}}"
                )
            };
            let points = if let Some(poly) = s
                .get("clip-path")
                .and_then(|v| v.strip_prefix("polygon("))
                .and_then(|p| p.strip_suffix(')'))
            {
                poly.split(',')
                    .map(|p| {
                        let mut i = p.split_whitespace();
                        (coord(i.next().unwrap(), 1.), coord(i.next().unwrap(), 1.))
                    })
                    .collect::<Vec<_>>()
            } else if s.get("transform") == Some(&"rotate(45deg)") {
                let s = std::f32::consts::FRAC_1_SQRT_2;
                vec![
                    (0.5, 0.5 - s),
                    (0.5 + s, 0.5),
                    (0.5, 0.5 + s),
                    (0.5 - s, 0.5),
                ]
            } else {
                vec![(0., 0.), (1., 0.), (1., 1.), (0., 1.)]
            };
            let alpha = s.get("opacity").map_or(1., |v| coord(v, 1.));
            src.push_str(&format!(
                "Layer{{frame:{rect},points:&{points:?},color:0x{},alpha:{alpha:?}}},",
                color(ink)
            ));
        }
        src.push_str("]},");
    }
    src.push_str("];");
    std::fs::write(out.join("biome_scenes.rs"), src).expect("biome scenes");
}
