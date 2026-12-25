// SPDX-License-Identifier: CC0-1.0

//! How a refusal names a constraint one ELEMENT of a modelled collection member broke.
//!
//! THE RULE, over every operation and every collection member rather than the two calls the
//! recordings happened to make: a constraint declared on the ELEMENT SHAPE of a collection
//! member is a requirement OF THAT MEMBER, so the refusal states it at the member — one
//! `FieldList` entry naming the collection as the request names it, with no element
//! position, no step into the collection and no `Code`, whose `Message` is every
//! requirement the element shape declares nested inside `Member must satisfy constraint:
//! [ … ]` and closed with the presence requirement every element of a list that is not
//! `@sparse` also has to meet. The set is the element shape's WHOLE set and not the one
//! constraint a value happened to break, so one entry outside two constraints, and two
//! offending elements, are ONE validation error about one member; the envelope counts it
//! once and `Message`'s clause is the same sentence the entry carries.
//!
//! A constraint the collection ITSELF declares (its own `@length`) is not an element's and
//! keeps its own clause and its own code, and a member nested inside a STRUCTURE element
//! keeps the traversal the walk reported — both are asserted in
//! `constraint_refusal_body.rs`, which owns the ungrouped clause.
//!
//! Where a scalar member fails in the same request, the scalar entries are stated first and
//! the collection aggregate behind them, in `FieldList` and in `Message` alike.
//!
//! Every bound, expression and value set asserted here is read off the model
//! (`smithy_query(query="shape",shape="CampaignIdentifierList,TagKeyList,UseCaseFilterList,\
//! LanguageFilterList,CampaignStateList,ThemeFilterList,CustomerSegmentFilterList,\
//! IndustryFilterList,CampaignTemplateCollectionFilterList")`), and the enumerated sets are
//! compared against the model-derived `*_VALUES` constants of `ops::types`. The rows span
//! what the rule generalises over: the operation, the collection member, the class of the
//! element shape (a constrained string with both a `@length` and a `@pattern`, one with a
//! `@length` alone, an enumerated type), how many of the element's constraints one value
//! breaks, how many elements offend, and which position they sit at.

use ciborium::value::Value as CborValue;

use service_com_amazonaws_partnercentralmarketing_awspartnerdemandgenerator::ops::types::{
    ListCampaignsInput, SearchCampaignTemplatesInput, UntagResourceInput,
    ASSET_LANGUAGE_VALUES, CAMPAIGN_STATE_VALUES, CAMPAIGN_TEMPLATE_COLLECTION_VALUES,
    CUSTOMER_SEGMENT_VALUES, INDUSTRY_VALUES, LIST_CAMPAIGNS_INPUT_SCHEMA,
    SEARCH_CAMPAIGN_TEMPLATES_INPUT_SCHEMA, THEME_VALUES, UNTAG_RESOURCE_INPUT_SCHEMA,
};

use crate::campaign_lifecycle::{assert_envelope, Answer, Emulator, CATALOG};

/// A well-formed `CampaignId`, so a row about one offending element carries no second
/// violation (`CampaignIdentifier` @length 18..200).
const WELL_FORMED_CAMPAIGN: &str = "camp-A1b2C3d4E5f6G";

/// A campaign ARN this account could hold, so an `UntagResource` row's `ResourceArn` breaks
/// nothing of its own.
const WELL_FORMED_ARN: &str =
    "arn:aws:partnercentral:us-west-2:123456789012:catalog/Sandbox/campaign/camp-A1b2C3d4E5f6G";

/// What a grouped clause opens the element shape's requirement set with.
const SET_OPEN: &str = "Member must satisfy constraint: [";

/// The requirement every element of a list the model does not declare `@sparse` also has to
/// meet, which closes the set.
const PRESENT: &str = "Member must not be null";

/// One entry of a refusal's `FieldList`, as the body carries it.
#[derive(Debug, PartialEq, Eq)]
struct Field {
    name: String,
    message: String,
    code: Option<String>,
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

/// The modelled `ValidationException` a refused request was answered with: `Message` and the
/// `FieldList` entries, read back off the wire a client reads them off.
#[derive(Debug)]
struct Refusal {
    message: String,
    field_list: Vec<Field>,
}

/// Require `answered` to be the modelled `ValidationException` at HTTP 400 and read it back
/// out of the body.
fn refused(case: &str, answered: &Answer) -> Refusal {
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
        field_list: member(map, "FieldList")
            .and_then(CborValue::as_array)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the body carries no modelled FieldList: {}",
                    answered.render()
                )
            })
            .iter()
            .map(|entry| {
                let entry = map_of(case, entry);
                Field {
                    name: text(entry, "Name").unwrap_or_default(),
                    message: text(entry, "Message").unwrap_or_default(),
                    code: text(entry, "Code"),
                }
            })
            .collect(),
    }
}

