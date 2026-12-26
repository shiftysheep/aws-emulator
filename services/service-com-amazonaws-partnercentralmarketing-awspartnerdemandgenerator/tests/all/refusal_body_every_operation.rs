// SPDX-License-Identifier: CC0-1.0

//! THE RULE, over EVERY operation this service binds rather than the handful any one
//! recording called: the three members of `ValidationException` are a fact of the EXCEPTION
//! SHAPE, not of the operation a refused request happened to name, so every operation states
//! all three — `Message`, `Reason` and `FieldList` — whenever it refuses a request at the
//! boundary.
//!
//! `constraint_refusal_body.rs` owns the words of one clause and the order of several;
//! this suite asserts only what must hold for every operation alike, so it needs no
//! per-operation expectation:
//!
//! * the refusal is HTTP 400 carrying the modelled `ValidationException`;
//! * `Reason` is a value of the modelled `ValidationExceptionReason`, and for a refusal
//!   attributable to the request's own members it is `FIELD_VALIDATION_FAILED`;
//! * `FieldList` is present and carries an entry per failing member — "Every field that
//!   failed, not just the first" — each naming a member and the requirement it broke, with
//!   a `Code` only from the modelled `ValidationExceptionFieldCode` set;
//! * `Message` is the envelope over exactly those entries: the count agrees with the number
//!   of entries, and each entry's member and requirement appear in it as one clause, so a
//!   client that parses `Message` and a client that reads `FieldList` are told the same
//!   thing.
//!
//! The request each row sends is a body naming NONE of the members its operation's input
//! shape requires — every operation of this service declares at least one `@required`
//! member — which is the one refusal every operation can be asked for without knowing
//! anything else about its shape.

use service_com_amazonaws_partnercentralmarketing_awspartnerdemandgenerator::ops::types::{
    VALIDATION_EXCEPTION_FIELD_CODE_VALUES, VALIDATION_EXCEPTION_REASON_VALUES,
};

use crate::campaign_lifecycle::Emulator;
use crate::constraint_refusal_body::{envelope_head, refused, REASON_FIELD_VALIDATION_FAILED};

/// Every operation this service binds, from the crate's own contract (`OPERATIONS.md`, one
/// `##` section per operation, which is the service shape's bound operation set:
/// `smithy_query(query="list_operations")`). A new operation belongs in this list, and a
/// list that drifts from the model is what this suite is here to catch.
const OPERATIONS: [&str; 23] = [
    "BatchCreateCampaignAsset",
    "CreateCampaign",
    "CreateSocialConnectionAuthorizationUrl",
    "DeactivateCampaignAsset",
    "DeleteCampaign",
    "DeleteCampaignAsset",
    "DeleteSocialConnection",
    "GetCampaign",
    "GetCampaignAsset",
    "GetCampaignAssetActivationTask",
    "GetCampaignAssetExportTask",
    "GetCampaignTemplate",
    "ListCampaignAssets",
    "ListCampaigns",
    "ListSocialConnections",
    "ListTagsForResource",
    "SearchCampaignTemplates",
    "StartCampaignAssetActivationTask",
    "StartCampaignAssetExportTask",
    "TagResource",
    "UntagResource",
    "UpdateCampaign",
    "UpdateCampaignAsset",
];

/// A request body carrying no member at all: the `rpcv2Cbor` encoding of an empty map,
/// which is a well-formed body of every input shape's own type and names none of the
/// members that shape requires.
const EMPTY_BODY: [u8; 1] = [0xa0];

/// RULE: every operation answers a boundary refusal with all three members of the modelled
/// `ValidationException`, and its `Message` states exactly the entries its `FieldList`
/// carries.
#[tokio::test]
async fn every_operation_states_message_reason_and_field_list() {
    let emulator = Emulator::new();
    assert!(
        VALIDATION_EXCEPTION_REASON_VALUES.contains(&REASON_FIELD_VALIDATION_FAILED),
        "{REASON_FIELD_VALIDATION_FAILED:?} is not a value the modelled \
         ValidationExceptionReason declares ({VALIDATION_EXCEPTION_REASON_VALUES:?})"
    );
    for operation in OPERATIONS {
        let case = format!("{operation} refusing a request naming none of its members");
        let case = case.as_str();
        let answered = emulator.post(operation, EMPTY_BODY.to_vec()).await;
        let exception = refused(case, &answered);

        assert_eq!(
            exception.reason.as_deref(),
            Some(REASON_FIELD_VALIDATION_FAILED),
            "case {case:?}: expected the reason {REASON_FIELD_VALIDATION_FAILED:?}, got {:?}",
            exception.reason
        );

        let fields = exception.field_list.as_deref().unwrap_or_else(|| {
            panic!(
                "case {case:?}: the body carries no modelled FieldList member: {}",
                answered.render()
            )
        });
        assert!(
            !fields.is_empty(),
            "case {case:?}: expected an entry per failing member, got {fields:?}"
        );
        assert!(
            exception.message.starts_with(&envelope_head(fields.len())),
            "case {case:?}: expected the envelope over {} entries, got {:?}",
            fields.len(),
            exception.message
        );
        for field in fields {
            assert!(
                !field.name.is_empty() && !field.message.is_empty(),
                "case {case:?}: an entry must name the member and the requirement, got \
                 {field:?}"
            );
            // The clause the same failure contributes to `Message`. An ABSENT member is
            // stated with the `null` the request's own shape reports in place of a value,
            // so the member and the requirement — not the whole sentence — are what both
            // readings share.
            let clause = format!(
                "at '{}' failed to satisfy constraint: {}",
                field.name, field.message
            );
            assert!(
                exception.message.contains(&clause),
                "case {case:?}: expected the clause {clause:?} in {:?}",
                exception.message
            );
            if let Some(code) = field.code.as_deref() {
                assert!(
                    VALIDATION_EXCEPTION_FIELD_CODE_VALUES.contains(&code),
                    "case {case:?}: {code:?} is not a value the modelled \
                     ValidationExceptionFieldCode declares \
                     ({VALIDATION_EXCEPTION_FIELD_CODE_VALUES:?})"
                );
            }
        }
    }
}
