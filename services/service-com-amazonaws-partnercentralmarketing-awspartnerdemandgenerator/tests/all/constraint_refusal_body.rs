// SPDX-License-Identifier: CC0-1.0

//! The BODY a request refused by a MODELLED input constraint is answered with, over this
//! service's own `rpcv2Cbor` wire.
//!
//! THE RULE, over every operation and every constraint class rather than the three calls
//! the recordings happened to make: a value outside a constraint the model declares is
//! refused HTTP 400 `ValidationException`, whose `Message` is the AWS validation envelope
//! over one clause per violation —
//! `1 validation error detected: Value at '<member>' failed to satisfy constraint:
//! <requirement>` — in which
//!
//! * the member is named as the REQUEST names it, the model's own member name
//!   (`ValidationExceptionField$Name`: "The member of the request that failed, as the
//!   request names it: FieldValues for a template field value, Layout, EmailTarget,
//!   Identifier, and so on"), at whatever depth the violation sits;
//! * the value the caller submitted appears NOWHERE: the member and the requirement are
//!   the whole clause;
//! * a `@pattern` requirement quotes the expression without the `^`…`$` pair the model
//!   writes around it to make the match total;
//! * a member outside SEVERAL of its constraints at once contributes one entry per
//!   constraint, all naming that member, with its `@pattern` stated ahead of either
//!   `@length` bound in `FieldList` and in `Message` alike.
//!
//! The same refusal carries the other two members of the shape beside `Message`: `Reason`
//! (`FIELD_VALIDATION_FAILED`, the class of failure) and `FieldList`, "Every field that
//! failed, not just the first", each entry naming the member the same way, stating the
//! requirement it broke and carrying the `ValidationExceptionFieldCode` for that class —
//! where the model declares one. A numeric `@range` bound is named by none of the declared
//! codes (each one reports a length, an expression, a set of accepted values, or a file or
//! content condition), so such an entry carries `Name` and `Message` alone.
//!
//! Every pattern, bound and value set asserted here is read off the model
//! (`smithy_query(query="operation",operation="GetCampaignAssetExportTask,GetCampaignTemplate,\
//! ListCampaigns,StartCampaignAssetExportTask,DeactivateCampaignAsset,\
//! BatchCreateCampaignAsset,TagResource,CreateCampaign,GetCampaign,GetCampaignAsset,\
//! UpdateCampaign,DeleteCampaign,DeleteCampaignAsset,DeleteSocialConnection,\
//! ListTagsForResource,UntagResource")`), and the rows span the classes the rule
//! generalises over: `@pattern` on a top-level member and on one nested inside a list
//! element, an enumerated value set, both ends of a `@range`, and a `@length` floor.
//!
//! The rows also span the OPERATION a refused request named, because the three members are
//! a fact of the exception shape rather than of the operation: a read, a create, an update,
//! a delete and a tagging call each state the whole body. The same holds for a member whose
//! `@pattern` admits a bare id OR that resource's ARN, and for an identifier that is both
//! off its pattern and under its length floor, which is stated with both clauses.

use ciborium::value::Value as CborValue;

use service_com_amazonaws_partnercentralmarketing_awspartnerdemandgenerator::ops::types::{
    BatchCreateCampaignAssetEntry, BatchCreateCampaignAssetInput, DeactivateCampaignAssetInput,
    DeleteCampaignAssetInput, DeleteSocialConnectionInput, GetCampaignAssetExportTaskInput,
    GetCampaignAssetInput, GetCampaignTemplateInput, ListCampaignsInput, ListSocialConnectionsInput,
    ListTagsForResourceInput, SearchCampaignTemplatesInput, StartCampaignAssetExportTaskInput, Tag,
    TagResourceInput, UntagResourceInput, UpdateCampaignInput,
    BATCH_CREATE_CAMPAIGN_ASSET_INPUT_SCHEMA, DEACTIVATE_CAMPAIGN_ASSET_INPUT_SCHEMA,
    DELETE_CAMPAIGN_ASSET_INPUT_SCHEMA, DELETE_SOCIAL_CONNECTION_INPUT_SCHEMA,
    GET_CAMPAIGN_ASSET_EXPORT_TASK_INPUT_SCHEMA, GET_CAMPAIGN_ASSET_INPUT_SCHEMA,
    GET_CAMPAIGN_TEMPLATE_INPUT_SCHEMA, LIST_CAMPAIGNS_INPUT_SCHEMA,
    LIST_SOCIAL_CONNECTIONS_INPUT_SCHEMA, LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
    SEARCH_CAMPAIGN_TEMPLATES_INPUT_SCHEMA, START_CAMPAIGN_ASSET_EXPORT_TASK_INPUT_SCHEMA,
    TAG_RESOURCE_INPUT_SCHEMA, UNTAG_RESOURCE_INPUT_SCHEMA,
    VALIDATION_EXCEPTION_FIELD_CODE_VALUES, VALIDATION_EXCEPTION_REASON_VALUES,
};

