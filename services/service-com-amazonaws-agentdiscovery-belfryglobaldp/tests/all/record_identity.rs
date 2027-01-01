// SPDX-License-Identifier: CC0-1.0

//! Which publications the index treats as ONE public record.
//!
//! `Identifier` is a discriminated union — "exactly one member is set"
//! (`smithy_query(query="shape", shape="Identifier")`) — so an identity is the member that
//! is set together with the value it carries, compared the way that member's own modelled
//! type documents:
//!
//! * the domain member is a `DomainName`, "FQDN per RFC-1035/1123, case-insensitive, at
//!   least two labels" (`smithy_query(query="doc", shape="DomainName")`), so two spellings
//!   differing only in ASCII case are the one identity;
//! * the URI member is an "arbitrary resolvable URI (urn / url / did)" and documents no such
//!   rule, so it identifies a record as the text it is;
//! * two identifiers setting different members are different identities, whatever text they
//!   carry.
//!
//! Re-publishing an identity the index already holds updates that record in place, so the
//! index holds one record per identity and a search reports it once — under the same
//! comparison a condition on `identifier` applies.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves on
//! its socket.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_agentdiscovery_belfryglobaldp::ops::types::{Identifier, PublicRecord};
use service_com_amazonaws_agentdiscovery_belfryglobaldp::state::ComAmazonawsAgentdiscoveryBelfryglobaldpState;
use service_com_amazonaws_agentdiscovery_belfryglobaldp::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::public_record_search::search;

/// The display name the first publication of an identity carries.
const FIRST: &str = "First Publication";
/// The display name the second publication carries, so a record the second replaced is
/// recognisable from the one it replaced.
const SECOND: &str = "Second Publication";

/// The record a publication writes: the members this suite is about, with everything
/// optional left off.
fn record(identifier: &Identifier, display_name: &str) -> PublicRecord {
    PublicRecord {
        identifier: identifier.clone(),
        display_name: display_name.to_string(),
        description: None,
        record_type: "AGENT".to_string(),
        domain: None,
        descriptors: None,
        trust_manifests: None,
        record_version: None,
        created_at: None,
        updated_at: None,
    }
}

/// A router serving this service over an index `publications` were published into, in order.
fn router_over(publications: &[PublicRecord]) -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    {
        let state = engine.state::<ComAmazonawsAgentdiscoveryBelfryglobaldpState>();
        let mut index = state.lock();
        for published in publications {
            index.insert_record(published.clone());
        }
    }
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router
}

/// The display name of each record a search reports, in the order it reports them.
async fn reported_display_names(
    case: &str,
    router: &MultiServiceRouter,
    body: &Value,
) -> Vec<String> {
    let (status, response) = search(router, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200, got {status}: {response}"
    );
    response["records"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: records must be a list, got {response}"))
        .iter()
        .map(|record| {
            record["displayName"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: a record carries a displayName, got {record}")
                })
                .to_string()
        })
        .collect()
}

/// One publication pair: an identity published, then published again under `again`.
#[derive(Debug)]
struct Case {
    name: &'static str,
    first: Identifier,
    again: Identifier,
    /// The display names the index holds after both publications, in publication order:
    /// one entry where `again` names the identity `first` already holds, two where it
    /// names another identity.
    reported: Vec<&'static str>,
    /// The operand an `identifier` condition is spelled with after both publications …
    operand: &'static str,
    /// … and the display names that condition selects, under the comparison the compared
    /// member's type documents.
    selected: Vec<&'static str>,
}

