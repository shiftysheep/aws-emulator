// SPDX-License-Identifier: CC0-1.0

//! Which class of refusal a bad value bound to the REQUEST LINE earns from this
//! service, end to end over the production router: a value that never BECAME a
//! value against one that was read and then broke a rule.
//!
//! The rule under test: a value a request binds to the request line that cannot
//! be READ as the type its member's documentation states — a query parameter the
//! model types as a string and the member documents as a Boolean — is refused
//! HTTP 400 with the sentence naming the value sent and the type it could not
//! become, in the class the OPERATION that answers it refuses it in: the
//! protocol's own `SerializationException` where the reading layer converts the
//! member (`ListMembers`), and this service's modelled `ValidationException`
//! where the operation reads the member itself (`DeleteAllowList`). A value that
//! WAS read and then broke a rule its documentation states — an id outside its
//! grammar, a page size past the ceiling its operation documents — keeps the
//! modelled `ValidationException` and the constraint clause in the lowercase
//! `message`.
//!
//! Both halves are settled before anything about this account's Macie state is
//! consulted, so every case runs against an emulator with no session and against
//! one where Macie is enabled, and both must answer the same refusal. The
//! companion assertion is what makes the class observable: each of the two words
//! a Boolean is spelled in, in any case, is never answered in either class.
//!
//! The members documented as Booleans are the catalog this suite is written
//! against: `ListMembersRequest$onlyAssociated` ("To include all accounts, set
//! this value to false") and `DeleteAllowListRequest$ignoreJobChecks` ("To skip
//! these checks and delete the list, set this value to true"), both `__string`
//! and both bound to the query string —
//! `smithy_query(query="operation",operation="ListMembers,DeleteAllowList")`.

use smithy_server_runtime::MultiServiceRouter;

use super::macie_session_and_custom_data_identifiers::{
    call_reporting_error_type, emulator, enable_in, error_code, error_message,
};

/// The region every case signs for.
const REGION: &str = "us-west-2";

/// The error type the layer that reads a request refuses a value it could not
/// read with. Spelled out here rather than read from the crate, so this
/// expectation can fail.
const SERIALIZATION_EXCEPTION: &str = "SerializationException";

/// The modelled error a value that WAS read and then broke a rule earns.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// Values that spell neither of a Boolean's two words, as a caller sends them.
/// They differ along what the rule generalises over: a word, a digit of either
/// value, a near-synonym of either word, nothing at all, and two words at once.
const NOT_BOOLEANS: [(&str, &str); 8] = [
    ("a word that is neither", "sometimes"),
    ("another such word", "maybe"),
    ("the digit a true is written as elsewhere", "1"),
    ("the digit a false is written as elsewhere", "0"),
    ("a near-synonym of true", "yes"),
    ("a near-synonym of false", "no"),
    ("nothing at all", ""),
    ("both words at once", "true,false"),
];

/// Both words a Boolean is spelled in, in the cases a caller sends them in —
/// case is not part of the spelling.
const BOOLEANS: [&str; 6] = ["true", "false", "TRUE", "FALSE", "True", "False"];

/// One member documented as a Boolean: its name, the method of the operation
/// that binds it, the path that operation is bound to, the error type that
/// operation refuses an unreadable value with, and the body member the sentence
/// travels in there.
struct BooleanMember {
    name: &'static str,
    method: &'static str,
    path: &'static str,
    unreadable_code: &'static str,
    sentence_member: &'static str,
}

/// The two members of this service whose documentation states a Boolean, each
/// with the route that carries it — `GET /members` and
/// `DELETE /allow-lists/{id}`, as each operation's own `@http` binding spells
/// it. The id that route names is of the documented form (`^[a-z0-9]{22}$`,
/// from `GetAllowListResponse$id`), so such a case is refused for its query
/// value rather than for the id in its path.
const BOOLEAN_MEMBERS: [BooleanMember; 2] = [
    BooleanMember {
        name: "onlyAssociated",
        method: "GET",
        path: "/members",
        unreadable_code: SERIALIZATION_EXCEPTION,
        sentence_member: "Message",
    },
    BooleanMember {
        name: "ignoreJobChecks",
        method: "DELETE",
        path: "/allow-lists/zyxwvutsrq9876543210aa",
        unreadable_code: VALIDATION_EXCEPTION,
        sentence_member: "message",
    },
];

/// The URI a case sends: the member's own route with `value` bound to it.
fn uri_binding(member: &BooleanMember, value: &str) -> String {
    format!("{}?{}={value}", member.path, member.name)
}

/// The sentence a value that could not be read as a Boolean earns: the value as
/// sent and the type it could not become.
fn unreadable_sentence(value: &str) -> String {
    format!("'{value}' can not be converted to Boolean")
}

/// An emulator with Macie enabled in [`REGION`] when `enabled`, and with no
/// session at all when not.
async fn emulator_with_session(enabled: bool) -> MultiServiceRouter {
    let router = emulator();
    if enabled {
        enable_in(&router, REGION, "{}").await;
    }
    router
}

