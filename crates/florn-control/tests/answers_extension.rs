//! The trailing optional section of an answer (RFC 012 finding F-12) and the inspect query: an
//! answer with nothing to add is byte for byte the answer of release 0.3; one with something has a
//! section after it that a reader of this release reads, that a reader of another section version
//! skips by its length, and that an answer of a Host without it simply lacks.
use florn_control::message::{
    ActorInfo, ActorSummary, Amount, InspectCell, InspectField, InspectTable, InspectValue,
    Inspection, ReportEntry, Scale, ScenarioSummary, TraceEntry,
};
use florn_control::{Answer, At, Command, DecodeError, Envelope, Message, Query, decode, encode};

fn at() -> At {
    At {
        tick: 7,
        microstep: 1,
    }
}

fn actor(id: u32, builtin: Option<&str>) -> ActorSummary {
    ActorSummary {
        id,
        name: format!("a{id}"),
        module: builtin.is_none().then(|| "m".to_string()),
        class: "default".into(),
        ports: Vec::new(),
        config: Vec::new(),
        builtin: builtin.map(str::to_string),
    }
}

fn scenario(actors: Vec<ActorSummary>) -> Answer {
    Answer::Scenario(Some(ScenarioSummary {
        name: "s".into(),
        sha256: "ab".into(),
        tick: "1ns".into(),
        end: 100,
        tie: "by-identity".into(),
        seed: 1,
        actors,
        connections: Vec::new(),
        modules: Vec::new(),
        missing_modules: Vec::new(),
        domains: vec!["test".into()],
        changes: Vec::new(),
        classes: Vec::new(),
        limits: Vec::new(),
        tables: Vec::new(),
        views: String::new(),
    }))
}

fn entry(reports: Vec<ReportEntry>) -> TraceEntry {
    TraceEntry::Handled {
        at: at(),
        class: 7,
        origin: 1,
        seq: 2,
        target: 3,
        metered: 4,
        draws: 0,
        effects: reports.len() as u32,
        sends: Vec::new(),
        reports,
    }
}

fn report(seq: u64, payload: Option<Vec<u8>>) -> ReportEntry {
    ReportEntry {
        seq,
        channel: 1,
        len: 16,
        payload,
    }
}

fn bytes(a: Answer) -> Vec<u8> {
    encode(&Envelope::new(Message::Answer(a)))
}

fn answer(bytes: &[u8]) -> Result<Answer, DecodeError> {
    match decode(bytes)?.message {
        Message::Answer(a) => Ok(a),
        other => panic!("{other:?}"),
    }
}

/// A section after the answer: its version, then its block as a length-prefixed byte string.
fn section(version: u8, block: &[u8]) -> Vec<u8> {
    let mut out = vec![version];
    out.extend_from_slice(&(block.len() as u32).to_le_bytes());
    out.extend_from_slice(block);
    out
}

#[test]
fn an_answer_with_nothing_to_add_has_no_section_and_is_the_answer_of_0_3() {
    // No built-in, no report: not one byte more than the answer's own encoding.
    let plain = scenario(vec![actor(1, None), actor(2, None)]);
    let with = scenario(vec![actor(1, None), actor(2, Some("test/sink"))]);
    let (a, b) = (bytes(plain.clone()), bytes(with.clone()));
    assert!(
        b.len() > a.len(),
        "the section is there only when it has something"
    );
    // The answer's own encoding is the same prefix in both: the section is after it.
    let own = a.len();
    assert_eq!(answer(&a).unwrap(), plain);
    assert_eq!(answer(&b).unwrap(), with);
    // The built-in's name is nowhere in the prefix, which is what an older reader reads: a Host
    // without the section writes `a`, and reading it gives no built-in.
    let Answer::Scenario(Some(s)) = answer(&a).unwrap() else {
        unreachable!()
    };
    assert!(s.actors.iter().all(|x| x.builtin.is_none()));
    assert!(own < b.len());
    // Trace windows too: reports with no payload bytes still make a section (they carry the
    // channel and the length), none at all do not.
    let none = Answer::TraceWindow(vec![entry(Vec::new()), entry(Vec::new())]);
    let some = Answer::TraceWindow(vec![entry(Vec::new()), entry(vec![report(0, None)])]);
    assert!(bytes(some.clone()).len() > bytes(none.clone()).len());
    assert_eq!(answer(&bytes(none.clone())).unwrap(), none);
    assert_eq!(answer(&bytes(some.clone())).unwrap(), some);
}

