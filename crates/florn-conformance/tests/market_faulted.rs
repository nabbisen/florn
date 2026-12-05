//! A faulted owner (RFC 016 rules 4 and 9; RFC 015 rule 18): hand-worked cases, written before
//! the code.

mod market_kit;

use florn_conformance::host;
use florn_domain_market::wire::{Cancellation, Liquidity};
use florn_host::EndReason;
use market_kit::*;

/// `f` rests two asks, one of which `t` takes a lot of; sends a bid at 15 and an ask, a cancel
/// and a malformed order at 18 and 19; and traps in its timer at 20. The bid arrives at 20, at
/// the instant of the fault, and so does `t`'s buy; the ask, the cancel and the malformed order
/// arrive later.
fn trap_at_twenty() -> Market {
    market(vec![
        agent(
            "f",
            5,
            "10:S,10000,5;10:S,10050,1;15:B,9000,1;18:S,9999,3;19:C,1;19:X;20:T",
        ),
        agent("t", 5, "11:B,10000,1;15:B,10000,2;30:B,10000,5"),
    ])
}

#[test]
#[ignore = "the venue around the book is the next commit"]
fn nothing_of_a_faulted_session_trades_after_its_fault() {
    let run = trap_at_twenty().run();
    let faulted = Cancellation::Faulted;
    let ask = |quantity, last| data(None, Some((10_000, quantity)), last, false);
    let last = Some((10_000, 1));
    // What the venue sent the faulted session, which none of it reaches after tick 20.
    assert_eq!(
        venue_sent(&run, 0),
        [
            (0, welcome()),
            (15, rested(1, 5)),
            (15, rested(2, 1)),
            (16, filled(1, 10_000, 1, 4, Liquidity::Resting)),
            (16, ask(5, None)),
            (17, ask(4, last)),
            // The bid in flight at the fault, on arrival.
            (20, cancelled(3, 1, faulted)),
            // The resting ask `t`'s buy meets in the instant of the fault.
            (20, cancelled(1, 4, faulted)),
            // The one left, at the next microstep.
            (20, cancelled(2, 1, faulted)),
            (21, data(Some((10_000, 2)), None, last, false)),
            // The ask in flight; nothing for the cancel and the malformed order.
            (23, cancelled(4, 3, faulted)),
            (36, data(Some((10_000, 7)), None, last, false)),
        ]
    );
    assert_eq!(told(&run, 2), [(5, welcome())]);
    assert_eq!(
        told(&run, 3),
        [
            (5, welcome()),
            (21, ask(5, None)),
            (21, filled(1, 10_000, 1, 0, Liquidity::Incoming)),
            (22, ask(4, last)),
            // Nothing of the faulted ask: the order rests.
            (25, rested(2, 2)),
            (26, data(Some((10_000, 2)), None, last, false)),
            (40, rested(3, 5)),
            (41, data(Some((10_000, 7)), None, last, false)),
        ]
    );
    assert_eq!(trades(&run), [(16, [10_000, 1, 3, 2, 1])]);
    // Once, with the orders that rested at the fault.
    assert_eq!(
        logged(&run, "market.agent-faulted"),
        [(20, pairs(&[("actor", "f"), ("cancelled", "2")]))]
    );
    // The position and the cash stay as at the fault.
    assert_eq!(
        field(&run, 100, "position") + " " + &field(&run, 100, "cash"),
        "-1 100.00 CR"
    );
    assert_eq!(field(&run, 100, "state"), "faulted");
    assert_eq!(field(&run, 100, "faulted-at"), "20 ticks");
}

/// A fault at `init` is heard as any other (RFC 015 finding C-5 (a)).
#[test]
#[ignore = "the venue around the book is the next commit"]
fn a_fault_at_init_is_heard() {
    let run = market(vec![
        agent("f", 5, "").trap_init(),
        agent("t", 5, "10:B,10000,1"),
    ])
    .run();
    assert_eq!(
        logged(&run, "market.agent-faulted"),
        [(0, pairs(&[("actor", "f"), ("cancelled", "0")]))]
    );
    assert_eq!(field(&run, 100, "state"), "faulted");
    assert_eq!(field(&run, 100, "faulted-at"), "0 ticks");
    assert!(told(&run, 2).is_empty());
    assert!(told(&run, 3).contains(&(20, rested(1, 1))));
}

#[test]
#[ignore = "the venue around the book is the next commit"]
fn under_stop_run_a_fault_ends_the_run() {
    let mut m = trap_at_twenty();
    m.table = "faulted-policy = \"stop-run\"\n".to_string();
    let mut run = m.start();
    assert_eq!(run.run_to_end(), EndReason::ActorFault);
    assert_eq!(host::faults(&run).len(), 1);
}
