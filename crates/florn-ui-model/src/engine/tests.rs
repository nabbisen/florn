use super::*;

#[test]
fn a_trap_shows_one_notice_of_its_own_code_and_what_the_engine_said() {
    let mut vm = ViewModel::new();
    vm.engine_trapped("RuntimeError: Out of bounds memory access");
    let n: Vec<_> = vm
        .notices
        .iter()
        .filter(|n| n.notification.code == "host.engine-trapped")
        .collect();
    assert_eq!(n.len(), 1);
    assert_eq!(
        n[0].notification.params,
        vec![(
            "text".to_string(),
            Value::Text("RuntimeError: Out of bounds memory access".into())
        )]
    );
    assert!(vm.engine_failed());
}

#[test]
fn after_a_trap_nothing_is_sent_to_the_host_by_a_command_a_query_or_a_message() {
    let mut vm = ViewModel::new();
    vm.connect();
    assert!(!vm.take_outbox().is_empty(), "a view that works sends");
    vm.engine_trapped("trap");
    vm.run();
    vm.pause();
    vm.reset();
    vm.connect();
    assert!(
        vm.take_outbox().is_empty(),
        "nothing is sent after the trap"
    );
}

#[test]
fn a_trap_discards_what_was_waiting_to_be_sent_and_the_digest_that_was_not_reached() {
    let mut vm = ViewModel::new();
    vm.run.chain = Some("abc".into());
    vm.run.reproducible = true;
    vm.run();
    vm.engine_trapped("trap");
    assert!(vm.take_outbox().is_empty());
    assert_eq!(vm.run.chain, None);
    assert!(!vm.run.reproducible);
}

#[test]
fn a_second_message_changes_nothing() {
    let mut vm = ViewModel::new();
    vm.engine_trapped("first");
    vm.engine_trapped("second");
    assert_eq!(
        vm.notices
            .iter()
            .filter(|n| n.notification.code == "host.engine-trapped")
            .count(),
        1
    );
    assert_eq!(vm.engine_trap.as_deref(), Some("first"));
}
