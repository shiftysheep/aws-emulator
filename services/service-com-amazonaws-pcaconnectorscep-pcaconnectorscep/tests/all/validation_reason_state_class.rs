// SPDX-License-Identifier: CC0-1.0

//! Which `ValidationExceptionReason` this service attaches to a refusal, per CLASS of refusal.
//!
//! The rule these cases assert, over a table rather than one recorded request: every
//! `ValidationException` this service answers because a resource is in a status that does not
//! admit the call carries `Reason` `INVALID_STATE` — whichever operation applies that
//! precondition, whether the call NAMES that resource or merely REFERENCES it, and whether this
//! service or another owns the resource whose status was read — while a `ValidationException`
//! about anything else carries the member the model has for that other class, or no `Reason` at
//! all.
//!
//! What the model says: `Reason` targets `ValidationExceptionReason`, a closed enum whose
//! members name the KIND of precondition a call failed — `INVALID_STATE` beside
//! `INVALID_CONNECTOR_TYPE`, `CA_CERT_VALIDITY_TOO_SHORT` and `INVALID_CA_USAGE_MODE`, the last
//! two of which are about the private certificate authority a create REFERENCES rather than
//! about the connector a call is addressed at (smithy_query: shape ValidationExceptionReason,
//! shape ValidationException). So which of the request's resources the status belongs to does
//! not pick the value: the kind of precondition does. A client branching on `Reason` can
//! therefore treat the two creates alike.
//!
//! The rows of the first table differ along what the rule generalises over: which operation is
//! refused (both creates, both tag writes, the challenge listing), which resource's status
//! refused it (the private CA a create references, owned by Amazon Web Services Private CA, and
//! the connector a call names, owned by this service), which status that resource is in (four
//! of Private CA's own, three of this service's), and how it came to be in it. The second
//! table's rows are refusals of the OTHER classes, so the member is shown to be chosen rather
//! than always sent: a tag no caller may set, a pagination token this service never minted, and
//! a connector whose TYPE rather than whose status refuses the call.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{self, label, new_router};
use service_com_amazonaws_acmpca_acmprivateca::state as pca;
use service_com_amazonaws_pcaconnectorscep_pcaconnectorscep as scep;

/// The Region every call in this suite is addressed at and signed for — not the emulator
/// default, so nothing passes by a hardcoded default.
const REGION: &str = "eu-west-2";

/// The account id every generated emulator presents, which is the account a connector of this
/// endpoint can reach a private CA in.
const ACCOUNT: &str = "000000000000";

/// Another account, whose private CAs this endpoint's principal is granted nothing on — which
/// is how a connector is brought to its failed status.
const OTHER_ACCOUNT: &str = "123456789012";

/// The modelled error every precondition of this service is refused with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The service's own reason and status vocabulary, named from its constants so no case can
/// drift off them.
const REASON_INVALID_STATE: &str = scep::state::REASON_INVALID_STATE;
const REASON_INVALID_CONNECTOR_TYPE: &str = scep::state::REASON_INVALID_CONNECTOR_TYPE;
const STATUS_CREATING: &str = scep::state::STATUS_CREATING;
const STATUS_DELETING: &str = scep::state::STATUS_DELETING;
const STATUS_FAILED: &str = scep::state::STATUS_FAILED;

/// An emulator holding this service alone: every well-formed `CertificateAuthorityArn` of this
/// endpoint's own account and Region then resolves, because absence and status are established
/// by the owning service's own read and never inferred from a dependency that did not answer.
/// The rows about a CONNECTOR's status use it, so their setup turns on nothing but this
/// service.
fn connector_emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    new_router()
}

/// An emulator holding this service AND Amazon Web Services Private CA over one shared engine,
/// which is what the assembled emulator mounts — so the rows about a referenced CA's status can
/// put that question to the service that owns it.
fn private_ca_emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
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

/// A private-CA ARN of exactly the form `CertificateAuthorityArn`'s own pattern requires.
fn ca_arn(account: &str, id: &str) -> String {
    format!("arn:aws:acm-pca:{REGION}:{account}:certificate-authority/{id}")
}