use crate::campaign_lifecycle::{
    assert_envelope, create_input, created_id, effective_templates, expected_arn, Answer, Emulator,
    CATALOG,
};

/// The `ValidationExceptionReason` a refusal of the request's own members states — a value
/// of the modelled enum (asserted against the model-derived
/// `VALIDATION_EXCEPTION_REASON_VALUES` below).
pub(crate) const REASON_FIELD_VALIDATION_FAILED: &str = "FIELD_VALIDATION_FAILED";

/// A well-formed `CampaignId`, so a row about ANOTHER member of the same request carries
/// no second violation.
const WELL_FORMED_CAMPAIGN: &str = "camp-A1b2C3d4E5f6G";

/// One entry of a refusal's `FieldList`, as the body carries it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Field {
    pub(crate) name: String,
    pub(crate) message: String,
    pub(crate) code: Option<String>,
}

/// The modelled `ValidationException` a refused request was answered with, read back out
/// of the answered body.
///
/// The error shape carries no generated reader (an `@error` shape is serialized, never
/// deserialized, by this emulator), so the body is read as the CBOR map it is: the wire is
/// what a client sees, and reading it here is what proves each member reached the wire
/// under the name the model declares.
#[derive(Debug)]
pub(crate) struct Refusal {
    pub(crate) message: String,
    pub(crate) reason: Option<String>,
    pub(crate) field_list: Option<Vec<Field>>,
}

/// One member of a CBOR map, by the key the model declares for it.
fn member<'body>(map: &'body [(CborValue, CborValue)], name: &str) -> Option<&'body CborValue> {
    map.iter()
        .find(|(key, _)| key.as_text() == Some(name))
        .map(|(_, value)| value)
}

/// The text one member carries, and `None` for a member the body does not carry at all.
fn text(map: &[(CborValue, CborValue)], name: &str) -> Option<String> {
    member(map, name)?.as_text().map(str::to_string)
}

/// The map a CBOR value is, failing the case when it is anything else.
fn map_of<'body>(case: &str, value: &'body CborValue) -> &'body Vec<(CborValue, CborValue)> {
    value
        .as_map()
        .unwrap_or_else(|| panic!("case {case:?}: expected a CBOR map, got {value:?}"))
}

/// One refused request and the body it must be answered with.
struct Row {
    case: &'static str,
    /// The operation's own name, as the wire routes it.
    operation: &'static str,
    /// The member as the request names it, which is what the clause and the field entry
    /// must both name.
    member: &'static str,
    /// What that member had to satisfy.
    requirement: String,
    /// The `ValidationExceptionFieldCode` naming the class it broke, and `None` for a
    /// class the model declares no code for.
    code: Option<&'static str>,
}

/// The clause one violation is stated with: the member as the request names it, and the
/// requirement — and no value the caller sent.
fn clause(member: &str, requirement: &str) -> String {
    format!("Value at '{member}' failed to satisfy constraint: {requirement}")
}

/// What the envelope over `count` violations opens with, as AWS words it: the plural sits
/// on the noun, so one failure reads "1 validation error detected: ".
pub(crate) fn envelope_head(count: usize) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} validation error{plural} detected: ")
}

/// The envelope one violation is stated in.
fn one(clause: &str) -> String {
    format!("{}{clause}", envelope_head(1))
}

/// The requirement a value outside a `@pattern` broke, quoting the expression as the
/// service advertises it: unanchored.
fn pattern(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}

/// Require `answered` to be the modelled `ValidationException` at HTTP 400, and read the
/// exception back out of the body.
pub(crate) fn refused(case: &str, answered: &Answer) -> Refusal {
    assert_eq!(
        answered.status,
        400,
        "case {case:?}: expected HTTP 400, got {} with body {}",
        answered.status,
        answered.render()
    );
    assert_envelope(case, answered);
    let body: CborValue = ciborium::from_reader(answered.wire_body()).unwrap_or_else(|error| {
        panic!(
            "case {case:?}: the body is not readable CBOR ({error}), body {}",
            answered.render()
        )
    });
    let map = map_of(case, &body);
    assert_eq!(
        text(map, "__type").as_deref(),
        Some("ValidationException"),
        "case {case:?}: expected the modelled ValidationException, got {}",
        answered.render()
    );
    Refusal {
        message: text(map, "Message").unwrap_or_else(|| {
            panic!(
                "case {case:?}: the body carries no modelled Message member: {}",
                answered.render()
            )
        }),
        reason: text(map, "Reason"),
        field_list: member(map, "FieldList").map(|entries| {
            entries
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: FieldList is not a list: {entries:?}"))
                .iter()
                .map(|entry| {
                    let entry = map_of(case, entry);
                    Field {
                        name: text(entry, "Name").unwrap_or_default(),
                        message: text(entry, "Message").unwrap_or_default(),
                        code: text(entry, "Code"),
                    }
                })
                .collect()
        }),
    }
}

