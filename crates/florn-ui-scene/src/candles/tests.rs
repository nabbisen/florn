//! The chart of RFC 017 rules 1, 3 and 7 over a view model that holds a market: candles in one ink,
//! hollow for a rise and filled for a fall, so that the two differ in grey scale and in shape and
//! not in colour; a single stroke for a bar with no body; the volume columns; the labelled last
//! trade; the cursor. The model is the real one, loaded by the messages the Host sends.
use super::*;
use florn_ui_model::ViewModel;
use florn_ui_model::florn_control::message::{
    ActorSummary, Amount, InspectCell, InspectField, InspectTable, InspectValue, Inspection, Scale,
    ScenarioSummary,
};
use florn_ui_model::florn_control::{Answer, Message};
use florn_ui_model::topology::Point;

const SPAN: u64 = 10;

fn actor(id: u32, name: &str, builtin: Option<&str>) -> ActorSummary {
    ActorSummary {
        id,
        name: name.into(),
        module: None,
        class: "default".into(),
        ports: Vec::new(),
        config: Vec::new(),
        builtin: builtin.map(Into::into),
    }
}

fn summary() -> ScenarioSummary {
    ScenarioSummary {
        name: "candles".into(),
        sha256: String::new(),
        tick: "1ns".into(),
        end: 100,
        tie: "by-identity".into(),
        seed: 1,
        actors: vec![actor(4, "venue", Some("market/venue"))],
        connections: Vec::new(),
        modules: Vec::new(),
        missing_modules: Vec::new(),
        domains: vec!["core".into(), "market".into()],
        changes: Vec::new(),
        classes: Vec::new(),
        limits: Vec::new(),
        tables: vec![("market".into(), format!("bar-span = \"{SPAN}ns\"\n"))],
        views: String::new(),
    }
}

/// A model with the bars given (tick of the report, open, high, low, close, volume), the window
/// 0 to 100 on a 400 by 300 panel.
fn model(bars: &[(u64, [i64; 4], u64)]) -> ViewModel {
    let mut vm = ViewModel::new();
    vm.apply(&Message::Answer(Answer::Scenario(Some(summary()))));
    for (tick, [o, h, l, c], v) in bars {
        for (index, value) in [(6, *o), (7, *h), (8, *l), (9, *c), (10, *v as i64)] {
            vm.series.display(0, index, value as f32, *tick);
        }
    }
    vm.plots.viewport.from = 0;
    vm.plots.viewport.span = 100;
    vm.plots.viewport.follow = false;
    vm.plots.viewport.size = Point { x: 400.0, y: 300.0 };
    vm
}

fn money(steps: i64) -> InspectCell {
    InspectCell::Amount(Amount {
        value: steps,
        scale: Scale {
            digits: 1,
            places: 2,
        },
        unit: "CR".into(),
    })
}

fn with_last_price(vm: &mut ViewModel, steps: i64) {
    let InspectCell::Amount(a) = money(steps) else {
        unreachable!()
    };
    vm.apply(&Message::Answer(Answer::Inspection(Some(Inspection {
        id: 4,
        kind: "builtin".into(),
        fields: vec![InspectField {
            name: "last-price".into(),
            value: InspectValue::Amount(a),
        }],
    }))));
}

/// A batch of rectangles with its fill and its outline.
type Batch<'a> = (&'a [[f32; 4]], &'a Option<Color>, &'a Option<Stroke>);

fn rects(scene: &Scene) -> Vec<Batch<'_>> {
    flat(&scene.items)
        .into_iter()
        .filter_map(|i| match i {
            Item::Rects {
                rects,
                fill,
                stroke,
            } => Some((rects.as_slice(), fill, stroke)),
            _ => None,
        })
        .collect()
}

fn flat(items: &[Item]) -> Vec<&Item> {
    items
        .iter()
        .flat_map(|i| match i {
            Item::Clip { items, .. } => flat(items),
            other => vec![other],
        })
        .collect()
}