/// A query value the Boolean its member documents admits no reading of is
/// refused 400 with the sentence naming the value and the type it could not
/// become, in the class the operation that answers it refuses it in — whether or
/// not Macie is enabled in the region the request addresses.
#[tokio::test]
async fn an_unreadable_query_value_is_refused_in_its_operations_own_class() {
    for enabled in [false, true] {
        let router = emulator_with_session(enabled).await;
        for member in &BOOLEAN_MEMBERS {
            for (what, value) in NOT_BOOLEANS {
                let case = format!(
                    "{}={value:?} ({what}) with Macie enabled == {enabled}",
                    member.name
                );
                let uri = uri_binding(member, value);
                let (status, error_type, reply) =
                    call_reporting_error_type(&router, REGION, member.method, &uri, "").await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: a value that cannot be read must be refused 400, \
                     got {status} with {reply:?}"
                );
                let named = error_type.as_deref().unwrap_or_default();
                assert_eq!(
                    named, member.unreadable_code,
                    "case {case:?}: expected this operation's own error type, got {named:?}"
                );
                assert_eq!(
                    error_code(&reply),
                    member.unreadable_code,
                    "case {case:?}: the body must name the same shape as the header, \
                     got {reply:?}"
                );
                let expected = unreadable_sentence(value);
                let stated = reply[member.sentence_member].as_str().unwrap_or_default();
                assert_eq!(
                    stated, expected,
                    "case {case:?}: expected {expected:?}, got {stated:?} in {reply:?}"
                );
            }
        }
    }
}

/// A request-line value that READS and then breaks a rule its documentation
/// states keeps the modelled `ValidationException` and the constraint clause —
/// the half of the rule that makes the class above a discrimination rather than
/// one code for every bad request line.
#[tokio::test]
async fn a_value_that_reads_and_breaks_a_rule_keeps_the_modelled_class() {
    // (case, method, uri, the clause the member earns)
    let rows: [(&str, &str, String, String); 4] = [
        (
            "an allow list id outside its grammar",
            "GET",
            "/allow-lists/ABCDEFGHIJ0123456789ZZ".to_string(),
            "1 validation error detected: Value 'ABCDEFGHIJ0123456789ZZ' at 'id' failed to \
             satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{22}"
                .to_string(),
        ),
        (
            "a shorter id than one is spelled in",
            "DELETE",
            "/allow-lists/nosuchlist".to_string(),
            "1 validation error detected: Value 'nosuchlist' at 'id' failed to satisfy \
             constraint: Member must satisfy regular expression pattern: [a-z0-9]{22}"
                .to_string(),
        ),
        (
            "a page size one past the ceiling ListAllowLists documents",
            "GET",
            "/allow-lists?maxResults=11".to_string(),
            "1 validation error detected: Value '11' at 'maxResults' failed to satisfy \
             constraint: Member must have value less than or equal to 10"
                .to_string(),
        ),
        (
            "the largest page size the shared range still admits",
            "GET",
            "/allow-lists?maxResults=25".to_string(),
            "1 validation error detected: Value '25' at 'maxResults' failed to satisfy \
             constraint: Member must have value less than or equal to 10"
                .to_string(),
        ),
    ];

    for enabled in [false, true] {
        let router = emulator_with_session(enabled).await;
        for (what, method, uri, clause) in &rows {
            let case = format!("{what} with Macie enabled == {enabled}");
            let (status, error_type, reply) =
                call_reporting_error_type(&router, REGION, method, uri, "").await;
            assert_eq!(
                status, 400,
                "case {case:?}: a value that breaks a rule must be refused 400, \
                 got {status} with {reply:?}"
            );
            let named = error_type.as_deref().unwrap_or_default();
            assert_eq!(
                named, VALIDATION_EXCEPTION,
                "case {case:?}: a value that WAS read is a constraint refusal, got {named:?}"
            );
            let stated = error_message(&reply);
            assert_eq!(
                stated, clause,
                "case {case:?}: expected {clause:?}, got {stated:?}"
            );
        }
    }
}

/// Either word a Boolean is spelled in, in any case, is answered in neither
/// class: with no session the call is refused for the session instead, and with
/// Macie enabled it is not refused for its request line at all.
#[tokio::test]
async fn every_spelling_of_a_boolean_clears_both_classes() {
    for enabled in [false, true] {
        let router = emulator_with_session(enabled).await;
        for member in &BOOLEAN_MEMBERS {
            for value in BOOLEANS {
                let case = format!(
                    "{}={value:?} with Macie enabled == {enabled}",
                    member.name
                );
                let uri = uri_binding(member, value);
                let (status, _error_type, reply) =
                    call_reporting_error_type(&router, REGION, member.method, &uri, "").await;
                for refused in [SERIALIZATION_EXCEPTION, VALIDATION_EXCEPTION] {
                    assert_ne!(
                        error_code(&reply),
                        refused,
                        "case {case:?}: a Boolean's own spelling must not be refused as \
                         {refused}, got {status} with {reply:?}"
                    );
                }
                // The request line was read, so the call reached the handler: with
                // no session the gate refuses it 403, and with one it is answered
                // on what the region holds rather than on how it was spelled.
                assert_ne!(
                    status, 400,
                    "case {case:?}: a read request line must reach the handler, \
                     got {status} with {reply:?}"
                );
                if !enabled {
                    assert_eq!(
                        status, 403,
                        "case {case:?}: with no session the gate refuses the call, \
                         got {status} with {reply:?}"
                    );
                }
            }
        }
    }
}