async fn create_connector(router: &MultiServiceRouter, body: Value) -> harness::Answer {
    harness::call(router, REGION, "POST", "/connectors", Some(body)).await
}

async fn create_challenge(router: &MultiServiceRouter, body: Value) -> harness::Answer {
    harness::call(router, REGION, "POST", "/challenges", Some(body)).await
}

async fn get_connector(router: &MultiServiceRouter, arn: &str) -> harness::Answer {
    harness::call(
        router,
        REGION,
        "GET",
        &format!("/connectors/{}", label(arn)),
        None,
    )
    .await
}

async fn delete_connector(router: &MultiServiceRouter, arn: &str) -> harness::Answer {
    harness::call(
        router,
        REGION,
        "DELETE",
        &format!("/connectors/{}", label(arn)),
        None,
    )
    .await
}

async fn tag_resource(router: &MultiServiceRouter, arn: &str, tags: Value) -> harness::Answer {
    harness::call(
        router,
        REGION,
        "POST",
        &format!("/tags/{}", label(arn)),
        Some(json!({ "Tags": tags })),
    )
    .await
}

async fn list_challenge_metadata(
    router: &MultiServiceRouter,
    connector_arn: &str,
    extra: &str,
) -> harness::Answer {
    harness::call(
        router,
        REGION,
        "GET",
        &format!("/challengeMetadata?ConnectorArn={}{extra}", label(connector_arn)),
        None,
    )
    .await
}

/// The status of this service's own connector a row drives its subject into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConnectorState {
    /// The clock still owes the connector the status its creation lands in.
    Creating,
    /// Its teardown has been accepted and has not completed.
    Deleting,
    /// Its creation did not come up.
    Failed,
}

impl ConnectorState {
    /// The `ConnectorStatus` this service reports a connector in this state in.
    fn status(self) -> &'static str {
        match self {
            Self::Creating => STATUS_CREATING,
            Self::Deleting => STATUS_DELETING,
            Self::Failed => STATUS_FAILED,
        }
    }
}

/// Which call the row makes once its subject is out of state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Call {
    CreateChallenge,
    TagResource,
    UntagResource,
    ListChallengeMetadata,
}

/// Stand a connector up in `state` and answer its ARN.
///
/// A connector whose creation cannot come up is one linking a private CA of another account,
/// which nothing grants this connector the use of; the other two are brought about through this
/// service's own front door. No case sleeps out or races a transition span: the transition the
/// clock owes is moved to where the row needs it.
async fn connector_in(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    case: &str,
    state: ConnectorState,
) -> String {
    let authority = match state {
        ConnectorState::Failed => ca_arn(OTHER_ACCOUNT, "99999999-8888-7777-6666-555544443333"),
        _ => ca_arn(ACCOUNT, "11111111-2222-3333-4444-555555555555"),
    };
    let created = create_connector(router, json!({ "CertificateAuthorityArn": authority })).await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: expected 202 from CreateConnector, got {} / {:?}",
        created.status, created.body
    );
    let arn = created.text("ConnectorArn");

    match state {
        ConnectorState::Creating => harness::hold_pending(engine, &arn),
        ConnectorState::Failed => harness::release_pending(engine, &arn),
        ConnectorState::Deleting => {
            harness::release_pending(engine, &arn);
            let deleted = delete_connector(router, &arn).await;
            assert_eq!(
                deleted.status, 202,
                "case {case:?}: expected 202 from DeleteConnector, got {} / {:?}",
                deleted.status, deleted.body
            );
            // From here the row is about the teardown window, so pin it.
            harness::hold_pending(engine, &arn);
        }
    }

    // What this service itself reports: the row rests on that answer rather than on how it was
    // brought about.
    let reported = get_connector(router, &arn).await;
    assert_eq!(
        reported.connector("Status"),
        &json!(state.status()),
        "case {case:?}: expected the connector to report {}, got {:?}",
        state.status(),
        reported.body
    );
    arn
}

