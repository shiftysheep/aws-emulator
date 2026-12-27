// SPDX-License-Identifier: CC0-1.0

//! How a `SearchPublicRecords` filter condition COMPARES its operand against the values a
//! record holds.
//!
//! A condition is matched under the comparison the compared member's own modelled type
//! documents, not byte for byte:
//!
//! * `DomainName` is "FQDN per RFC-1035/1123, case-insensitive, at least two labels"
//!   (`smithy_query(query="doc", shape="DomainName")`), so every domain — the `domain`
//!   field, and the `identifier` union's domain member — is matched with case folded.
//! * `ProvenanceRelation` states what the filter takes for a relation: "The `provenance`
//!   filter on SearchPublicRecords and ARD takes these values or `authoritative`,
//!   `discovered` and `federated`, in any case"
//!   (`smithy_query(query="doc", shape="ProvenanceRelation")`), so an operand naming a
//!   relation in either documented spelling and any case selects the records that relation
//!   links, and `$ne` on one excludes exactly those records.
//!
//! Every other value is matched as the record publishes it: a record type, a descriptor
//! slot key, a version string, a provenance source and a URI identifier carry no such
//! rule, and the rows below hold them to that.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves
//! on its socket.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_agentdiscovery_belfryglobaldp::ops::types::{
    Identifier, ProvenanceLink, PublicRecord, TrustManifest, PROVENANCE_RELATION_VALUES,
};
use service_com_amazonaws_agentdiscovery_belfryglobaldp::state::{
    identifier_value, ComAmazonawsAgentdiscoveryBelfryglobaldpState,
};
use service_com_amazonaws_agentdiscovery_belfryglobaldp::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::public_record_search::search;

/// The contributor the seeded manifests attribute their claims to.
const CONTRIBUTOR: &str = "did:web:registry.example";

/// One record of the seeded index, in the members a comparison rule is about.
#[derive(Debug)]
struct Indexed {
    identifier: Identifier,
    /// The domain the record is published under, where it has one.
    domain: Option<&'static str>,
    record_type: &'static str,
    /// The record's one provenance link, as a (`relation`, `sourceId`) pair, or none
    /// where the record carries no trust manifest at all.
    provenance: Option<(&'static str, &'static str)>,
}

/// The seeded index: records whose domains are published in MIXED case, whose identifiers
/// take both forms of the union, and whose provenance links span every relation of the
/// model's `ProvenanceRelation` — plus one carrying neither a domain nor a manifest, which
/// is what `$ne` has to admit.
fn indexed() -> Vec<Indexed> {
    vec![
        Indexed {
            identifier: Identifier::Domain("Payments.Agents.Example.COM".to_string()),
            domain: Some("Payments.Agents.Example.COM"),
            record_type: "AGENT",
            provenance: Some(("publishedFrom", "https://acme.example/publish")),
        },
        Indexed {
            identifier: Identifier::Uri("https://tools.example.com/MCP/Invoices".to_string()),
            domain: Some("tools.example.com"),
            record_type: "TOOL",
            provenance: Some(("discoveredFrom", "crawler-seed")),
        },
        Indexed {
            identifier: Identifier::Domain("peer.example.net".to_string()),
            domain: Some("peer.example.net"),
            record_type: "SKILL",
            provenance: Some(("federatedFrom", "https://partner.example/registry")),
        },
        Indexed {
            identifier: Identifier::Uri("urn:example:unattributed".to_string()),
            domain: None,
            record_type: "GATEWAY",
            provenance: None,
        },
    ]
}

/// The record one entry publishes, as the index holds it.
fn public_record(entry: &Indexed) -> PublicRecord {
    let trust_manifests = entry.provenance.map(|(relation, source_id)| {
        vec![TrustManifest {
            contributor: CONTRIBUTOR.to_string(),
            provenance: Some(vec![ProvenanceLink {
                relation: relation.to_string(),
                source_id: source_id.to_string(),
            }]),
        }]
    });
    PublicRecord {
        identifier: entry.identifier.clone(),
        display_name: identifier_value(&entry.identifier).to_string(),
        description: None,
        record_type: entry.record_type.to_string(),
        domain: entry.domain.map(str::to_string),
        descriptors: None,
        trust_manifests,
        record_version: None,
        created_at: None,
        updated_at: None,
    }
}

/// A router serving this service over the index above.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    {
        let state = engine.state::<ComAmazonawsAgentdiscoveryBelfryglobaldpState>();
        let mut index = state.lock();
        for entry in indexed().iter() {
            index.insert_record(public_record(entry));
        }
    }
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router
}

/// The identifiers of the seeded index, in the order it was published in.
fn seeded_identifiers() -> Vec<String> {
    indexed()
        .iter()
        .map(|entry| identifier_value(&entry.identifier).to_string())
        .collect()
}

/// The identifier of the record at `position` of the seeded index.
fn held(position: usize) -> String {
    seeded_identifiers()
        .get(position)
        .cloned()
        .unwrap_or_else(|| panic!("the seeded index holds a record at {position}"))
}