/// Assert the whole body of a refusal of ONE member: the envelope over its clause, the
/// reason, and the one field entry naming it.
fn assert_single_field_refusal(row: &Row, answered: &Answer) {
    let case = row.case;
    let exception = refused(case, answered);
    let expected = one(&clause(row.member, &row.requirement));
    assert_eq!(
        exception.message, expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        exception.message
    );
    assert_eq!(
        exception.reason.as_deref(),
        Some(REASON_FIELD_VALIDATION_FAILED),
        "case {case:?}: expected the reason {REASON_FIELD_VALIDATION_FAILED:?}, got {:?}",
        exception.reason
    );
    assert!(
        VALIDATION_EXCEPTION_REASON_VALUES.contains(&REASON_FIELD_VALIDATION_FAILED),
        "case {case:?}: {REASON_FIELD_VALIDATION_FAILED:?} is not a value the modelled \
         ValidationExceptionReason declares ({VALIDATION_EXCEPTION_REASON_VALUES:?})"
    );
    let expected_fields = vec![Field {
        name: row.member.to_string(),
        message: row.requirement.clone(),
        code: row.code.map(str::to_string),
    }];
    assert_eq!(
        exception.field_list.as_deref(),
        Some(expected_fields.as_slice()),
        "case {case:?}: expected one field entry naming {:?}, got {:?}",
        row.member,
        exception.field_list
    );
    if let Some(code) = row.code {
        assert!(
            VALIDATION_EXCEPTION_FIELD_CODE_VALUES.contains(&code),
            "case {case:?}: {code:?} is not a value the modelled ValidationExceptionFieldCode \
             declares ({VALIDATION_EXCEPTION_FIELD_CODE_VALUES:?})"
        );
    }
    assert!(
        !exception.message.contains('^') && !exception.message.contains('$'),
        "case {case:?}: the message quotes the model's anchors: {:?}",
        exception.message
    );
}

