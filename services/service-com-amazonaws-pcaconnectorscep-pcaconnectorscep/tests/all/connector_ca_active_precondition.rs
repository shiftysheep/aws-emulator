// SPDX-License-Identifier: CC0-1.0

//! Whether the private CA a create links is IN SERVICE is a PRECONDITION of the call, checked
//! before anything is written.
//!
//! The RULE these cases assert, over a table rather than one recorded request: a create whose
//! referenced resource the service that OWNS it holds in a status other than the one it can be
//! used from is refused synchronously with this operation's modelled 400 `ValidationException`,
//! carrying the sentence this service words that precondition with over the identifier the
//! request supplied, and nothing is admitted to state — the caller is told at once what to put
//! right instead of being handed a resource. The identical call succeeds once the owning
//! service reports that resource in service.
//!
//! What the model says: `CreateConnector` declares `ValidationException` (errorKind client,
//! httpError 400, "An input validation error occurred.") beside its 404 for a reference that
//! resolves to nothing, and `CertificateAuthorityArn` is `@required` (smithy_query
//! operation=CreateConnector, shape=ValidationException) — so a CA the owning service holds in
//! a status a connector cannot issue from is this operation's own client error rather than an
//! outcome reported later on a connector.
//!
//! So this suite mounts Private CA beside this service on ONE engine — what the assembled
//! emulator does — and builds every CA through that service's own front door, asking it for the
//! status each row rests on rather than assuming it.
//!
//! Rows differ along what the rule generalises over: which status of Private CA's own
//! catalogue the CA is in (still being created, waiting for its certificate, in service,
//! disabled again, deleted), how it got there, the Region the CA and the connector live in,
//! and whether the request also restricts the connector to a VPC endpoint or carries tags.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{self, label};
use service_com_amazonaws_pcaconnectorscep_pcaconnectorscep as scep;

use service_com_amazonaws_acmpca_acmprivateca::state as pca;

/// The Region most cases are signed for — not the emulator default, so nothing can pass by a
/// hardcoded default.
const REGION: &str = "eu-west-2";

/// A second Region this emulator also serves, so the rule is not one Region's.
const OTHER_REGION: &str = "ap-northeast-1";

/// The status a freshly created connector is in until its transition comes due.
const STATUS_CREATING: &str = scep::state::STATUS_CREATING;
/// The settled status of a connector whose creation came up.
const STATUS_ACTIVE: &str = scep::state::STATUS_ACTIVE;

/// The modelled error a precondition this call does not meet is refused with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// An emulator holding this service AND Amazon Web Services Private CA over one shared
/// engine, which is what the assembled emulator mounts.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification is the emulator's own concern and is exercised elsewhere; these
    // cases are about these services' behaviour.
    router.set_request_authentication(false);
    router.register_service(scep::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_acmpca_acmprivateca::EmulatedService::new(Arc::clone(&engine)),
    );
    (router, engine)
}

/// What else a row's `CreateConnector` request carries beside the CA it names, so the outcome
/// is shown to follow from the CA's status rather than from the rest of the request.
#[derive(Debug, Clone, Copy, Default)]
struct Extras {
    vpc_endpoint_id: Option<&'static str>,
    client_token: Option<&'static str>,
    tagged: bool,
}

/// One `CreateConnector` call for `ca_arn`, signed for `region`.
async fn create_connector(
    router: &MultiServiceRouter,
    region: &str,
    ca_arn: &str,
    extras: Extras,
) -> harness::Answer {
    let mut request = json!({ "CertificateAuthorityArn": ca_arn });
    if let Some(vpce) = extras.vpc_endpoint_id {
        request["VpcEndpointId"] = json!(vpce);
    }
    if let Some(token) = extras.client_token {
        request["ClientToken"] = json!(token);
    }
    if extras.tagged {
        request["Tags"] = json!({ "owner": "ca-precondition" });
    }
    harness::call(router, region, "POST", "/connectors", Some(request)).await
}

