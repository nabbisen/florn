//! The workspace of a scenario (RFC 014 rule 15, item 2; UI-001): which scene and which panels the
//! domains it declares call for. The network's stay as they are; a scenario that declares the
//! circuit domain also shows the schematic and the plots (RFC 014 rules 6 and 7, drawn by the
//! units that follow). What a domain draws as a series is its own knowledge and is kept here, in
//! one place, as the declaration of what its sensors and controllers report and which of a guest's
//! channels the timeline lists.

/// What the canvas shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneKind {
    /// Nodes and links: the network's topology.
    Topology,
    /// The circuit's schematic (RFC 014 rule 6).
    Schematic,
    /// The market's price chart, with the ladder and the profit and loss table beside it (RFC 017
    /// rule 6). The sessions' topology is its second scene.
    Market,
}

/// A panel a domain adds beside the canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelKind {
    /// The waveforms (RFC 014 rule 7).
    Plots,
    /// The market's book ladder (RFC 017 rule 6).
    Ladder,
    /// The market's profit and loss table (RFC 017 rule 6).
    Profit,
}

/// What a field a series is drawn from holds (RFC 015 finding C-2 (b)): a real (`f64`), or an
/// integer (`s64`, `u64`) whose `sample`, a float of 32 bits, is the integer itself below 2²⁴.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueKind {
    Real,
    Signed,
    Unsigned,
}

impl ValueKind {
    /// The kind of a field of a report's layout (RFC 002 rule 16), when a series can be drawn from
    /// one at all.
    pub fn of(ty: &str) -> Option<Self> {
        match ty {
            "f64" => Some(Self::Real),
            "s64" => Some(Self::Signed),
            "u64" => Some(Self::Unsigned),
            _ => None,
        }
    }

    pub fn integer(self) -> bool {
        self != Self::Real
    }

    /// The value of a field's eight bytes as the display carries it: the same float the Host
    /// writes, by way of an `f64`.
    pub fn sample(self, bytes: [u8; 8]) -> f32 {
        let v = match self {
            Self::Real => f64::from_le_bytes(bytes),
            Self::Signed => i64::from_le_bytes(bytes) as f64,
            Self::Unsigned => u64::from_le_bytes(bytes) as f64,
        };
        v as f32
    }
}

/// Where a series' unit comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitOf {
    /// A value of no unit.
    None,
    /// The domain's own.
    Fixed(&'static str),
    /// The module's own domain table: `<table>.<key>`, an inline table of a unit for each field
    /// (the circuit's `control-units`, RFC 012 rule 18).
    Table(&'static str, &'static str),
}

/// A built-in's field a domain draws as a series (RFC 015 finding C-2 (a)): the built-in's
/// `<domain>/<name>`, the channel it reports on, the field, where it stands, its label key and its
/// unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuiltinSeries {
    pub builtin: &'static str,
    pub channel: u32,
    pub field: &'static str,
    pub kind: ValueKind,
    /// The field's index among the actor's fields of the domain's drawn kinds, in channel order
    /// and then field order: what a `sample` record says.
    pub index: u8,
    /// The byte offset of the field in the report.
    pub offset: usize,
    /// The catalogue's key for the field's name; `None` is the field's own name (RFC 014 rule 5).
    pub label: Option<&'static str>,
    pub unit: Option<&'static str>,
}

/// A guest's channel a domain draws, by its name (a guest declares its layouts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChannelSeries {
    pub channel: &'static str,
    /// One field of the channel, or `None` for every field of the domain's drawn kinds.
    pub field: Option<&'static str>,
    /// The catalogue's key for the field's name; `None` is the field's own name.
    pub label: Option<&'static str>,
    pub unit: UnitOf,
}

/// A built-in with a value a learner can set while the plant runs (RFC 012 rule 15): its
/// `<domain>/<name>` and the field a `source` intervention or a scheduled change sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settable {
    pub builtin: &'static str,
    pub field: &'static str,
}

/// What the circuit lets a learner set (RFC 012 rule 15; the kit compares the table with the
/// domain's own): `v` of a `voltage-source`, `i` of a `current-source`, `value` of a `constant`,
/// `threshold` of a `comparator`.
pub const CIRCUIT_SETTABLE: &[Settable] = &[
    Settable {
        builtin: "circuit/voltage-source",
        field: "v",
    },
    Settable {
        builtin: "circuit/current-source",
        field: "i",
    },
    Settable {
        builtin: "circuit/constant",
        field: "value",
    },
    Settable {
        builtin: "circuit/comparator",
        field: "threshold",
    },
];