/// Every record of the seeded index except the ones at `positions`.
fn all_but(positions: &[usize]) -> Vec<String> {
    seeded_identifiers()
        .into_iter()
        .enumerate()
        .filter(|(position, _)| !positions.contains(position))
        .map(|(_, identifier)| identifier)
        .collect()
}

/// The records one filter expression selects, in the order the search reports them.
async fn selected(case: &str, router: &MultiServiceRouter, filters: &Value) -> Vec<String> {
    let body = json!({ "filters": filters, "maxResults": 100 });
    let (status, response) = search(router, &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200, got {status}: {response}"
    );
    response["records"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: records must be a list, got {response}"))
        .iter()
        .map(|record| {
            let identifier = &record["identifier"];
            identifier["domain"]
                .as_str()
                .or_else(|| identifier["uri"].as_str())
                .unwrap_or_else(|| {
                    panic!("case {case:?}: an identifier names domain or uri, got {identifier}")
                })
                .to_string()
        })
        .collect()
}

/// A condition selects the records its operand names under the comparison the compared
/// type documents — over every operator, every documented spelling of a relation, and
/// both the fields the rule reaches and the ones it does not.
#[tokio::test]
async fn a_condition_compares_a_value_the_way_its_type_documents() {
    let router = router();
    // The rows differ along the field, the operator, the spelling and case of the
    // operand, and how many records the condition admits.
    let cases: Vec<(&str, Value, Vec<String>)> = vec![
        // `provenance`, by relation: each documented spelling of each relation, in the
        // case the model publishes it in and in others.
        (
            "$eq on provenance by the published relation",
            json!({ "provenance": { "$eq": "publishedFrom" } }),
            vec![held(0)],
        ),
        (
            "$eq on provenance by an upper-case relation",
            json!({ "provenance": { "$eq": "PUBLISHEDFROM" } }),
            vec![held(0)],
        ),
        (
            "$eq on provenance by a lower-case relation",
            json!({ "provenance": { "$eq": "publishedfrom" } }),
            vec![held(0)],
        ),
        (
            "$eq on provenance by a mixed-case relation",
            json!({ "provenance": { "$eq": "PublishedFrom" } }),
            vec![held(0)],
        ),
        (
            "$eq on provenance by the alternative spelling of publishedFrom",
            json!({ "provenance": { "$eq": "authoritative" } }),
            vec![held(0)],
        ),
        (
            "$eq on provenance by that alternative spelling upper-cased",
            json!({ "provenance": { "$eq": "AUTHORITATIVE" } }),
            vec![held(0)],
        ),
        (
            "$eq on provenance by the discovered relation",
            json!({ "provenance": { "$eq": "DiscoveredFrom" } }),
            vec![held(1)],
        ),
        (
            "$eq on provenance by the alternative spelling of discoveredFrom",
            json!({ "provenance": { "$eq": "discovered" } }),
            vec![held(1)],
        ),
        (
            "$eq on provenance by that alternative spelling upper-cased",
            json!({ "provenance": { "$eq": "DISCOVERED" } }),
            vec![held(1)],
        ),
        (
            "$eq on provenance by the federated relation",
            json!({ "provenance": { "$eq": "FEDERATEDFROM" } }),
            vec![held(2)],
        ),
        (
            "$eq on provenance by the alternative spelling of federatedFrom",
            json!({ "provenance": { "$eq": "Federated" } }),
            vec![held(2)],
        ),
        (
            // Only the three alternatives the documentation names are relations; the
            // stem of a relation value is not one of them.
            "$eq on provenance by a spelling the model does not name",
            json!({ "provenance": { "$eq": "published" } }),
            Vec::new(),
        ),
        // `provenance`, by source: a `sourceId` is a `trustUri` and carries no
        // case-insensitivity, so it is matched as the record publishes it.
        (
            "$eq on provenance by the published source",
            json!({ "provenance": { "$eq": "https://acme.example/publish" } }),
            vec![held(0)],
        ),
        (
            "$eq on provenance by a source in another case",
            json!({ "provenance": { "$eq": "HTTPS://ACME.EXAMPLE/PUBLISH" } }),
            Vec::new(),
        ),
        (
            "$eq on provenance by a source that is not a URI",
            json!({ "provenance": { "$eq": "crawler-seed" } }),
            vec![held(1)],
        ),
        // `$ne` on a relation excludes exactly the records that relation links, whichever
        // documented spelling names it; a record carrying no provenance at all satisfies
        // it.
        (
            "$ne on provenance by an alternative spelling",
            json!({ "provenance": { "$ne": "discovered" } }),
            all_but(&[1]),
        ),
        (
            "$ne on provenance by an upper-case relation",
            json!({ "provenance": { "$ne": "DISCOVEREDFROM" } }),
            all_but(&[1]),
        ),
        (
            "$ne on provenance by the alternative spelling of publishedFrom",
            json!({ "provenance": { "$ne": "authoritative" } }),
            all_but(&[0]),
        ),
        (
            "$in on provenance over alternative spellings",
            json!({ "provenance": { "$in": ["AUTHORITATIVE", "federated"] } }),
            vec![held(0), held(2)],
        ),
        // `domain`: a case-insensitive name, published here in mixed case.
        (
            "$eq on a domain spelled in lower case",
            json!({ "domain": { "$eq": "payments.agents.example.com" } }),
            vec![held(0)],
        ),
        (
            "$eq on a domain spelled in upper case",
            json!({ "domain": { "$eq": "PAYMENTS.AGENTS.EXAMPLE.COM" } }),
            vec![held(0)],
        ),
        (
            "$eq on a domain the index holds in lower case, spelled in mixed case",
            json!({ "domain": { "$eq": "Tools.Example.Com" } }),
            vec![held(1)],
        ),
        (
            "$ne on a domain in another case, which a record carrying no domain satisfies",
            json!({ "domain": { "$ne": "payments.agents.example.com" } }),
            all_but(&[0]),
        ),
        (
            "$in on domains in other cases",
            json!({ "domain": { "$in": ["PAYMENTS.AGENTS.EXAMPLE.COM", "PEER.example.NET"] } }),
            vec![held(0), held(2)],
        ),
        // `identifier`: its domain member is the same case-insensitive name, its URI
        // member is not.
        (
            "$eq on a domain identifier in another case",
            json!({ "identifier": { "$eq": "payments.agents.example.com" } }),
            vec![held(0)],
        ),
        (
            "$prefix on a domain identifier in another case",
            json!({ "identifier": { "$prefix": "PAYMENTS." } }),
            vec![held(0)],
        ),
        (
            "$eq on a URI identifier as the record publishes it",
            json!({ "identifier": { "$eq": "https://tools.example.com/MCP/Invoices" } }),
            vec![held(1)],
        ),
        (
            "$eq on a URI identifier in another case",
            json!({ "identifier": { "$eq": "https://tools.example.com/mcp/invoices" } }),
            Vec::new(),
        ),
        // `recordType`: the enumerated values, as the model spells them.
        (
            "$eq on the record type the model spells",
            json!({ "recordType": { "$eq": "AGENT" } }),
            vec![held(0)],
        ),
        (
            "$eq on a record type in another case",
            json!({ "recordType": { "$eq": "agent" } }),
            Vec::new(),
        ),
    ];

    for (case, filters, expected) in cases {
        let reported = selected(case, &router, &filters).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {expected:?}, got {reported:?}"
        );
    }
}

