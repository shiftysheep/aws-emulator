// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for a pagination token the request CARRIED but left EMPTY on the two SMS
//! listings, driven over the wire through the router the emulator serves in production.
//!
//! The RULE asserted here: the SMS listings SNS fronts read their `NextToken` as a parameter
//! value of their own rather than as a cursor that may be absent, so a value of no characters
//! is an empty parameter value they refuse HTTP 400 before any page is cut — where the
//! listings this service serves itself read the same value as the request having named no page
//! and answer their first page (`empty_next_token_is_the_first_page.rs` holds that side, and
//! the controls below keep it asserted from here too). Each listing states the refusal in the
//! error its own model declares for an unusable parameter:
//! `smithy_query(query="operation", operation="ListSMSSandboxPhoneNumbers")` declares
//! `InvalidParameterException` (awsQuery `InvalidParameter`, HTTP 400) and
//! `smithy_query(query="operation", operation="ListOriginationNumbers")` declares
//! `ValidationException` (awsQuery `ValidationException`, HTTP 400) beside it.
//!
//! The rows differ along what the rule generalises over: WHICH SMS listing the empty token
//! arrives at, how many records the account holds (none, one, more than one — so the refusal
//! does not depend on whether a page would have reported anything), and the page SIZE asked
//! for (none, one, and each listing's published maximum). The controls keep the member itself
//! working: a call with no token at all, and a token the listing DID mint, are both served,
//! and the listings of the other planes still read an empty token as their first page.

use std::time::{Duration, SystemTime};

use service_com_amazonaws_sns_amazonsimplenotificationservice::state::listing_continuation::{
    sms_null_empty_or_invalid_refusal, SMS_NEXT_TOKEN_ARGUMENT,
};
use service_com_amazonaws_sns_amazonsimplenotificationservice::state::{
    sms_origination, OriginationNumberRecord, SandboxPhoneNumberRecord, INVALID_NEXT_TOKEN_REFUSAL,
    SANDBOX_NUMBER_PENDING,
};

use super::topics_subscriptions_publish::{Answer, Sns};

/// The member every listing here carries its pagination token in on the wire.
const MEMBER: &str = "NextToken";

/// One SMS listing of the table: the action, the awsQuery code its refusal of an empty token
/// carries, the whole sentence it states, and the largest page it serves — `MaxResults`'
/// published maximum (`smithy_query(query="shape", shape="MaxItems")` reports `range {min: 1,
/// max: 100}` for the sandbox listing and `MaxItemsListOriginationNumbers` `range {min: 1, max:
/// 30}` for the origination-number listing).
struct SmsListing {
    action: &'static str,
    code: &'static str,
    sentence: String,
    largest_page: &'static str,
}

/// The two listings an empty token is refused by.
fn sms_listings() -> Vec<SmsListing> {
    vec![
        SmsListing {
            action: "ListSMSSandboxPhoneNumbers",
            code: "InvalidParameter",
            sentence: sms_null_empty_or_invalid_refusal(&[SMS_NEXT_TOKEN_ARGUMENT]),
            largest_page: "100",
        },
        SmsListing {
            action: "ListOriginationNumbers",
            code: "ValidationException",
            sentence: INVALID_NEXT_TOKEN_REFUSAL.to_string(),
            largest_page: "30",
        },
    ]
}

/// Put `held` destination numbers in the account's SMS sandbox and `held` dedicated origination
/// numbers in its inventory, the way the sandbox registration and the out-of-band provisioning
/// write them, so both listings have the same number of records to report.
fn seed(sns: &Sns, held: usize) {
    let state = sns.state();
    let mut state = state.lock();
    for at in 0..held {
        let sandboxed = format!("+1206555{at:04}");
        state.sandbox_phone_numbers.insert(
            sandboxed.clone(),
            SandboxPhoneNumberRecord {
                phone_number: sandboxed,
                status: SANDBOX_NUMBER_PENDING.to_string(),
                one_time_password: format!("{at:06}"),
                created_at: SystemTime::UNIX_EPOCH + Duration::from_secs(at as u64 + 1),
            },
        );
        let origination = format!("+1800555{at:04}");
        state.origination_numbers.insert(
            origination.clone(),
            OriginationNumberRecord {
                phone_number: origination,
                status: "Active".to_string(),
                iso2_country_code: "US".to_string(),
                route_type: "Transactional".to_string(),
                number_capabilities: vec![sms_origination::SMS_CAPABILITY.to_string()],
                created_at: SystemTime::UNIX_EPOCH + Duration::from_secs(at as u64 + 1),
            },
        );
    }
}

/// The phone numbers a listing's page reported, in document order — both listings report one
/// `PhoneNumber` per entry.
fn reported(answer: &Answer) -> Vec<String> {
    answer.elements("PhoneNumber")
}