/// The `Connector` `GetConnector` reports for `arn` in `region`.
async fn get_connector(router: &MultiServiceRouter, region: &str, arn: &str) -> harness::Answer {
    harness::call(
        router,
        region,
        "GET",
        &format!("/connectors/{}", label(arn)),
        None,
    )
    .await
}

/// How many connectors of `region` name `ca_arn` — read through `ListConnectors`, so a claim
/// about what a call left behind rests on what this service reports rather than on its store.
async fn connectors_for(router: &MultiServiceRouter, region: &str, ca_arn: &str) -> usize {
    let listed = harness::call(router, region, "GET", "/connectors", None).await;
    assert_eq!(
        listed.status, 200,
        "expected 200 from ListConnectors, got {} / {:?}",
        listed.status, listed.body
    );
    listed.body["Connectors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|entry| entry["CertificateAuthorityArn"] == json!(ca_arn))
        .count()
}

/// The sentence this service refuses a resource that is not in the state that lets it be used
/// with, built the one way this service builds it — so the case checks the handler reaches that
/// builder over the ARN the request supplied rather than re-spelling the sentence here.
fn not_active_message(resource_arn: &str) -> String {
    scep::state::resources_not_active_message(resource_arn)
}

/// Drive one row whose CA is NOT in service: the call is refused, worded over the ARN it named,
/// and nothing is left behind for it.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    ca_arn: &str,
    extras: Extras,
) {
    let before = connectors_for(router, region, ca_arn).await;
    let answer = create_connector(router, region, ca_arn, extras).await;
    assert_eq!(
        (answer.status, answer.error_type.as_str()),
        (400, VALIDATION_EXCEPTION),
        "case {case:?}: a create naming a CA that is not in service is refused, so expected 400 \
         {VALIDATION_EXCEPTION}, got {} / {:?}",
        answer.status,
        answer.body
    );
    assert_eq!(
        answer.message(),
        not_active_message(ca_arn),
        "case {case:?}: expected the not-active sentence over the ARN the request named, got {:?}",
        answer.message()
    );
    assert_eq!(
        answer.body["ConnectorArn"],
        Value::Null,
        "case {case:?}: a refused create must answer no ConnectorArn, got {:?}",
        answer.body
    );
    assert_eq!(
        connectors_for(router, region, ca_arn).await,
        before,
        "case {case:?}: a refused create must leave no connector behind for {ca_arn:?}"
    );
}

/// Drive one row whose CA IS in service: the call is accepted, the connector starts
/// provisioning and comes up, and it is listed under the CA it named. Answers its ARN.
async fn assert_accepted(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    case: &str,
    region: &str,
    ca_arn: &str,
    extras: Extras,
) -> String {
    let created = create_connector(router, region, ca_arn, extras).await;
    assert_eq!(
        (created.status, created.error_type.as_str()),
        (202, ""),
        "case {case:?}: a create naming a CA in service is accepted, so expected 202, got {} / \
         {:?}",
        created.status,
        created.body
    );
    let arn = created.text("ConnectorArn");
    assert!(
        !arn.is_empty(),
        "case {case:?}: the accepted create must answer a ConnectorArn, got {:?}",
        created.body
    );

    harness::hold_pending(engine, &arn);
    let creating = get_connector(router, region, &arn).await;
    assert_eq!(
        (creating.connector("Status"), creating.connector("StatusReason")),
        (&json!(STATUS_CREATING), &Value::Null),
        "case {case:?}: a connector whose transition is not due yet is {STATUS_CREATING} with no \
         StatusReason, got {:?}",
        creating.body
    );

    harness::release_pending(engine, &arn);
    let settled = get_connector(router, region, &arn).await;
    assert_eq!(
        (settled.connector("Status"), settled.connector("StatusReason")),
        (&json!(STATUS_ACTIVE), &Value::Null),
        "case {case:?}: a connector whose CA is in service comes up, got {:?}",
        settled.body
    );
    assert_eq!(
        settled.connector("CertificateAuthorityArn"),
        &json!(ca_arn),
        "case {case:?}: the connector must carry the CA its create named, got {:?}",
        settled.body
    );
    arn
}

