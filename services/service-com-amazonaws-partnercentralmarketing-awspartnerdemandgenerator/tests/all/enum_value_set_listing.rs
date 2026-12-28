// SPDX-License-Identifier: CC0-1.0

//! The ORDER a refusal lists an enumerated type's admissible values in.
//!
//! THE RULE, over every enumerated type of this model rather than the one a recording
//! happened to refuse: the values are listed in the order the layer in front of this service
//! walks its own table of them — ascending bucket of each value's string hash, two values
//! sharing a bucket read from the head each was pushed onto — and NOT in the order the model
//! declares the type's members. The order is computed from the declared values themselves,
//! so it belongs to the enumerated TYPE: one type is listed alike on every operation, at
//! every depth, and inside the set a collection member's elements have to satisfy.
//!
//! The expected listings below are that rule applied to each type's declared values
//! (`smithy_query(query="shape",shape="Catalog,Platform,CampaignSortName,SortOrder,\
//! CampaignState,AssetLanguage,CustomerSegment,CampaignTemplateCollection")`), which is what
//! makes them a table rather than a transcript: the rows span a two-value type whose listing
//! reverses the declaration, a three-value type whose values are rotated, a four-value type
//! whose two values COLLIDE (so the later-declared one is listed first), and a type whose
//! listing happens to coincide with the declaration. Which value set a member takes is
//! asserted against the model-derived `*_VALUES` constants of `ops::types`.
//!
//! A type carried as the ELEMENT of a collection member is listed the same way, inside the
//! set that member's elements have to satisfy — asserted below over the types this model
//! only ever carries that way, which is where the listing of a FOURTEEN-value type holding
//! two pairs of colliding values is pinned. That the set a collection aggregate states is the
//! element shape's whole one, and that it is stated at the member with no code, is
//! `collection_element_refusals.rs`.

use ciborium::value::Value as CborValue;

use service_com_amazonaws_partnercentralmarketing_awspartnerdemandgenerator::ops::types::{
    CampaignSort, GetCampaignTemplateInput, ListCampaignsInput, ListSocialConnectionsInput,
    SearchCampaignTemplatesInput, ASSET_LANGUAGE_VALUES, CAMPAIGN_SORT_NAME_VALUES,
    CAMPAIGN_STATE_VALUES, CAMPAIGN_TEMPLATE_COLLECTION_VALUES, CATALOG_VALUES,
    CUSTOMER_SEGMENT_VALUES, GET_CAMPAIGN_TEMPLATE_INPUT_SCHEMA, LIST_CAMPAIGNS_INPUT_SCHEMA,
    LIST_SOCIAL_CONNECTIONS_INPUT_SCHEMA, PLATFORM_VALUES,
    SEARCH_CAMPAIGN_TEMPLATES_INPUT_SCHEMA, SORT_ORDER_VALUES,
};

use crate::campaign_lifecycle::{assert_envelope, Answer, Emulator, CATALOG};

/// A well-formed `CampaignTemplateId`, so a row about the catalog carries no second
/// violation.
const WELL_FORMED_TEMPLATE: &str = "tmpl-a1b2c3d4e5f6g";

/// One refused request, the member it names and the value list the clause must carry.
struct Row {
    case: &'static str,
    /// The member as the REQUEST names it, at whatever depth it sits.
    member: &'static str,
    /// The values the type admits, listed in the order a clause lists them.
    listed: &'static [&'static str],
    /// The same values as the model declares them, which is what the listing permutes.
    declared: &'static [&'static str],
}

/// The `Message` a refused request was answered with, read off the wire a client reads it
/// off, together with the one `FieldList` entry's own message.
fn refused(case: &str, answered: &Answer) -> (String, String) {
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
    let map = body
        .as_map()
        .unwrap_or_else(|| panic!("case {case:?}: expected a CBOR map, got {body:?}"))
        .clone();
    let text = |name: &str| {
        map.iter()
            .find(|(key, _)| key.as_text() == Some(name))
            .and_then(|(_, value)| value.as_text())
            .map(str::to_string)
    };
    let entry = map
        .iter()
        .find(|(key, _)| key.as_text() == Some("FieldList"))
        .and_then(|(_, value)| value.as_array())
        .and_then(|entries| entries.first())
        .and_then(CborValue::as_map)
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the body carries no FieldList entry: {}",
                answered.render()
            )
        });
    let entry_message = entry
        .iter()
        .find(|(key, _)| key.as_text() == Some("Message"))
        .and_then(|(_, value)| value.as_text())
        .unwrap_or_default()
        .to_string();
    (
        text("Message").unwrap_or_else(|| {
            panic!(
                "case {case:?}: the body carries no Message member: {}",
                answered.render()
            )
        }),
        entry_message,
    )
}

