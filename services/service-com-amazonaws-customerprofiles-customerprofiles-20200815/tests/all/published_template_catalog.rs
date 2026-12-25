// SPDX-License-Identifier: CC0-1.0

//! The MEMBERSHIP of the published profile-object-type template catalog: which templates
//! `ListProfileObjectTypeTemplates` reports, how an entry that reads no source application
//! is serialized, and that every identifier the listing reports resolves through
//! `GetProfileObjectTypeTemplate` while a near-miss of one does not.
//!
//! The rule under test: the catalog is REFERENCE DATA the service publishes — the same set
//! for every account, Region and caller, in the service's own order — so each of its
//! entries is reported with exactly the identity the service publishes it under, a
//! `TemplateId` plus the source application and source object it reads, and those two
//! members are ABSENT (not back-filled) for a standard object type the service defines,
//! which reads no source. `ListProfileObjectTypeTemplateItem` is what makes them optional
//! (`smithy_query(query="shape", shape="ListProfileObjectTypeTemplateItem")`).
//!
//! Each half of a connector entry's `TemplateId` is spelled as its OWN API spells it: the
//! source application as the service's connector type names it
//! (`smithy_query(query="shape", shape="SourceConnectorType")` lists `Salesforce`,
//! `Marketo`, `Zendesk`, `Servicenow`, `S3`) and the source object as that application's
//! API names its objects.
//!
//! The rows below span the classes the rule generalises over: an entry with no source at
//! all, a family of entries of one source whose objects are the channels of that source,
//! entries whose source object is spelled in upper camel case, entries whose source object
//! is spelled in lower case and plural, entries whose source objects are the lower
//! snake-case tables of the application's own database, a source whose name repeats in the
//! object it reads, and an entry whose source application is the service itself. The
//! near-miss rows differ from a published identifier only in case or in number, which is
//! what a client that guesses an identifier — or spells an application the way prose names
//! it rather than the way its API does — instead of reading it off the listing gets wrong.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing is this crate's one test harness, in
//! `tests/all/domain_profile_lifecycle.rs`.

use serde_json::Value;

use crate::domain_profile_lifecycle::{error_code, Emulator};
use crate::profile_object_type_template_surface::listed_templates;

/// One entry of the published catalog: the identifier it is published under, and the
/// source it reads — `None` for a standard object type the service defines.
struct Published {
    /// `TemplateId`, as the catalog publishes it.
    template_id: &'static str,
    /// `SourceName`, or `None` for an entry that names no source application.
    source_name: Option<&'static str>,
    /// `SourceObject`, unset for the same reason.
    source_object: Option<&'static str>,
}