/// Every status Private CA reports a CA in other than `ACTIVE` refuses the create outright and
/// leaves nothing behind, and the `ACTIVE` one brings a connector up — whatever else the
/// request carries.
#[tokio::test]
async fn a_ca_not_in_service_refuses_the_create_rather_than_failing_a_connector() {
    let (router, engine) = emulator();

    // The CAs, each built through Private CA's own API and left in a different status: one
    // waiting for its certificate, one in service, one put in service and disabled again, one
    // deleted inside its restoration period, and — created last, so no later fixture's clock
    // move settles it — one still being created.
    let pending =
        harness::pending_certificate_private_ca(&router, &engine, REGION, "scep-ca-status-pending")
            .await;
    let (active, _held) =
        harness::active_private_ca(&router, &engine, REGION, "scep-ca-status-active").await;
    let (disabled, _disabled_held) =
        harness::active_private_ca(&router, &engine, REGION, "scep-ca-status-disabled").await;
    harness::private_ca_client(&router, REGION)
        .update_certificate_authority()
        .certificate_authority_arn(&disabled)
        .status(::aws_sdk_acmpca::types::CertificateAuthorityStatus::Disabled)
        .send()
        .await
        .expect("Private CA must disable the certificate authority");
    let deleted =
        harness::pending_certificate_private_ca(&router, &engine, REGION, "scep-ca-status-deleted")
            .await;
    harness::private_ca_client(&router, REGION)
        .delete_certificate_authority()
        .certificate_authority_arn(&deleted)
        .send()
        .await
        .expect("Private CA must delete the certificate authority");
    let creating = harness::created_private_ca(&router, REGION, "scep-ca-status-creating").await;

    // The rows: the CA, whether the create must be accepted, and what else the request carries
    // on some of them, so the outcome is shown to be about the CA and not about the rest of the
    // request.
    let rows: Vec<(&str, &String, bool, Extras)> = vec![
        ("a CA still being created", &creating, false, Extras::default()),
        (
            "a CA waiting for its certificate",
            &pending,
            false,
            Extras::default(),
        ),
        ("a CA in service", &active, true, Extras::default()),
        (
            "a CA its account disabled again",
            &disabled,
            false,
            Extras::default(),
        ),
        (
            "a CA inside the restoration period of its delete",
            &deleted,
            false,
            Extras::default(),
        ),
        (
            "a CA waiting for its certificate, restricted to a VPC endpoint",
            &pending,
            false,
            Extras {
                vpc_endpoint_id: Some("vpce-0123abcd"),
                ..Extras::default()
            },
        ),
        (
            "a CA its account disabled again, with a client token and tags",
            &disabled,
            false,
            Extras {
                client_token: Some("ca-precondition-token"),
                tagged: true,
                ..Extras::default()
            },
        ),
        (
            "a CA in service, restricted to a VPC endpoint",
            &active,
            true,
            Extras {
                vpc_endpoint_id: Some("vpce-00112233445566778"),
                ..Extras::default()
            },
        ),
    ];

    // Which statuses of that service's own catalogue the rows actually rest on, so the table is
    // shown to span the class rather than one status reported five times.
    let mut statuses: BTreeSet<String> = BTreeSet::new();
    let mut connectors_created = 0usize;

    for (case, ca_arn, accepted, extras) in rows {
        // What Private CA itself reports: the rule is about that answer, so the row's
        // expectation is checked against it rather than against how this suite built the CA.
        let reported = harness::reported_private_ca_status(&router, REGION, ca_arn).await;
        assert_eq!(
            reported == pca::STATUS_ACTIVE,
            accepted,
            "case {case:?}: a create is accepted exactly when Private CA reports {:?}; it \
             reports {reported:?}",
            pca::STATUS_ACTIVE
        );
        statuses.insert(reported);

        if accepted {
            assert_accepted(&router, &engine, case, REGION, ca_arn, extras).await;
            connectors_created += 1;
        } else {
            assert_refused(&router, case, REGION, ca_arn, extras).await;
        }
    }

    assert!(
        statuses.len() >= 4,
        "the table must rest on several of Private CA's statuses, got {statuses:?}"
    );
    // Only the rows naming a CA in service left a record: the refused ones registered nothing
    // at all, which is what the whole rule turns on.
    assert_eq!(
        connectors_for(&router, REGION, &pending).await
            + connectors_for(&router, REGION, &disabled).await
            + connectors_for(&router, REGION, &deleted).await
            + connectors_for(&router, REGION, &creating).await,
        0,
        "no refused create may register a connector"
    );
    assert_eq!(
        connectors_for(&router, REGION, &active).await,
        connectors_created,
        "every accepted create must be answered with a connector of its own"
    );
}

