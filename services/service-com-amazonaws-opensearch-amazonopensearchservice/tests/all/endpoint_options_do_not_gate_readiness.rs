// SPDX-License-Identifier: CC0-1.0

//! WHAT decides that a domain a client just created is ready to be handed to another
//! service, and what does NOT.
//!
//! ONE rule:
//!
//! > a domain's readiness — `DomainStatus$Processing` going false with the `Active`
//! > processing status, and the data-plane address published beside it — is decided by the
//! > provisioning the clock owes the domain and by the access mode it was created in, never
//! > by the endpoint options it carries or the access policy it was created with: a domain
//! > reached on a public endpoint publishes that endpoint on the first read past the span the
//! > clock owed it, whatever its `DomainEndpointOptions` ask for.
//!
//! `DomainStatus$Processing` is "the status of the domain configuration. True if OpenSearch
//! Service is processing configuration changes. False if the configuration is active", and
//! `DomainStatus$Endpoint` is the "domain-specific endpoint used to submit index, search, and
//! data upload requests" — so the pair is exactly what a client that has to hand the domain to
//! another service (a delivery stream, an ingestion pipeline) waits for before it can go on,
//! and the endpoint options are a property of HOW that endpoint answers rather than a second
//! gate on whether it exists at all.
//!
//! The rows span what the rule generalises over — the `DomainEndpointOptions` the create
//! carries: none at all, HTTPS not enforced, HTTPS enforced with no policy named, and HTTPS
//! enforced under EVERY `TLSSecurityPolicy` value the model publishes, taken from
//! [`crate::domain_input_validation::PUBLISHED_TLS_POLICIES`] rather than re-listed here so a
//! change to that set moves this suite with it. An access policy naming a service role rides
//! on the HTTPS rows, since whom the domain admits is no part of whether it is up.
//!
//! WHICH member carries the address per access mode is
//! [`super::domain_endpoint_publication`]'s axis, and the window a create rests in is
//! [`super::readiness_on_the_next_call`]'s; what this suite adds is that neither depends on
//! the endpoint options, so a client that enforces HTTPS on its domain waits no differently
//! from one that does not.
//!
//! Nothing here sleeps for a span or asserts how long one took: every create is issued first
//! and each row's readiness is then polled as a CONDITION until it holds
//! ([`super::domain_lifecycle::settled_domain`]), so the spans overlap rather than being
//! waited out one after another. The harness is this crate's one test harness
//! ([`super::domain_lifecycle`]).

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    PROCESSING_STATUS_ACTIVE, PROCESSING_STATUS_CREATING,
};

use crate::domain_input_validation::PUBLISHED_TLS_POLICIES;
use crate::domain_lifecycle::{publishes_an_address, settled_domain, Emulator, REGION};

/// One create a client makes: what a failure reports it by, the domain it mints, the
/// `DomainEndpointOptions` it carries and whether it names an access policy.
struct Row {
    case: String,
    domain: String,
    /// The container the create sends, or `None` for a create that names none.
    endpoint_options: Option<Value>,
    /// Whether the create names an `AccessPolicies` document — whom the domain admits, which
    /// is no part of whether its cluster is up.
    access_policy: bool,
}

/// The rows: the endpoint options the create carries, which is what the rule generalises
/// over, over the whole published `TLSSecurityPolicy` value set.
fn rows() -> Vec<Row> {
    let mut rows = vec![
        Row {
            case: "a create naming no endpoint options".to_string(),
            domain: "endpointopts-none".to_string(),
            endpoint_options: None,
            access_policy: false,
        },
        Row {
            case: "HTTPS not enforced".to_string(),
            domain: "endpointopts-plain".to_string(),
            endpoint_options: Some(json!({ "EnforceHTTPS": false })),
            access_policy: false,
        },
        Row {
            case: "HTTPS enforced, naming no policy, with an access policy".to_string(),
            domain: "endpointopts-https".to_string(),
            endpoint_options: Some(json!({ "EnforceHTTPS": true })),
            access_policy: true,
        },
    ];
    for (index, policy) in PUBLISHED_TLS_POLICIES.iter().enumerate() {
        rows.push(Row {
            case: format!("HTTPS enforced under {policy}"),
            domain: format!("endpointopts-tls{index}"),
            endpoint_options: Some(json!({
                "EnforceHTTPS": true,
                "TLSSecurityPolicy": policy,
            })),
            access_policy: true,
        });
    }
    rows
}