/// The rows differ along the union member that is set, which of a domain's labels are
/// spelled in another case, whether the second publication names the same identity at all,
/// and how many records the index then holds.
fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "a domain identity re-published with every label in upper case",
            first: Identifier::Domain("payments.agents.example.com".to_string()),
            again: Identifier::Domain("PAYMENTS.AGENTS.EXAMPLE.COM".to_string()),
            reported: vec![SECOND],
            operand: "payments.agents.example.com",
            selected: vec![SECOND],
        },
        Case {
            name: "a domain identity re-published with single labels in another case",
            first: Identifier::Domain("Support.Agents.Example.Org".to_string()),
            again: Identifier::Domain("support.Agents.EXAMPLE.org".to_string()),
            reported: vec![SECOND],
            operand: "SUPPORT.AGENTS.EXAMPLE.ORG",
            selected: vec![SECOND],
        },
        Case {
            name: "a domain identity re-published as published",
            first: Identifier::Domain("telemetry.example.net".to_string()),
            again: Identifier::Domain("telemetry.example.net".to_string()),
            reported: vec![SECOND],
            operand: "telemetry.example.net",
            selected: vec![SECOND],
        },
        Case {
            name: "another domain, differing in a label's text and not its case",
            first: Identifier::Domain("alpha.example.net".to_string()),
            again: Identifier::Domain("beta.example.net".to_string()),
            reported: vec![FIRST, SECOND],
            operand: "beta.example.net",
            selected: vec![SECOND],
        },
        Case {
            name: "a URI identity re-published as published",
            first: Identifier::Uri("https://tools.example.com/MCP/Invoices".to_string()),
            again: Identifier::Uri("https://tools.example.com/MCP/Invoices".to_string()),
            reported: vec![SECOND],
            operand: "https://tools.example.com/MCP/Invoices",
            selected: vec![SECOND],
        },
        Case {
            // A URI documents no case rule, so another case of one is another identity —
            // and a condition on it compares the text as published, selecting only the
            // record spelled that way.
            name: "a URI published in another case",
            first: Identifier::Uri("https://tools.example.com/MCP/Invoices".to_string()),
            again: Identifier::Uri("https://tools.example.com/mcp/invoices".to_string()),
            reported: vec![FIRST, SECOND],
            operand: "https://tools.example.com/mcp/invoices",
            selected: vec![SECOND],
        },
        Case {
            // The union discriminates: the same text as a domain and as a URI is two
            // identities. A condition compares VALUES, not identities, so one operand can
            // still name both records' values.
            name: "the same text set as a domain and as a URI",
            first: Identifier::Domain("gateway.example.com".to_string()),
            again: Identifier::Uri("gateway.example.com".to_string()),
            reported: vec![FIRST, SECOND],
            operand: "gateway.example.com",
            selected: vec![FIRST, SECOND],
        },
        Case {
            name: "a URI published beside the domain of another case",
            first: Identifier::Domain("Ledger.Example.Org".to_string()),
            again: Identifier::Uri("did:web:ledger.example.org".to_string()),
            reported: vec![FIRST, SECOND],
            operand: "ledger.example.org",
            selected: vec![FIRST],
        },
    ]
}

/// An identity published twice is one record: the second publication replaces the first
/// whenever the two identifiers name the same identity under the comparison the set member's
/// type documents, and is listed beside it when they do not.
#[tokio::test]
async fn an_identity_published_twice_is_held_once() {
    for case in cases() {
        let name = case.name;
        let router = router_over(&[record(&case.first, FIRST), record(&case.again, SECOND)]);

        let reported = reported_display_names(name, &router, &json!({ "maxResults": 100 })).await;
        assert_eq!(
            reported, case.reported,
            "case {name:?}: expected the index to hold {:?}, got {reported:?}",
            case.reported
        );

        let operand = case.operand;
        let selected = reported_display_names(
            name,
            &router,
            &json!({
                "filters": { "identifier": { "$eq": operand } },
                "maxResults": 100,
            }),
        )
        .await;
        assert_eq!(
            selected, case.selected,
            "case {name:?}: expected an identifier condition on {operand:?} to select {:?}, got {selected:?}",
            case.selected
        );
    }
}

/// A record re-published under another spelling of its identity keeps its position, so the
/// order a search pages over does not change under an update.
#[tokio::test]
async fn re_publishing_an_identity_in_another_case_keeps_its_position() {
    let held = Identifier::Domain("first.agents.example.com".to_string());
    let router = router_over(&[
        record(&held, FIRST),
        record(&Identifier::Domain("second.agents.example.com".to_string()), "Second Record"),
        record(&Identifier::Uri("urn:example:third".to_string()), "Third Record"),
        record(&Identifier::Domain("FIRST.AGENTS.EXAMPLE.COM".to_string()), SECOND),
    ]);

    let reported = reported_display_names(
        "re-published in another case",
        &router,
        &json!({ "maxResults": 100 }),
    )
    .await;
    assert_eq!(
        reported,
        vec![
            SECOND.to_string(),
            "Second Record".to_string(),
            "Third Record".to_string(),
        ],
        "expected the updated record in its own position, got {reported:?}"
    );
}