/// Assert `answer` is this service's 400 `ValidationException` carrying `Reason`
/// `INVALID_STATE`.
fn assert_invalid_state(answer: &harness::Answer, case: &str) {
    assert_eq!(
        (answer.status, answer.error_type.as_str()),
        (400, VALIDATION_EXCEPTION),
        "case {case:?}: a call a resource's status does not allow is refused 400 \
         {VALIDATION_EXCEPTION}, got {} / {:?}",
        answer.status,
        answer.body
    );
    assert_eq!(
        answer.body["Reason"],
        json!(REASON_INVALID_STATE),
        "case {case:?}: expected Reason {REASON_INVALID_STATE:?}, got {:?}",
        answer.body["Reason"]
    );
}

/// A create refused because the resource it links or names is not in the state that lets it be
/// used is answered with the sentence this service words that one precondition with, over the
/// ARN the request supplied — the same sentence from either create.
fn assert_not_active_sentence(answer: &harness::Answer, case: &str, subject_arn: &str) {
    assert_eq!(
        answer.message(),
        scep::state::resources_not_active_message(subject_arn),
        "case {case:?}: expected the not-active sentence over {subject_arn:?}, got {:?}",
        answer.message()
    );
}

/// Every refusal this service answers because a resource's status does not admit the call
/// carries `INVALID_STATE` — across the operations that have such a precondition, and across
/// the statuses of the connector this service owns.
#[tokio::test]
async fn a_refusal_for_a_named_resources_status_carries_invalid_state() {
    let rows: &[(&str, ConnectorState, Call)] = &[
        (
            "minting a challenge under a connector the clock still owes its status",
            ConnectorState::Creating,
            Call::CreateChallenge,
        ),
        (
            "minting a challenge under a connector accepted for teardown",
            ConnectorState::Deleting,
            Call::CreateChallenge,
        ),
        (
            "minting a challenge under a connector whose creation did not come up",
            ConnectorState::Failed,
            Call::CreateChallenge,
        ),
        (
            "writing a tag onto a connector accepted for teardown",
            ConnectorState::Deleting,
            Call::TagResource,
        ),
        (
            "taking a tag off a connector accepted for teardown",
            ConnectorState::Deleting,
            Call::UntagResource,
        ),
        (
            "listing the challenges of a connector whose creation did not come up",
            ConnectorState::Failed,
            Call::ListChallengeMetadata,
        ),
    ];

    for (case, state, call) in rows.iter().copied() {
        let (router, engine) = connector_emulator();
        let arn = connector_in(&router, &engine, case, state).await;

        let answer = match call {
            Call::CreateChallenge => {
                create_challenge(&router, json!({ "ConnectorArn": arn.clone() })).await
            }
            Call::TagResource => tag_resource(&router, &arn, json!({ "owner": "platform" })).await,
            Call::UntagResource => harness::untag_resource(&router, REGION, &arn, &["owner"]).await,
            Call::ListChallengeMetadata => list_challenge_metadata(&router, &arn, "").await,
        };
        assert_invalid_state(&answer, case);

        // A create is refused with the ONE sentence this service words that precondition with;
        // the tag plane and the listing word their own clauses, so only the create's is pinned
        // against the shared builder here.
        if call == Call::CreateChallenge {
            assert_not_active_sentence(&answer, case, &arn);
        }
    }
}

/// Which status of Private CA's own catalogue the referenced certificate authority is in, and
/// how it got there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CaState {
    /// Still being created by that service.
    Creating,
    /// Created, and waiting for the certificate that would put it in service.
    PendingCertificate,
    /// Put in service and then disabled again by its account.
    Disabled,
    /// Deleted, inside the restoration period of that delete.
    Deleted,
}