/// The series a domain declares (RFC 015 finding C-2 (a)): a series it did not declare is not
/// drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drawn {
    /// The kinds of field its series are drawn from: what a series' index counts, drawn or not.
    pub kinds: &'static [ValueKind],
    pub channels: &'static [ChannelSeries],
    pub builtins: &'static [BuiltinSeries],
}

impl Drawn {
    pub const NONE: Drawn = Drawn {
        kinds: &[],
        channels: &[],
        builtins: &[],
    };

    /// The circuit domain's (RFC 012 rule 24; RFC 014 rules 1 to 3 and 5): the `f64` fields of a
    /// controller's `control`, a sensor's `probe` (channel 1) and a detector's `condition`
    /// (channel 2).
    pub const CIRCUIT: Drawn = Drawn {
        kinds: &[ValueKind::Real],
        channels: &[ChannelSeries {
            channel: "control",
            field: None,
            label: None,
            unit: UnitOf::Table("circuit", "control-units"),
        }],
        builtins: &[
            BuiltinSeries {
                builtin: "circuit/voltmeter",
                channel: 1,
                field: "v",
                kind: ValueKind::Real,
                index: 0,
                offset: 0,
                label: None,
                unit: Some("V"),
            },
            BuiltinSeries {
                builtin: "circuit/ammeter",
                channel: 1,
                field: "i",
                kind: ValueKind::Real,
                index: 0,
                offset: 0,
                label: None,
                unit: Some("A"),
            },
            BuiltinSeries {
                builtin: "circuit/dc-motor",
                channel: 1,
                field: "speed",
                kind: ValueKind::Real,
                index: 0,
                offset: 0,
                label: None,
                unit: Some("rad/s"),
            },
            BuiltinSeries {
                builtin: "circuit/comparator",
                channel: 2,
                field: "y",
                kind: ValueKind::Real,
                index: 0,
                offset: 0,
                label: None,
                unit: None,
            },
        ],
    };
}

impl Drawn {
    /// The market's (RFC 017 rule 1; RFC 015 finding C-2 (a), (b)): the venue's `bar` report, one
    /// series for each of the open, the high, the low, the close, the volume and the count of trades. The fields are
    /// `s64` and `u64`, counted in channel order and then field order over the venue's `trade`
    /// report (indexes 0 to 4) and its `bar` (5 to 11: the start, the four prices, the volume and
    /// the count of trades): so the open is 6 and the volume 10. Prices are whole price steps, and
    /// the series has no unit of its own: the chart writes them in the instrument's currency.
    pub const MARKET: Drawn = Drawn {
        kinds: &[ValueKind::Signed, ValueKind::Unsigned],
        channels: &[],
        builtins: &[
            BuiltinSeries {
                builtin: "market/venue",
                channel: 2,
                field: "open",
                kind: ValueKind::Signed,
                index: 6,
                offset: 8,
                label: Some("market.series.open"),
                unit: None,
            },
            BuiltinSeries {
                builtin: "market/venue",
                channel: 2,
                field: "high",
                kind: ValueKind::Signed,
                index: 7,
                offset: 16,
                label: Some("market.series.high"),
                unit: None,
            },
            BuiltinSeries {
                builtin: "market/venue",
                channel: 2,
                field: "low",
                kind: ValueKind::Signed,
                index: 8,
                offset: 24,
                label: Some("market.series.low"),
                unit: None,
            },
            BuiltinSeries {
                builtin: "market/venue",
                channel: 2,
                field: "close",
                kind: ValueKind::Signed,
                index: 9,
                offset: 32,
                label: Some("market.series.close"),
                unit: None,
            },
            BuiltinSeries {
                builtin: "market/venue",
                channel: 2,
                field: "volume",
                kind: ValueKind::Unsigned,
                index: 10,
                offset: 40,
                label: Some("market.series.volume"),
                unit: None,
            },
            BuiltinSeries {
                builtin: "market/venue",
                channel: 2,
                field: "trades",
                kind: ValueKind::Unsigned,
                index: 11,
                offset: 48,
                label: Some("market.series.trades"),
                unit: None,
            },
        ],
    };
}

