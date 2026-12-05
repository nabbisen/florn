//! The messages of a market session (RFC 015 rule 12): bytes that a guest or a scenario file
//! chose, read by the Host (RFC 006 rule 7). What is taken is exactly what was read, a refusal
//! says what could be read, and the guest library takes and refuses the same bytes.
#![no_main]

use florn_domain_market::wire;
use florn_guest_market as guest;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let to_venue = match wire::decode_to_venue(data) {
        Ok(m) => {
            let again = m.encode();
            assert_eq!(again, data);
            Some(again)
        }
        Err(refused) => {
            assert!(refused.request != wire::Request::Unreadable || refused.client_id == 0);
            None
        }
    };
    let order = guest::Order::decode(data).map(|o| o.encode().to_vec());
    let cancel = guest::Cancel::decode(data).map(|c| c.encode().to_vec());
    assert_eq!(to_venue, order.or(cancel));

    let from_venue = wire::decode_from_venue(data).map(|m| m.encode());
    if let Some(again) = &from_venue {
        assert_eq!(again, data);
    }
    assert_eq!(from_venue, guest::VenueMessage::decode(data).map(|m| m.encode()));

    // The inspector shows what either reading takes, and nothing else.
    assert_eq!(
        wire::fields(data).is_some(),
        to_venue.is_some() || from_venue.is_some()
    );
});