/// The bodies of the price panel, each with whether it is filled in the ink (a fall) or in the
/// paper's colour (a rise). (Volume columns are filled in their own grey and have no outline.)
fn bodies(scene: &Scene) -> Vec<(&[f32; 4], bool)> {
    rects(scene)
        .into_iter()
        .filter(|(_, _, stroke)| stroke.is_some_and(|s| s.color == INK))
        .flat_map(|(r, fill, _)| r.iter().map(move |r| (r, *fill == Some(INK))))
        .collect()
}

#[test]
fn a_rise_is_hollow_and_a_fall_is_filled_in_the_same_ink() {
    // Bar 1 rises 100 to 130, bar 2 falls 130 to 100: bodies of 30 steps over a range of 40, far
    // more than 3 pixels tall.
    let vm = model(&[(20, [100, 135, 95, 130], 3), (40, [130, 135, 95, 100], 4)]);
    let scene = market(&vm);
    let b = bodies(&scene);
    assert_eq!(b.len(), 2, "one body for each bar: {b:?}");
    let (rise, fall) = (b[0], b[1]);
    assert!(!rise.1, "a rise is hollow");
    assert!(fall.1, "a fall is filled");
    // Both are outlined in the one ink, so that in grey scale the hollow one is lighter by its
    // inside and the two are told apart by shape and not by colour.
    let ink = |i: &Item| matches!(i, Item::Rects { stroke: Some(s), .. } if s.color == INK);
    assert!(flat(&scene.items).into_iter().filter(|i| ink(i)).count() >= 2);
    assert_eq!(rects_fill_colours(&scene), vec![PAPER, INK]);
}

/// The fill colours of the bodies: the paper for a hollow one, the ink for a filled one.
fn rects_fill_colours(scene: &Scene) -> Vec<Color> {
    let mut v: Vec<Color> = rects(scene)
        .into_iter()
        .filter(|(_, _, s)| s.is_some_and(|s| s.color == INK))
        .filter_map(|(_, f, _)| *f)
        .collect();
    v.dedup();
    v
}

#[test]
fn a_bar_with_no_body_is_a_single_stroke() {
    // Open equals close: no rectangle, a stroke across the candle at the price.
    let vm = model(&[(20, [100, 110, 90, 100], 1)]);
    let scene = market(&vm);
    assert!(bodies(&scene).is_empty());
    let strokes: Vec<_> = flat(&scene.items)
        .into_iter()
        .filter_map(|i| match i {
            Item::Lines { segments, stroke } if stroke.color == INK && !stroke.dashed => {
                Some(segments.len())
            }
            _ => None,
        })
        .collect();
    // The wick and the stroke across it.
    assert_eq!(strokes.iter().sum::<usize>(), 2);
}

#[test]
fn a_body_under_three_pixels_tall_is_a_single_stroke_and_one_of_three_is_a_body() {
    // The price panel is the area's height less the volume panel's; a range of 1000 steps puts one
    // step well under a pixel and 20 steps near 3.
    let thin = model(&[(20, [500, 1000, 0, 501], 1)]);
    assert!(bodies(&market(&thin)).is_empty());
    let thick = model(&[(20, [100, 1000, 0, 700], 1)]);
    assert_eq!(bodies(&market(&thick)).len(), 1);
}

#[test]
fn a_bar_covers_the_span_before_its_report() {
    let vm = model(&[(30, [100, 120, 90, 110], 1)]);
    let scene = market(&vm);
    let [x, _, w, _] = *bodies(&scene)[0].0;
    let vp = vm.plots.viewport;
    // The body lies inside 20 to 30 and is centred on it, to the pixel.
    assert!(x >= vp.x_of(20) && x + w <= vp.x_of(30), "{x} {w}");
    assert!((x + w / 2.0 - (vp.x_of(20) + vp.x_of(30)) / 2.0).abs() <= 1.0);
}