/// RULE: every constraint class, on every operation that declares one, is refused with the
/// member named as the request names it, no submitted value, and an unanchored pattern.
#[tokio::test]
async fn every_constraint_class_states_the_member_the_requirement_and_no_value() {
    let emulator = Emulator::new();
    // The rows differ along the constraint class, the operation that declares it, and
    // where in the request the member sits (top level, or inside a list element).
    let rows: Vec<(Row, Answer)> = vec![
        (
            Row {
                // The recorded instance of all three causes at once.
                case: "a CampaignAssetExportTaskIdentifier outside its pattern",
                operation: "GetCampaignAssetExportTask",
                member: "CampaignAssetExportTaskIdentifier",
                requirement: pattern("etsk-[A-Za-z0-9]{13}"),
                code: Some("PATTERN_MISMATCH"),
            },
            emulator
                .call(
                    "GetCampaignAssetExportTask",
                    GET_CAMPAIGN_ASSET_EXPORT_TASK_INPUT_SCHEMA,
                    &GetCampaignAssetExportTaskInput {
                        catalog: CATALOG.to_string(),
                        campaign_identifier: WELL_FORMED_CAMPAIGN.to_string(),
                        campaign_asset_export_task_identifier: "etsk-k01e987b7a35!".to_string(),
                    },
                )
                .await,
        ),
        (
            Row {
                case: "a Catalog off the enumerated value set",
                operation: "GetCampaignTemplate",
                member: "Catalog",
                // The value set as this service LISTS it, which is not the order the model
                // declares the type's members in (`Catalog` declares AWS then Sandbox).
                requirement: "Member must satisfy enum value set: [Sandbox, AWS]".to_string(),
                code: Some("INVALID_VALUE"),
            },
            emulator
                .call(
                    "GetCampaignTemplate",
                    GET_CAMPAIGN_TEMPLATE_INPUT_SCHEMA,
                    &GetCampaignTemplateInput {
                        catalog: "sandbox".to_string(),
                        identifier: "tmpl-a1b2c3d4e5f6g".to_string(),
                    },
                )
                .await,
        ),
        (
            Row {
                case: "a MaxResults one past the declared ceiling",
                operation: "ListCampaigns",
                member: "MaxResults",
                requirement: "Member must have value less than or equal to 100".to_string(),
                // No code: the model declares none that reports a value's magnitude.
                code: None,
            },
            emulator
                .call(
                    "ListCampaigns",
                    LIST_CAMPAIGNS_INPUT_SCHEMA,
                    &ListCampaignsInput {
                        catalog: CATALOG.to_string(),
                        max_results: Some(101),
                        ..Default::default()
                    },
                )
                .await,
        ),
        (
            Row {
                case: "a MaxResults one under the declared floor",
                operation: "ListCampaigns",
                member: "MaxResults",
                requirement: "Member must have value greater than or equal to 1".to_string(),
                code: None,
            },
            emulator
                .call(
                    "ListCampaigns",
                    LIST_CAMPAIGNS_INPUT_SCHEMA,
                    &ListCampaignsInput {
                        catalog: CATALOG.to_string(),
                        max_results: Some(0),
                        ..Default::default()
                    },
                )
                .await,
        ),
        (
            Row {
                case: "a NextToken under the declared length floor",
                operation: "ListCampaigns",
                member: "NextToken",
                requirement: "Member must have length greater than or equal to 1".to_string(),
                code: Some("VALUE_TOO_SHORT"),
            },
            emulator
                .call(
                    "ListCampaigns",
                    LIST_CAMPAIGNS_INPUT_SCHEMA,
                    &ListCampaignsInput {
                        catalog: CATALOG.to_string(),
                        next_token: Some(String::new()),
                        ..Default::default()
                    },
                )
                .await,
        ),
        (
            Row {
                case: "a ClientToken carrying a character its pattern excludes",
                operation: "StartCampaignAssetExportTask",
                member: "ClientToken",
                requirement: pattern("[\\x21-\\x7E]+"),
                code: Some("PATTERN_MISMATCH"),
            },
            emulator
                .call(
                    "StartCampaignAssetExportTask",
                    START_CAMPAIGN_ASSET_EXPORT_TASK_INPUT_SCHEMA,
                    &StartCampaignAssetExportTaskInput {
                        catalog: CATALOG.to_string(),
                        campaign_identifier: WELL_FORMED_CAMPAIGN.to_string(),
                        client_token: Some("a token with spaces".to_string()),
                    },
                )
                .await,
        ),
        (
            Row {
                case: "a CampaignAssetIdentifier of the right length outside its pattern",
                operation: "DeactivateCampaignAsset",
                member: "CampaignAssetIdentifier",
                requirement: pattern("ast-[0-9a-z]{13}"),
                code: Some("PATTERN_MISMATCH"),
            },
            emulator
                .call(
                    "DeactivateCampaignAsset",
                    DEACTIVATE_CAMPAIGN_ASSET_INPUT_SCHEMA,
                    &DeactivateCampaignAssetInput {
                        catalog: CATALOG.to_string(),
                        campaign_identifier: WELL_FORMED_CAMPAIGN.to_string(),
                        // 17 characters, so only the pattern is broken.
                        campaign_asset_identifier: "ast-A1B2C3D4E5F6G".to_string(),
                    },
                )
                .await,
        ),
        (
            Row {
                case: "a ResourceArn that is not a campaign ARN",
                operation: "TagResource",
                member: "ResourceArn",
                requirement: pattern(
                    "arn:[\\w+=/,.@-]+:partnercentral:[\\w+=/,.@-]*:[0-9]{12}:catalog/\
                     ([a-zA-Z]+)/campaign/[\\w+=,.@-]+",
                ),
                code: Some("PATTERN_MISMATCH"),
            },
            emulator
                .call(
                    "TagResource",
                    TAG_RESOURCE_INPUT_SCHEMA,
                    &TagResourceInput {
                        resource_arn: "arn:aws:s3:::not-a-campaign".to_string(),
                        tags: vec![Tag {
                            key: "Owner".to_string(),
                            value: "demand-gen".to_string(),
                        }],
                    },
                )
                .await,
        ),
        (
            Row {
                // A member nested inside a list element: the path keeps the traversal,
                // each segment named as the request names it.
                case: "a SourceAssetTemplateIdentifier of a batch entry outside its pattern",
                operation: "BatchCreateCampaignAsset",
                member: "Entries.1.Member.SourceAssetTemplateIdentifier",
                requirement: pattern("[\\w:/+=,.@-]+"),
                code: Some("PATTERN_MISMATCH"),
            },
            emulator
                .call(
                    "BatchCreateCampaignAsset",
                    BATCH_CREATE_CAMPAIGN_ASSET_INPUT_SCHEMA,
                    &BatchCreateCampaignAssetInput {
                        catalog: CATALOG.to_string(),
                        campaign_identifier: WELL_FORMED_CAMPAIGN.to_string(),
                        entries: vec![BatchCreateCampaignAssetEntry {
                            source_asset_template_identifier: "not a template id!".to_string(),
                        }],
                    },
                )
                .await,
        ),
        (
            Row {
                // A page size under the floor of the SAME @range, on the search: a range
                // bound is named by no ValidationExceptionFieldCode, so the entry carries
                // the member and the clause alone.
                case: "a search page size one under the declared floor",
                operation: "SearchCampaignTemplates",
                member: "MaxResults",
                requirement: "Member must have value greater than or equal to 1".to_string(),
                code: None,
            },
            emulator
                .call(
                    "SearchCampaignTemplates",
                    SEARCH_CAMPAIGN_TEMPLATES_INPUT_SCHEMA,
                    &SearchCampaignTemplatesInput {
                        catalog: CATALOG.to_string(),
                        max_results: Some(0),
                        ..Default::default()
                    },
                )
                .await,
        ),
        (
            Row {
                // An OPTIONAL member off its enumerated set, on a third operation: the
                // set is the model's own (`smithy_query(query="shape",shape="Platform")`:
                // FACEBOOK, LINKEDIN, X), listed as this service lists one.
                case: "a Platform off the enumerated value set",
                operation: "ListSocialConnections",
                member: "Platform",
                requirement: "Member must satisfy enum value set: [FACEBOOK, X, LINKEDIN]"
                    .to_string(),
                code: Some("INVALID_VALUE"),
            },
            emulator
                .call(
                    "ListSocialConnections",
                    LIST_SOCIAL_CONNECTIONS_INPUT_SCHEMA,
                    &ListSocialConnectionsInput {
                        catalog: CATALOG.to_string(),
                        platform: Some("facebook".to_string()),
                        ..Default::default()
                    },
                )
                .await,
        ),
        (
            Row {
                // A COLLECTION under its own size floor: the clause names the list member
                // itself, with the length requirement and no element position
                // (`CampaignIdentifierList` @length 1..100).
                case: "an empty CampaignIdentifiers filter list",
                operation: "ListCampaigns",
                member: "CampaignIdentifiers",
                requirement: "Member must have length greater than or equal to 1".to_string(),
                code: Some("VALUE_TOO_SHORT"),
            },
            emulator
                .call(
                    "ListCampaigns",
                    LIST_CAMPAIGNS_INPUT_SCHEMA,
                    &ListCampaignsInput {
                        catalog: CATALOG.to_string(),
                        campaign_identifiers: Some(Vec::new()),
                        ..Default::default()
                    },
                )
                .await,
        ),
        (
            Row {
                // A CREATE: the same body on an operation that mints a resource
                // (`CampaignTemplateId` @length 18..18 @pattern ^tmpl-[0-9a-z]{13}$, so an
                // 18-character value breaks the expression alone).
                case: "a CampaignTemplateId outside its pattern on a create",
                operation: "CreateCampaign",
                member: "CampaignTemplateId",
                requirement: pattern("tmpl-[0-9a-z]{13}"),
                code: Some("PATTERN_MISMATCH"),
            },
            emulator
                .create(&create_input(
                    "off the template pattern",
                    "tmpl-A1B2C3D4E5F6G",
                ))
                .await,
        ),
        (
            Row {
                // A member whose expression admits a bare id OR that resource's ARN: the
                // clause advertises the whole alternation, unanchored, rather than either
                // branch of it.
                case: "a CampaignIdentifier that is neither an id nor a campaign ARN",
                operation: "GetCampaign",
                member: "CampaignIdentifier",
                requirement: pattern(
                    "(arn:[a-z-]+:partnercentral:[a-z0-9-]+:[0-9]{12}:catalog/[A-Za-z]+\
                     /campaign/)?camp-[A-Za-z0-9]{13}",
                ),
                code: Some("PATTERN_MISMATCH"),
            },
            // 19 characters, so the @length 18..200 floor is met and only the expression
            // is broken.
            emulator.get(CATALOG, "camp-not-a-valid-id").await,
        ),
        (
            Row {
                // An UPDATE, and a member whose expression states a calendar form rather
                // than a resource id (`UtcDate` @pattern ^\d{4}-\d{2}-\d{2}$, no @length).
                case: "a StartOn outside the calendar-date pattern",
                operation: "UpdateCampaign",
                member: "StartOn",
                requirement: pattern("\\d{4}-\\d{2}-\\d{2}"),
                code: Some("PATTERN_MISMATCH"),
            },
            emulator
                .update(&UpdateCampaignInput {
                    catalog: CATALOG.to_string(),
                    campaign_identifier: WELL_FORMED_CAMPAIGN.to_string(),
                    start_on: Some("2026/04/01".to_string()),
                    ..Default::default()
                })
                .await,
        ),
        (
            Row {
                // A DELETE of a child resource: 17 characters, so the @length 17..17 bound
                // is met and the expression alone is broken.
                case: "a CampaignAssetIdentifier outside its pattern on a delete",
                operation: "DeleteCampaignAsset",
                member: "CampaignAssetIdentifier",
                requirement: pattern("ast-[0-9a-z]{13}"),
                code: Some("PATTERN_MISMATCH"),
            },
            emulator
                .call(
                    "DeleteCampaignAsset",
                    DELETE_CAMPAIGN_ASSET_INPUT_SCHEMA,
                    &DeleteCampaignAssetInput {
                        catalog: CATALOG.to_string(),
                        campaign_identifier: WELL_FORMED_CAMPAIGN.to_string(),
                        campaign_asset_identifier: "ast-A1B2C3D4E5F6G".to_string(),
                    },
                )
                .await,
        ),
        (
            Row {
                // The enumerated value set on a DELETE: the accepted values are the whole
                // point of the clause, whatever the operation.
                case: "a Catalog off the enumerated value set on a delete",
                operation: "DeleteCampaign",
                member: "Catalog",
                requirement: "Member must satisfy enum value set: [Sandbox, AWS]".to_string(),
                code: Some("INVALID_VALUE"),
            },
            emulator.delete("sandbox", WELL_FORMED_CAMPAIGN).await,
        ),
        (
            Row {
                // A TAGGING read, which names its resource by ARN alone.
                case: "a ResourceArn that is not a campaign ARN on a tag read",
                operation: "ListTagsForResource",
                member: "ResourceArn",
                requirement: pattern(
                    "arn:[\\w+=/,.@-]+:partnercentral:[\\w+=/,.@-]*:[0-9]{12}:catalog/\
                     ([a-zA-Z]+)/campaign/[\\w+=,.@-]+",
                ),
                code: Some("PATTERN_MISMATCH"),
            },
            emulator
                .call(
                    "ListTagsForResource",
                    LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
                    &ListTagsForResourceInput {
                        resource_arn: "arn:aws:s3:::not-a-campaign".to_string(),
                    },
                )
                .await,
        ),
        (
            Row {
                // A REQUIRED collection under its own size floor (`TagKeyList` @length
                // 1..50): the clause names the list member itself, with no element
                // position, and the ARN beside it breaks nothing.
                case: "an empty TagKeys list",
                operation: "UntagResource",
                member: "TagKeys",
                requirement: "Member must have length greater than or equal to 1".to_string(),
                code: Some("VALUE_TOO_SHORT"),
            },
            emulator
                .call(
                    "UntagResource",
                    UNTAG_RESOURCE_INPUT_SCHEMA,
                    &UntagResourceInput {
                        resource_arn: expected_arn(CATALOG, WELL_FORMED_CAMPAIGN),
                        tag_keys: Vec::new(),
                    },
                )
                .await,
        ),
        (
            Row {
                // Another id-or-ARN alternation, on another resource and another
                // operation (`SocialConnectionIdentifier` @length 16..200): 17 characters,
                // so the floor is met.
                case: "an Identifier that is neither an id nor a social-connection ARN",
                operation: "DeleteSocialConnection",
                member: "Identifier",
                requirement: pattern(
                    "(arn:[a-z-]+:partnercentral:[a-z0-9-]+:[0-9]{12}:catalog/[A-Za-z]+\
                     /social-connection/)?sc-[0-9a-z]{13}",
                ),
                code: Some("PATTERN_MISMATCH"),
            },
            emulator
                .call(
                    "DeleteSocialConnection",
                    DELETE_SOCIAL_CONNECTION_INPUT_SCHEMA,
                    &DeleteSocialConnectionInput {
                        catalog: CATALOG.to_string(),
                        identifier: "sc-NOT-A-VALID-ID".to_string(),
                        ..Default::default()
                    },
                )
                .await,
        ),
    ];

    for (row, answered) in &rows {
        assert_single_field_refusal(row, answered);
        assert!(
            !answered.mentions("NotImplemented"),
            "case {:?}: {} must refuse the input before reaching its handler, got {}",
            row.case,
            row.operation,
            answered.render()
        );
    }
}

