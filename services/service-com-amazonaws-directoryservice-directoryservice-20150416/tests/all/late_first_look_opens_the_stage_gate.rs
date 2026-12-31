// SPDX-License-Identifier: CC0-1.0

//! THE GATE A LATE FIRST LOOK OPENS.
//!
//! A directory create is answered BEFORE the directory exists and reports no status at all
//! (`smithy_query(query="operation",operation="CreateMicrosoftAD")` answers an output of
//! `DirectoryId` and nothing else), so the stages after it are owed to the CLOCK and the only
//! readiness signal a client has is `DescribeDirectories` -> `DirectoryDescriptions[].Stage`.
//! Such a client reads that stage at ITS OWN cadence — a waiter looks again seconds or minutes
//! apart — so its FIRST look at the directory can land after EVERY step of the chain has
//! already fallen due, with nothing read in between.
//!
//! RULE: a reporting read materialises every step the clock has already made due, so that one
//! late first look reports the SETTLED stage — the whole chain in one pass, not one step per
//! look — and every operation that settled stage GATES is served from that look on, off the
//! directory's own state.
//!
//! Why the clock is SUPPLIED rather than waited for: the materialisation seam every reporting
//! operation of this service calls takes the instant it materialises FOR
//! (`state::ComAmazonawsDirectoryserviceDirectoryservice20150416State::advance_clock`), so a
//! look taken a whole day after the create is graded without this suite sleeping for one and
//! without any case depending on how fast the host runs. Everything else is the client's own
//! path: the create, the read and the gated calls are the modelled operations, over the wire.
//!
//! Neighbours, so no rule is pinned twice: `crate::stage_settles_at_a_clients_poll_cadence`
//! owns WHICH stage and WHICH instant a late look reports, `crate::directory_build_stages` owns
//! the refusals the two transient stages gate, `crate::conditional_forwarders` and
//! `crate::managed_ad_client_path` own the forwarder representation itself, and
//! `crate::documented_directory_client_walk` owns both ends of a client's poll at a fast
//! cadence (where each step materialises in a look of its own). What is this suite's own is the
//! JOIN: that a chain materialised in ONE pass leaves the gate OPEN, so the calls a client
//! makes straight after that single look are SERVED rather than refused as a directory that is
//! still being built. The address lists below vary the input the gated write carries rather
//! than re-owning the representation.

use std::time::{Duration, SystemTime};

use serde_json::json;

use crate::harness::{
    chain_runs_out, clock_reaches, creates, ok, service_with_its_store, string, STAGE_ACTIVE,
    AN_HOUR, A_DAY, WAITER_INTERVAL,
};

/// The modelled error a password reset for an account the directory does not hold is refused
/// with (`smithy_query(query="operation",operation="ResetUserPassword")` lists it beside
/// `DirectoryUnavailableException`, the one a directory still being built is refused with).
/// Reading THIS one back is what proves the stage gate was open: the call got past the stage
/// and as far as the directory's own accounts.
const USER_NOT_FOUND: &str = "UserDoesNotExistException";

/// The slack the look instant below is computed with: the create's own instant is read from
/// this suite's clock just BEFORE the call, so the record's steps fall due a few microseconds
/// later than the offsets here count from. A tenth of a second covers that and stays far
/// inside every span of the chain, so no case is turned into another case by it.
const CLOCK_SLACK: Duration = Duration::from_millis(100);

/// One row of the table: when the client's FIRST look at the directory lands, and the address
/// list the forwarder it then configures carries.
struct Row {
    case: &'static str,
    /// How long after the create that first look is taken.
    after: Duration,
    /// The `DnsIpAddrs` the gated write submits — `DnsIpAddrs` is a plain list with no
    /// `@uniqueItems`, so its order and its repetitions are part of the representation.
    addresses: Vec<&'static str>,
}

/// The looks the rule is graded over: one taken as soon as the whole chain has fallen due, one
/// at the interval a client's waiter looks again at, and two taken long after everything was
/// due — each configuring a forwarder whose address list differs in length, order and whether
/// it repeats an address.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a first look as soon as the whole chain has fallen due",
            after: chain_runs_out(),
            addresses: vec!["198.51.100.11", "198.51.100.5", "198.51.100.200"],
        },
        Row {
            case: "a first look one waiter interval after the create",
            after: WAITER_INTERVAL,
            addresses: vec!["203.0.113.7"],
        },
        Row {
            case: "a first look an hour after the create",
            after: AN_HOUR,
            addresses: vec!["10.0.0.9", "10.0.0.8", "10.0.0.7"],
        },
        Row {
            case: "a first look a day after the create",
            after: A_DAY,
            addresses: vec!["192.0.2.5", "192.0.2.1", "192.0.2.5", "192.0.2.1"],
        },
    ]
}