#[test]
fn a_gap_is_drawn_as_a_gap() {
    // Bars in 0 to 10 and 30 to 40 only: nothing between 10 and 30.
    let vm = model(&[(10, [100, 110, 90, 105], 1), (40, [105, 110, 90, 95], 1)]);
    let scene = market(&vm);
    let vp = vm.plots.viewport;
    for (r, _) in bodies(&scene) {
        assert!(
            r[0] + r[2] <= vp.x_of(10) + 0.01 || r[0] >= vp.x_of(30) - 0.01,
            "{r:?}"
        );
    }
}

#[test]
fn the_volume_columns_are_in_their_own_panel_under_the_prices_and_scale_with_the_volume() {
    let vm = model(&[(20, [100, 110, 90, 105], 10), (40, [105, 110, 90, 95], 20)]);
    let scene = market(&vm);
    let cols: Vec<_> = rects(&scene)
        .into_iter()
        .filter(|(_, f, s)| f.is_some_and(|f| f == VOLUME) && s.is_none())
        .flat_map(|(r, _, _)| r.iter().copied())
        .collect();
    assert_eq!(cols.len(), 2);
    // The second has twice the height, and both stand on the same base.
    assert!((cols[1][3] - 2.0 * cols[0][3]).abs() < 0.01, "{cols:?}");
    assert!((cols[0][1] + cols[0][3] - (cols[1][1] + cols[1][3])).abs() < 0.01);
    // Under the prices.
    let [_, ay, _, ah] = vm.plots.viewport.area();
    let (price_bottom, _) = panels(ay, ah);
    assert!(cols[0][1] >= price_bottom.0 + price_bottom.1 - 0.01);
}

#[test]
fn the_last_trade_is_a_labelled_line_across_the_price_panel() {
    let mut vm = model(&[(20, [10_000, 10_100, 9_900, 10_050], 1)]);
    with_last_price(&mut vm, 10_050);
    let scene = market(&vm);
    let labels: Vec<_> = flat(&scene.items)
        .into_iter()
        .filter_map(|i| match i {
            Item::Labels { labels, .. } => Some(labels.iter().map(|(_, t)| t.clone())),
            _ => None,
        })
        .flatten()
        .collect();
    assert!(labels.iter().any(|t| t == "100.50 CR"), "{labels:?}");
    // And a dashed line across the width of the area.
    let [ax, _, aw, _] = vm.plots.viewport.area();
    assert!(flat(&scene.items).into_iter().any(|i| matches!(i,
        Item::Lines { segments, stroke } if stroke.dashed
            && segments.iter().any(|s| s[0] <= ax + 0.01 && s[2] >= ax + aw - 0.01 && s[1] == s[3]))));
}

#[test]
fn before_a_trade_there_is_no_last_price_line_and_no_candle() {
    let vm = model(&[]);
    let scene = market(&vm);
    assert!(bodies(&scene).is_empty());
    assert!(
        !flat(&scene.items).into_iter().any(
            |i| matches!(i, Item::Lines { stroke, .. } if stroke.dashed && stroke.color == INK)
        )
    );
    // The axes and frames are drawn, so that the chart is there to be seen waiting.
    assert!(scene.items.iter().any(|i| matches!(i, Item::Axis(_))));
}

#[test]
fn a_scene_has_at_most_a_few_objects_for_each_column_however_many_bars() {
    // Ten bars in a window of 100 ticks, then 1,000 of them in one of 10,000: merged as bars so
    // that what is drawn grows with the width, not with the bars.
    let run = |n: u64| {
        let bars: Vec<_> = (1..=n)
            .map(|k| {
                (
                    k * 10,
                    [100 + (k % 7) as i64, 120, 80, 100 + (k % 5) as i64],
                    1,
                )
            })
            .collect();
        let mut vm = model(&bars);
        vm.plots.viewport.span = n * 10;
        vm
    };
    let a = market(&run(10)).objects();
    let big = run(1_000);
    let b = market(&big).objects();
    let columns = big.plots.viewport.columns() / bars::COLUMN_PX as usize + 1;
    assert!(
        b <= columns * PER_COLUMN + FIXED,
        "{b} objects in {columns} columns"
    );
    assert!(a < b);
}