/// RULE: a request breaking two constraints is told about both — `FieldList` carries
/// "every field that failed, not just the first" — in the plural envelope.
#[tokio::test]
async fn a_request_breaking_two_constraints_states_both() {
    let emulator = Emulator::new();
    let case = "a page size past the ceiling and an empty continuation token";
    let answered = emulator
        .call(
            "ListCampaigns",
            LIST_CAMPAIGNS_INPUT_SCHEMA,
            &ListCampaignsInput {
                catalog: CATALOG.to_string(),
                max_results: Some(101),
                next_token: Some(String::new()),
                ..Default::default()
            },
        )
        .await;
    let exception = refused(case, &answered);
    assert!(
        exception
            .message
            .starts_with(&envelope_head(2)),
        "case {case:?}: expected the plural envelope, got {:?}",
        exception.message
    );
    for expected in [
        clause(
            "MaxResults",
            "Member must have value less than or equal to 100",
        ),
        clause(
            "NextToken",
            "Member must have length greater than or equal to 1",
        ),
    ] {
        assert!(
            exception.message.contains(&expected),
            "case {case:?}: expected a clause {expected:?} in {:?}",
            exception.message
        );
    }
    let named: Vec<&str> = exception
        .field_list
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|field| field.name.as_str())
        .collect();    assert_eq!(
        named,
        vec!["MaxResults", "NextToken"],
        "case {case:?}: expected an entry per failing member, got {named:?}"
    );
}

