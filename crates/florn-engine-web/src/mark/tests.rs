use super::*;
use std::panic::{AssertUnwindSafe, catch_unwind};

fn reset() {
    DEPTH.with(|d| d.set(0));
}

#[test]
fn a_function_that_returns_leaves_the_depth_where_it_was() {
    reset();
    let seen = within(depth);
    assert_eq!(seen, 1, "raised inside");
    assert_eq!(depth(), 0, "lowered after");
}

#[test]
fn what_the_function_drops_is_dropped_inside_the_mark() {
    struct Probe(std::rc::Rc<Cell<u32>>);
    impl Drop for Probe {
        fn drop(&mut self) {
            self.0.set(depth());
        }
    }
    reset();
    let at_drop = std::rc::Rc::new(Cell::new(99));
    within(|| {
        let _p = Probe(at_drop.clone());
    });
    assert_eq!(
        at_drop.get(),
        1,
        "a drop at the end of the body runs with the mark raised"
    );
}

#[test]
fn a_panic_anywhere_in_the_body_leaves_the_mark_raised() {
    reset();
    let r = catch_unwind(AssertUnwindSafe(|| {
        within(|| -> u32 { panic!("in the lookup") })
    }));
    assert!(r.is_err());
    assert_eq!(
        depth(),
        1,
        "a trap or a panic leaves it raised: the Host's failure"
    );
    reset();
}

#[test]
fn a_refusal_lowers_the_mark_once_before_it_traps_and_leaves_the_depth_equal() {
    reset();
    let r = catch_unwind(AssertUnwindSafe(|| {
        within(|| -> u32 {
            lower_before_trap();
            panic!("the refusal's trap")
        })
    }));
    assert!(r.is_err());
    assert_eq!(depth(), 0, "the guest's fault: the depth is what it was");
}

#[test]
fn a_function_running_when_it_calls_a_guest_that_traps_does_not_count_against_the_guest() {
    reset();
    within(|| {
        let before = depth();
        let r = catch_unwind(AssertUnwindSafe(|| panic!("the guest's own trap")));
        assert!(r.is_err());
        assert_eq!(depth(), before);
    });
    assert_eq!(depth(), 0);
}

/// Every function a guest may call begins with `within(`: the five named trampolines and each arm
/// of the slot macro. Held by reading the adapter's source, since the trampolines are wasm-only.
#[test]
fn every_trampoline_is_its_body_within_the_mark() {
    let src = include_str!("../web.rs");
    let lines: Vec<&str> = src.lines().collect();
    let mut found = 0;
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim_start();
        let is_trampoline = t.starts_with("pub extern \"C\" fn florn_import_")
            || t.starts_with("pub extern \"C\" fn $f(");
        if !is_trampoline {
            continue;
        }
        found += 1;
        let next = lines[i + 1..]
            .iter()
            .map(|l| l.trim_start())
            .find(|l| !l.is_empty())
            .unwrap_or("");
        assert!(
            next.starts_with("within("),
            "the first statement of `{}` is `{}`, not `within(`",
            t,
            next
        );
    }
    // Five named, and three arms of the slot macro (no result, i32, i64).
    assert_eq!(found, 8, "the trampolines found");
}