#[test]
fn the_cursor_is_a_dashed_line_at_the_run_instant_or_where_the_person_put_it() {
    let mut vm = model(&[(20, [100, 110, 90, 105], 1)]);
    vm.plots.cursor = Some(50);
    let scene = market(&vm);
    let x = vm.plots.viewport.x_of(50);
    assert!(flat(&scene.items).into_iter().any(|i| matches!(i,
        Item::Lines { segments, stroke } if stroke.dashed
            && segments.iter().any(|s| s[0] == x && s[2] == x && s[1] < s[3]))));
}

#[test]
fn the_bar_in_progress_is_dashed_besides_its_shape() {
    let mut vm = model(&[]);
    let cell = |n: i64| {
        InspectCell::Amount(Amount {
            value: n,
            scale: Scale {
                digits: 1,
                places: 0,
            },
            unit: String::new(),
        })
    };
    vm.apply(&Message::Answer(Answer::Inspection(Some(Inspection {
        id: 4,
        kind: "builtin".into(),
        fields: vec![InspectField {
            name: "bar".into(),
            value: InspectValue::Table(InspectTable {
                columns: ["start", "open", "high", "low", "close", "volume", "trades"]
                    .map(String::from)
                    .to_vec(),
                rows: vec![[40, 100, 140, 90, 130, 5, 3].map(cell).to_vec()],
            }),
        }],
    }))));
    let scene = market(&vm);
    let dashed_body = rects(&scene)
        .into_iter()
        .any(|(_, _, s)| s.is_some_and(|s| s.color == INK && s.dashed));
    assert!(dashed_body);
}

fn priced(digits: u64, places: u8) -> Scale {
    Scale { digits, places }
}

/// The venue's last price at `steps`, in an instrument of the scale given.
fn with_instrument(vm: &mut ViewModel, steps: i64, scale: Scale) {
    vm.apply(&Message::Answer(Answer::Inspection(Some(Inspection {
        id: 4,
        kind: "builtin".into(),
        fields: vec![InspectField {
            name: "last-price".into(),
            value: InspectValue::Amount(Amount {
                value: steps,
                scale,
                unit: "CR".into(),
            }),
        }],
    }))));
}

#[test]
fn the_price_axis_writes_the_amounts_at_their_height_for_any_price_step() {
    // 5 CR, 0.05 CR and 0.25 CR a step: the axis read off the drawn candle must say the amount
    // the table says at that height, steps times the step.
    let (low, high) = (52i64, 62i64);
    for scale in [priced(5, 0), priced(5, 2), priced(25, 2)] {
        let mut vm = model(&[(20, [56, high, low, 59], 1)]);
        with_instrument(&mut vm, 59, scale);
        let scene = market(&vm);
        let wick = flat(&scene.items)
            .into_iter()
            .find_map(|i| match i {
                Item::Lines { segments, stroke } if stroke.color == INK && !stroke.dashed => {
                    segments.iter().find(|s| s[0] == s[2]).copied()
                }
                _ => None,
            })
            .expect("the wick");
        let (y_high, y_low) = (wick[1].min(wick[3]), wick[1].max(wick[3]));
        let axis = flat(&scene.items)
            .into_iter()
            .find_map(|i| match i {
                Item::Axis(a) if !a.horizontal && a.unit == "CR" => Some(a),
                _ => None,
            })
            .expect("the price axis");
        assert!(axis.ticks.len() >= 2, "{axis:?}");
        assert_eq!(axis.texts.len(), axis.ticks.len(), "a text for each tick");
        for ((offset, _), text) in axis.ticks.iter().zip(&axis.texts) {
            let y = axis.origin.y - offset;
            let steps = low as f32 + (y_low - y) / (y_low - y_high) * (high - low) as f32;
            assert!(
                (steps - steps.round()).abs() < 0.05,
                "a whole step: {steps}"
            );
            assert_eq!(
                text,
                &scale.number(steps.round() as i64),
                "at {steps} steps"
            );
        }
    }
}