/// The envelope two violations are stated in, the clauses joined the way the shared
/// rendering joins them.
fn two(first: &str, second: &str) -> String {
    format!("{}{first}; {second}", envelope_head(2))
}

/// One member broken twice over — outside its `@pattern` AND outside one of its `@length`
/// bounds — and the two clauses the refusal must carry, in the order it must carry them.
struct DoubleFailure {
    case: &'static str,
    /// The member as the request names it, which both entries name.
    member: &'static str,
    /// The expression the value does not match, as the service quotes it: unanchored.
    expression: &'static str,
    /// The requirement of the `@length` bound the same value broke.
    bound: &'static str,
    /// The `ValidationExceptionFieldCode` naming that bound's class.
    bound_code: &'static str,
}

/// RULE: when ONE member breaks its `@pattern` and a `@length` bound at once, the pattern
/// clause is stated first — in `FieldList` and in the `Message` sentence alike — whichever
/// bound was broken.
#[tokio::test]
async fn one_member_outside_its_pattern_and_a_length_bound_states_the_pattern_first() {
    let emulator = Emulator::new();
    // The rows differ along the bound that was broken (floor and ceiling), the member, the
    // operation and whether the member is `@required`. Every pattern and bound is the
    // model's own (`smithy_query(query="shape",shape="TemplateSearchText,CampaignTemplateId,\
    // CampaignAssetId,ClientToken")`: TemplateSearchText @length 1..512 @pattern ^[^\n\r]+$;
    // CampaignTemplateId @length 18..18 @pattern ^tmpl-[0-9a-z]{13}$; CampaignAssetId
    // @length 17..17 @pattern ^ast-[0-9a-z]{13}$; ClientToken @length 1..128 @pattern
    // ^[\x21-\x7E]+$).
    let rows: Vec<(DoubleFailure, Answer)> = vec![
        (
            DoubleFailure {
                // The recorded instance of cause 1.
                case: "a SearchText under its length floor and outside its pattern",
                member: "SearchText",
                expression: "[^\\n\\r]+",
                bound: "Member must have length greater than or equal to 1",
                bound_code: "VALUE_TOO_SHORT",
            },
            emulator
                .call(
                    "SearchCampaignTemplates",
                    SEARCH_CAMPAIGN_TEMPLATES_INPUT_SCHEMA,
                    &SearchCampaignTemplatesInput {
                        catalog: CATALOG.to_string(),
                        // Empty: too short for the floor of 1, and the expression admits no
                        // empty value either.
                        search_text: Some(String::new()),
                        ..Default::default()
                    },
                )
                .await,
        ),
        (
            DoubleFailure {
                // The recorded instance of cause 2: the OTHER bound of the same rule.
                case: "an Identifier past its length ceiling and outside its pattern",
                member: "Identifier",
                expression: "tmpl-[0-9a-z]{13}",
                bound: "Member must have length less than or equal to 18",
                bound_code: "VALUE_TOO_LONG",
            },
            emulator
                .call(
                    "GetCampaignTemplate",
                    GET_CAMPAIGN_TEMPLATE_INPUT_SCHEMA,
                    &GetCampaignTemplateInput {
                        catalog: CATALOG.to_string(),
                        // 22 characters, and uppercase where the expression admits only
                        // lowercase and digits.
                        identifier: "tmpl-A1B2C3D4E5F6G7H8I".to_string(),
                    },
                )
                .await,
        ),
        (
            DoubleFailure {
                case: "an Identifier under its length floor and outside its pattern",
                member: "Identifier",
                expression: "tmpl-[0-9a-z]{13}",
                bound: "Member must have length greater than or equal to 18",
                bound_code: "VALUE_TOO_SHORT",
            },
            emulator
                .call(
                    "GetCampaignTemplate",
                    GET_CAMPAIGN_TEMPLATE_INPUT_SCHEMA,
                    &GetCampaignTemplateInput {
                        catalog: CATALOG.to_string(),
                        identifier: "tmpl-9".to_string(),
                    },
                )
                .await,
        ),
        (
            DoubleFailure {
                case: "a CampaignAssetIdentifier under its length floor and outside its pattern",
                member: "CampaignAssetIdentifier",
                expression: "ast-[0-9a-z]{13}",
                bound: "Member must have length greater than or equal to 17",
                bound_code: "VALUE_TOO_SHORT",
            },
            emulator
                .call(
                    "DeactivateCampaignAsset",
                    DEACTIVATE_CAMPAIGN_ASSET_INPUT_SCHEMA,
                    &DeactivateCampaignAssetInput {
                        catalog: CATALOG.to_string(),
                        campaign_identifier: WELL_FORMED_CAMPAIGN.to_string(),
                        campaign_asset_identifier: "ast-NOPE".to_string(),
                    },
                )
                .await,
        ),
        (
            DoubleFailure {
                // A READ of a child resource, broken the same two ways: the body states
                // both clauses whatever operation the request named.
                case: "a CampaignAssetIdentifier under its length floor on a read",
                member: "CampaignAssetIdentifier",
                expression: "ast-[0-9a-z]{13}",
                bound: "Member must have length greater than or equal to 17",
                bound_code: "VALUE_TOO_SHORT",
            },
            emulator
                .call(
                    "GetCampaignAsset",
                    GET_CAMPAIGN_ASSET_INPUT_SCHEMA,
                    &GetCampaignAssetInput {
                        catalog: CATALOG.to_string(),
                        campaign_identifier: WELL_FORMED_CAMPAIGN.to_string(),
                        campaign_asset_identifier: "ast-SHORT".to_string(),
                    },
                )
                .await,
        ),
        (
            DoubleFailure {
                // An OPTIONAL member, and the ceiling of a bound whose floor is 1.
                case: "a ClientToken past its length ceiling and outside its pattern",
                member: "ClientToken",
                expression: "[\\x21-\\x7E]+",
                bound: "Member must have length less than or equal to 128",
                bound_code: "VALUE_TOO_LONG",
            },
            emulator
                .call(
                    "StartCampaignAssetExportTask",
                    START_CAMPAIGN_ASSET_EXPORT_TASK_INPUT_SCHEMA,
                    &StartCampaignAssetExportTaskInput {
                        catalog: CATALOG.to_string(),
                        campaign_identifier: WELL_FORMED_CAMPAIGN.to_string(),
                        // 129 characters, one of them a space the expression excludes.
                        client_token: Some("a".repeat(128) + " "),
                    },
                )
                .await,
        ),
    ];

    for (row, answered) in &rows {
        let case = row.case;
        let exception = refused(case, answered);
        let pattern_clause = clause(row.member, &pattern(row.expression));
        let bound_clause = clause(row.member, row.bound);
        let expected_message = two(&pattern_clause, &bound_clause);
        assert_eq!(
            exception.message, expected_message,
            "case {case:?}: expected {expected_message:?}, got {:?}",
            exception.message
        );
        let expected_fields = vec![
            Field {
                name: row.member.to_string(),
                message: pattern(row.expression),
                code: Some("PATTERN_MISMATCH".to_string()),
            },
            Field {
                name: row.member.to_string(),
                message: row.bound.to_string(),
                code: Some(row.bound_code.to_string()),
            },
        ];
        assert_eq!(
            exception.field_list.as_deref(),
            Some(expected_fields.as_slice()),
            "case {case:?}: expected the pattern entry first, got {:?}",
            exception.field_list
        );
        assert_eq!(
            exception.reason.as_deref(),
            Some(REASON_FIELD_VALIDATION_FAILED),
            "case {case:?}: expected the reason {REASON_FIELD_VALIDATION_FAILED:?}, got {:?}",
            exception.reason
        );
        for code in ["PATTERN_MISMATCH", row.bound_code] {
            assert!(
                VALIDATION_EXCEPTION_FIELD_CODE_VALUES.contains(&code),
                "case {case:?}: {code:?} is not a value the modelled \
                 ValidationExceptionFieldCode declares \
                 ({VALIDATION_EXCEPTION_FIELD_CODE_VALUES:?})"
            );
        }
    }
}