/// The scene and the panels of a scenario, by the domains it declares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workspace {
    /// The scenes the canvas can show, the first by default.
    pub scenes: Vec<SceneKind>,
    /// Which of the market's two views the canvas shows now: 0 is the chart, 1 the sessions'
    /// topology (RFC 017 rule 6: "one key away"). A person's choice, forgotten with the scenario.
    pub shown: usize,
    pub panels: Vec<PanelKind>,
    pub drawn: Drawn,
    /// The channels of a guest the timeline lists as reports (RFC 008 rule 17 for the network): a
    /// report on one is decoded by the layout the module declares for it, whatever the domain.
    pub reads: &'static [&'static str],
    /// The built-ins whose value a `source` intervention sets.
    pub settable: &'static [Settable],
    /// The pace a scenario of these domains opens at, in logical ticks per wall-clock second; 0 is
    /// "as fast as possible". A network tick is a unit of the lesson, a circuit's is as short as a
    /// nanosecond: at the network's pace a circuit's three seconds would take weeks.
    pub pace: u64,
}

/// The pace a network scenario opens at, and the page's default.
pub const NETWORK_PACE: u64 = 1_000;
/// The pace a circuit scenario opens at: as fast as possible.
pub const CIRCUIT_PACE: u64 = 0;

/// The pace a market scenario opens at: as fast as possible, like the circuit's (a tick is a
/// nanosecond, and a lab runs for minutes of them). A lab may name its own.
pub const MARKET_PACE: u64 = 0;

/// What the network's views read (RFC 008 rule 17; RFC 011 rule 8).
pub const NETWORK_READS: &[&str] = &["neighbour", "route", "peer"];

impl Default for Workspace {
    fn default() -> Self {
        Self::of(&[])
    }
}

impl Workspace {
    /// The workspace of the domains a scenario declares (`core` is always there and calls for
    /// nothing of its own). A scenario with no domain of the workspaces below keeps the network's
    /// layout, as before.
    pub fn of(domains: &[String]) -> Self {
        let has = |d: &str| domains.iter().any(|x| x == d);
        if has("circuit") {
            let mut scenes = vec![SceneKind::Schematic];
            if has("network") {
                scenes.push(SceneKind::Topology);
            }
            return Self {
                scenes,
                shown: 0,
                panels: vec![PanelKind::Plots],
                drawn: Drawn::CIRCUIT,
                // A controller's reports are its series (rule 3); the timeline lists the activations.
                reads: &[],
                settable: CIRCUIT_SETTABLE,
                pace: CIRCUIT_PACE,
            };
        }
        if has("market") {
            return Self {
                scenes: vec![SceneKind::Market, SceneKind::Topology],
                shown: 0,
                panels: vec![PanelKind::Ladder, PanelKind::Profit],
                drawn: Drawn::MARKET,
                // The venue's reports are bars and trades, which the chart and a table show; the
                // timeline's default for a market run is its own (RFC 017 rule 6).
                reads: &[],
                settable: &[],
                pace: MARKET_PACE,
            };
        }
        Self {
            scenes: vec![SceneKind::Topology],
            shown: 0,
            panels: Vec::new(),
            drawn: Drawn::NONE,
            reads: NETWORK_READS,
            settable: &[],
            pace: NETWORK_PACE,
        }
    }

    /// The scene the canvas shows now.
    pub fn scene(&self) -> SceneKind {
        self.scenes
            .get(self.shown)
            .or(self.scenes.first())
            .copied()
            .unwrap_or(SceneKind::Topology)
    }

    /// The market has two views of its own, the chart and the sessions' topology, and the person
    /// can switch between them. The circuit's second scene is not offered (it is not reachable in
    /// the application): only the market's.
    pub fn switchable(&self) -> bool {
        self.scenes.len() == 2 && self.scenes[0] == SceneKind::Market
    }

    /// The other view of the market, when there is one; the canvas is fitted by the caller.
    pub fn switch_scene(&mut self) -> bool {
        if !self.switchable() {
            return false;
        }
        self.shown = 1 - self.shown.min(1);
        true
    }

    pub fn shows(&self, panel: PanelKind) -> bool {
        self.panels.contains(&panel)
    }
}

#[cfg(test)]
mod tests;
