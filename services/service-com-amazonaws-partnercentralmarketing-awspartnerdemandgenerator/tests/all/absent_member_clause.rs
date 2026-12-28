// SPDX-License-Identifier: CC0-1.0

//! How a refusal states a member the request did NOT carry.
//!
//! THE RULE, over every operation and every depth rather than the one nested member a
//! recording happened to omit: a clause of this service names the member and the
//! requirement and carries NO VALUE HALF — neither the value a present member submitted nor
//! the `null` written in place of the value of a member the request never carried. So a
//! `@required` member that is absent is stated exactly the way every other member is,
//! `Value at '<Member>' failed to satisfy constraint: Member must not be null`, with the
//! member named as the REQUEST names it at whatever depth it sits
//! (`ValidationExceptionField$Name`: "The member of the request that failed, as the request
//! names it"), and `Message` and the `FieldList` entry state the same requirement.
//!
//! The rows span what the rule generalises over: WHICH HALF the framework wrote (the `null`
//! of an absent member and the value of a present one), the DEPTH the missing member sits at
//! (a top-level member, a member of a nested structure, a member of a structure inside a
//! list), the TYPE of the absent member (an enumerated type, a string, a list) and the
//! operation the request named. Every member asserted here is `@required` per
//! `smithy_query(query="operation",operation="GetCampaign,TagResource,ListCampaigns,\
//! BatchCreateCampaignAsset")` and
//! `smithy_query(query="shape",shape="CampaignSort,BatchCreateCampaignAssetEntry")`.
//!
//! A request with a member left out is not a value of the operation's input shape, so each
//! row sends the body it means: the `rpcv2Cbor` map naming only the members that request
//! carries.

use ciborium::value::Value as CborValue;

use crate::campaign_lifecycle::{expected_arn, Emulator, CATALOG};
use crate::constraint_refusal_body::{envelope_head, refused, Field};

/// The requirement a member that has to be there but was not states, as the shared AWS
/// rendering words it.
const PRESENT: &str = "Member must not be null";

/// A well-formed `CampaignIdentifier`, so a row about ANOTHER member of the same request
/// carries no second violation.
const WELL_FORMED_CAMPAIGN: &str = "camp-A1b2C3d4E5f6G";

/// A `CampaignIdentifier` inside its `@length` bounds (18 characters) but outside its
/// `@pattern`, so the row about a member the request DOES carry states exactly one
/// requirement.
const OFF_PATTERN_CAMPAIGN: &str = "camp-A1b2C3d4E5f6!";

/// One refused request and the clause it must be answered with.
struct Row {
    case: &'static str,
    /// The operation's own name, as the wire routes it.
    operation: &'static str,
    /// The request body, as the wire carries it.
    body: Vec<u8>,
    /// The member as the request names it, which the clause and the field entry both name.
    member: &'static str,
    /// What that member had to satisfy.
    requirement: String,
    /// The `ValidationExceptionFieldCode` naming the class it broke, and `None` for a class
    /// the model declares no code for — a member that was not there is named by none of
    /// them.
    code: Option<&'static str>,
    /// The value the request submitted for that member, which the answer must not carry;
    /// `None` for a member the request left out, whose value half is the framework's
    /// `null`.
    submitted: Option<&'static str>,
}

/// One `rpcv2Cbor` request body naming exactly `members` — the body a caller that leaves a
/// `@required` member out actually sends.
fn encoded(members: Vec<(&str, CborValue)>) -> Vec<u8> {
    let map = CborValue::Map(
        members
            .into_iter()
            .map(|(name, value)| (text(name), value))
            .collect(),
    );
    let mut body = Vec::new();
    ciborium::into_writer(&map, &mut body).expect("a serializable request body");
    body
}

/// One CBOR text value.
fn text(value: &str) -> CborValue {
    CborValue::Text(value.to_string())
}

/// The clause one violation is stated with: the member as the request names it, the
/// requirement, and no value either side of them.
fn clause(member: &str, requirement: &str) -> String {
    format!("Value at '{member}' failed to satisfy constraint: {requirement}")
}

