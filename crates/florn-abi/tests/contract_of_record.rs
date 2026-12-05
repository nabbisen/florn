//! RFC 002 rule 19: the WIT text in the RFC is the contract of record, and the files under
//! `contracts/` must be identical to it. This test fails on any difference, in either direction.
use std::path::Path;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

/// The first ```wit block of a Markdown file.
fn first_wit_block(markdown: &str) -> &str {
    let start = markdown.find("```wit\n").expect("a ```wit block") + "```wit\n".len();
    let end = markdown[start..].find("```").expect("end of the block") + start;
    &markdown[start..end]
}

#[test]
fn core_wit_equals_rfc_002() {
    let rfc = std::fs::read_to_string(root().join("rfcs/done/002-guest-contract.md")).unwrap();
    let file = std::fs::read_to_string(root().join("contracts/florn-core/wit/core.wit")).unwrap();
    assert_eq!(
        first_wit_block(&rfc),
        file,
        "contracts/florn-core/wit/core.wit differs from RFC 002 §4"
    );
}

/// RFC 008 rule 15: the network contract's file equals the RFC's block.
#[test]
fn network_wit_equals_rfc_008() {
    let rfc = std::fs::read_to_string(root().join("rfcs/done/008-network-domain.md"))
        .or_else(|_| std::fs::read_to_string(root().join("rfcs/done/008-network-domain.md")))
        .unwrap();
    let file =
        std::fs::read_to_string(root().join("contracts/florn-network/wit/network.wit")).unwrap();
    assert_eq!(
        first_wit_block(&rfc),
        file,
        "contracts/florn-network/wit/network.wit differs from RFC 008 §6"
    );
}

/// The network package resolves over the core package, with the world `router`.
#[test]
fn network_wit_parses_as_package_florn_network() {
    let mut resolve = wit_parser::Resolve::default();
    resolve
        .push_dir(root().join("contracts/florn-core/wit"))
        .expect("the core WIT parses");
    let (pkg, _) = resolve
        .push_dir(root().join("contracts/florn-network/wit"))
        .expect("the network WIT parses");
    let name = &resolve.packages[pkg].name;
    assert_eq!(name.namespace, "florn");
    assert_eq!(name.name, "network");
    assert!(resolve.select_world(&[pkg], Some("router")).is_ok());
}

#[test]
fn core_wit_parses_as_package_florn_core() {
    let mut resolve = wit_parser::Resolve::default();
    let (pkg, _) = resolve
        .push_dir(root().join("contracts/florn-core/wit"))
        .expect("the WIT parses");
    let name = &resolve.packages[pkg].name;
    assert_eq!(name.namespace, "florn");
    assert_eq!(name.name, "core");
    assert_eq!(
        name.version.as_ref().map(|v| v.to_string()).as_deref(),
        Some("0.1.0")
    );
    let world = resolve
        .worlds
        .iter()
        .find(|(_, w)| w.name == "guest")
        .expect("world guest");
    assert_eq!(world.1.imports.len(), 2, "types and host are imported");
    assert_eq!(world.1.exports.len(), 1, "actor is exported");
}

// ---------------------------------------------------------------------------------------------
// A contract of record in several blocks (RFC 002 rule 19; RFC 012 rules 18 to 22).
//
// RFC 012 gives `florn:circuit@0.1.0` in two ```wit blocks (the controller's interfaces and world,
// then the device's, with prose between them) and `florn:cps@0.1.0` in a third. The file of a
// contract is the blocks that belong to it, in the order they appear, one blank line between two
// of them: a block ends with its newline, so the join is one more.
// ---------------------------------------------------------------------------------------------

/// Every ```wit block of a Markdown text, in order, each with its final newline.
fn wit_blocks(markdown: &str) -> Vec<&str> {
    let mut blocks = Vec::new();
    let mut rest = markdown;
    while let Some(at) = rest.find("```wit\n") {
        let body = &rest[at + "```wit\n".len()..];
        let end = body.find("```").expect("end of the block");
        blocks.push(&body[..end]);
        rest = &body[end + "```".len()..];
    }
    blocks
}

