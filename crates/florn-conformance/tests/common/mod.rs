//! What the kit's tests share.

/// The scene as SVG, for the pictures of a review request.
#[allow(dead_code)]
pub mod picture {
    use florn_ui_scene::{Axis, Color, Item, Scene, Stroke};
    use std::fmt::Write;

    fn rgb(c: Color) -> String {
        format!("rgb({},{},{})", c.0, c.1, c.2)
    }
    fn number(v: f64) -> String {
        let t = format!("{v:.6}");
        let t = t.trim_end_matches('0').trim_end_matches('.');
        if t.is_empty() || t == "-0" {
            "0".into()
        } else {
            t.into()
        }
    }
    fn dash(n: u8) -> &'static str {
        ["", "8 4", "2 3", "10 3 2 3"][usize::from(n) % 4]
    }
    fn stroke(s: &Stroke, pattern: &str) -> String {
        let d = if pattern.is_empty() && !s.dashed {
            String::new()
        } else if pattern.is_empty() {
            " stroke-dasharray=\"6 4\"".into()
        } else {
            format!(" stroke-dasharray=\"{pattern}\"")
        };
        format!(
            "stroke=\"{}\" stroke-width=\"{}\" fill=\"none\"{d}",
            rgb(s.color),
            s.width
        )
    }
    fn axis(out: &mut String, a: &Axis) {
        let (ox, oy) = (f64::from(a.origin.x), f64::from(a.origin.y));
        let top = a.ticks.iter().map(|t| t.1.abs()).fold(0.0, f64::max);
        let (scale, unit) = if a.unit == "s" {
            if top >= 1.0 || top == 0.0 {
                (1.0, "s")
            } else if top >= 1e-3 {
                (1e3, "ms")
            } else if top >= 1e-6 {
                (1e6, "µs")
            } else {
                (1e9, "ns")
            }
        } else {
            (1.0, a.unit.as_str())
        };
        let len = f64::from(a.length);
        let (x1, y1) = if a.horizontal {
            (ox + len, oy)
        } else {
            (ox, oy - len)
        };
        let _ = writeln!(
            out,
            "<line x1=\"{ox}\" y1=\"{oy}\" x2=\"{x1}\" y2=\"{y1}\" {}/>",
            stroke(&a.stroke, "")
        );
        for (offset, value) in &a.ticks {
            let o = f64::from(*offset);
            let text = number(value * scale);
            if a.horizontal {
                let _ = writeln!(
                    out,
                    "<line x1=\"{x}\" y1=\"{oy}\" x2=\"{x}\" y2=\"{}\" {}/><text x=\"{x}\" y=\"{}\" text-anchor=\"middle\" font-size=\"{}\" fill=\"{}\">{text}</text>",
                    oy + 4.0,
                    stroke(&a.stroke, ""),
                    oy + 4.0 + f64::from(a.font_px),
                    a.font_px,
                    rgb(a.fill),
                    x = ox + o
                );
            } else {
                let y = oy - o;
                let _ = writeln!(
                    out,
                    "<line x1=\"{ox}\" y1=\"{y}\" x2=\"{}\" y2=\"{y}\" {}/><text x=\"{}\" y=\"{}\" text-anchor=\"end\" font-size=\"{}\" fill=\"{}\">{text}</text>",
                    ox - 4.0,
                    stroke(&a.stroke, ""),
                    ox - 6.0,
                    y + f64::from(a.font_px) * 0.35,
                    a.font_px,
                    rgb(a.fill)
                );
            }
        }
        if !unit.is_empty() {
            let (x, y) = if a.horizontal {
                (ox + len, oy + 4.0 + 2.0 * f64::from(a.font_px))
            } else {
                (ox - 6.0, oy - len - 2.0)
            };
            let _ = writeln!(
                out,
                "<text x=\"{x}\" y=\"{y}\" text-anchor=\"end\" font-size=\"{}\" fill=\"{}\">{unit}</text>",
                a.font_px,
                rgb(a.fill)
            );
        }
    }
    fn items(out: &mut String, list: &[Item], clip: &mut usize) {
        for item in list {
            match item {
                // The words are the shell's catalogue's; a picture here names the key.
                Item::Words {
                    words,
                    font_px,
                    fill,
                    ..
                } => {
                    for (p, key) in words {
                        let _ = writeln!(
                            out,
                            "<text x=\"{}\" y=\"{}\" text-anchor=\"middle\" font-size=\"{font_px}\" fill=\"{}\">{key}</text>",
                            p.x,
                            p.y,
                            rgb(*fill)
                        );
                    }
                }
                Item::Lines {
                    segments,
                    stroke: s,
                } => {
                    for g in segments {
                        let _ = writeln!(
                            out,
                            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" {}/>",
                            g[0],
                            g[1],
                            g[2],
                            g[3],
                            stroke(s, "")
                        );
                    }
                }
                Item::Polyline {
                    points,
                    stroke: s,
                    dash: d,
                } => {
                    let pts: Vec<String> = points
                        .iter()
                        .map(|p| format!("{:.2},{:.2}", p.x, p.y))
                        .collect();
                    let _ = writeln!(
                        out,
                        "<polyline points=\"{}\" {}/>",
                        pts.join(" "),
                        stroke(s, dash(*d))
                    );
                }
                Item::Rects {
                    rects,
                    fill,
                    stroke: s,
                } => {
                    for r in rects {
                        let f = fill.map_or("none".to_string(), rgb);
                        let st = s.as_ref().map_or(String::new(), |s| {
                            format!("stroke=\"{}\" stroke-width=\"{}\"", rgb(s.color), s.width)
                        });
                        let _ = writeln!(
                            out,
                            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{f}\" {st}/>",
                            r[0], r[1], r[2], r[3]
                        );
                    }
                }
                Item::Axis(a) => axis(out, a),
                Item::Clip { rect, items: inner } => {
                    *clip += 1;
                    let _ = writeln!(
                        out,
                        "<clipPath id=\"c{clip}\"><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/></clipPath><g clip-path=\"url(#c{clip})\">",
                        rect[0], rect[1], rect[2], rect[3]
                    );
                    items(out, inner, clip);
                    out.push_str("</g>\n");
                }
                Item::Labels {
                    labels,
                    font_px,
                    fill,
                    align,
                } => {
                    let anchor = match align {
                        florn_ui_scene::Align::Middle => "middle",
                        florn_ui_scene::Align::Start => "start",
                        florn_ui_scene::Align::End => "end",
                    };
                    for (p, t) in labels {
                        let _ = writeln!(
                            out,
                            "<text x=\"{}\" y=\"{}\" text-anchor=\"{anchor}\" font-size=\"{font_px}\" fill=\"{}\">{t}</text>",
                            p.x,
                            p.y,
                            rgb(*fill)
                        );
                    }
                }
                Item::Circles {
                    centers,
                    radius,
                    fill,
                } => {
                    for c in centers {
                        let _ = writeln!(
                            out,
                            "<circle cx=\"{}\" cy=\"{}\" r=\"{radius}\" fill=\"{}\"/>",
                            c.x,
                            c.y,
                            rgb(*fill)
                        );
                    }
                }
                Item::Crosses {
                    centers,
                    size,
                    stroke: s,
                } => {
                    for c in centers {
                        let _ = writeln!(
                            out,
                            "<path d=\"M{} {}L{} {}M{} {}L{} {}\" {}/>",
                            c.x - size,
                            c.y - size,
                            c.x + size,
                            c.y + size,
                            c.x - size,
                            c.y + size,
                            c.x + size,
                            c.y - size,
                            stroke(s, "")
                        );
                    }
                }
            }
        }
    }
    pub fn svg(scene: &Scene, w: f32, h: f32, title: &str) -> String {
        let mut out = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\" font-family=\"system-ui, sans-serif\"><title>{title}</title><rect width=\"100%\" height=\"100%\" fill=\"white\"/>\n"
        );
        items(&mut out, &scene.items, &mut 0);
        out.push_str("</svg>\n");
        out
    }
}