/// RULE: a clause names the member and the requirement alone, so a `@required` member the
/// request never carried is stated without the `null` the framework writes for it, at
/// whatever depth it sits.
#[tokio::test]
async fn a_clause_states_no_value_half_for_a_member_the_request_omits() {
    let emulator = Emulator::new();
    let arn = expected_arn(CATALOG, WELL_FORMED_CAMPAIGN);
    let rows: Vec<Row> = vec![
        Row {
            case: "a top-level enumerated member the request leaves out",
            operation: "GetCampaign",
            body: encoded(vec![(
                "CampaignIdentifier",
                text(WELL_FORMED_CAMPAIGN),
            )]),
            member: "Catalog",
            requirement: PRESENT.to_string(),
            code: None,
            submitted: None,
        },
        Row {
            case: "a top-level list member the request leaves out",
            operation: "TagResource",
            body: encoded(vec![("ResourceArn", text(&arn))]),
            member: "Tags",
            requirement: PRESENT.to_string(),
            code: None,
            submitted: None,
        },
        Row {
            case: "a member of a nested structure the request leaves out",
            operation: "ListCampaigns",
            body: encoded(vec![
                ("Catalog", text(CATALOG)),
                (
                    "Sort",
                    CborValue::Map(vec![(text("SortOrder"), text("ASCENDING"))]),
                ),
            ]),
            member: "Sort.SortBy",
            requirement: PRESENT.to_string(),
            code: None,
            submitted: None,
        },
        Row {
            case: "the other member of that nested structure left out",
            operation: "ListCampaigns",
            body: encoded(vec![
                ("Catalog", text(CATALOG)),
                (
                    "Sort",
                    CborValue::Map(vec![(text("SortBy"), text("NAME"))]),
                ),
            ]),
            member: "Sort.SortOrder",
            requirement: PRESENT.to_string(),
            code: None,
            submitted: None,
        },
        Row {
            case: "a member of a structure inside a list the request leaves out",
            operation: "BatchCreateCampaignAsset",
            body: encoded(vec![
                ("Catalog", text(CATALOG)),
                ("CampaignIdentifier", text(WELL_FORMED_CAMPAIGN)),
                ("Entries", CborValue::Array(vec![CborValue::Map(Vec::new())])),
            ]),
            member: "Entries.1.Member.SourceAssetTemplateIdentifier",
            requirement: PRESENT.to_string(),
            code: None,
            submitted: None,
        },
        Row {
            // The other half the framework writes: a member the request DOES carry, whose
            // submitted value the clause withholds the same way.
            case: "a member the request carries, outside its expression",
            operation: "GetCampaign",
            body: encoded(vec![
                ("Catalog", text(CATALOG)),
                ("CampaignIdentifier", text(OFF_PATTERN_CAMPAIGN)),
            ]),
            member: "CampaignIdentifier",
            requirement: "Member must satisfy regular expression pattern: \
                          (arn:[a-z-]+:partnercentral:[a-z0-9-]+:[0-9]{12}:catalog/\
                          [A-Za-z]+/campaign/)?camp-[A-Za-z0-9]{13}"
                .to_string(),
            code: Some("PATTERN_MISMATCH"),
            submitted: Some(OFF_PATTERN_CAMPAIGN),
        },
    ];

    for row in rows {
        let case = row.case;
        let answered = emulator.post(row.operation, row.body.clone()).await;
        let exception = refused(case, &answered);

        assert_eq!(
            exception.message,
            format!("{}{}", envelope_head(1), clause(row.member, &row.requirement)),
            "case {case:?}: expected the clause for {:?}, got {:?}",
            row.member,
            exception.message
        );
        assert_eq!(
            exception.field_list,
            Some(vec![Field {
                name: row.member.to_string(),
                message: row.requirement.clone(),
                code: row.code.map(str::to_string),
            }]),
            "case {case:?}: expected one entry naming {:?}, got {:?}",
            row.member,
            exception.field_list
        );
        // No value half anywhere in the answered body, whichever half the framework wrote
        // for this violation.
        assert!(
            !answered.mentions("Value null"),
            "case {case:?}: expected no value half, got {}",
            answered.render()
        );
        if let Some(submitted) = row.submitted {
            assert!(
                !answered.mentions(submitted),
                "case {case:?}: expected the submitted value to be withheld, got {}",
                answered.render()
            );
        }
    }
}
