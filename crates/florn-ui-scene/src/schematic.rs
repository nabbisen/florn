//! The schematic (RFC 014 rule 6): the circuit domain's scene. Every actor is a labelled box with its
//! pins and signal ports on its edges; every `net` is a hyperedge drawn as one orthogonal bus
//! joining its pins, the ground net marked; every `signal` is an arrow from its producer to its
//! consumers; a connection of another domain (a controller on a network) is drawn as a plain line
//! between its ports, as the topology draws one, so that `cps-loop` shows a wire into a controller
//! into a plant.
//!
//! The layout is the scene's, computed once from the scenario and the same on every Host (it uses
//! additions, subtractions, multiplications and divisions of `f32` only, in a fixed order): sources
//! to the left, the plant in the middle, sensors and then the guests to the right, each kind by
//! identity, in rows of at most [`ROW_MAX`] boxes. Pins are on the top edge and the signal ports on
//! the bottom edge; a net's bus runs in a band above its row and a signal's wire in a band below
//! it; a net or signal that spans two rows is drawn in each row, with its name at the start of the
//! bus (as a schematic's net label does), so that nothing crosses a box.
//!
//! Positions are in world units like the topology's, drawn through the same viewport.
use florn_ui_model::florn_control::message::{ActorSummary, ConnectionSummary, ScenarioSummary};
use florn_ui_model::topology::Point;
use florn_ui_model::{Selection, ViewModel};

use crate::{
    Align, Color, Description, FAULT, Item, LABEL, LINK, NODE, NODE_ACTIVE, NODE_SELECTED, Scene,
    Stroke,
};

/// Boxes in a row before the next row begins.
pub const ROW_MAX: usize = 8;
pub const BOX_W: f32 = 120.0;
/// What a label of the scene is estimated to take, in world units a character (the font is at
/// least eight pixels and the scene writes names at 0.6 of the zoom upwards): a box is as wide as
/// its ports' labels, its name and its kind need, so that no two labels of a box overlap.
pub const PORT_CHAR: f32 = 5.4;
pub const NAME_CHAR: f32 = 7.0;
pub const KIND_CHAR: f32 = 6.0;
pub const LABEL_PAD: f32 = 10.0;
pub const BOX_H: f32 = 64.0;
pub const GAP: f32 = 70.0;
/// The distance between two buses of a band, and the band's margin.
pub const LANE: f32 = 18.0;
const ROW_GAP: f32 = 40.0;
const PIN_STUB: f32 = 6.0;

/// The colours of the schematic's own marks.
pub const NET: Color = Color(20, 90, 150, 255);
pub const SIGNAL: Color = Color(150, 70, 0, 255);
pub const BOX_FILL: Color = Color(245, 247, 250, 255);

/// Which edge of its box a port is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Top,
    Bottom,
}

/// A port's place on its box's edge.
#[derive(Clone, Debug, PartialEq)]
pub struct Anchor {
    pub port: u32,
    pub name: String,
    pub ty: String,
    pub edge: Edge,
    pub at: Point,
}

/// One actor as a box.
#[derive(Clone, Debug, PartialEq)]
pub struct Box2 {
    pub actor: u32,
    pub name: String,
    /// The built-in's `<domain>/<name>` or the module's name.
    pub kind: String,
    pub row: usize,
    pub min: Point,
    /// The width: at least [`BOX_W`], wider for the labels of its ports, its name and its kind.
    pub w: f32,
    pub anchors: Vec<Anchor>,
}

impl Box2 {
    pub fn max(&self) -> Point {
        Point {
            x: self.min.x + self.w,
            y: self.min.y + BOX_H,
        }
    }
    fn anchor(&self, port: u32) -> Option<&Anchor> {
        self.anchors.iter().find(|a| a.port == port)
    }
}

/// What a connection is, for how it is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteKind {
    /// A `circuit/net`, with whether it is the ground.
    Net { ground: bool },
    /// A `circuit/signal`: an arrow from its producer to its consumers.
    Signal,
    /// A connection of another domain, a plain line between its ports.
    Link,
}

/// One connection as it is drawn: segments `[x0, y0, x1, y1]`, the junction dots, the arrow heads
/// (a pair of segments each) and where its name is written.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub connection: u32,
    pub name: String,
    pub kind: RouteKind,
    pub segments: Vec<[f32; 4]>,
    pub dots: Vec<Point>,
    pub heads: Vec<[f32; 8]>,
    pub label: Point,
}

