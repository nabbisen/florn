//! The market's chart (RFC 017 rules 1, 3 and 7): the price bars as candles over the plot window
//! the waveforms use, with the volume columns under them, the last trade as a labelled line and the
//! cursor. It is drawn with the scene's primitives and carries numbers and the currency's symbol
//! and no text a language decides (RFC 007 rule 19).
//!
//! **The candles are in one ink, and a rise differs from a fall by shape.** A rise is hollow (its
//! body outlined and not filled), a fall is filled; a bar with no body, or a body under 3 pixels,
//! is a single stroke across its wick. Red and green are never the only cue (UI-008): in grey scale
//! a hollow body and a filled one still differ, and the shell's twin table says the word.
//! The bar in progress is outlined dashed, besides its place at the end of the bars.
//!
//! **A candle is wide enough to read at every zoom** (rule 6): a column is at least
//! [`bars::COLUMN_PX`] wide, bars being merged as bars until it is ([`bars::candles`], where only a
//! column the window's edge cuts is narrower), its body's
//! edges lie on pixels, and a hollow body is filled with the paper's colour, so that the wick does
//! not run through it. What is drawn therefore grows with the width of the panel and never with
//! the bars: at most three objects for each column, so the chart of a long run costs what the
//! chart of a short one does (rule 40's budget).
use florn_ui_model::ViewModel;
use florn_ui_model::amount::amount_text;
use florn_ui_model::market::bars::{self, Direction};
use florn_ui_model::plot::nice_step;
use florn_ui_model::topology::Point;

use crate::plot::{CURSOR, FRAME, padded, time_axis};
use crate::{Align, Axis, Color, Description, Item, LABEL, Scene, Stroke};

/// The candles' one ink.
pub const INK: Color = Color(30, 30, 30, 255);
/// The inside of a hollow body: the canvas's own white.
pub const PAPER: Color = Color(255, 255, 255, 255);
/// The volume columns: a grey, since the columns say how much and not which way, at least 3:1
/// against the paper, which is the chart's ground (WCAG 1.4.11; the application has one theme).
pub const VOLUME: Color = Color(128, 134, 145, 255);
/// A body shorter than this many pixels is a single stroke.
pub const MIN_BODY_PX: f32 = 3.0;
/// The most objects a pixel column of candles draws: its wick, its stroke or body, its volume.
pub const PER_COLUMN: usize = 3;
/// What the frames, axes, last-trade line, its label and the cursor draw besides the columns.
pub const FIXED: usize = 16;

/// The price axis's text size, and where a text stands: right of its end at this distance from the
/// axis, its baseline this share of the size under the price (as the shell draws a tick's).
const AXIS_FONT_PX: f32 = 11.0;
const AXIS_GAP_PX: f32 = 6.0;
const BASELINE: f32 = 0.35;
/// The most characters of the last price with its currency that the axis's margin holds; a longer
/// amount is written as the ticks are, under the currency the axis names.
const AMOUNT_CHARS: usize = 9;
/// The catalogue's key of the words over the span in progress.
pub const IN_PROGRESS: &str = "market.bar.in-progress";
/// Half the width the words over the span in progress may take, so that they stay in the panel.
const LABEL_HALF_PX: f32 = 36.0;
/// The strip at the top of the price panel that no price reaches.
const HEADROOM_PX: f32 = 18.0;

/// The gap between the price panel and the volume panel, in pixels.
const GAP: f32 = 8.0;
/// The share of the area the price panel has.
const PRICE_SHARE: f32 = 0.72;
/// The share of a bar's column its body takes: the rest is the air between candles.
const BODY_SHARE: f32 = 0.7;
/// The least a body is wide, in pixels: 3 within its outline (rule 6).
const MIN_BODY_W: f32 = 4.0;
const VALUE_SPACING_PX: f32 = 36.0;

/// The two panels of an area of the given top and height: the price panel's `(top, height)` and the
/// volume panel's.
pub fn panels(top: f32, height: f32) -> ((f32, f32), (f32, f32)) {
    let price = (height * PRICE_SHARE).max(1.0);
    let volume = (height - price - GAP).max(1.0);
    ((top, price), (top + price + GAP, volume))
}

fn frame(rect: [f32; 4]) -> Item {
    Item::Rects {
        rects: vec![rect],
        fill: None,
        stroke: Some(Stroke {
            color: FRAME,
            width: 1.0,
            dashed: false,
        }),
    }
}

fn ink(dashed: bool) -> Stroke {
    Stroke {
        color: INK,
        width: 1.0,
        dashed,
    }
}