/// The clause one stated member earns: the member as the request names it, the requirement,
/// and nothing of the value the caller sent.
fn clause(member: &str, requirement: &str) -> String {
    format!("Value at '{member}' failed to satisfy constraint: {requirement}")
}

/// What the element shape's set a row expects reads as.
enum ElementSet {
    /// The requirements the element shape declares, in the order the clause states them.
    Stated(Vec<String>),
    /// An enumerated element shape, by the model-derived set of values it admits. The clause
    /// lists that set; which ORDER it lists it in is a property of the enumerated type rather
    /// than of this rule, so the values are compared as a set.
    Enumerated(&'static [&'static str]),
}

/// One refused request and the member the refusal must be stated at.
struct Row {
    case: &'static str,
    /// The operation's own name, as the wire routes it.
    operation: &'static str,
    /// The collection member as the REQUEST names it, which the one entry must name.
    member: &'static str,
    /// What every element of that member has to satisfy.
    set: ElementSet,
}

/// The requirement a value outside a `@length` ceiling broke.
fn at_most(bound: usize) -> String {
    format!("Member must have length less than or equal to {bound}")
}

/// The requirement a value under a `@length` floor broke.
fn at_least(bound: usize) -> String {
    format!("Member must have length greater than or equal to {bound}")
}

/// The requirement a value outside a `@pattern` broke, quoting the expression as this
/// service quotes one: unanchored.
fn pattern(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}

/// The identifier expression `CampaignIdentifier` declares, as the service quotes it.
fn campaign_identifier_expression() -> String {
    pattern(
        "(arn:[a-z-]+:partnercentral:[a-z0-9-]+:[0-9]{12}:catalog/[A-Za-z]+/campaign/)?\
         camp-[A-Za-z0-9]{13}",
    )
}

/// The whole set `CampaignIdentifiers`' elements have to satisfy (`CampaignIdentifier`
/// @length 18..200, @pattern).
fn campaign_identifier_set() -> ElementSet {
    ElementSet::Stated(vec![
        at_most(200),
        at_least(18),
        campaign_identifier_expression(),
    ])
}

/// A `ListCampaigns` naming `identifiers` as its filter, and nothing else that could fail.
fn listing(identifiers: &[&str]) -> ListCampaignsInput {
    ListCampaignsInput {
        catalog: CATALOG.to_string(),
        campaign_identifiers: Some(identifiers.iter().map(|id| (*id).to_string()).collect()),
        ..Default::default()
    }
}

/// Assert the whole refusal of ONE collection member: one entry naming it, carrying the
/// element shape's whole set and no code, and the envelope counting it once.
fn assert_one_aggregate(row: &Row, answered: &Answer) {
    let case = row.case;
    let exception = refused(case, answered);
    assert_eq!(
        exception.field_list.len(),
        1,
        "case {case:?}: expected exactly one entry about {:?}, got {:?}",
        row.member,
        exception.field_list
    );
    let entry = &exception.field_list[0];
    assert_eq!(
        entry.name, row.member,
        "case {case:?}: expected the entry to name {:?}, got {:?}",
        row.member, entry.name
    );
    assert_eq!(
        entry.code, None,
        "case {case:?}: expected no Code on a collection aggregate, got {:?}",
        entry.code
    );
    assert_requirements(case, &entry.message, &row.set);
    let expected = format!("1 validation error detected: {}", clause(row.member, &entry.message));
    assert_eq!(
        exception.message, expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        exception.message
    );
    assert!(
        !exception.message.contains('^') && !exception.message.contains('$'),
        "case {case:?}: the message quotes the model's anchors: {:?}",
        exception.message
    );
}

/// Assert `message` states the element shape's whole set, nested and closed with the
/// presence requirement.
fn assert_requirements(case: &str, message: &str, set: &ElementSet) {
    match set {
        ElementSet::Stated(expected) => {
            let stated = format!("{SET_OPEN}{}, {PRESENT}]", expected.join(", "));
            assert_eq!(
                message, stated,
                "case {case:?}: expected the element shape's declared set {stated:?}, got \
                 {message:?}"
            );
        }
        ElementSet::Enumerated(admitted_values) => {
            let open = format!("{SET_OPEN}Member must satisfy enum value set: [");
            let close = format!("], {PRESENT}]");
            let values = message
                .strip_prefix(&open)
                .and_then(|rest| rest.strip_suffix(&close))
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected the nested set {open}…{close}, got {message:?}"
                    )
                });
            let mut listed: Vec<&str> = values.split(", ").collect();
            listed.sort_unstable();
            let mut admitted: Vec<&str> = admitted_values.to_vec();
            admitted.sort_unstable();
            assert_eq!(
                listed, admitted,
                "case {case:?}: expected the values the model admits, got {message:?}"
            );
        }
    }
}