/// What a file must be to equal the blocks `which` (0-based, in the order they appear) of a text.
fn record_of(markdown: &str, which: &[usize]) -> String {
    let blocks = wit_blocks(markdown);
    which
        .iter()
        .map(|i| *blocks.get(*i).unwrap_or_else(|| panic!("no block {i}")))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `Ok` when `file` is the record of the blocks `which`, else which block differs and how.
fn same_as_record(markdown: &str, which: &[usize], file: &str) -> Result<(), String> {
    let record = record_of(markdown, which);
    if record == file {
        return Ok(());
    }
    // Name the first block whose text is not at its place in the file.
    let mut at = 0;
    for i in which {
        let block = wit_blocks(markdown)[*i];
        let there = file.get(at..at + block.len());
        if there != Some(block) {
            return Err(format!(
                "block {i} of the text is not in the file at byte {at}: the file has {:?}",
                there.unwrap_or("<the end of the file>")
            ));
        }
        at += block.len() + 1;
    }
    Err("the file has more than the blocks of the text".into())
}

const TWO_BLOCKS: &str = "# A contract\n\nThe first part.\n\n```wit\npackage florn:x@0.1.0;\n\ninterface one {\n    f: func();\n}\n```\n\nThe second part, after some prose.\n\n```wit\ninterface two {\n    g: func(a: u32) -> u32;\n}\n```\n\nAnd another contract, which is not this one's:\n\n```wit\npackage florn:y@0.1.0;\n```\n";

#[test]
fn the_blocks_of_a_text_are_found_in_order() {
    let blocks = wit_blocks(TWO_BLOCKS);
    assert_eq!(blocks.len(), 3);
    assert!(blocks[0].starts_with("package florn:x@0.1.0;"));
    assert!(blocks[1].starts_with("interface two {"));
    assert!(blocks[2].starts_with("package florn:y@0.1.0;"));
    assert!(blocks.iter().all(|b| b.ends_with('\n')));
}

#[test]
fn a_file_of_two_blocks_equals_them_joined_by_one_blank_line() {
    let file = "package florn:x@0.1.0;\n\ninterface one {\n    f: func();\n}\n\ninterface two {\n    g: func(a: u32) -> u32;\n}\n";
    assert_eq!(same_as_record(TWO_BLOCKS, &[0, 1], file), Ok(()));
    // One block alone is the single-block case.
    assert_eq!(
        same_as_record(TWO_BLOCKS, &[2], "package florn:y@0.1.0;\n"),
        Ok(())
    );
}

#[test]
fn it_fails_when_either_block_is_edited_in_the_text_or_in_the_file() {
    let file = "package florn:x@0.1.0;\n\ninterface one {\n    f: func();\n}\n\ninterface two {\n    g: func(a: u32) -> u32;\n}\n";
    // The second block of the text edited: the file no longer equals it, and it is block 1 that
    // is named.
    let edited_text = TWO_BLOCKS.replace("g: func(a: u32) -> u32;", "g: func(a: u64) -> u32;");
    let e = same_as_record(&edited_text, &[0, 1], file).unwrap_err();
    assert!(e.starts_with("block 1 "), "{e}");
    // The first block edited in the text: block 0.
    let edited_text = TWO_BLOCKS.replace("f: func();", "f: func(x: u8);");
    let e = same_as_record(&edited_text, &[0, 1], file).unwrap_err();
    assert!(e.starts_with("block 0 "), "{e}");
    // The file edited, in either direction.
    let e = same_as_record(TWO_BLOCKS, &[0, 1], &file.replace("func(a", "func(b")).unwrap_err();
    assert!(e.starts_with("block 1 "), "{e}");
    let e = same_as_record(TWO_BLOCKS, &[0, 1], &format!("{file}\n// more\n")).unwrap_err();
    assert!(e.contains("more than"), "{e}");
    let e = same_as_record(
        TWO_BLOCKS,
        &[0, 1],
        &file.replace("\n\ninterface two", "\ninterface two"),
    )
    .unwrap_err();
    assert!(e.starts_with("block 1 "), "a missing blank line: {e}");
    // A file with only the first block.
    let only_first = "package florn:x@0.1.0;\n\ninterface one {\n    f: func();\n}\n";
    assert!(same_as_record(TWO_BLOCKS, &[0, 1], only_first).is_err());
}

#[test]
fn the_blocks_of_the_text_in_the_repository_are_found_by_the_same_reading() {
    // The reading is the one the single-block tests use: the first block of RFC 002 is the core
    // contract, whatever else the text holds.
    let rfc = std::fs::read_to_string(root().join("rfcs/done/002-guest-contract.md")).unwrap();
    let file = std::fs::read_to_string(root().join("contracts/florn-core/wit/core.wit")).unwrap();
    assert_eq!(same_as_record(&rfc, &[0], &file), Ok(()));
    assert_eq!(wit_blocks(&rfc)[0], first_wit_block(&rfc));
}

/// RFC 012 rules 18 and 19: the circuit contract's file is the controller's block and the device's
/// (the first two ```wit blocks of the RFC, in the order they appear). The third block is the
/// `florn:cps` package of rule 22.
#[test]
fn circuit_wit_equals_rfc_012_blocks_one_and_two() {
    let rfc = std::fs::read_to_string(root().join("rfcs/done/012-circuit-domain.md")).unwrap();
    let file =
        std::fs::read_to_string(root().join("contracts/florn-circuit/wit/circuit.wit")).unwrap();
    assert_eq!(
        same_as_record(&rfc, &[0, 1], &file),
        Ok(()),
        "contracts/florn-circuit/wit/circuit.wit differs from RFC 012 rules 18 and 19"
    );
    assert_eq!(wit_blocks(&rfc)[0], first_wit_block(&rfc));
}

/// The circuit package resolves over the core package, with both worlds: `controller` and
/// `device`. The device's interface is `device-model` (RFC 012 rule 19, amended 2026-11-27): WIT
/// gives an interface and a world one name space, so the two cannot both be `device`.
#[test]
fn circuit_wit_parses_as_package_florn_circuit_with_both_worlds() {
    let mut resolve = wit_parser::Resolve::default();
    resolve
        .push_dir(root().join("contracts/florn-core/wit"))
        .expect("the core WIT parses");
    let (pkg, _) = resolve
        .push_dir(root().join("contracts/florn-circuit/wit"))
        .expect("the circuit WIT parses");
    let name = &resolve.packages[pkg].name;
    assert_eq!(
        (name.namespace.as_str(), name.name.as_str()),
        ("florn", "circuit")
    );
    assert!(resolve.select_world(&[pkg], Some("controller")).is_ok());
    let device = resolve
        .select_world(&[pkg], Some("device"))
        .expect("the world `device`");
    let world = &resolve.worlds[device];
    // The device world exports the interface `device-model` (and the core's, by its include).
    let exports: Vec<&str> = world
        .exports
        .keys()
        .filter_map(|k| match k {
            wit_parser::WorldKey::Name(n) => Some(n.as_str()),
            wit_parser::WorldKey::Interface(i) => resolve.interfaces[*i].name.as_deref(),
        })
        .collect();
    assert!(exports.contains(&"device-model"), "{exports:?}");
    // The interface carries the four calls of the compound activation (RFC 002 rule 44).
    let interface = resolve.packages[pkg].interfaces["device-model"];
    let mut functions: Vec<&str> = resolve.interfaces[interface]
        .functions
        .keys()
        .map(String::as_str)
        .collect();
    functions.sort_unstable();
    assert_eq!(
        functions,
        ["accept-step", "begin-step", "evaluate", "reject-step"]
    );
}

/// The edit of PR-49's first commit is what the RFC says: the text names `device-model`, and a
/// file that kept the old name would not parse.
#[test]
fn the_device_block_names_its_interface_device_model_and_the_old_form_does_not_parse() {
    let rfc = std::fs::read_to_string(root().join("rfcs/done/012-circuit-domain.md")).unwrap();
    let both = record_of(&rfc, &[0, 1]);
    assert!(both.contains("interface device-model {"));
    assert!(both.contains("export device-model;"));
    assert!(rfc.contains("(Amended 2026-11-27, review of PR-47:"));
    let old = both
        .replace("interface device-model {", "interface device {")
        .replace("export device-model;", "export device;");
    let dir = std::env::temp_dir().join(format!("florn-circuit-wit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("circuit.wit"), old).unwrap();
    let mut resolve = wit_parser::Resolve::default();
    resolve
        .push_dir(root().join("contracts/florn-core/wit"))
        .expect("the core WIT parses");
    let error = resolve
        .push_dir(&dir)
        .expect_err("the old names collide with the world");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        format!("{error:?}").contains("duplicate item named `device`"),
        "{error:?}"
    );
}

/// RFC 012 rule 22: the composed world's file is the third ```wit block of the RFC, the package
/// `florn:cps@0.1.0` (RFC 002 rule 19).
#[test]
fn cps_wit_equals_rfc_012_block_three() {
    let rfc = std::fs::read_to_string(root().join("rfcs/done/012-circuit-domain.md")).unwrap();
    let file = std::fs::read_to_string(root().join("contracts/florn-cps/wit/cps.wit")).unwrap();
    assert_eq!(
        same_as_record(&rfc, &[2], &file),
        Ok(()),
        "contracts/florn-cps/wit/cps.wit differs from RFC 012 rule 22"
    );
}

/// The composed package resolves over the three it includes and imports from (core, network,
/// circuit), with the world `networked-controller`: the core's guest, the network's link and
/// router events, the circuit's signals and controller events.
#[test]
fn cps_wit_parses_as_package_florn_cps_over_the_three_packages() {
    let mut resolve = wit_parser::Resolve::default();
    for dir in ["florn-core", "florn-network", "florn-circuit"] {
        resolve
            .push_dir(root().join("contracts").join(dir).join("wit"))
            .unwrap_or_else(|e| panic!("{dir}: {e:?}"));
    }
    let (pkg, _) = resolve
        .push_dir(root().join("contracts/florn-cps/wit"))
        .expect("the composed WIT parses");
    let name = &resolve.packages[pkg].name;
    assert_eq!(
        (name.namespace.as_str(), name.name.as_str()),
        ("florn", "cps")
    );
    let world = resolve
        .select_world(&[pkg], Some("networked-controller"))
        .expect("the world networked-controller");
    let world = &resolve.worlds[world];
    let named = |keys: &mut dyn Iterator<Item = &wit_parser::WorldKey>| -> Vec<String> {
        keys.filter_map(|k| match k {
            wit_parser::WorldKey::Name(n) => Some(n.clone()),
            wit_parser::WorldKey::Interface(i) => resolve.interfaces[*i].name.clone(),
        })
        .collect()
    };
    let imports = named(&mut world.imports.keys());
    let exports = named(&mut world.exports.keys());
    for want in ["link", "signals"] {
        assert!(imports.iter().any(|i| i == want), "imports {imports:?}");
    }
    for want in ["router-events", "controller-events"] {
        assert!(exports.iter().any(|i| i == want), "exports {exports:?}");
    }
}

/// RFC 015, wherever its life cycle has put it.
fn rfc_015() -> String {
    let name = "015-market-domain.md";
    std::fs::read_to_string(root().join("rfcs/accepted").join(name))
        .or_else(|_| std::fs::read_to_string(root().join("rfcs/done").join(name)))
        .unwrap()
}

/// RFC 015 rule 11: the market contract's file equals the RFC's block (RFC 002 rule 19).
#[test]
fn market_wit_equals_rfc_015() {
    let file =
        std::fs::read_to_string(root().join("contracts/florn-market/wit/market.wit")).unwrap();
    assert_eq!(
        first_wit_block(&rfc_015()),
        file,
        "contracts/florn-market/wit/market.wit differs from RFC 015 rule 11"
    );
}

/// RFC 015 rule 12: the message layouts' file equals the rule, byte for byte.
#[test]
fn market_messages_equal_rfc_015_rule_12() {
    let rfc = rfc_015();
    let from = rfc.find("**Rule 12.**").expect("rule 12");
    let to = rfc.find("**Rule 13.**").expect("rule 13");
    let file = std::fs::read_to_string(root().join("contracts/florn-market/messages.md")).unwrap();
    assert_eq!(
        format!("{}\n", rfc[from..to].trim_end()),
        file,
        "contracts/florn-market/messages.md differs from RFC 015 rule 12"
    );
}

/// RFC 015 rule 12: the two enumerations it carries, so that the contract of record is complete
/// by itself, are RFC 016's tables, line for line (rules 5 and 6).
#[test]
fn the_messages_enumerations_are_rfc_016s_tables() {
    let name = "016-market-venue.md";
    let venue = std::fs::read_to_string(root().join("rfcs/accepted").join(name))
        .or_else(|_| std::fs::read_to_string(root().join("rfcs/done").join(name)))
        .unwrap();
    let messages =
        std::fs::read_to_string(root().join("contracts/florn-market/messages.md")).unwrap();
    // Every table of values of a text: its rows from the header on, as they are written.
    let tables = |text: &str| -> Vec<Vec<String>> {
        let mut out: Vec<Vec<String>> = Vec::new();
        let mut within = false;
        for line in text.lines() {
            if line == "| Value | Name | Meaning |" {
                out.push(Vec::new());
                within = true;
            }
            within &= line.starts_with('|');
            if within {
                out.last_mut().expect("a table").push(line.to_string());
            }
        }
        out
    };
    let of_record = tables(&messages);
    assert_eq!(of_record.len(), 2, "the two enumerations");
    assert_eq!(of_record, tables(&venue));
}

/// The market package resolves over the core package, with the world `agent`, which adds no
/// import and no export to the core's.
#[test]
fn market_wit_adds_nothing_to_the_core_world() {
    let mut resolve = wit_parser::Resolve::default();
    resolve
        .push_dir(root().join("contracts/florn-core/wit"))
        .expect("the core WIT parses");
    let core = resolve
        .packages
        .iter()
        .find(|(_, p)| p.name.name == "core")
        .map(|(id, _)| id)
        .unwrap();
    let guest = resolve.select_world(&[core], Some("guest")).unwrap();
    let (market, _) = resolve
        .push_dir(root().join("contracts/florn-market/wit"))
        .expect("the market WIT parses");
    let name = &resolve.packages[market].name;
    assert_eq!(
        (name.namespace.as_str(), name.name.as_str()),
        ("florn", "market")
    );
    let agent = resolve
        .select_world(&[market], Some("agent"))
        .expect("the world agent");
    let keys = |id: wit_parser::WorldId, exports: bool| -> std::collections::BTreeSet<String> {
        let w = &resolve.worlds[id];
        let map = if exports { &w.exports } else { &w.imports };
        map.keys().map(|k| resolve.name_world_key(k)).collect()
    };
    for exports in [false, true] {
        assert_eq!(keys(agent, exports), keys(guest, exports));
    }
}