/// Build a certificate authority through Private CA's own front door, left in `state`.
async fn private_ca_in(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    case: &str,
    state: CaState,
) -> String {
    let name = "scep-reason-class";
    match state {
        CaState::Creating => harness::created_private_ca(router, REGION, name).await,
        CaState::PendingCertificate => {
            harness::pending_certificate_private_ca(router, engine, REGION, name).await
        }
        CaState::Disabled => {
            let (arn, _certificate) =
                harness::active_private_ca(router, engine, REGION, name).await;
            harness::private_ca_client(router, REGION)
                .update_certificate_authority()
                .certificate_authority_arn(&arn)
                .status(::aws_sdk_acmpca::types::CertificateAuthorityStatus::Disabled)
                .send()
                .await
                .unwrap_or_else(|_| {
                    panic!("case {case:?}: Private CA must disable the certificate authority")
                });
            arn
        }
        CaState::Deleted => {
            let arn = harness::pending_certificate_private_ca(router, engine, REGION, name).await;
            harness::private_ca_client(router, REGION)
                .delete_certificate_authority()
                .certificate_authority_arn(&arn)
                .send()
                .await
                .unwrap_or_else(|_| {
                    panic!("case {case:?}: Private CA must delete the certificate authority")
                });
            arn
        }
    }
}

/// The same rule over a resource this service does NOT own: a create refused because the
/// private certificate authority it REFERENCES is in a status that service reports it out of
/// service in carries the same `INVALID_STATE`, and the same sentence, as the create refused
/// over a connector of this service's own.
#[tokio::test]
async fn a_refusal_for_a_referenced_authoritys_status_carries_invalid_state() {
    let rows: &[(&str, CaState)] = &[
        ("a CA still being created", CaState::Creating),
        (
            "a CA waiting for its certificate",
            CaState::PendingCertificate,
        ),
        ("a CA its account disabled again", CaState::Disabled),
        (
            "a CA inside the restoration period of its delete",
            CaState::Deleted,
        ),
    ];

    for (case, state) in rows.iter().copied() {
        let (router, engine) = private_ca_emulator();
        let authority = private_ca_in(&router, &engine, case, state).await;

        // What Private CA itself reports: the row is about that answer, so it is asked rather
        // than assumed from how the CA was built.
        let reported = harness::reported_private_ca_status(&router, REGION, &authority).await;
        assert_ne!(
            reported,
            pca::STATUS_ACTIVE,
            "case {case:?}: the row needs a CA Private CA reports out of service, it reports \
             {reported:?}"
        );

        let answer =
            create_connector(&router, json!({ "CertificateAuthorityArn": authority.clone() })).await;
        assert_invalid_state(&answer, case);
        assert_not_active_sentence(&answer, case, &authority);
    }
}

/// The two creates answer ONE precondition with ONE payload: the `ValidationException` a create
/// is refused with over a referenced CA that is not in service and the one the other create is
/// refused with over the connector it would mint a password under differ only in the ARN each
/// names.
#[tokio::test]
async fn both_creates_answer_the_one_precondition_with_the_one_payload() {
    let (ca_router, ca_engine) = private_ca_emulator();
    let authority = private_ca_in(
        &ca_router,
        &ca_engine,
        "the referenced certificate authority",
        CaState::PendingCertificate,
    )
    .await;
    let over_authority =
        create_connector(&ca_router, json!({ "CertificateAuthorityArn": authority.clone() })).await;

    let (connector_router, connector_engine) = connector_emulator();
    let connector = connector_in(
        &connector_router,
        &connector_engine,
        "the connector a password would be minted under",
        ConnectorState::Creating,
    )
    .await;
    let over_connector = create_challenge(
        &connector_router,
        json!({ "ConnectorArn": connector.clone() }),
    )
    .await;

    assert_eq!(
        (
            over_authority.status,
            over_authority.error_type.as_str(),
            over_authority.body["Reason"].clone(),
        ),
        (
            over_connector.status,
            over_connector.error_type.as_str(),
            over_connector.body["Reason"].clone(),
        ),
        "one precondition must answer one status, one error and one Reason; got {:?} over the \
         certificate authority and {:?} over the connector",
        over_authority.body,
        over_connector.body
    );
    // The only difference between the two payloads is the ARN each names.
    assert_eq!(
        (
            over_authority.message().replace(&authority, "<subject>"),
            over_connector.message().replace(&connector, "<subject>"),
        ),
        (
            scep::state::resources_not_active_message("<subject>"),
            scep::state::resources_not_active_message("<subject>"),
        ),
        "both creates must word the precondition with the one sentence over the ARN they were \
         given; got {:?} and {:?}",
        over_authority.message(),
        over_connector.message()
    );
}