/// RULE: the refusal is stated for a request that breaks a constraint and for no other —
/// a well-formed request still reaches its own operation and still round-trips through it.
#[tokio::test]
async fn a_request_that_breaks_no_constraint_is_served_by_its_operation() {
    let emulator = Emulator::new();
    let templates = effective_templates();
    let template = templates.first().expect("the catalog carries a template");
    let case = "a create and a read through the validation front";
    let identifier = created_id(&emulator, case, &create_input("through the front", template.id)).await;

    let read = emulator.get(CATALOG, &identifier).await;
    assert_eq!(
        read.status,
        200,
        "case {case:?}: GetCampaign expected 200, got {} with body {}",
        read.status,
        read.render()
    );
    assert!(
        read.mentions(&identifier),
        "case {case:?}: the read must report the campaign the create minted, got {}",
        read.render()
    );

    // And the reads whose members are all well formed are not refused as invalid either,
    // whatever their own handlers answer.
    for (case, answered) in [
        (
            "a ListCampaigns naming the largest admissible page size",
            emulator
                .call(
                    "ListCampaigns",
                    LIST_CAMPAIGNS_INPUT_SCHEMA,
                    &ListCampaignsInput {
                        catalog: CATALOG.to_string(),
                        max_results: Some(100),
                        ..Default::default()
                    },
                )
                .await,
        ),
        (
            "a TagResource naming a campaign ARN of this catalog",
            emulator
                .call(
                    "TagResource",
                    TAG_RESOURCE_INPUT_SCHEMA,
                    &TagResourceInput {
                        resource_arn: expected_arn(CATALOG, &identifier),
                        tags: vec![Tag {
                            key: "Owner".to_string(),
                            value: "demand-gen".to_string(),
                        }],
                    },
                )
                .await,
        ),
    ] {
        assert!(
            !answered.mentions("ValidationException"),
            "case {case:?}: a request breaking no modelled constraint must not be refused \
             as invalid, got {} with body {}",
            answered.status,
            answered.render()
        );
    }
}