/// Every documented spelling of one relation selects the SAME records, and `$ne` on any
/// of them selects exactly the rest of the index — so a caller using a documented operand
/// never gets a silently wider or narrower result set than one using another.
///
/// The relations are the model's own (`PROVENANCE_RELATION_VALUES`); the alternative
/// spellings are the ones `ProvenanceRelation` names for the filter.
#[tokio::test]
async fn every_documented_spelling_of_a_relation_selects_the_same_records() {
    let router = router();
    let all = seeded_identifiers();
    // Each relation beside the alternative spelling the documentation pairs with it.
    let alternatives: Vec<(&str, &str)> = vec![
        ("publishedFrom", "authoritative"),
        ("discoveredFrom", "discovered"),
        ("federatedFrom", "federated"),
    ];
    for relation in PROVENANCE_RELATION_VALUES {
        let (_, alternative) = alternatives
            .iter()
            .find(|(named, _)| named == relation)
            .unwrap_or_else(|| panic!("case {relation:?}: the model's relation has a spelling"));
        let spellings = [
            (*relation).to_string(),
            relation.to_ascii_uppercase(),
            relation.to_ascii_lowercase(),
            (*alternative).to_string(),
            alternative.to_ascii_uppercase(),
        ];
        let mut selections: Vec<Vec<String>> = Vec::new();
        for spelling in &spellings {
            let case = format!("$eq on provenance {spelling:?}");
            let matched = selected(
                &case,
                &router,
                &json!({ "provenance": { "$eq": spelling } }),
            )
            .await;
            assert!(
                !matched.is_empty(),
                "case {case:?}: a documented spelling of {relation:?} selects the records it links, got none"
            );
            let excluded = selected(
                &format!("$ne on provenance {spelling:?}"),
                &router,
                &json!({ "provenance": { "$ne": spelling } }),
            )
            .await;
            let rest: Vec<String> = all
                .iter()
                .filter(|identifier| !matched.contains(identifier))
                .cloned()
                .collect();
            assert_eq!(
                excluded, rest,
                "case {case:?}: expected $ne to select {rest:?}, got {excluded:?}"
            );
            selections.push(matched);
        }
        let first = selections
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {relation:?}: the relation has spellings"));
        for (spelling, matched) in spellings.iter().zip(selections.iter()) {
            assert_eq!(
                matched, &first,
                "case {spelling:?}: expected the same records as {:?}, {first:?}, got {matched:?}",
                spellings[0]
            );
        }
    }
}