/// RULE (above): the first reporting read taken after the whole chain a create owes has fallen
/// due reports the settled stage, and every call that stage gates is served from it.
///
/// The rows differ along what the rule generalises over: how long after the create the client's
/// first look lands (as the chain runs out, one waiter interval, an hour, a day), which create
/// answered the directory early (two directory types), and the address list the gated write
/// submits (one, three and four addresses; out of sorted order, descending, and repeating one).
#[tokio::test]
async fn a_late_first_look_reports_the_settled_stage_and_serves_what_it_gates() {
    for (index, row) in rows().into_iter().enumerate() {
        for (kind, operation, body) in creates(&format!("gate{index}.sim2real.test")) {
            let case = &format!("{kind}, {}", row.case);
            let (router, engine) = service_with_its_store();

            // The create's own instant, read just before the call: every look of this row is an
            // offset from it, so the case states a cadence rather than a clock reading.
            let created_at = SystemTime::now();
            let answered = ok(&router, operation, body, case).await;
            let directory_id = string(&answered, "DirectoryId", case);

            // The client's FIRST look at the directory — nothing has read it since the create,
            // so every step of the chain falls due before this one read.
            clock_reaches(&engine, created_at + row.after + CLOCK_SLACK);
            let described = ok(
                &router,
                "DescribeDirectories",
                json!({ "DirectoryIds": [&directory_id] }),
                case,
            )
            .await;
            let page = described["DirectoryDescriptions"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            assert_eq!(
                page.len(),
                1,
                "case {case:?}: expected the read filtered by {directory_id} to report the one \
                 directory it names, got {described}"
            );
            assert_eq!(
                page[0]["Stage"],
                json!(STAGE_ACTIVE),
                "case {case:?}: expected the first look taken {:?} after the create to report \
                 the stage the chain settles on, got {}",
                row.after,
                page[0]
            );

            // WHAT THAT STAGE GATES, from the very same look: the forwarder write is SERVED,
            // with the empty result body the operation models...
            let remote_domain = format!("remote{index}.example.com");
            let served = ok(
                &router,
                "CreateConditionalForwarder",
                json!({
                    "DirectoryId": &directory_id,
                    "RemoteDomainName": &remote_domain,
                    "DnsIpAddrs": row.addresses,
                }),
                case,
            )
            .await;
            assert_eq!(
                served,
                json!({}),
                "case {case:?}: expected the gated write to answer an empty result body, got \
                 {served}"
            );

            // ...and the representation it round-trips is the one the request sent: the
            // submitted order, element for element, repetitions and all.
            let reported = ok(
                &router,
                "DescribeConditionalForwarders",
                json!({ "DirectoryId": &directory_id, "RemoteDomainNames": [&remote_domain] }),
                case,
            )
            .await;
            let forwarders = reported["ConditionalForwarders"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            assert_eq!(
                forwarders.len(),
                1,
                "case {case:?}: expected exactly the one forwarder the filter names, got \
                 {reported}"
            );
            assert_eq!(
                forwarders[0]["RemoteDomainName"],
                json!(&remote_domain),
                "case {case:?}: expected the submitted remote domain to be echoed, got {reported}"
            );
            assert_eq!(
                forwarders[0]["DnsIpAddrs"],
                json!(row.addresses),
                "case {case:?}: expected {:?} element for element in the submitted order, got \
                 {reported}",
                row.addresses
            );

            // And a gated call whose subject the directory does not hold gets as far as the
            // directory's own accounts: the account is what is refused, not the directory's
            // readiness.
            let unknown = "no-such-account";
            let (status, refused) = crate::harness::call(
                &router,
                "ResetUserPassword",
                json!({
                    "DirectoryId": &directory_id,
                    "UserName": unknown,
                    "NewPassword": "Sim2Real-Pw2!",
                }),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected an account the directory does not hold to be refused, \
                 got {status} with {refused}"
            );
            assert!(
                refused["__type"]
                    .as_str()
                    .is_some_and(|named| named.contains(USER_NOT_FOUND)),
                "case {case:?}: expected {USER_NOT_FOUND} once the gate is open, got {refused}"
            );
            assert!(
                refused["Message"]
                    .as_str()
                    .is_some_and(|message| message.contains(unknown)),
                "case {case:?}: expected the refusal to name the account the request asked for, \
                 got {refused}"
            );
        }
    }
}