/// The layout of a scenario's schematic.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Schematic {
    pub boxes: Vec<Box2>,
    pub routes: Vec<Route>,
    pub min: Point,
    pub max: Point,
}

/// The column a kind is placed in (rule 6: sources left, sensors right).
fn rank(a: &ActorSummary) -> u8 {
    match a.builtin.as_deref() {
        Some("circuit/voltage-source" | "circuit/current-source" | "circuit/constant") => 0,
        Some("circuit/voltmeter" | "circuit/ammeter") => 2,
        Some(_) => 1,
        None => 3,
    }
}

fn is_pin(ty: &str) -> bool {
    ty == "circuit/pin"
}

impl Schematic {
    /// The layout of the scenario: boxes by kind and identity, then each connection's route.
    pub fn of(s: &ScenarioSummary) -> Self {
        let mut actors: Vec<&ActorSummary> = s.actors.iter().collect();
        actors.sort_by_key(|a| (rank(a), a.id));
        // A learner's layout (`[views.positions]`, RFC 014 rule 6) when it places every actor: the
        // rows are then the distinct heights; else the automatic one.
        let positions = view_positions(&s.views);
        let placed: Option<Vec<Point>> = (!actors.is_empty())
            .then(|| {
                actors
                    .iter()
                    .map(|a| {
                        positions
                            .iter()
                            .find(|(n, _)| *n == a.name)
                            .map(|(_, p)| *p)
                    })
                    .collect()
            })
            .flatten();
        let row_index: Vec<usize> = match &placed {
            Some(ps) => {
                let mut ys: Vec<f32> = ps.iter().map(|p| p.y).collect();
                ys.sort_by(f32::total_cmp);
                ys.dedup();
                ps.iter()
                    .map(|p| ys.iter().position(|y| *y == p.y).unwrap_or(0))
                    .collect()
            }
            None => (0..actors.len()).map(|i| i / ROW_MAX).collect(),
        };
        let rows = row_index.iter().max().map_or(1, |m| m + 1);
        // The buses and wires each row needs decide its bands: a connection is in a row when one of
        // its ports is.
        let row_of = |actor: u32| {
            actors
                .iter()
                .position(|a| a.id == actor)
                .map(|i| row_index[i])
        };
        let mut nets_in = vec![0usize; rows];
        let mut wires_in = vec![0usize; rows];
        for c in &s.connections {
            let mut seen = vec![false; rows];
            for (a, _) in &c.ports {
                if let Some(r) = row_of(*a) {
                    seen[r] = true;
                }
            }
            for (r, yes) in seen.iter().enumerate() {
                if *yes {
                    if kind_of(c) == RouteKind::Signal || kind_of(c) == RouteKind::Link {
                        wires_in[r] += 1;
                    } else {
                        nets_in[r] += 1;
                    }
                }
            }
        }
        let mut row_top = vec![0.0f32; rows];
        match &placed {
            Some(ps) => {
                for (i, p) in ps.iter().enumerate() {
                    row_top[row_index[i]] = p.y;
                }
            }
            None => {
                let mut y = 0.0f32;
                for r in 0..rows {
                    row_top[r] = y + (nets_in[r] as f32 + 1.0) * LANE;
                    y = row_top[r] + BOX_H + (wires_in[r] as f32 + 1.0) * LANE + ROW_GAP;
                }
            }
        }
        let mut boxes = Vec::with_capacity(actors.len());
        let mut next_x = vec![0.0f32; rows];
        for (i, a) in actors.iter().enumerate() {
            let row = row_index[i];
            let w = width_of(a);
            let min = match &placed {
                Some(ps) => ps[i],
                None => {
                    let x = next_x[row];
                    next_x[row] = x + w + GAP;
                    Point { x, y: row_top[row] }
                }
            };
            boxes.push(place(a, row, min, w));
        }
        let mut routes = Vec::new();
        let mut net_lane = vec![0usize; rows];
        let mut wire_lane = vec![0usize; rows];
        for c in &s.connections {
            routes.push(route(c, &boxes, &row_top, &mut net_lane, &mut wire_lane));
        }
        let mut min = Point {
            x: f32::MAX,
            y: f32::MAX,
        };
        let mut max = Point {
            x: f32::MIN,
            y: f32::MIN,
        };
        let mut grow = |x: f32, y: f32| {
            min.x = min.x.min(x);
            min.y = min.y.min(y);
            max.x = max.x.max(x);
            max.y = max.y.max(y);
        };
        for b in &boxes {
            grow(b.min.x, b.min.y);
            grow(b.max().x, b.max().y);
        }
        for r in &routes {
            for g in &r.segments {
                grow(g[0], g[1]);
                grow(g[2], g[3]);
            }
        }
        if boxes.is_empty() {
            min = Point::default();
            max = Point::default();
        }
        Self {
            boxes,
            routes,
            min,
            max,
        }
    }

