//! RFC 002 rule 11, the bounds on a module's contract sections (PR-55): the library that decodes
//! them recurses over what it finds, so a section is measured first, by code that recurses over
//! nothing. A section of 64 KiB or more, one whose types nest more than 32 deep and one whose
//! packages depend on one another in a cycle are each refused with the code a section that does
//! not decode gets; every shipped module is admitted as it was.

use std::path::{Path, PathBuf};

use florn_admission::manifest::CONTRACT_SECTION_PREFIX;
use florn_admission::{Admission, COST_MODEL_VERSIONS, ClassLimits};
use wasm_encoder::{
    Component, ComponentType, ComponentTypeSection, ComponentValType, CustomSection, Module,
    PrimitiveValType,
};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The refusals of a module under both cost-model versions, as text.
fn refusals(bytes: &[u8]) -> Vec<String> {
    let mut admission = Admission::default();
    COST_MODEL_VERSIONS
        .into_iter()
        .map(
            |version| match admission.admit_under("t", bytes, &ClassLimits::defaults(), version) {
                Ok(_) => String::new(),
                Err(e) => format!("{e:?}"),
            },
        )
        .collect()
}

/// A shipped module with one more contract section, of the given bytes, after its own.
fn module_with(contract: &[u8]) -> Vec<u8> {
    let mut bytes = std::fs::read(root().join("scenarios/modules/echo.wasm")).unwrap();
    let mut extra = Module::new();
    extra.section(&CustomSection {
        name: format!("{CONTRACT_SECTION_PREFIX}:extra").into(),
        data: contract.into(),
    });
    // The module's eight-byte header is not part of a section.
    bytes.extend_from_slice(&extra.finish()[8..]);
    bytes
}

/// A component whose only types are `list<list<…<u8>>>`, `n` of them.
fn nested_lists(n: u32) -> Vec<u8> {
    let mut types = ComponentTypeSection::new();
    types
        .defined_type()
        .list(ComponentValType::Primitive(PrimitiveValType::U8));
    for i in 1..n {
        types.defined_type().list(ComponentValType::Type(i - 1));
    }
    let mut c = Component::new();
    c.section(&types);
    c.finish()
}

#[test]
fn a_section_larger_than_the_maximum_is_refused_before_it_is_decoded() {
    let big = vec![0u8; 64 * 1024 + 1];
    for r in refusals(&module_with(&big)) {
        assert!(
            r.contains("contract identity") && r.contains("65537 bytes"),
            "{r}"
        );
    }
}

#[test]
fn types_that_nest_deeper_than_the_maximum_are_refused_and_shallow_ones_are_not() {
    for r in refusals(&module_with(&nested_lists(40))) {
        assert!(r.contains("contract identity") && r.contains("nest"), "{r}");
    }
    // Thirty deep is inside the bound: whatever else is wrong with the module, it is not this.
    for r in refusals(&module_with(&nested_lists(30))) {
        assert!(!r.contains("nest"), "{r}");
    }
}

#[test]
fn a_section_whose_packages_depend_on_each_other_in_a_cycle_is_refused_and_does_not_abort() {
    // The input the `module` fuzz target found: a mutation of a shipped module whose second contract
    // section declares `florn:core@0.1.0` and `florn:core@5.1.0`, each using a type of the other. The
    // library's ordering of packages recursed over them until the stack was gone.
    let bytes =
        std::fs::read(root().join("fuzz/seeds/module/contract-package-cycle.wasm")).unwrap();
    for r in refusals(&bytes) {
        assert!(
            r.contains("contract identity") && r.contains("cycle"),
            "{r}"
        );
    }
}

#[test]
fn every_shipped_module_passes_the_bounds() {
    let mut seen = 0;
    for entry in std::fs::read_dir(root().join("scenarios/modules")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "wasm") {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        for r in refusals(&bytes) {
            assert!(!r.contains("contract identity"), "{}: {r}", path.display());
        }
        seen += 1;
    }
    assert!(seen >= 25, "{seen} modules");
}

/// A component with one type: a component type that holds a component type, and so on, `n` deep.
fn nested_components(n: u32) -> Vec<u8> {
    let mut inner = ComponentType::new();
    for _ in 1..n {
        let mut outer = ComponentType::new();
        outer.ty().component(&inner);
        inner = outer;
    }
    let mut types = ComponentTypeSection::new();
    types.component(&inner);
    let mut c = Component::new();
    c.section(&types);
    c.finish()
}

#[test]
fn the_bounds_are_where_the_rule_puts_them() {
    // Exactly 64 KiB is inside the size bound (it is no component, which is another refusal).
    for r in refusals(&module_with(&vec![0u8; 64 * 1024])) {
        assert!(!r.contains("the maximum is 65536"), "{r}");
    }
    // 31 lists nest 31 deep, and the section's own scope is the 32nd; 32 lists are one too many.
    for r in refusals(&module_with(&nested_lists(31))) {
        assert!(!r.contains("nest"), "{r}");
    }
    for r in refusals(&module_with(&nested_lists(32))) {
        assert!(r.contains("nest 33 deep"), "{r}");
    }
}

#[test]
fn component_types_inside_component_types_count_as_nesting() {
    for r in refusals(&module_with(&nested_components(40))) {
        assert!(r.contains("contract identity") && r.contains("nest"), "{r}");
    }
    for r in refusals(&module_with(&nested_components(10))) {
        assert!(!r.contains("nest"), "{r}");
    }
}