/// The decision is made from the CA's status at the instant of the call: the identical call is
/// refused while the CA is waiting for its certificate and brings a connector up once that same
/// CA is in service — in either Region this suite uses — and the refused call left no record a
/// later listing reports.
#[tokio::test]
async fn the_same_request_is_served_once_that_ca_reaches_active() {
    for (case, region) in [
        ("the Region most cases use", REGION),
        ("a second Region", OTHER_REGION),
    ] {
        let (router, engine) = emulator();
        let ca_arn =
            harness::pending_certificate_private_ca(&router, &engine, region, "scep-waited-for")
                .await;
        assert_eq!(
            harness::reported_private_ca_status(&router, region, &ca_arn).await,
            pca::STATUS_PENDING_CERTIFICATE,
            "case {case:?}: the CA must start out waiting for its certificate"
        );
        assert_refused(&router, case, region, &ca_arn, Extras::default()).await;

        // That same CA is then put in service through Private CA's own procedure, and the
        // identical call is made again.
        harness::activate_private_ca(&router, &engine, region, &ca_arn).await;
        assert_eq!(
            harness::reported_private_ca_status(&router, region, &ca_arn).await,
            pca::STATUS_ACTIVE,
            "case {case:?}: the CA must now be in service"
        );
        assert_accepted(&router, &engine, case, region, &ca_arn, Extras::default()).await;

        assert_eq!(
            connectors_for(&router, region, &ca_arn).await,
            1,
            "case {case:?}: only the accepted create may be listed"
        );
    }
}

/// A `ClientToken` does not carry the refusal: the token a refused create carried is filed
/// against nothing, so the same token names the connector the later, accepted call creates.
#[tokio::test]
async fn a_refused_create_files_its_client_token_against_nothing() {
    let (router, engine) = emulator();
    let ca_arn =
        harness::pending_certificate_private_ca(&router, &engine, REGION, "scep-token-after-refusal")
            .await;
    let extras = Extras {
        client_token: Some("retried-after-activation"),
        ..Extras::default()
    };
    assert_refused(&router, "before the CA is in service", REGION, &ca_arn, extras).await;

    harness::activate_private_ca(&router, &engine, REGION, &ca_arn).await;
    let arn = assert_accepted(
        &router,
        &engine,
        "the retry once the CA is in service",
        REGION,
        &ca_arn,
        extras,
    )
    .await;

    // The same token now answers with the connector it created, rather than conflicting with a
    // record the refused call never wrote.
    let retried = create_connector(&router, REGION, &ca_arn, extras).await;
    assert_eq!(
        (retried.status, retried.error_type.as_str()),
        (202, ""),
        "the retry carrying the same token is answered with the connector it created, got {} / \
         {:?}",
        retried.status,
        retried.body
    );
    assert_eq!(
        retried.text("ConnectorArn"),
        arn,
        "the retry must answer the connector the token was filed against, got {:?}",
        retried.body
    );
    assert_eq!(
        connectors_for(&router, REGION, &ca_arn).await,
        1,
        "the token must not have minted a second connector"
    );
}