/// Every SMS listing refuses a `NextToken` the request carried and left empty, whatever the
/// account holds and whatever page size the request asks for.
#[tokio::test]
async fn an_empty_next_token_is_refused_by_every_sms_listing() {
    for (holding, held) in [
        ("no number at all", 0usize),
        ("one number", 1),
        ("more than one number", 3),
    ] {
        let sns = Sns::new();
        seed(&sns, held);

        for listing in sms_listings() {
            for (sizing, size) in [
                ("no MaxResults", None),
                ("a page of one", Some("1")),
                ("the largest page", Some(listing.largest_page)),
            ] {
                let case = format!("{holding} / {} / {sizing}", listing.action);
                let mut params: Vec<(&str, &str)> = vec![(MEMBER, "")];
                if let Some(size) = size {
                    params.push(("MaxResults", size));
                }
                let answer = sns.call(listing.action, &params).await;
                assert_eq!(
                    answer.status, 400,
                    "case {case:?}: expected HTTP 400, got {} / {}",
                    answer.status, answer.body
                );
                assert_eq!(
                    answer.code(),
                    listing.code,
                    "case {case:?}: expected the {} code, got {}",
                    listing.code,
                    answer.body
                );
                assert_eq!(
                    answer.element("Message").as_deref(),
                    Some(listing.sentence.as_str()),
                    "case {case:?}: expected {:?}, got {}",
                    listing.sentence,
                    answer.body
                );
                assert!(
                    reported(&answer).is_empty(),
                    "case {case:?}: a refused call serves no page, got {}",
                    answer.body
                );
            }

            // The control, and the proof the refusals consumed nothing: the same call with no
            // token at all is served, and reports every record the account holds.
            let case = format!("{holding} / {} / no token", listing.action);
            let served = sns.call(listing.action, &[]).await;
            assert_eq!(
                served.status, 200,
                "case {case:?}: expected HTTP 200, got {} / {}",
                served.status, served.body
            );
            assert_eq!(
                reported(&served).len(),
                held,
                "case {case:?}: expected {held} numbers, got {}",
                served.body
            );
        }
    }
}

/// The member itself still serves the listing: a token one of these listings DID mint walks on
/// from the page that handed it out, so only the empty VALUE is refused.
#[tokio::test]
async fn a_token_an_sms_listing_minted_still_walks_the_pages() {
    for listing in sms_listings() {
        let sns = Sns::new();
        seed(&sns, 2);

        let first = sns
            .call(listing.action, &[("MaxResults", "1")])
            .await;
        assert_eq!(
            first.status, 200,
            "case {}: the first page expected HTTP 200, got {} / {}",
            listing.action, first.status, first.body
        );
        let token = first.element(MEMBER).unwrap_or_else(|| {
            panic!(
                "case {}: a page with a number still to come must carry a {MEMBER}, got {}",
                listing.action, first.body
            )
        });
        let second = sns
            .call(listing.action, &[("MaxResults", "1"), (MEMBER, &token)])
            .await;
        assert_eq!(
            second.status, 200,
            "case {}: the page after the first expected HTTP 200, got {} / {}",
            listing.action, second.status, second.body
        );
        let walked = [reported(&first), reported(&second)].concat();
        assert_eq!(
            walked.len(),
            2,
            "case {}: the walk must report both numbers once, got {walked:?}",
            listing.action
        );
        assert_ne!(
            walked[0], walked[1],
            "case {}: the pages must not report one number twice, got {walked:?}",
            listing.action
        );
    }
}

/// The CONTROL from the other side: the listings this service serves itself — one of the
/// notification plane, the mobile push listing, and the opted-out-number listing that is the
/// SMS listings' nearest neighbour — still read an empty token as their first page, so the
/// refusal is confined to the two listings that own it.
#[tokio::test]
async fn the_listings_of_the_other_planes_still_read_an_empty_token_as_the_first_page() {
    let sns = Sns::new();
    let topic = sns.topic("empty-token-control").await;
    seed(&sns, 2);

    // `(action, the member it carries its token in, the element its page reports one record
    // per)`: `ListPhoneNumbersOptedOut` names its token `nextToken`
    // (`smithy_query(query="operation", operation="ListPhoneNumbersOptedOut")`), the others
    // `NextToken`.
    for (action, member, element) in [
        ("ListTopics", MEMBER, "TopicArn"),
        ("ListPlatformApplications", MEMBER, "PlatformApplicationArn"),
        ("ListPhoneNumbersOptedOut", "nextToken", "member"),
    ] {
        let absent = sns.call(action, &[]).await;
        assert_eq!(
            absent.status, 200,
            "case {action:?} with no token: expected HTTP 200, got {} / {}",
            absent.status, absent.body
        );
        let empty = sns.call(action, &[(member, "")]).await;
        assert_eq!(
            empty.status, 200,
            "case {action:?} with an empty token: expected HTTP 200, got {} / {}",
            empty.status, empty.body
        );
        assert_eq!(
            empty.elements(element),
            absent.elements(element),
            "case {action:?}: an empty token must answer the first page, got {}",
            empty.body
        );
        if action == "ListTopics" {
            // The first page is a page of what the account HOLDS, not an empty one: the
            // empty token named no cursor, it did not cut the listing short.
            assert_eq!(
                empty.elements(element),
                vec![topic.clone()],
                "case {action:?}: expected the account's topic on the page, got {}",
                empty.body
            );
        }
    }
}