/// What a row of the contrast table expects in `Reason`: another member of the enum, or no
/// member at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    Reason(&'static str),
    Absent,
}

/// A `ValidationException` of any OTHER class carries the member the model has for that class,
/// or none — so `Reason` is chosen by the kind of precondition rather than attached to every
/// refusal.
#[tokio::test]
async fn a_refusal_of_another_class_carries_its_own_reason_or_none() {
    let (router, engine) = connector_emulator();
    let authority = ca_arn(ACCOUNT, "11111111-2222-3333-4444-555555555555");

    // A connector that is serving, for the rows that need a resource their refusal is NOT about.
    let created = create_connector(&router, json!({ "CertificateAuthorityArn": authority })).await;
    assert_eq!(
        created.status, 202,
        "expected 202 from CreateConnector, got {} / {:?}",
        created.status, created.body
    );
    let serving = created.text("ConnectorArn");
    harness::release_pending(&engine, &serving);

    // An Intune connector, whose challenge passwords are held in its mobile device management:
    // its TYPE refuses the call, which the model carries its own member for.
    let intune = create_connector(
        &router,
        json!({
            "CertificateAuthorityArn": ca_arn(ACCOUNT, "22222222-3333-4444-5555-666666666666"),
            "MobileDeviceManagement": {
                "Intune": {
                    "AzureApplicationId": "01234567-89ab-cdef-0123-456789abcdef",
                    "Domain": "example.onmicrosoft.com",
                }
            },
        }),
    )
    .await;
    assert_eq!(
        intune.status, 202,
        "expected 202 from CreateConnector for an Intune connector, got {} / {:?}",
        intune.status, intune.body
    );
    let intune = intune.text("ConnectorArn");
    harness::release_pending(&engine, &intune);

    // A `NextToken` of exactly the form the model admits that this store never minted, so the
    // HANDLER is what refuses it rather than the request boundary.
    let forged = "deadbeefdeadbeef";

    let rows: Vec<(&str, harness::Answer, Expected)> = vec![
        (
            "a create carrying a tag key reserved for the tags Amazon Web Services sets itself",
            create_connector(
                &router,
                json!({
                    "CertificateAuthorityArn": ca_arn(
                        ACCOUNT,
                        "33333333-4444-5555-6666-777777777777",
                    ),
                    "Tags": { "aws:owner": "platform" },
                }),
            )
            .await,
            Expected::Absent,
        ),
        (
            "minting a challenge with such a tag key",
            create_challenge(
                &router,
                json!({ "ConnectorArn": serving.clone(), "Tags": { "aws:owner": "platform" } }),
            )
            .await,
            Expected::Absent,
        ),
        (
            "writing such a tag key onto a connector that is serving",
            tag_resource(&router, &serving, json!({ "aws:owner": "platform" })).await,
            Expected::Absent,
        ),
        (
            "listing connectors from a position this store never minted",
            harness::call(
                &router,
                REGION,
                "GET",
                &format!("/connectors?NextToken={}", label(forged)),
                None,
            )
            .await,
            Expected::Absent,
        ),
        (
            "listing a connector's challenges from such a position",
            list_challenge_metadata(
                &router,
                &serving,
                &format!("&NextToken={}", label(forged)),
            )
            .await,
            Expected::Absent,
        ),
        (
            "minting a challenge under a connector of the other type",
            create_challenge(&router, json!({ "ConnectorArn": intune.clone() })).await,
            Expected::Reason(REASON_INVALID_CONNECTOR_TYPE),
        ),
    ];

    for (case, answer, expected) in rows {
        assert_eq!(
            (answer.status, answer.error_type.as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: expected 400 {VALIDATION_EXCEPTION}, got {} / {:?}",
            answer.status,
            answer.body
        );
        let found = answer.body["Reason"].clone();
        match expected {
            Expected::Reason(reason) => assert_eq!(
                found,
                json!(reason),
                "case {case:?}: expected Reason {reason:?}, got {found:?}"
            ),
            Expected::Absent => assert_eq!(
                found,
                Value::Null,
                "case {case:?}: this class of refusal carries no Reason, got {found:?}"
            ),
        }
    }
}