/// Require a row's listing to hold exactly the values the model admits for that type,
/// whatever ORDER the row expects them listed in — so a row can only ever permute the
/// model's set.
fn assert_same_values(case: &str, listed: &[&str], declared: &[&str]) {
    let mut admitted: Vec<&str> = listed.to_vec();
    admitted.sort_unstable();
    let mut modelled: Vec<&str> = declared.to_vec();
    modelled.sort_unstable();
    assert_eq!(
        admitted, modelled,
        "case {case:?}: the row lists values the model does not admit"
    );
}

/// RULE: a refusal lists an enumerated type's values in the order this service lists that
/// type, on every operation and at every depth, and `Message` and the field entry list it
/// the same way.
#[tokio::test]
async fn an_enumerated_types_values_are_listed_in_this_services_own_order() {
    let emulator = Emulator::new();
    let rows: Vec<(Row, Answer)> = vec![
        (
            Row {
                // Two values, listed the other way round from the declaration.
                case: "a Catalog off its value set",
                member: "Catalog",
                listed: &["Sandbox", "AWS"],
                declared: CATALOG_VALUES,
            },
            emulator
                .call(
                    "GetCampaignTemplate",
                    GET_CAMPAIGN_TEMPLATE_INPUT_SCHEMA,
                    &GetCampaignTemplateInput {
                        catalog: "sandbox".to_string(),
                        identifier: WELL_FORMED_TEMPLATE.to_string(),
                    },
                )
                .await,
        ),
        (
            Row {
                // Three values, the last two transposed.
                case: "a Platform off its value set",
                member: "Platform",
                listed: &["FACEBOOK", "X", "LINKEDIN"],
                declared: PLATFORM_VALUES,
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
                // A member NESTED inside a structure, whose four values are rotated.
                case: "a Sort.SortBy off its value set",
                member: "Sort.SortBy",
                listed: &["CREATED_AT", "NAME", "STATE", "START_ON"],
                declared: CAMPAIGN_SORT_NAME_VALUES,
            },
            emulator
                .call(
                    "ListCampaigns",
                    LIST_CAMPAIGNS_INPUT_SCHEMA,
                    &ListCampaignsInput {
                        catalog: CATALOG.to_string(),
                        sort: Some(CampaignSort {
                            sort_by: "CREATED".to_string(),
                            sort_order: "ASCENDING".to_string(),
                        }),
                        ..Default::default()
                    },
                )
                .await,
        ),
        (
            Row {
                // The two values of this type COLLIDE, so the later-declared one is listed
                // first.
                case: "a Sort.SortOrder off its value set",
                member: "Sort.SortOrder",
                listed: &["DESCENDING", "ASCENDING"],
                declared: SORT_ORDER_VALUES,
            },
            emulator
                .call(
                    "ListCampaigns",
                    LIST_CAMPAIGNS_INPUT_SCHEMA,
                    &ListCampaignsInput {
                        catalog: CATALOG.to_string(),
                        sort: Some(CampaignSort {
                            sort_by: "NAME".to_string(),
                            sort_order: "ascending".to_string(),
                        }),
                        ..Default::default()
                    },
                )
                .await,
        ),
        (
            Row {
                // A type whose listing coincides with the declaration, reached through the
                // set a COLLECTION member's elements have to satisfy: the order belongs to
                // the type at that depth too.
                case: "a States element off its value set",
                member: "States",
                listed: &["DRAFT", "ACTIVE", "COMPLETED"],
                declared: CAMPAIGN_STATE_VALUES,
            },
            emulator
                .call(
                    "ListCampaigns",
                    LIST_CAMPAIGNS_INPUT_SCHEMA,
                    &ListCampaignsInput {
                        catalog: CATALOG.to_string(),
                        states: Some(vec!["draft".to_string()]),
                        ..Default::default()
                    },
                )
                .await,
        ),
    ];

    for (row, answered) in &rows {
        let case = row.case;
        let (message, entry) = refused(case, answered);
        assert_same_values(case, row.listed, row.declared);
        let listed = format!("Member must satisfy enum value set: [{}]", row.listed.join(", "));
        assert!(
            entry.contains(&listed),
            "case {case:?}: expected the entry to list {listed:?}, got {entry:?}"
        );
        let clause = format!("Value at '{}' failed to satisfy constraint: {entry}", row.member);
        assert_eq!(
            message,
            format!("1 validation error detected: {clause}"),
            "case {case:?}: expected the sentence to state {clause:?}, got {message:?}"
        );
    }
}

/// What the set a collection member's elements have to satisfy opens with.
const SET_OPEN: &str = "Member must satisfy constraint: [";