/// Labels that overlap in a scene, by their text: each label is a rectangle of the width the
/// canvas gives its characters (about 0.55 of the font's size) and the height of the font,
/// anchored as the label says (RFC 014 rule 6, PR-53's review: port names never overlap).
#[allow(dead_code)]
pub fn overlapping_labels(scene: &florn_ui_scene::Scene) -> Vec<(String, String)> {
    use florn_ui_scene::{Align, Item};
    let mut rects: Vec<(String, [f32; 4])> = Vec::new();
    for item in &scene.items {
        if let Item::Labels {
            labels,
            font_px,
            align,
            ..
        } = item
        {
            for (p, t) in labels {
                let w = t.chars().count() as f32 * 0.55 * font_px;
                let x0 = match align {
                    Align::Middle => p.x - w / 2.0,
                    Align::Start => p.x,
                    Align::End => p.x - w,
                };
                rects.push((t.clone(), [x0, p.y - font_px, x0 + w, p.y + font_px * 0.25]));
            }
        }
    }
    let mut out = Vec::new();
    for (i, (a, r)) in rects.iter().enumerate() {
        for (b, q) in &rects[i + 1..] {
            if r[0] < q[2] && q[0] < r[2] && r[1] < q[3] && q[1] < r[3] {
                out.push((a.clone(), b.clone()));
            }
        }
    }
    out
}