/// Entries the catalog publishes, in the order it publishes them.
///
/// The contact of the contact centre reads no source and so carries neither member; the
/// campaign entries are one per channel a campaign writes an event on (the event types the
/// campaign service's own API names); the Salesforce entries spell their source objects as
/// that application spells them, in upper camel case, the Zendesk and Marketo entries spell
/// theirs in lower case and plural, and the service-management entries spell theirs as the
/// tables of that application's own database, in lower snake case, under the application
/// name the service's connector type publishes; the contact-trace-record entries name the
/// record itself as both the source and the object they read, one per rule for associating
/// a record with a profile; and the last entries read the directory a customer signs in
/// through, the cases the contact centre records, and the service's own recommendation,
/// whose source application is the service itself.
const PUBLISHED: &[Published] = &[
    Published {
        template_id: "_contact",
        source_name: None,
        source_object: None,
    },
    Published {
        template_id: "Campaign-Email",
        source_name: Some("Campaign"),
        source_object: Some("Email"),
    },
    Published {
        template_id: "Campaign-SMS",
        source_name: Some("Campaign"),
        source_object: Some("SMS"),
    },
    Published {
        template_id: "Campaign-Telephony",
        source_name: Some("Campaign"),
        source_object: Some("Telephony"),
    },
    Published {
        template_id: "Campaign-WhatsApp",
        source_name: Some("Campaign"),
        source_object: Some("WhatsApp"),
    },
    Published {
        template_id: "Campaign-WebNotification",
        source_name: Some("Campaign"),
        source_object: Some("WebNotification"),
    },
    Published {
        template_id: "Campaign-Orchestration",
        source_name: Some("Campaign"),
        source_object: Some("Orchestration"),
    },
    Published {
        template_id: "Campaign-Task",
        source_name: Some("Campaign"),
        source_object: Some("Task"),
    },
    Published {
        template_id: "Salesforce-Account",
        source_name: Some("Salesforce"),
        source_object: Some("Account"),
    },
    Published {
        template_id: "Salesforce-Asset",
        source_name: Some("Salesforce"),
        source_object: Some("Asset"),
    },
    Published {
        template_id: "Salesforce-Contact",
        source_name: Some("Salesforce"),
        source_object: Some("Contact"),
    },
    Published {
        template_id: "Segment-Identify",
        source_name: Some("Segment"),
        source_object: Some("Identify"),
    },
    Published {
        template_id: "Zendesk-users",
        source_name: Some("Zendesk"),
        source_object: Some("users"),
    },
    Published {
        template_id: "Zendesk-tickets",
        source_name: Some("Zendesk"),
        source_object: Some("tickets"),
    },
    Published {
        template_id: "CTR-AutoAssociateOnly",
        source_name: Some("CTR"),
        source_object: Some("CTR"),
    },
    Published {
        template_id: "CTR",
        source_name: Some("CTR"),
        source_object: Some("CTR"),
    },
    Published {
        template_id: "Marketo-leads",
        source_name: Some("Marketo"),
        source_object: Some("leads"),
    },
    Published {
        template_id: "Servicenow-sys_user",
        source_name: Some("Servicenow"),
        source_object: Some("sys_user"),
    },
    Published {
        template_id: "Servicenow-task",
        source_name: Some("Servicenow"),
        source_object: Some("task"),
    },
    Published {
        template_id: "Servicenow-incident",
        source_name: Some("Servicenow"),
        source_object: Some("incident"),
    },
    Published {
        template_id: "CTR-NoInferred",
        source_name: Some("CTR"),
        source_object: Some("CTR"),
    },
    Published {
        template_id: "Shopify-Customer",
        source_name: Some("Shopify"),
        source_object: Some("Customer"),
    },
    Published {
        template_id: "Shopify-DraftOrder",
        source_name: Some("Shopify"),
        source_object: Some("DraftOrder"),
    },
    Published {
        template_id: "Shopify-Order",
        source_name: Some("Shopify"),
        source_object: Some("Order"),
    },
    Published {
        template_id: "Cognito-attributes",
        source_name: Some("Cognito"),
        source_object: Some("attributes"),
    },
    Published {
        template_id: "Connect-case",
        source_name: Some("Connect"),
        source_object: Some("case"),
    },
    Published {
        template_id: "Recommendation",
        source_name: Some("CustomerProfiles"),
        source_object: Some("Recommendation"),
    },
];

/// The whole catalog as the listing reports it, read with the largest page the model
/// admits so one page carries it all.
async fn whole_catalog(emulator: &Emulator, case: &str) -> Vec<Value> {
    let (items, next_token) = listed_templates(emulator, case, "?max-results=100").await;
    assert_eq!(
        next_token, None,
        "case {case:?}: a page carrying the whole catalogue hands back no token, got \
         {next_token:?}"
    );
    items
}