#[test]
fn a_trace_window_carries_the_payloads_of_its_reports() {
    let w = Answer::TraceWindow(vec![
        entry(vec![report(0, Some(vec![1; 16])), report(1, None)]),
        TraceEntry::Intervention {
            at: at(),
            seq: 9,
            len: 4,
        },
        entry(vec![report(0, Some(vec![2; 16]))]),
    ]);
    assert_eq!(answer(&bytes(w.clone())).unwrap(), w);
}

#[test]
fn an_actor_answer_and_a_scenario_carry_the_builtins_name() {
    let info = Answer::Actor(Some(ActorInfo {
        summary: actor(5, Some("test/sink")),
        alive: true,
        faults: Vec::new(),
        recent_telemetry: Vec::new(),
    }));
    assert_eq!(answer(&bytes(info.clone())).unwrap(), info);
    let s = scenario(vec![actor(1, Some("circuit/resistor")), actor(2, None)]);
    assert_eq!(answer(&bytes(s.clone())).unwrap(), s);
}

#[test]
fn a_section_of_another_version_is_skipped_by_its_length() {
    // A newer Host's section: this reader reads the answer and ignores it, as it ignores the
    // fields of a block of its own version that it does not know.
    for plain in [
        scenario(vec![actor(1, None)]),
        Answer::TraceWindow(vec![entry(Vec::new())]),
        Answer::Done,
    ] {
        let mut b = bytes(plain.clone());
        b.extend(section(2, &[1, 2, 3, 4, 5]));
        assert_eq!(answer(&b).unwrap(), plain);
        // And one of version 0.
        let mut b = bytes(plain.clone());
        b.extend(section(0, &[]));
        assert_eq!(answer(&b).unwrap(), plain);
    }
    // A block of this version for an answer that has none to read is skipped too.
    let mut b = bytes(Answer::Decoded(None));
    b.extend(section(1, &[9, 9]));
    assert_eq!(answer(&b).unwrap(), Answer::Decoded(None));
}

#[test]
fn a_section_that_does_not_fit_or_is_cut_is_malformed() {
    // The built-in list as long as the actors, or the answer is refused.
    let mut b = bytes(scenario(vec![actor(1, None), actor(2, None)]));
    let mut block = Vec::new();
    block.extend_from_slice(&1u32.to_le_bytes()); // one name for two actors
    block.push(0);
    b.extend(section(1, &block));
    assert!(matches!(answer(&b), Err(DecodeError::Malformed(_))));
    // A length that runs past the end.
    let mut b = bytes(Answer::Done);
    b.push(1);
    b.extend_from_slice(&1000u32.to_le_bytes());
    assert!(matches!(answer(&b), Err(DecodeError::Malformed(_))));
    // A version byte alone.
    let mut b = bytes(Answer::Done);
    b.push(1);
    assert!(matches!(answer(&b), Err(DecodeError::Malformed(_))));
    // Bytes after the section.
    let mut b = bytes(scenario(vec![actor(1, Some("x/y"))]));
    b.push(0);
    assert!(matches!(answer(&b), Err(DecodeError::Malformed(_))));
}