/// The run stands at `tick`, paused.
fn ran_to(vm: &mut ViewModel, tick: u64) {
    use florn_ui_model::florn_control::message::RunState;
    vm.run.state = RunState::Paused;
    vm.run.now = Some(florn_ui_model::florn_control::At { tick, microstep: 0 });
}

fn words(scene: &Scene) -> Vec<(Point, &'static str)> {
    flat(&scene.items)
        .into_iter()
        .filter_map(|i| match i {
            Item::Words { words, .. } => Some(words.clone()),
            _ => None,
        })
        .flatten()
        .collect()
}

#[test]
fn the_span_in_progress_says_so_at_its_place_and_not_before_a_run() {
    let bars = [(10, [100, 110, 90, 105], 1), (40, [105, 110, 90, 95], 1)];
    assert!(words(&market(&model(&bars))).is_empty(), "before a run");
    // At 65 the span 60 to 70 is in progress, with no bar in it.
    let mut vm = model(&bars);
    ran_to(&mut vm, 65);
    let said = words(&market(&vm));
    let vp = vm.plots.viewport;
    let [(at, key)] = said[..] else {
        panic!("one label: {said:?}")
    };
    assert_eq!(key, IN_PROGRESS);
    assert!(at.x >= vp.x_of(60) && at.x <= vp.x_of(70), "{}", at.x);
    // No price reaches the words, on a low panel too: a body under them would hide them. The
    // second bar's body runs up to the highest price of the window.
    let mut low = model(&[(10, [100, 110, 90, 105], 1), (40, [90, 140, 90, 140], 1)]);
    ran_to(&mut low, 65);
    low.plots.viewport.size = Point { x: 400.0, y: 130.0 };
    let scene = market(&low);
    let at = words(&scene)[0].0;
    let top = bodies(&scene)
        .into_iter()
        .map(|(r, _)| r[1])
        .fold(f32::INFINITY, f32::min);
    assert!(
        top > at.y + 2.0,
        "a body at {top} under the words at {}",
        at.y
    );
}

#[test]
fn the_fit_holds_the_whole_first_bar_and_the_description_counts_bars_not_columns() {
    // 2,000 bars of 10 ticks in a panel far narrower than that: the chart merges them into
    // columns, the description still counts the bars.
    let bars: Vec<_> = (1..=2_000)
        .map(|k| (k * 10, [100, 110, 90, 105], 1))
        .collect();
    let mut vm = model(&bars);
    ran_to(&mut vm, 20_000);
    vm.scenario.as_mut().expect("a scenario").end = 30_000;
    vm.plots.viewport.follow = true;
    vm.fit_plots();
    assert_eq!(vm.plots.viewport.from, 0, "from the first bar's start");
    assert_eq!(market(&vm).description.series, 2_000);

    let few = [(10, [100, 110, 90, 105], 1), (20, [105, 110, 90, 95], 1)];
    let mut vm = model(&few);
    ran_to(&mut vm, 25);
    vm.plots.viewport.follow = true;
    vm.fit_plots();
    let scene = market(&vm);
    assert_eq!(scene.description.series, 2, "the first bar is drawn");
    assert_eq!(bodies(&scene).len(), 2);
}

