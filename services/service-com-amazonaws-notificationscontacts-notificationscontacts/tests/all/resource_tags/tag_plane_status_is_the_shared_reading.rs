// SPDX-License-Identifier: CC0-1.0

//! The tag plane's not-found refusal read against the SHARED class whole, status included.
//!
//! The rule under test: each of the three values the tag plane's not-found refusal states —
//! the frontend's own error code and fixed sentence, and the status this service's frontend
//! answers that class in — is written ONCE, in the workspace's one reading of that class
//! (`service_common::tagging_refusal`, the value `TaggingRefusal::not_found()` hands back
//! whole), so this crate spells none of them a second time and cannot drift from the other
//! services the same frontend fronts. WHICH status a frontend answers the class in stays the
//! serving service's to state; what this suite reads is that the one this service answers is
//! the value that reading carries.
//!
//! The sibling `shared_tagging_vocabulary` suite reads the same refusal through THIS crate's
//! exported constants; this one reads it through the shared class itself, which is the side
//! of the comparison that used to be missing for the status. Both sides must answer the same
//! bytes, which is what makes the two readings one.
//!
//! A child module of the `resource_tags` suite rather than a suite of its own, so it drives
//! the same request builders the rest of the tag plane's coverage drives. The `#[path]` in
//! the parent is what points it into `tests/all/resource_tags/`.
//!
//! The table spans what the rule generalises over: which of the three ARN-addressed tag
//! operations answers the refusal — all three go through the crate's one assembler, which is
//! where the status used to be stated a second time — crossed with the ways a well-formed ARN
//! of the modelled form can resolve to no email contact.

use serde_json::Value;
use service_com_amazonaws_notificationscontacts_notificationscontacts::state::{
    TAGGING_NOT_FOUND_CODE, TAGGING_NOT_FOUND_STATUS,
};
use service_common::tagging_refusal::{TaggingRefusal, TAG_NOT_FOUND_MESSAGE};

use crate::email_contacts::{
    create_ok, delete, emulator, error_code, unknown_arn, Emulator, ACCOUNT,
};
use crate::resource_tag_writes::{tag, untag};
use crate::resource_tags::{create_tagged, list_tags, pair, tag_map, tags_ok};

/// Which operation a row drives. Named here rather than imported, so this suite states the
/// set it covers itself.
#[derive(Clone, Copy, Debug)]
enum TagCall {
    List,
    Tag,
    Untag,
}

/// Every ARN-addressed tag operation of this service: all three resolve the ARN through the
/// one assembler whose status this rule is about.
const EVERY_TAG_CALL: [TagCall; 3] = [TagCall::List, TagCall::Tag, TagCall::Untag];

impl TagCall {
    /// The operation's name, for the case label of every assertion.
    fn name(self) -> &'static str {
        match self {
            Self::List => "ListTagsForResource",
            Self::Tag => "TagResource",
            Self::Untag => "UntagResource",
        }
    }

    /// Drive this operation against `arn` over the wire, with a request every modelled
    /// constraint admits so the only thing that can refuse it is the ARN lookup.
    async fn drive(self, em: &Emulator, arn: &str) -> (u16, Value) {
        match self {
            Self::List => list_tags(em, arn).await,
            Self::Tag => tag(em, arn, &tag_map([pair("team", "infra")])).await,
            Self::Untag => untag(em, arn, &["team".to_string()]).await,
        }
    }
}

/// The members a refusal body carries, leaving out the `__type` the wire identifies the
/// class by (which the test harness lifts out of the error-type header).
fn stated_members(body: &Value) -> Vec<String> {
    let object = body
        .as_object()
        .unwrap_or_else(|| panic!("a refusal body is an object, got {body:?}"));
    let mut names: Vec<String> = object
        .keys()
        .filter(|name| name.as_str() != "__type")
        .cloned()
        .collect();
    names.sort();
    names
}

/// The sentence a refusal body states.
fn message(body: &Value) -> &str {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("a refusal carries a message, got {body:?}"))
}

/// Every tag operation answers an ARN that resolves to no contact with the shared class
/// whole: the status, the code and the fixed sentence that class states, and that one
/// `message` member and nothing else.
#[tokio::test]
async fn every_tag_operation_answers_the_shared_not_found_class_whole() {
    let em = emulator();

    // The refusal as the shared reading hands it back, which is where the expected status
    // and code come from here — not from a literal and not from this crate's constants.
    let expected = TaggingRefusal::not_found();

    let held_tags = tag_map([pair("team", "infra"), pair("env", "prod")]);
    let held = create_tagged(&em, "held", Some(&held_tags)).await;

    let removed = create_ok(&em, "removed", "removed@example.com").await;
    let (deleted_status, deleted_body) = delete(&em, &removed).await;
    assert_eq!(
        deleted_status, 200,
        "deleting the contact a row addresses must succeed, got {deleted_status} / \
         {deleted_body:?}"
    );

    // Rows differ along why a well-formed ARN of this service's modelled form resolves to
    // nothing: an id nothing minted, an id of digits only, a stored contact's ARN under
    // another account, and a contact that was created and then deleted.
    let rows: Vec<(&str, String)> = vec![
        ("an id nothing ever minted", unknown_arn('z')),
        ("an id of digits only", unknown_arn('7')),
        (
            "a stored contact's arn under another account",
            held.replace(ACCOUNT, "210987654321"),
        ),
        ("a contact that was created and then deleted", removed),
    ];

    for (what, arn) in &rows {
        for call in EVERY_TAG_CALL {
            let case = format!("{}: {what}", call.name());
            let (status, body) = call.drive(&em, arn).await;
            assert_eq!(
                status,
                expected.http_status(),
                "case {case:?}: the shared class is answered at {}, got {status} / {body:?}",
                expected.http_status()
            );
            assert_eq!(
                error_code(&body),
                expected.error_code(),
                "case {case:?}: expected the shared class {}, got {body:?}",
                expected.error_code()
            );
            let stated = message(&body);
            assert_eq!(
                stated, TAG_NOT_FOUND_MESSAGE,
                "case {case:?}: expected the class's fixed sentence \
                 {TAG_NOT_FOUND_MESSAGE:?}, got {stated:?}"
            );
            let members = stated_members(&body);
            assert_eq!(
                members,
                vec!["message".to_string()],
                "case {case:?}: the class carries its sentence as its one member, got \
                 {members:?} in {body:?}"
            );
        }
    }

    // Nothing a refusal touched reached the store.
    let got = tags_ok(&em, &held).await;
    assert_eq!(
        got, held_tags,
        "case \"after the refusals\": a refused tag call must change nothing, got {got:?}"
    );
}

/// The crate answers that class through the shared reading: the code and the status the tag
/// plane carries are the values the class value itself holds, so neither is a second spelling
/// that could drift from it.
#[test]
fn the_crate_states_the_whole_class_through_the_shared_reading() {
    let expected = TaggingRefusal::not_found();

    assert_eq!(
        TAGGING_NOT_FOUND_STATUS,
        expected.http_status(),
        "the status must be the one the shared class itself carries, got \
         {TAGGING_NOT_FOUND_STATUS} against {}",
        expected.http_status()
    );
    assert_eq!(
        TAGGING_NOT_FOUND_CODE,
        expected.error_code(),
        "the code must be the one the shared class itself carries, got \
         {TAGGING_NOT_FOUND_CODE:?} against {:?}",
        expected.error_code()
    );
}