/// The `CreateDomain` body for one row: the single-node, general-purpose cluster a client
/// hands to another service, plus that row's endpoint options and access policy.
fn create_body(row: &Row) -> Value {
    let mut body = json!({
        "DomainName": row.domain,
        "EngineVersion": "OpenSearch_2.11",
        "ClusterConfig": { "InstanceType": "t3.small.search", "InstanceCount": 1 },
        "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
    });
    if let Some(options) = &row.endpoint_options {
        body["DomainEndpointOptions"] = options.clone();
    }
    if row.access_policy {
        body["AccessPolicies"] = json!(access_policy(&row.domain).to_string());
    }
    body
}

/// An access policy admitting a service role to the domain's data plane — the document a
/// client that hands its domain to another service attaches to it.
fn access_policy(domain: &str) -> Value {
    let account = ::engine::emulator_account_id();
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{account}:role/{domain}-writer") },
            "Action": "es:ESHttp*",
            "Resource": format!("arn:aws:es:{REGION}:{account}:domain/{domain}/*"),
        }],
    })
}

/// The ARN the service names a domain by: `arn:aws:es:<region>:<account>:domain/<name>`.
fn domain_arn(domain: &str) -> String {
    format!(
        "arn:aws:es:{REGION}:{}:domain/{domain}",
        ::engine::emulator_account_id()
    )
}

/// RULE: whatever endpoint options a create carries, the domain rests in its provisioning
/// publishing no address, and the first read past the span the clock owed it reports the
/// domain settled with its endpoint published — so a client's readiness wait converges on
/// every one of these domains alike.
#[tokio::test]
async fn endpoint_options_gate_neither_the_readiness_nor_the_published_endpoint() {
    let emulator = Emulator::new();
    let rows = rows();

    // Every create first, so the provisioning each one starts runs alongside the others and
    // the waits below are one wait rather than one per row.
    for row in &rows {
        let created = emulator.create(create_body(row)).await;
        assert_eq!(
            created.status, 200,
            "case {}: expected 200 from CreateDomain, got {} with {:?}",
            row.case, created.status, created.body
        );
        let answered = &created.body["DomainStatus"];
        // The create answers the domain in the status its provisioning rests in, with no
        // address published: the endpoint does not exist before the cluster behind it does.
        assert_eq!(
            (
                answered["Processing"].as_bool(),
                answered["DomainProcessingStatus"].as_str(),
                publishes_an_address(answered),
            ),
            (Some(true), Some(PROCESSING_STATUS_CREATING), false),
            "case {}: expected the create to answer a domain being provisioned with no \
             address published, got {answered:?}",
            row.case
        );
    }

    for row in &rows {
        let case = &row.case;
        // The CONDITION a client waits for, looked for again until it holds rather than
        // waited out.
        let settled = settled_domain(&emulator, &row.domain).await;
        assert_eq!(
            settled["DomainProcessingStatus"].as_str(),
            Some(PROCESSING_STATUS_ACTIVE),
            "case {case}: expected the settled domain to report the active status, got \
             {settled:?}"
        );
        // The pair a client hands on: the public endpoint published, under the ARN the
        // service names this domain by.
        let endpoint = settled["Endpoint"].as_str().unwrap_or_default().to_string();
        assert!(
            !endpoint.is_empty(),
            "case {case}: expected the settled domain to publish its Endpoint, got {settled:?}"
        );
        assert_eq!(
            settled["ARN"].as_str(),
            Some(domain_arn(&row.domain).as_str()),
            "case {case}: expected the documented ARN form, got {settled:?}"
        );
        // The options the create carried are the domain's, reported beside that address:
        // they say how the endpoint answers, not whether it exists.
        if let Some(options) = &row.endpoint_options {
            let reported = &settled["DomainEndpointOptions"];
            for (member, value) in options.as_object().expect("every row sends an object") {
                assert_eq!(
                    &reported[member], value,
                    "case {case}: expected DomainEndpointOptions.{member} to be reported as \
                     created, got {reported:?}"
                );
            }
        }

        // It stays settled: a later read reports the same domain, publishing the same
        // address, rather than resting in its provisioning again.
        let again = emulator.describe(&row.domain).await;
        let again = &again.body["DomainStatus"];
        assert_eq!(
            (
                again["Processing"].as_bool(),
                again["DomainProcessingStatus"].as_str(),
                again["Endpoint"].as_str(),
            ),
            (
                Some(false),
                Some(PROCESSING_STATUS_ACTIVE),
                Some(endpoint.as_str()),
            ),
            "case {case}: expected a later read to report the same settled domain, got {again:?}"
        );
    }
}