/// The requirement that closes that set: every element of a list the model does not declare
/// `@sparse` also has to BE there.
const PRESENT: &str = "Member must not be null";

/// One refused request and the enumerated type one ELEMENT of a collection member of it
/// belongs to.
struct ElementRow {
    case: &'static str,
    /// The collection member as the REQUEST names it, which the one entry names.
    member: &'static str,
    /// The values the element type admits, listed in the order a clause lists them.
    listed: &'static [&'static str],
    /// The same values as the model declares them, which the listing permutes.
    declared: &'static [&'static str],
}

/// RULE: the order belongs to the enumerated TYPE, so a type carried as the ELEMENT of a
/// collection member is listed that same way inside the set that member's elements have to
/// satisfy.
///
/// The rows are the enumerated types this model carries ONLY that way, so this is where
/// each of their listings is pinned: a two-value type, a four-value type, and a
/// fourteen-value type holding TWO pairs of values that share a bucket — each pair listed
/// from the head it was pushed onto, so the later-declared of the two comes first. Each
/// expected listing is the bucket order of the type's own declared values
/// (`smithy_query(query="shape",shape="AssetLanguage,CustomerSegment,\
/// CampaignTemplateCollection")`), and is checked to hold exactly the values the model
/// admits.
#[tokio::test]
async fn an_enumerated_element_types_values_are_listed_in_that_same_order() {
    let emulator = Emulator::new();
    let rows: Vec<(ElementRow, Answer)> = vec![
        (
            ElementRow {
                // The widest set of this model, whose buckets are 1, 4, 9, 11, 12, 14, 17,
                // 23, 25, 27, 29 (`zh-Hans` and `es-419`) and 30 (`zh-Hant` and `tr`).
                case: "a Language element off the asset-language value set",
                member: "Language",
                listed: &[
                    "de", "ko", "en", "it", "fr", "es", "ar", "ja", "pt-BR", "id", "zh-Hans",
                    "es-419", "zh-Hant", "tr",
                ],
                declared: ASSET_LANGUAGE_VALUES,
            },
            emulator
                .call(
                    "SearchCampaignTemplates",
                    SEARCH_CAMPAIGN_TEMPLATES_INPUT_SCHEMA,
                    &SearchCampaignTemplatesInput {
                        catalog: CATALOG.to_string(),
                        language: Some(vec!["xx".to_string()]),
                        ..Default::default()
                    },
                )
                .await,
        ),
        (
            ElementRow {
                // Four values, no two of them sharing a bucket: 1, 8, 12, 28.
                case: "a CustomerSegments element off the customer-segment value set",
                member: "CustomerSegments",
                listed: &["ENTERPRISE", "SMB", "ISV", "PUBLIC_SECTOR"],
                declared: CUSTOMER_SEGMENT_VALUES,
            },
            emulator
                .call(
                    "SearchCampaignTemplates",
                    SEARCH_CAMPAIGN_TEMPLATES_INPUT_SCHEMA,
                    &SearchCampaignTemplatesInput {
                        catalog: CATALOG.to_string(),
                        // A `CompanySize` value, which this member does not admit.
                        customer_segments: Some(vec!["STARTUP".to_string()]),
                        ..Default::default()
                    },
                )
                .await,
        ),
        (
            ElementRow {
                // Two values, at buckets 8 and 16.
                case: "a Collection element off the template-collection value set",
                member: "Collection",
                listed: &["GENERAL", "BUILD_WITH_AI"],
                declared: CAMPAIGN_TEMPLATE_COLLECTION_VALUES,
            },
            emulator
                .call(
                    "SearchCampaignTemplates",
                    SEARCH_CAMPAIGN_TEMPLATES_INPUT_SCHEMA,
                    &SearchCampaignTemplatesInput {
                        catalog: CATALOG.to_string(),
                        collection: Some(vec!["general".to_string()]),
                        ..Default::default()
                    },
                )
                .await,
        ),
    ];

    for (row, answered) in &rows {
        let case = row.case;
        let (message, entry) = refused(case, answered);
        assert_same_values(case, row.listed, row.declared);
        let stated = format!(
            "{SET_OPEN}Member must satisfy enum value set: [{}], {PRESENT}]",
            row.listed.join(", ")
        );
        assert_eq!(
            entry, stated,
            "case {case:?}: expected the entry to state {stated:?}, got {entry:?}"
        );
        let clause = format!("Value at '{}' failed to satisfy constraint: {entry}", row.member);
        assert_eq!(
            message,
            format!("1 validation error detected: {clause}"),
            "case {case:?}: expected the sentence to state {clause:?}, got {message:?}"
        );
    }
}