#[test]
fn the_inspect_query_and_its_answer_round_trip() {
    let q = Envelope::new(Message::Query(Query::Inspect { id: 0xF000_0010 }));
    assert_eq!(decode(&encode(&q)).unwrap(), q);
    assert_eq!(Query::Inspect { id: 1 }.name(), "inspect");
    assert!(Query::Inspect { id: 1 }.validate().is_ok());
    let a = Answer::Inspection(Some(Inspection {
        id: 12,
        kind: "builtin".into(),
        fields: vec![
            InspectField {
                name: "state".into(),
                value: InspectValue::Text("conducting".into()),
            },
            InspectField {
                name: "current".into(),
                value: InspectValue::Real {
                    value: -1.5e-3,
                    unit: "A".into(),
                },
            },
            InspectField {
                name: "ratio".into(),
                value: InspectValue::Real {
                    value: 0.0,
                    unit: String::new(),
                },
            },
        ],
    }));
    assert_eq!(answer(&bytes(a.clone())).unwrap(), a);
    assert_eq!(
        answer(&bytes(Answer::Inspection(None))).unwrap(),
        Answer::Inspection(None)
    );
    // A real is its bits: `-0` is not `+0`, and a NaN keeps its payload.
    let Answer::Inspection(Some(i)) = answer(&bytes(Answer::Inspection(Some(Inspection {
        id: 1,
        kind: "world".into(),
        fields: vec![InspectField {
            name: "z".into(),
            value: InspectValue::Real {
                value: -0.0,
                unit: String::new(),
            },
        }],
    }))))
    .unwrap() else {
        unreachable!()
    };
    let InspectValue::Real { value, .. } = &i.fields[0].value else {
        unreachable!()
    };
    assert_eq!(value.to_bits(), (-0.0f64).to_bits());
}

#[test]
fn a_scenario_carries_each_domains_table_after_the_builtins_names() {
    // RFC 012 finding F-19: an empty table too, with and without a built-in; the block as first
    // written (the names alone) still reads, with no tables.
    for actors in [
        vec![actor(1, None)],
        vec![actor(1, Some("circuit/resistor")), actor(2, None)],
    ] {
        let Answer::Scenario(Some(mut s)) = scenario(actors) else {
            unreachable!()
        };
        s.tables = vec![
            ("circuit".into(), String::new()),
            ("network".into(), "mtu = 1500\nname = \"lan\"\n".into()),
        ];
        let with = Answer::Scenario(Some(s.clone()));
        assert_eq!(answer(&bytes(with.clone())).unwrap(), with);
        s.tables.clear();
        let without = Answer::Scenario(Some(s));
        assert!(bytes(with).len() > bytes(without.clone()).len());
        assert_eq!(answer(&bytes(without.clone())).unwrap(), without);
    }
    // A block of names alone, as 0.4's first form wrote it, has no tables to read.
    let old = scenario(vec![actor(1, Some("circuit/resistor"))]);
    let Answer::Scenario(Some(s)) = answer(&bytes(old)).unwrap() else {
        unreachable!()
    };
    assert!(s.tables.is_empty());
}

#[test]
fn a_scenario_carries_its_views_after_the_tables() {
    // RFC 012 finding F-19, extended (PR-53's review): a learner's layout is not lost silently.
    let views = "layout = \"free\"\npositions = { a1 = [10, 20] }\n".to_string();
    // Views alone (no built-in, no table), views with tables, views with a built-in.
    for (actors, tables) in [
        (vec![actor(1, None)], Vec::new()),
        (
            vec![actor(1, None)],
            vec![("circuit".to_string(), String::new())],
        ),
        (vec![actor(1, Some("circuit/resistor"))], Vec::new()),
    ] {
        let Answer::Scenario(Some(mut s)) = scenario(actors) else {
            unreachable!()
        };
        s.tables = tables;
        let without = Answer::Scenario(Some(s.clone()));
        s.views = views.clone();
        let with = Answer::Scenario(Some(s));
        assert!(bytes(with.clone()).len() > bytes(without.clone()).len());
        assert_eq!(answer(&bytes(with.clone())).unwrap(), with);
        assert_eq!(answer(&bytes(without.clone())).unwrap(), without);
    }
    // The block with the names and the tables only, as the release before wrote it, has no views.
    let Answer::Scenario(Some(mut s)) = scenario(vec![actor(1, None)]) else {
        unreachable!()
    };
    s.tables = vec![("circuit".into(), String::new())];
    let Answer::Scenario(Some(read)) = answer(&bytes(Answer::Scenario(Some(s)))).unwrap() else {
        unreachable!()
    };
    assert!(read.views.is_empty() && read.tables.len() == 1);
}