/// RULE: a constraint one element of a collection member breaks is stated at that MEMBER —
/// one entry, the element shape's whole declared set, no position and no code — whatever the
/// element shape is and however many constraints or elements offended.
#[tokio::test]
async fn an_elements_broken_constraint_is_stated_at_the_collection_member() {
    let emulator = Emulator::new();
    let rows: Vec<(Row, Answer)> = vec![
        (
            Row {
                // The recorded instance: a well-formed id and one element the expression
                // admits nowhere, at the SECOND position.
                case: "a CampaignIdentifiers element outside the identifier expression",
                operation: "ListCampaigns",
                member: "CampaignIdentifiers",
                set: campaign_identifier_set(),
            },
            emulator
                .call(
                    "ListCampaigns",
                    LIST_CAMPAIGNS_INPUT_SCHEMA,
                    &listing(&[WELL_FORMED_CAMPAIGN, "not-a-campaign-id-value"]),
                )
                .await,
        ),
        (
            Row {
                // TWO of the element shape's constraints broken by one value: 6 characters,
                // so under the length floor AND outside the expression. Still one entry.
                case: "a CampaignIdentifiers element under the length floor and outside the \
                       expression",
                operation: "ListCampaigns",
                member: "CampaignIdentifiers",
                set: campaign_identifier_set(),
            },
            emulator
                .call(
                    "ListCampaigns",
                    LIST_CAMPAIGNS_INPUT_SCHEMA,
                    &listing(&["camp-9"]),
                )
                .await,
        ),
        (
            Row {
                // TWO offending elements, at two positions: still one entry about the member.
                case: "two CampaignIdentifiers elements outside the identifier expression",
                operation: "ListCampaigns",
                member: "CampaignIdentifiers",
                set: campaign_identifier_set(),
            },
            emulator
                .call(
                    "ListCampaigns",
                    LIST_CAMPAIGNS_INPUT_SCHEMA,
                    &listing(&["not-a-campaign-id-value", "nor-is-this-one-either"]),
                )
                .await,
        ),
        (
            Row {
                // An element past the length CEILING of the same shape: 201 characters.
                case: "a CampaignIdentifiers element past the length ceiling",
                operation: "ListCampaigns",
                member: "CampaignIdentifiers",
                set: campaign_identifier_set(),
            },
            emulator
                .call(
                    "ListCampaigns",
                    LIST_CAMPAIGNS_INPUT_SCHEMA,
                    &listing(&[&"c".repeat(201)]),
                )
                .await,
        ),
        (
            Row {
                // An ENUMERATED element shape on the same operation.
                case: "a States element off the campaign-state value set",
                operation: "ListCampaigns",
                member: "States",
                set: ElementSet::Enumerated(CAMPAIGN_STATE_VALUES),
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
        (
            Row {
                // The recorded instance on the search.
                case: "a Language element off the asset-language value set",
                operation: "SearchCampaignTemplates",
                member: "Language",
                set: ElementSet::Enumerated(ASSET_LANGUAGE_VALUES),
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
            Row {
                case: "a Themes element off the theme value set",
                operation: "SearchCampaignTemplates",
                member: "Themes",
                set: ElementSet::Enumerated(THEME_VALUES),
            },
            emulator
                .call(
                    "SearchCampaignTemplates",
                    SEARCH_CAMPAIGN_TEMPLATES_INPUT_SCHEMA,
                    &SearchCampaignTemplatesInput {
                        catalog: CATALOG.to_string(),
                        themes: Some(vec!["ROBOTICS".to_string()]),
                        ..Default::default()
                    },
                )
                .await,
        ),
        (
            Row {
                case: "a CustomerSegments element off the customer-segment value set",
                operation: "SearchCampaignTemplates",
                member: "CustomerSegments",
                set: ElementSet::Enumerated(CUSTOMER_SEGMENT_VALUES),
            },
            emulator
                .call(
                    "SearchCampaignTemplates",
                    SEARCH_CAMPAIGN_TEMPLATES_INPUT_SCHEMA,
                    &SearchCampaignTemplatesInput {
                        catalog: CATALOG.to_string(),
                        customer_segments: Some(vec!["STARTUP".to_string()]),
                        ..Default::default()
                    },
                )
                .await,
        ),
        (
            Row {
                case: "an Industry element off the industry value set",
                operation: "SearchCampaignTemplates",
                member: "Industry",
                set: ElementSet::Enumerated(INDUSTRY_VALUES),
            },
            emulator
                .call(
                    "SearchCampaignTemplates",
                    SEARCH_CAMPAIGN_TEMPLATES_INPUT_SCHEMA,
                    &SearchCampaignTemplatesInput {
                        catalog: CATALOG.to_string(),
                        industry: Some(vec!["AGRICULTURE".to_string()]),
                        ..Default::default()
                    },
                )
                .await,
        ),
        (
            Row {
                case: "a Collection element off the template-collection value set",
                operation: "SearchCampaignTemplates",
                member: "Collection",
                set: ElementSet::Enumerated(CAMPAIGN_TEMPLATE_COLLECTION_VALUES),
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
        (
            Row {
                // An element shape declaring a `@length` and NO expression (`UseCaseFilter`
                // @length 1..100): the set is the two bounds alone.
                case: "an empty UseCase element under the length floor",
                operation: "SearchCampaignTemplates",
                member: "UseCase",
                set: ElementSet::Stated(vec![at_most(100), at_least(1)]),
            },
            emulator
                .call(
                    "SearchCampaignTemplates",
                    SEARCH_CAMPAIGN_TEMPLATES_INPUT_SCHEMA,
                    &SearchCampaignTemplatesInput {
                        catalog: CATALOG.to_string(),
                        use_case: Some(vec![String::new()]),
                        ..Default::default()
                    },
                )
                .await,
        ),
        (
            Row {
                // A third operation, whose collection is `@required` (`TagKey` @length
                // 1..128, @pattern).
                case: "a TagKeys element outside the tag-key expression",
                operation: "UntagResource",
                member: "TagKeys",
                set: ElementSet::Stated(vec![
                    at_most(128),
                    at_least(1),
                    pattern("([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)"),
                ]),
            },
            emulator
                .call(
                    "UntagResource",
                    UNTAG_RESOURCE_INPUT_SCHEMA,
                    &UntagResourceInput {
                        resource_arn: WELL_FORMED_ARN.to_string(),
                        tag_keys: vec!["owner?!".to_string()],
                    },
                )
                .await,
        ),
    ];

    for (row, answered) in &rows {
        assert_one_aggregate(row, answered);
        assert!(
            !answered.mentions("NotImplemented"),
            "case {:?}: {} must refuse the input before reaching its handler, got {}",
            row.case,
            row.operation,
            answered.render()
        );
        // Neither the element's position nor the step into the collection is a member of
        // the request, and the aggregate carries no `Code` member at all.
        let indexed = format!("{}.1", row.member);
        for forbidden in [".Member", indexed.as_str(), "Code"] {
            assert!(
                !answered.mentions(forbidden),
                "case {:?}: the body must not report {forbidden:?}, got {}",
                row.case,
                answered.render()
            );
        }
    }
}

/// RULE: where a scalar member fails in the same request, its entry is stated BEFORE the
/// collection aggregate, in `FieldList` and in `Message` alike.
#[tokio::test]
async fn a_scalar_member_is_stated_before_a_collection_aggregate() {
    let emulator = Emulator::new();
    // The rows differ along the scalar member's constraint class and the collection whose
    // element offended.
    let rows: Vec<(&str, &str, &str, Answer)> = vec![
        (
            // The recorded instance: a page size under its `@range` floor beside a bad
            // language filter.
            "a page size under its floor and a Language element off the value set",
            "MaxResults",
            "Language",
            emulator
                .call(
                    "SearchCampaignTemplates",
                    SEARCH_CAMPAIGN_TEMPLATES_INPUT_SCHEMA,
                    &SearchCampaignTemplatesInput {
                        catalog: CATALOG.to_string(),
                        max_results: Some(0),
                        language: Some(vec!["xx".to_string()]),
                        ..Default::default()
                    },
                )
                .await,
        ),
        (
            // Another scalar class (a `@length` floor) and another collection.
            "an empty continuation token and a CampaignIdentifiers element outside the \
             expression",
            "NextToken",
            "CampaignIdentifiers",
            emulator
                .call(
                    "ListCampaigns",
                    LIST_CAMPAIGNS_INPUT_SCHEMA,
                    &ListCampaignsInput {
                        catalog: CATALOG.to_string(),
                        next_token: Some(String::new()),
                        campaign_identifiers: Some(vec!["not-a-campaign-id-value".to_string()]),
                        ..Default::default()
                    },
                )
                .await,
        ),
    ];

    for (case, scalar, collection, answered) in &rows {
        let exception = refused(case, answered);
        let named: Vec<&str> = exception
            .field_list
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(
            named,
            vec![*scalar, *collection],
            "case {case:?}: expected the scalar member first, got {named:?}"
        );
        assert!(
            exception
                .message
                .starts_with("2 validation errors detected: "),
            "case {case:?}: expected the plural envelope, got {:?}",
            exception.message
        );
        // And the sentence states the entries in that same order, each as its own entry
        // words it.
        let stated: String = exception
            .field_list
            .iter()
            .map(|entry| clause(&entry.name, &entry.message))
            .collect::<Vec<String>>()
            .join("; ");
        let expected = format!("2 validation errors detected: {stated}");
        assert_eq!(
            exception.message, expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            exception.message
        );
    }
}