    pub fn box_of(&self, actor: u32) -> Option<&Box2> {
        self.boxes.iter().find(|b| b.actor == actor)
    }

    /// A digest of the layout, so that the browser and the native test can say they computed the
    /// same one: FNV-1a over every coordinate in quarters of a unit.
    pub fn digest(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut put = |v: f32| {
            let q = (v * 4.0).round() as i64;
            for b in q.to_le_bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        for b in &self.boxes {
            put(b.actor as f32);
            put(b.min.x);
            put(b.min.y);
            for a in &b.anchors {
                put(a.at.x);
                put(a.at.y);
            }
        }
        for r in &self.routes {
            put(r.connection as f32);
            for g in &r.segments {
                for v in g {
                    put(*v);
                }
            }
        }
        h
    }
}

fn kind_of(c: &ConnectionSummary) -> RouteKind {
    match c.ty.as_deref() {
        Some("circuit/net") => RouteKind::Net {
            ground: c.attrs.iter().any(|(k, v)| k == "ground" && v == "true"),
        },
        Some("circuit/signal") => RouteKind::Signal,
        _ => RouteKind::Link,
    }
}

/// A box with its anchors: pins along the top edge, every other port along the bottom, each in
/// port order and evenly spaced.
fn place(a: &ActorSummary, row: usize, min: Point, w: f32) -> Box2 {
    let mut ports: Vec<_> = a.ports.iter().collect();
    ports.sort_by_key(|p| p.id);
    let pins: Vec<_> = ports.iter().filter(|p| is_pin(&p.ty)).collect();
    let others: Vec<_> = ports.iter().filter(|p| !is_pin(&p.ty)).collect();
    let mut anchors = Vec::new();
    for (edge, list, y) in [
        (Edge::Top, &pins, min.y),
        (Edge::Bottom, &others, min.y + BOX_H),
    ] {
        // Centred on the edge, each as far from the one before as its label is wide.
        let total: f32 = list.iter().map(|p| port_width(&p.name)).sum();
        let mut x = min.x + (w - total) / 2.0;
        for p in list {
            let width = port_width(&p.name);
            anchors.push(Anchor {
                port: p.id,
                name: p.name.clone(),
                ty: p.ty.clone(),
                edge,
                at: Point {
                    x: x + width / 2.0,
                    y,
                },
            });
            x += width;
        }
    }
    Box2 {
        actor: a.id,
        name: a.name.clone(),
        kind: a
            .builtin
            .clone()
            .or_else(|| a.module.clone())
            .unwrap_or_default(),
        row,
        min,
        w,
        anchors,
    }
}

fn label_width(text: &str, per_char: f32) -> f32 {
    text.chars().count() as f32 * per_char
}

/// What a port's label takes along its edge.
fn port_width(name: &str) -> f32 {
    label_width(name, PORT_CHAR) + LABEL_PAD
}

/// A box is as wide as the labels on each of its edges, its name and its kind need.
fn width_of(a: &ActorSummary) -> f32 {
    let edge = |pin: bool| -> f32 {
        a.ports
            .iter()
            .filter(|p| is_pin(&p.ty) == pin)
            .map(|p| port_width(&p.name))
            .sum()
    };
    let kind = a
        .builtin
        .as_deref()
        .or(a.module.as_deref())
        .unwrap_or_default();
    BOX_W
        .max(edge(true))
        .max(edge(false))
        .max(label_width(&a.name, NAME_CHAR) + 2.0 * LABEL_PAD)
        .max(label_width(kind, KIND_CHAR) + 2.0 * LABEL_PAD)
}

/// `[views.positions]` as the Host shows `[views]`: the line `positions = { r1 = [100, 100], … }`,
/// each a box's top-left corner in world units. What cannot be read is no position.
pub fn view_positions(views: &str) -> Vec<(String, Point)> {
    let Some(start) = views.find("positions = {") else {
        return Vec::new();
    };
    let rest = &views[start + "positions = {".len()..];
    let Some(end) = rest.find('}') else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut s = &rest[..end];
    while let Some(eq) = s.find('=') {
        let name = s[..eq]
            .trim()
            .trim_matches(|c| c == ',' || c == ' ')
            .trim_matches('"');
        let after = &s[eq + 1..];
        let (Some(open), Some(close)) = (after.find('['), after.find(']')) else {
            break;
        };
        let nums: Vec<f32> = after[open + 1..close]
            .split(',')
            .filter_map(|n| n.trim().parse().ok())
            .collect();
        if let [x, y] = nums[..] {
            out.push((name.to_string(), Point { x, y }));
        }
        s = &after[close + 1..];
    }
    out
}

/// One connection's route: for each row it has ports in, a bus (for a net) or a wire (for a signal
/// or another domain's connection) with a stub to each of its ports.
fn route(
    c: &ConnectionSummary,
    boxes: &[Box2],
    row_top: &[f32],
    net_lane: &mut [usize],
    wire_lane: &mut [usize],
) -> Route {
    let kind = kind_of(c);
    let rows = row_top.len();
    let mut segments = Vec::new();
    let mut dots = Vec::new();
    let mut heads = Vec::new();
    let mut label = Point::default();
    let mut labelled = false;
    // The signal's producer is the first port that is a signal-out; its consumers the others.
    let producer = c.ports.iter().find(|(a, p)| {
        boxes
            .iter()
            .find(|b| b.actor == *a)
            .and_then(|b| b.anchor(*p))
            .is_some_and(|x| x.ty.ends_with("signal-out"))
    });
    for r in 0..rows {
        let ends: Vec<(&Anchor, &Box2, bool)> = c
            .ports
            .iter()
            .filter_map(|(a, p)| {
                let b = boxes.iter().find(|b| b.actor == *a && b.row == r)?;
                Some((b.anchor(*p)?, b, producer == Some(&(*a, *p))))
            })
            .collect();
        if ends.is_empty() {
            continue;
        }
        let top = row_top[r];
        let lane_y = match kind {
            RouteKind::Net { .. } => {
                let k = net_lane[r];
                net_lane[r] += 1;
                top - (k as f32 + 1.0) * LANE
            }
            _ => {
                let k = wire_lane[r];
                wire_lane[r] += 1;
                top + BOX_H + (k as f32 + 1.0) * LANE
            }
        };
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for (a, _, is_producer) in &ends {
            lo = lo.min(a.at.x);
            hi = hi.max(a.at.x);
            // The stub from the port to the lane.
            segments.push([a.at.x, a.at.y, a.at.x, lane_y]);
            dots.push(Point {
                x: a.at.x,
                y: lane_y,
            });
            if kind == RouteKind::Signal && !is_producer {
                // An arrow head at the consumer's port, pointing into the box.
                let (x, y) = (a.at.x, a.at.y);
                heads.push([x, y, x - 3.5, y + PIN_STUB, x, y, x + 3.5, y + PIN_STUB]);
            }
        }
        // A bus of one pin in this row is its stub and its name.
        if hi > lo {
            segments.push([lo, lane_y, hi, lane_y]);
        }
        if !labelled {
            label = Point {
                x: lo,
                y: lane_y - 2.0,
            };
            labelled = true;
        }
        if let RouteKind::Net { ground: true } = kind {
            // The ground's symbol hangs from the bus's left end.
            let (x, y) = (lo - 8.0, lane_y);
            segments.push([lo, lane_y, x, y]);
            segments.push([x, y, x, y + 5.0]);
            segments.push([x - 6.0, y + 5.0, x + 6.0, y + 5.0]);
            segments.push([x - 4.0, y + 8.0, x + 4.0, y + 8.0]);
            segments.push([x - 2.0, y + 11.0, x + 2.0, y + 11.0]);
        }
    }
    Route {
        connection: c.id,
        name: c.name.clone(),
        kind,
        segments,
        dots,
        heads,
        label,
    }
}

/// The scene of the schematic at the model's viewport (the topology's: pan, zoom and fit are the
/// same gestures).
pub fn build(vm: &ViewModel, layout: &Schematic) -> Scene {
    let vp = &vm.topology.viewport;
    let to = |p: Point| vp.world_to_screen(p);
    let visible = |min: Point, max: Point| {
        let (a, b) = (to(min), to(max));
        b.x >= 0.0 && b.y >= 0.0 && a.x <= vp.size.x && a.y <= vp.size.y
    };
    let selected_actor = match vm.selection {
        Selection::Actor(id) => Some(id),
        _ => None,
    };
    let selected_route = match vm.selection {
        Selection::Connection(id) => Some(id),
        _ => None,
    };
    let stroke = |color: Color, width: f32| Stroke {
        color,
        width,
        dashed: false,
    };
    let mut items = Vec::new();
    let mut nets = Vec::new();
    let mut signals = Vec::new();
    let mut links = Vec::new();
    let mut dots = Vec::new();
    let mut heads = Vec::new();
    let mut chosen = Vec::new();
    for r in &layout.routes {
        let target = match r.kind {
            RouteKind::Net { .. } => &mut nets,
            RouteKind::Signal => &mut signals,
            RouteKind::Link => &mut links,
        };
        for g in &r.segments {
            let (a, b) = (
                to(Point { x: g[0], y: g[1] }),
                to(Point { x: g[2], y: g[3] }),
            );
            if selected_route == Some(r.connection) {
                chosen.push([a.x, a.y, b.x, b.y]);
            } else {
                target.push([a.x, a.y, b.x, b.y]);
            }
        }
        for d in &r.dots {
            dots.push(to(*d));
        }
        for h in &r.heads {
            let (p0, p1, p2, p3) = (
                to(Point { x: h[0], y: h[1] }),
                to(Point { x: h[2], y: h[3] }),
                to(Point { x: h[4], y: h[5] }),
                to(Point { x: h[6], y: h[7] }),
            );
            heads.push([p0.x, p0.y, p1.x, p1.y]);
            heads.push([p2.x, p2.y, p3.x, p3.y]);
        }
    }
    items.push(Item::Lines {
        segments: nets,
        stroke: stroke(NET, 2.0),
    });
    items.push(Item::Lines {
        segments: signals,
        stroke: stroke(SIGNAL, 1.5),
    });
    if !links.is_empty() {
        items.push(Item::Lines {
            segments: links,
            stroke: Stroke {
                color: LINK,
                width: 1.5,
                dashed: true,
            },
        });
    }
    if !heads.is_empty() {
        items.push(Item::Lines {
            segments: heads,
            stroke: stroke(SIGNAL, 1.5),
        });
    }
    if !chosen.is_empty() {
        items.push(Item::Lines {
            segments: chosen,
            stroke: stroke(NODE_SELECTED, 3.0),
        });
    }
    if !dots.is_empty() {
        items.push(Item::Circles {
            centers: dots,
            radius: (vp.zoom * 2.0).clamp(1.5, 4.0),
            fill: NET,
        });
    }
    // The boxes: filled by the activity the display reports, outlined (heavier when selected), a
    // cross over a faulted one (never colour alone).
    let mut plain = Vec::new();
    let mut active = Vec::new();
    let mut selected = Vec::new();
    let mut crosses = Vec::new();
    let mut labels = Vec::new();
    let mut small = Vec::new();
    let mut ports = Vec::new();
    let mut faulted = 0;
    let rect = |b: &Box2| {
        let (a, c) = (to(b.min), to(b.max()));
        [a.x, a.y, c.x - a.x, c.y - a.y]
    };
    for b in &layout.boxes {
        let node = vm.topology.node(b.actor);
        let isfault = node.is_some_and(|n| n.faulted);
        if isfault {
            faulted += 1;
        }
        if !visible(b.min, b.max()) {
            continue;
        }
        let r = rect(b);
        if selected_actor == Some(b.actor) {
            selected.push(r);
        } else if node.is_some_and(|n| n.activity > 0) {
            active.push(r);
        } else {
            plain.push(r);
        }
        if isfault {
            crosses.push(Point {
                x: r[0] + r[2] / 2.0,
                y: r[1] + r[3] / 2.0,
            });
        }
        let cx = r[0] + r[2] / 2.0;
        labels.push((
            Point {
                x: cx,
                y: r[1] + r[3] / 2.0,
            },
            b.name.clone(),
        ));
        small.push((
            Point {
                x: cx,
                y: r[1] + r[3] / 2.0 + 13.0 * vp.zoom.clamp(0.6, 1.4),
            },
            b.kind.clone(),
        ));
        // The ports' names, just inside the box at their anchors, when there is room.
        if vp.zoom >= 0.7 {
            for x in &b.anchors {
                let p = to(x.at);
                let inside = 10.0 * vp.zoom.clamp(0.7, 1.4);
                let y = match x.edge {
                    Edge::Top => p.y + inside,
                    Edge::Bottom => p.y - inside * 0.5,
                };
                ports.push((Point { x: p.x, y }, x.name.clone()));
            }
        }
    }
    if !plain.is_empty() {
        items.push(Item::Rects {
            rects: plain,
            fill: Some(BOX_FILL),
            stroke: Some(stroke(NODE, 1.5)),
        });
    }
    if !active.is_empty() {
        items.push(Item::Rects {
            rects: active,
            fill: Some(Color(205, 228, 250, 255)),
            stroke: Some(stroke(NODE_ACTIVE, 2.0)),
        });
    }
    if !selected.is_empty() {
        items.push(Item::Rects {
            rects: selected,
            fill: Some(BOX_FILL),
            stroke: Some(stroke(NODE_SELECTED, 3.0)),
        });
    }
    if !crosses.is_empty() {
        let size = 14.0 * vp.zoom.clamp(0.5, 1.5);
        items.push(Item::Crosses {
            centers: crosses,
            size,
            stroke: stroke(FAULT, 2.0),
        });
    }
    let font = (11.0 * vp.zoom).clamp(8.0, 15.0);
    if vp.zoom >= 0.6 {
        items.push(Item::Labels {
            labels,
            font_px: font,
            fill: LABEL,
            align: Align::Middle,
        });
        items.push(Item::Labels {
            labels: small,
            font_px: font * 0.85,
            fill: Color(90, 96, 106, 255),
            align: Align::Middle,
        });
        if !ports.is_empty() {
            items.push(Item::Labels {
                labels: ports,
                font_px: font * 0.8,
                fill: Color(90, 96, 106, 255),
                align: Align::Middle,
            });
        }
        // The buses' names and the signals', where they begin.
        let names: Vec<(Point, String)> = layout
            .routes
            .iter()
            .map(|r| (to(r.label), r.name.clone()))
            .collect();
        items.push(Item::Labels {
            labels: names,
            font_px: font * 0.85,
            fill: NET,
            align: Align::Middle,
        });
    }
    let selected_name = match vm.selection {
        Selection::Actor(id) => layout.box_of(id).map(|b| b.name.clone()),
        Selection::Connection(id) => layout
            .routes
            .iter()
            .find(|r| r.connection == id)
            .map(|r| r.name.clone()),
        _ => None,
    };
    Scene {
        nodes_visible: layout.boxes.len(),
        items,
        description: Description {
            nodes: layout.boxes.len(),
            links: layout.routes.len(),
            links_down: 0,
            faulted,
            flights: 0,
            selected: selected_name,
            series: 0,
            lanes: 0,
        },
    }
}

/// Show the whole schematic: the topology's viewport, fitted to the layout.
pub fn fit(vm: &mut ViewModel, layout: &Schematic) {
    vm.topology.viewport.fit(layout.min, layout.max, 40.0);
}

/// What is under a screen point within `radius_px`: a box (its actor), else the nearest connection.
pub fn hit_test(vm: &ViewModel, layout: &Schematic, screen: Point, radius_px: f32) -> Selection {
    let vp = &vm.topology.viewport;
    let world = vp.screen_to_world(screen);
    for b in &layout.boxes {
        let (lo, hi) = (b.min, b.max());
        if world.x >= lo.x && world.x <= hi.x && world.y >= lo.y && world.y <= hi.y {
            return Selection::Actor(b.actor);
        }
    }
    let limit = radius_px / vp.zoom.max(1e-3);
    let mut best: Option<(f32, u32)> = None;
    for r in &layout.routes {
        for g in &r.segments {
            let d = distance(
                world,
                Point { x: g[0], y: g[1] },
                Point { x: g[2], y: g[3] },
            );
            if d <= limit && best.is_none_or(|(b, _)| d < b) {
                best = Some((d, r.connection));
            }
        }
    }
    best.map_or(Selection::None, |(_, id)| Selection::Connection(id))
}

fn distance(p: Point, a: Point, b: Point) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len2 = dx * dx + dy * dy;
    let k = if len2 <= 0.0 {
        0.0
    } else {
        (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0)
    };
    let (qx, qy) = (a.x + dx * k, a.y + dy * k);
    ((p.x - qx).powi(2) + (p.y - qy).powi(2)).sqrt()
}

#[cfg(test)]
mod tests;