#[test]
fn a_requests_reference_and_its_answer_are_trailing_sections() {
    // The review of PR-61: a front end learns which request was taken and which refused. Without
    // a reference the request is byte for byte that of release 0.4; with one, it follows in a
    // section, and the answer is `Done` with a section after it.
    let request = |reference| {
        encode(&Envelope::new(Message::Command(Command::Intervene {
            target: 5,
            content: vec![9],
            at: None,
            reference,
        })))
    };
    let plain = request(None);
    let named = request(Some(3));
    let section = [&[1u8][..], &8u32.to_le_bytes(), &3u64.to_le_bytes()].concat();
    assert_eq!(named, [plain.as_slice(), &section].concat());
    // A section of a version this release does not know is skipped by its length.
    let mut other = named.clone();
    other[plain.len()] = 9;
    assert_eq!(
        decode(&other).expect("read").message,
        decode(&plain).expect("read").message
    );
    let done = bytes(Answer::Done);
    let taken = bytes(Answer::Intervened {
        reference: 3,
        accepted: true,
    });
    let section = [&[1u8][..], &9u32.to_le_bytes(), &3u64.to_le_bytes(), &[1]].concat();
    assert_eq!(taken, [done.as_slice(), &section].concat());
    // A block of version 1 that is cut short is malformed.
    let section = [&[1u8][..], &2u32.to_le_bytes(), &[9, 9]].concat();
    assert!(answer(&[done.as_slice(), &section].concat()).is_err());
    // A reader of release 0.4 skips what it does not read: here, one that finds another version.
    let mut other = taken.clone();
    other[done.len()] = 9;
    assert_eq!(answer(&other).expect("read"), Answer::Done);
}

// ---- exact amounts and tables in an inspection (RFC 015 finding C-2 (d), (e)) -----------------

fn amount(value: i64) -> Amount {
    Amount {
        value,
        scale: Scale {
            digits: 1,
            places: 2,
        },
        unit: "CR".into(),
    }
}

fn field(name: &str, value: InspectValue) -> InspectField {
    InspectField {
        name: name.into(),
        value,
    }
}

fn inspection(fields: Vec<InspectField>) -> Answer {
    Answer::Inspection(Some(Inspection {
        id: 7,
        kind: "world".into(),
        fields,
    }))
}

fn state() -> InspectField {
    field("state", InspectValue::Text("open".into()))
}

fn count() -> InspectField {
    field(
        "n",
        InspectValue::Real {
            value: 2.0,
            unit: String::new(),
        },
    )
}

/// Text, an amount, a real and a table, in that order.
fn all_four() -> Answer {
    inspection(vec![
        state(),
        field("cash", InspectValue::Amount(amount(-1))),
        count(),
        field(
            "book",
            InspectValue::Table(InspectTable {
                columns: vec!["price".into(), "lots".into()],
                rows: vec![vec![
                    InspectCell::Amount(amount(10_050)),
                    InspectCell::Text("3".into()),
                ]],
            }),
        ),
    ])
}

#[derive(Default)]
struct B(Vec<u8>);

impl B {
    fn u8(mut self, v: u8) -> Self {
        self.0.push(v);
        self
    }
    fn u32(mut self, v: u32) -> Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn u64(mut self, v: u64) -> Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn text(mut self, v: &str) -> Self {
        self = self.u32(v.len() as u32);
        self.0.extend_from_slice(v.as_bytes());
        self
    }
    /// An amount of the scale `0.01` in `CR`.
    fn amount(self, value: i64) -> Self {
        self.u64(value as u64).u64(1).u8(2).text("CR")
    }
}

/// The answer's own encoding of text and a real: what release 0.4 wrote.
fn body_of_the_plain_fields() -> Vec<u8> {
    B::default()
        .u8(13)
        .u8(1)
        .u32(7)
        .text("world")
        .u32(2)
        .text("state")
        .u8(0)
        .text("open")
        .text("n")
        .u8(1)
        .u64(2.0f64.to_bits())
        .text("")
        .0
}