#[test]
fn every_body_is_on_whole_pixels_and_at_least_three_wide_inside_however_far_out_the_zoom() {
    // 1,000 bars that rise and fall, in windows that would give each from 8 pixels down to a
    // fraction of one.
    let many: Vec<_> = (1..=1_000u64)
        .map(|n| {
            let (o, c) = if n % 2 == 0 { (100, 130) } else { (130, 100) };
            (n * 10, [o, 140, 90, c], 1)
        })
        .collect();
    let mut vm = model(&many);
    for span in [300, 1_000, 3_333, 10_000] {
        vm.plots.viewport.span = span;
        let scene = market(&vm);
        let drawn = bodies(&scene);
        assert!(!drawn.is_empty(), "{span}");
        for ([x, y, w, h], _) in drawn {
            assert!(*w >= 4.0 && (w / 2.0).fract() == 0.0, "{span}: width {w}");
            assert_eq!((x.fract(), y.fract()), (0.5, 0.5), "{span}");
            assert!(*h >= MIN_BODY_PX && h.fract() == 0.0, "{span}: height {h}");
        }
        // No two bodies touch.
        let mut xs: Vec<_> = bodies(&scene).iter().map(|(r, _)| (r[0], r[2])).collect();
        xs.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!(
            xs.windows(2).all(|p| p[0].0 + p[0].1 + 1.0 <= p[1].0),
            "{span}: {:?}",
            xs.windows(2).find(|p| p[0].0 + p[0].1 + 1.0 > p[1].0)
        );
    }
}

#[test]
fn the_last_prices_label_is_in_the_axis_margin_and_crosses_no_body_and_no_number() {
    // The newest bar rises to the last price, at the right edge of the run.
    let mut vm = model(&[
        (20, [10_000, 10_100, 9_900, 10_050], 1),
        (40, [10_050, 10_200, 10_000, 10_180], 1),
    ]);
    with_last_price(&mut vm, 10_180);
    let scene = market(&vm);
    let [ax, ..] = vm.plots.viewport.area();
    let (at, align) = flat(&scene.items)
        .into_iter()
        .find_map(|i| match i {
            Item::Labels { labels, align, .. } => labels.first().map(|(at, _)| (*at, *align)),
            _ => None,
        })
        .expect("the label");
    // It ends before the axis, so it covers nothing of the panel.
    assert!(matches!(align, Align::End) && at.x < ax, "{at:?}");
    for item in flat(&scene.items) {
        if let Item::Rects { rects, .. } = item {
            assert!(rects.iter().all(|r| r[0] > at.x), "{rects:?}");
        }
    }
    // And no number of the axis is written across it.
    let axis = flat(&scene.items)
        .into_iter()
        .find_map(|i| match i {
            Item::Axis(a) if !a.texts.is_empty() => Some(a),
            _ => None,
        })
        .expect("the price axis");
    let baseline = |y: f32| y + 11.0 * 0.35;
    for ((offset, _), text) in axis.ticks.iter().zip(&axis.texts) {
        let tick = baseline(axis.origin.y - offset);
        assert!(
            text.is_empty() || (tick - at.y).abs() >= 11.0,
            "{text} at {tick} under the label at {}",
            at.y
        );
    }
    // A long amount stands without its currency, which the axis names.
    let mut vm = model(&[(20, [9_999_900, 10_000_100, 9_999_800, 10_000_000], 1)]);
    with_last_price(&mut vm, 10_000_000);
    let said: Vec<String> = flat(&market(&vm).items)
        .into_iter()
        .filter_map(|i| match i {
            Item::Labels { labels, .. } => Some(labels.iter().map(|(_, t)| t.clone())),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(said, ["100000.00"]);
}

#[test]
fn the_volume_columns_are_at_least_three_to_one_against_the_paper() {
    // WCAG 2.2: relative luminance of an sRGB colour, and the contrast ratio of two.
    let luminance = |c: Color| {
        let part = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(c.0) + 0.7152 * part(c.1) + 0.0722 * part(c.2)
    };
    let contrast = (luminance(PAPER) + 0.05) / (luminance(VOLUME) + 0.05);
    assert!(contrast >= 3.0, "{contrast}");
}