/// The member `member` of `item`, as text, or `None` when the item does not carry it.
fn member(item: &Value, member: &str) -> Option<String> {
    item.get(member)
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// RULE: every entry the service publishes is reported by the listing with exactly the
/// identity it is published under — and an entry that reads no source application reports
/// `SourceName` and `SourceObject` as ABSENT rather than back-filled.
#[tokio::test]
async fn every_published_template_is_listed_with_the_identity_it_is_published_under() {
    let emulator = Emulator::new();
    let items = whole_catalog(&emulator, "the whole catalogue").await;

    for expected in PUBLISHED {
        let case = expected.template_id;
        let listed = items
            .iter()
            .find(|item| member(item, "TemplateId").as_deref() == Some(case));
        let Some(listed) = listed else {
            panic!(
                "case {case:?}: the catalogue must publish this template, got {:?}",
                items
                    .iter()
                    .filter_map(|item| member(item, "TemplateId"))
                    .collect::<Vec<_>>()
            );
        };
        assert_eq!(
            (
                member(listed, "SourceName"),
                member(listed, "SourceObject")
            ),
            (
                expected.source_name.map(str::to_string),
                expected.source_object.map(str::to_string)
            ),
            "case {case:?}: expected the published source and object, got {listed:?}"
        );
        // An entry with no source names neither member at all: the two are optional in the
        // model, so an absent one is absent from the serialized item rather than null.
        for absent in ["SourceName", "SourceObject"] {
            if expected.source_name.is_none() {
                assert!(
                    listed.get(absent).is_none(),
                    "case {case:?}: an entry that reads no source application must omit \
                     {absent}, got {listed:?}"
                );
            }
        }
    }

    // The catalogue is published in ONE order, so the entries above appear in the order
    // they are stated in, whatever else the catalogue holds between them.
    let positions: Vec<usize> = PUBLISHED
        .iter()
        .map(|expected| {
            items
                .iter()
                .position(|item| member(item, "TemplateId").as_deref() == Some(expected.template_id))
                .unwrap_or_else(|| panic!("case {:?}: a published template", expected.template_id))
        })
        .collect();
    let mut ascending = positions.clone();
    ascending.sort_unstable();
    assert_eq!(
        positions, ascending,
        "the catalogue must report the published entries in the published order, got \
         {positions:?} for {:?}",
        PUBLISHED
            .iter()
            .map(|expected| expected.template_id)
            .collect::<Vec<_>>()
    );
}

/// RULE: a published identifier resolves through the single-template read, which reports
/// the same identity the listing does — so a client can take a `TemplateId` off the
/// listing and read that template.
#[tokio::test]
async fn every_published_template_resolves_through_the_single_template_read() {
    let emulator = Emulator::new();

    for expected in PUBLISHED {
        let case = expected.template_id;
        let (status, body) = emulator
            .send("GET", &format!("/templates/{case}"), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a published template must be served, got {status} {body:?}"
        );
        assert_eq!(
            (
                member(&body, "TemplateId"),
                member(&body, "SourceName"),
                member(&body, "SourceObject")
            ),
            (
                Some(case.to_string()),
                expected.source_name.map(str::to_string),
                expected.source_object.map(str::to_string)
            ),
            "case {case:?}: the read must report the published identity, got {body:?}"
        );
    }
}

/// RULE: the catalogue is matched as written, so an identifier that differs from a
/// published one only in case or in number is no template at all — it is absent from the
/// listing and `ResourceNotFoundException` (404) on a read.
#[tokio::test]
async fn a_near_miss_of_a_published_identifier_is_no_template() {
    let emulator = Emulator::new();
    let items = whole_catalog(&emulator, "the whole catalogue").await;
    let published: Vec<String> = items
        .iter()
        .filter_map(|item| member(item, "TemplateId"))
        .collect();

    for case in [
        // The singular of an entry published in the plural, and the reverse.
        "Zendesk-User",
        "Zendesk-Ticket",
        "Salesforce-Accounts",
        "Shopify-Customers",
        // The same identifier in another case.
        "zendesk-users",
        "campaign-email",
        "_Contact",
        // A channel of a published family that the family does not carry.
        "Campaign-Fax",
        // An application spelled the way prose names it rather than the way the service's
        // own connector type and that application's API spell it.
        "ServiceNow-Incident",
        "ServiceNow-System_User",
        "Servicenow-Incident",
        "Marketo-Lead",
        "Cognito-Attributes",
        "Connect-Case",
        // A standard object type without the underscore the service writes it with.
        "contact",
    ] {
        assert!(
            !published.contains(&case.to_string()),
            "case {case:?}: the catalogue must not publish a near-miss of an identifier, \
             got {published:?}"
        );
        let (status, error_type, body) = emulator
            .send_parts("GET", &format!("/templates/{case}"), None)
            .await;
        assert_eq!(
            (status, error_code(&body), error_type.as_str()),
            (404, "ResourceNotFoundException", "ResourceNotFoundException"),
            "case {case:?}: expected 404 ResourceNotFoundException in the body and the \
             error-type header, got {status} {error_type:?} {body:?}"
        );
    }
}