/// The section's block for `all_four`: the amount at place 1, the table at place 3.
fn block_of_all_four() -> Vec<u8> {
    B::default()
        .u32(2)
        .u32(1)
        .text("cash")
        .u8(0)
        .amount(-1)
        .u32(3)
        .text("book")
        .u8(1)
        .u32(2)
        .text("price")
        .text("lots")
        .u32(1)
        .u32(2)
        .u8(2)
        .amount(10_050)
        .u8(0)
        .text("3")
        .0
}

#[test]
fn an_inspection_of_text_and_reals_is_the_answer_of_0_4() {
    let a = inspection(vec![state(), count()]);
    let b = bytes(a.clone());
    // Nothing follows the answer's own encoding.
    assert!(b.ends_with(&body_of_the_plain_fields()), "{b:?}");
    assert_eq!(answer(&b).unwrap(), a);
}

#[test]
fn amounts_and_tables_are_in_the_section_with_their_places() {
    let mut expected = bytes(inspection(vec![state(), count()]));
    expected.extend(section(1, &block_of_all_four()));
    assert_eq!(bytes(all_four()), expected);
    assert_eq!(answer(&expected).unwrap(), all_four());
    // Nothing but amounts: the answer's own list is empty.
    let only = inspection(vec![field("cash", InspectValue::Amount(amount(i64::MIN)))]);
    assert_eq!(answer(&bytes(only.clone())).unwrap(), only);
    // The plain fields after the last of the section's keep their places.
    let before_the_text = inspection(vec![
        field("cash", InspectValue::Amount(amount(1))),
        state(),
        count(),
    ]);
    assert_eq!(
        answer(&bytes(before_the_text.clone())).unwrap(),
        before_the_text
    );
    // A table with no row yet keeps its columns.
    let empty = inspection(vec![field(
        "book",
        InspectValue::Table(InspectTable {
            columns: vec!["price".into()],
            rows: Vec::new(),
        }),
    )]);
    assert_eq!(answer(&bytes(empty.clone())).unwrap(), empty);
}

#[test]
fn a_reader_that_does_not_look_in_the_section_reads_the_plain_fields() {
    // What a reader skipping the section by its length sees, as release 0.4 does for this answer.
    let mut b = bytes(inspection(vec![state(), count()]));
    b.extend(section(2, &block_of_all_four()));
    assert_eq!(answer(&b).unwrap(), inspection(vec![state(), count()]));
}

#[test]
fn a_section_that_does_not_fit_the_inspection_is_malformed() {
    let refused = |block: Vec<u8>, why: &str| {
        let mut b = bytes(inspection(vec![state(), count()]));
        b.extend(section(1, &block));
        assert!(
            matches!(answer(&b), Err(DecodeError::Malformed(_))),
            "{why}"
        );
    };
    let one = |place: u32| B::default().u32(1).u32(place).text("x");
    refused(one(3).u8(0).amount(1).0, "a place beyond the fields");
    refused(
        B::default()
            .u32(2)
            .u32(1)
            .text("x")
            .u8(0)
            .amount(1)
            .u32(1)
            .text("y")
            .u8(0)
            .amount(1)
            .0,
        "places that do not rise",
    );
    refused(
        B::default()
            .u32(2)
            .u32(0)
            .text("x")
            .u8(0)
            .amount(1)
            .u32(0)
            .text("y")
            .u8(0)
            .amount(1)
            .0,
        "the same place twice",
    );
    refused(one(0).u8(2).0, "a kind of field that is not one");
    refused(
        one(0)
            .u8(1)
            .u32(2)
            .text("a")
            .text("b")
            .u32(1)
            .u32(1)
            .u8(0)
            .text("1")
            .0,
        "a row with a cell too few",
    );
    refused(
        one(0).u8(1).u32(1).text("a").u32(1).u32(1).u8(3).0,
        "a table inside a table",
    );
    let whole = block_of_all_four();
    for cut in 0..whole.len() {
        refused(whole[..cut].to_vec(), "a block cut short");
    }
}