/// The scene of the chart at the run's instant.
pub fn market(vm: &ViewModel) -> Scene {
    let vp = vm.plots.viewport;
    let [ax, ay, aw, ah] = vp.area();
    let ((py, ph), (vy, vh)) = panels(ay, ah);
    let now = vm.run.now.map_or(0, |a| a.tick);
    let view = vm.market();
    let (bars, last_price, currency) = match &view {
        Some(m) => (
            bars::candles(
                &m.bars,
                bars::column_ticks(m.span, vp.span, vp.columns()),
                m.span,
                vp.from,
                vp.to(),
            ),
            m.last_price,
            m.instrument
                .as_ref()
                .map(|i| i.currency.clone())
                .unwrap_or_default(),
        ),
        None => (Vec::new(), None, String::new()),
    };

    // The bars the window shows, as bars, however many pixel columns they are drawn in.
    let shown = view.as_ref().map_or(0, |m| {
        m.bars
            .iter()
            .filter(|b| b.end > vp.from && b.start <= vp.to())
            .count()
    });

    // The price range: the bars' extremes and the last price, with air around them.
    let mut extent: Option<(f32, f32)> = None;
    for v in bars
        .iter()
        .flat_map(|c| [c.bar.low, c.bar.high])
        .chain(last_price)
        .map(|p| p as f32)
    {
        extent = Some(extent.map_or((v, v), |(lo, hi)| (lo.min(v), hi.max(v))));
    }
    let (lo, hi) = padded(extent);
    // The prices are drawn under a strip kept free at the panel's top, where the words over the
    // span in progress stand: over a filled body they could not be read.
    let (top, height) = (py + HEADROOM_PX, (ph - HEADROOM_PX).max(1.0));
    let y_of = |p: i64| {
        let k = (p as f64 - lo) / (hi - lo);
        (top + height * (1.0 - k as f32)).clamp(top, top + height)
    };
    let top_volume = bars.iter().map(|c| c.bar.volume).max().unwrap_or(0).max(1);
    let volume_y = |v: u64| vy + vh * (1.0 - v as f32 / top_volume as f32);

    let mut items = vec![frame([ax, py, aw, ph]), frame([ax, vy, aw, vh])];

    // The price axis: ticks at whole price steps, each written as the amount it is (the steps
    // times the instrument's step, by integer arithmetic), so that it reads as the table does.
    let scale = view
        .as_ref()
        .and_then(|m| m.instrument.as_ref())
        .map(|i| i.scale);
    let step = nice_step(hi - lo, (ph / VALUE_SPACING_PX).floor().max(2.0) as usize).max(1.0);
    let mut ticks = Vec::new();
    let mut texts = Vec::new();
    let mut v = (lo / step).ceil() * step;
    while v <= hi && ticks.len() < 64 {
        ticks.push((py + ph - y_of(v as i64), v));
        if let Some(scale) = scale {
            // The last price stands in the same margin: a tick's number it would cross is left out.
            let crossed =
                last_price.is_some_and(|p| (y_of(p) - y_of(v as i64)).abs() < AXIS_FONT_PX);
            texts.push(if crossed {
                String::new()
            } else {
                scale.number(v as i64)
            });
        }
        v += step;
    }
    items.push(Item::Axis(Axis {
        origin: Point { x: ax, y: py + ph },
        length: ph,
        horizontal: false,
        ticks,
        texts,
        unit: currency.clone(),
        stroke: ink_frame(),
        font_px: 11.0,
        fill: LABEL,
    }));
    items.push(Item::Axis(Axis {
        origin: Point { x: ax, y: vy + vh },
        length: vh,
        horizontal: false,
        ticks: vec![(vh, top_volume as f64)],
        texts: Vec::new(),
        unit: String::new(),
        stroke: ink_frame(),
        font_px: 11.0,
        fill: LABEL,
    }));

    // The candles.
    let mut wicks = Vec::new();
    let mut strokes = Vec::new();
    // Bodies: hollow and filled, each solid and (for the bar in progress) dashed.
    let mut hollow = [Vec::new(), Vec::new()];
    let mut filled = [Vec::new(), Vec::new()];
    let mut columns = Vec::new();
    for c in &bars {
        let b = &c.bar;
        let (x0, x1) = (vp.x_of(c.from), vp.x_of(c.to));
        // A whole, even number of pixels, its edges and its middle each in the middle of a pixel,
        // so that a line one pixel wide is one pixel of ink.
        // A column the window's edge cuts may be too narrow for a body: it is drawn as the
        // stroke (rule 6), so that it meets no neighbour.
        let share = (((x1 - x0) * BODY_SHARE) / 2.0).round() * 2.0;
        let narrow = share < MIN_BODY_W;
        let bw = share.max(2.0);
        let x = ((x0 + x1) / 2.0 - bw / 2.0).floor() + 0.5;
        let cx = x + bw / 2.0;
        wicks.push([cx, y_of(b.high), cx, y_of(b.low)]);
        let (yo, yc) = (y_of(b.open), y_of(b.close));
        let live = usize::from(b.in_progress);
        let direction = b.direction();
        if narrow || direction == Direction::Unchanged || (yo - yc).abs() < MIN_BODY_PX {
            let y = ((yo + yc) / 2.0).floor() + 0.5;
            strokes.push([x, y, x + bw, y]);
        } else {
            let rect = [x, yo.min(yc).floor() + 0.5, bw, (yo - yc).abs().round()];
            match direction {
                Direction::Rise => hollow[live].push(rect),
                _ => filled[live].push(rect),
            }
        }
        columns.push([x, volume_y(b.volume), bw, vy + vh - volume_y(b.volume)]);
    }
    let mut drawn = Vec::new();
    if !wicks.is_empty() {
        drawn.push(Item::Lines {
            segments: wicks.iter().chain(&strokes).copied().collect(),
            stroke: ink(false),
        });
    }
    for (dashed, rects) in hollow.into_iter().enumerate() {
        if !rects.is_empty() {
            drawn.push(Item::Rects {
                rects,
                fill: Some(PAPER),
                stroke: Some(ink(dashed == 1)),
            });
        }
    }
    for (dashed, rects) in filled.into_iter().enumerate() {
        if !rects.is_empty() {
            drawn.push(Item::Rects {
                rects,
                fill: Some(INK),
                stroke: Some(ink(dashed == 1)),
            });
        }
    }
    items.push(Item::Clip {
        rect: [ax, py, aw, ph],
        items: drawn,
    });
    if !columns.is_empty() {
        items.push(Item::Clip {
            rect: [ax, vy, aw, vh],
            items: vec![Item::Rects {
                rects: columns,
                fill: Some(VOLUME),
                stroke: None,
            }],
        });
    }

    items.push(time_axis(&vp, vm.plots.seconds_per_tick));

    // The last trade: a dashed line across the panel, labelled with its price where the line meets
    // the price axis, in the axis's margin: a label over the panel would cover the newest candles
    // (rule 6).
    let mut labels = Vec::new();
    if let Some(p) = last_price {
        let y = y_of(p);
        items.push(Item::Lines {
            segments: vec![[ax, y, ax + aw, y]],
            stroke: ink(true),
        });
        if let Some(i) = view.as_ref().and_then(|m| m.instrument.as_ref()) {
            let amount = amount_text(&i.money(p));
            let text = if amount.chars().count() > AMOUNT_CHARS {
                i.scale.number(p)
            } else {
                amount
            };
            labels.push((
                Point {
                    x: ax - AXIS_GAP_PX,
                    y: y + AXIS_FONT_PX * BASELINE,
                },
                text,
            ));
        }
    }
    if !labels.is_empty() {
        items.push(Item::Labels {
            labels,
            font_px: AXIS_FONT_PX,
            fill: INK,
            align: Align::End,
        });
    }

    // The span in progress says so in words, at its place (rule 1): not by an outline alone, which
    // a bar drawn as a stroke does not have.
    if let Some((from, to)) = view.as_ref().and_then(|m| m.current_span())
        && to > vp.from
        && from <= vp.to()
    {
        let (x0, x1) = (vp.x_of(from).max(ax), vp.x_of(to).min(ax + aw));
        let x = ((x0 + x1) / 2.0).clamp(ax + LABEL_HALF_PX, (ax + aw - LABEL_HALF_PX).max(ax));
        items.push(Item::Words {
            words: vec![(Point { x, y: py + 12.0 }, IN_PROGRESS)],
            font_px: 11.0,
            fill: LABEL,
            align: Align::Middle,
        });
    }

    // The cursor, as the waveforms' is: where the person put it, else the run's instant.
    let at = vm.plots.cursor.unwrap_or(now);
    if (vp.from..=vp.to()).contains(&at) && !bars.is_empty() {
        let x = vp.x_of(at);
        items.push(Item::Lines {
            segments: vec![[x, ay, x, ay + ah]],
            stroke: Stroke {
                color: CURSOR,
                width: 1.0,
                dashed: true,
            },
        });
    }

    Scene {
        items,
        description: Description {
            series: shown,
            lanes: 2,
            ..Description::default()
        },
        nodes_visible: 0,
    }
}

fn ink_frame() -> Stroke {
    Stroke {
        color: FRAME,
        width: 1.0,
        dashed: false,
    }
}

#[cfg(test)]
mod tests;
