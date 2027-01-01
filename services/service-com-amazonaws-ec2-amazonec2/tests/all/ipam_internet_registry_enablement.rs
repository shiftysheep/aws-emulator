// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `EnableIpamInternetRegistryAssociation` and for the refusals every
//! operation addressed by an `IpamInternetRegistryAssociationId` answers, driven over the wire the
//! service actually speaks: `ec2Query` (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rules under test:
//!
//! * Enabling an association's delegated RPKI setup MOVES it: the call answers the association in
//!   the non-terminal `enable-in-progress` state with the clock owing it `enable-complete`, and
//!   "after enabling, you can create Route Origin Authorizations (ROAs)" — so a ROA write made
//!   before the association has been enabled is refused for the state it is in, and one made
//!   after the move has settled is served.
//! * An operation addressed by an id of a resource kind refuses a value outside the form this
//!   service ISSUES for that kind with the resource's own `Invalid<Kind>.Malformed` and HTTP 400,
//!   BEFORE any lookup, the message naming the value the request sent; a well-formed id the
//!   account holds no resource for with its `Invalid<Kind>.NotFound` and HTTP 400; and a `DryRun`
//!   request with `DryRunOperation` — which is answered BEFORE the id is read at all, so a
//!   malformed id does not pre-empt it. None of those is a server fault.
//!
//! The tables span what those rules generalise over: every operation of this service that takes
//! an `IpamInternetRegistryAssociationId`, each kind of value that is outside the issued id form
//! (another resource's prefix, a bare word, a suffix that is not hexadecimal, a suffix of the
//! wrong length, the empty string), and both the transient and the settled side of the move.
//!
//! The store is seeded directly, as `ipam_routing_policy_registrations` seeds its own: these rows
//! need an association sitting in a chosen `IpamInternetRegistryAssociationState`, and no
//! operation of the API puts one in an arbitrary state.

use ec2::ops::types::IPAM_INTERNET_REGISTRY_ASSOCIATION_STATE_VALUES;
use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, IPAM_INTERNET_REGISTRY_ASSOCIATION_ID_PREFIX,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    POLL_INTERVAL, call, element, emulator, error_code, error_message, poll_deadline,
};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The IPAM a seeded association belongs to.
const IPAM_ID: &str = "ipam-0123456789abcdef0";

/// The Regional Internet Registry a seeded association is with: the modelled `Rir` catalog's
/// `arin` member.
const RIR_ARIN: &str = "arin";

/// The `IpamInternetRegistryAssociationState` a created association rests in until it is enabled.
/// Spelled out here rather than imported, so the service cannot make this suite pass by agreeing
/// with itself; [`the_asserted_state_words_are_the_models_own`] holds each to the model's catalog.
const PENDING_ENABLE: &str = "pending-enable";

/// The state an enable answers with.
const ENABLE_IN_PROGRESS: &str = "enable-in-progress";

/// The state the clock then owes it.
const ENABLE_COMPLETE: &str = "enable-complete";

/// EC2's code for a value that is not an IPAM internet registry association id at all.
const ASSOCIATION_ID_MALFORMED: &str = "InvalidIpamInternetRegistryAssociationId.Malformed";

/// EC2's code for a well-formed association id the account holds no association for.
const ASSOCIATION_ID_NOT_FOUND: &str = "InvalidIpamInternetRegistryAssociationId.NotFound";

/// EC2's code for a resource that exists but is not in a state admitting the request.
const INCORRECT_STATE: &str = "IncorrectState";

/// EC2's code for a `DryRun` request that would otherwise have been served, and the status this
/// emulator answers it with (`Precondition Failed`, the status EC2's own dry-run refusal carries).
const DRY_RUN_OPERATION: &str = "DryRunOperation";
const DRY_RUN_STATUS: u16 = 412;

/// A well-formed association id this account holds no association for: the issued prefix with a
/// suffix of the issued length.
const UNKNOWN_ASSOCIATION_ID: &str = "ipam-ir-assoc-00000000000000000";

/// A `(key, value)` request parameter.
fn p(key: &str, value: &str) -> (String, String) {
    (key.to_string(), value.to_string())
}

/// One call of `action` signed for the Region above.
async fn invoke(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// Seed one internet registry association in `state` and answer its id.
fn seed_association(engine: &engine::InMemoryEngine, state: &str) -> String {
    let store = engine.state::<Ec2State>();
    let mut guard = store.lock();
    let association_id = guard
        .insert_ipam_internet_registry_association(
            ec2::ops::types::IpamInternetRegistryAssociation {
                ipam_id: Some(IPAM_ID.to_string()),
                ipam_region: Some(REGION.to_string()),
                rir: Some(RIR_ARIN.to_string()),
                organization_handle: Some("EXAMPLE-ORG".to_string()),
                state: Some(state.to_string()),
                ..Default::default()
            },
        )
        .expect("the store holds the seeded association");
    assert!(
        association_id.starts_with(&format!("{IPAM_INTERNET_REGISTRY_ASSOCIATION_ID_PREFIX}-")),
        "the minted association id {association_id:?} must carry the issued prefix \
         {IPAM_INTERNET_REGISTRY_ASSOCIATION_ID_PREFIX:?}"
    );
    association_id
}

/// The state the STORE holds the association in right now, read straight out of it.
fn stored_state(engine: &engine::InMemoryEngine, association_id: &str) -> Option<String> {
    engine
        .state::<Ec2State>()
        .lock()
        .ipam_internet_registry_association(association_id)
        .map(|record| record.state().to_string())
}

/// The five BPKI certificate details an enable carries, taken from the registry's Parent Response
/// XML. Their values are caller-supplied text the model publishes no form for, so any non-empty
/// value is a valid one.
fn enable_params(association_id: &str) -> Vec<(String, String)> {
    vec![
        p("IpamInternetRegistryAssociationId", association_id),
        p("RpkiVersion", "1"),
        p("ServiceUri", "https://rpki.example.net/rrdp/"),
        p("ChildHandle", "EXAMPLE-CHILD"),
        p("ParentHandle", "EXAMPLE-PARENT"),
        p("ParentBpkiTa", "MIIBIjANBgkqhkiG9w0BAQEFAAO"),
    ]
}

/// The state the describe reports for `association_id`.
async fn described_state(
    case: &str,
    router: &MultiServiceRouter,
    association_id: &str,
) -> String {
    let (status, body) = invoke(
        router,
        "DescribeIpamInternetRegistryAssociations",
        &[p("IpamInternetRegistryAssociationId.1", association_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the describe to be served, got {status} with body {body}"
    );
    element(&body, "state").unwrap_or_default()
}

/// Look again until the association reports `wanted`, or [`poll_deadline`] passes: what is waited
/// on is the STATE the association reports, never a span of time.
async fn poll_until_state(
    case: &str,
    router: &MultiServiceRouter,
    association_id: &str,
    wanted: &str,
) {
    let deadline = std::time::Instant::now() + poll_deadline();
    loop {
        let reported = described_state(case, router, association_id).await;
        if reported == wanted {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: {association_id} never reached {wanted:?}, last reported {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One routing policy registration write for `cidr`, which is what the enable is the precondition
/// of.
async fn create_registration(
    router: &MultiServiceRouter,
    association_id: &str,
    cidr: &str,
) -> (u16, String) {
    invoke(
        router,
        "CreateIpamRoutingPolicyRegistration",
        &[
            p("IpamInternetRegistryAssociationId", association_id),
            p("Cidr", cidr),
            p("Asn.1", "64496"),
        ],
    )
    .await
}

/// The state words this suite asserts on are the model's own: each is a member of the catalog the
/// model publishes for its enum, so a row cannot pin a word the API does not have.
#[test]
fn the_asserted_state_words_are_the_models_own() {
    for (case, word) in [
        ("an association resting after its create", PENDING_ENABLE),
        ("an association being enabled", ENABLE_IN_PROGRESS),
        ("an association whose enable is done", ENABLE_COMPLETE),
    ] {
        assert!(
            IPAM_INTERNET_REGISTRY_ASSOCIATION_STATE_VALUES.contains(&word),
            "case {case:?}: expected {word:?} to be a member of the modelled catalog, which \
             carries {catalog:?}",
            catalog = IPAM_INTERNET_REGISTRY_ASSOCIATION_STATE_VALUES
        );
    }
}

/// Enabling an association answers it in the transient `enable-in-progress` state, the clock then
/// owes it `enable-complete`, and only from that point on is a ROA write served — which is what
/// "after enabling, you can create Route Origin Authorizations (ROAs)" makes of the enable.
#[tokio::test]
async fn enabling_an_association_opens_the_roa_writes() {
    // Each row is a distinct prefix for the ROA the enable unlocks: both address families and two
    // prefix lengths, so the rule is not asserted on one shape of registration.
    for (case, cidr) in [
        ("an ipv4 /24", "192.0.2.0/24"),
        ("an ipv4 /22", "198.51.100.0/22"),
        ("an ipv6 /48", "2001:db8::/48"),
    ] {
        let (router, engine) = emulator();
        let association_id = seed_association(&engine, PENDING_ENABLE);

        // Before the enable the association cannot publish a ROA at all: the resource exists but
        // its state does not admit the request.
        let (status, body) = create_registration(&router, &association_id, cidr).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, INCORRECT_STATE),
            "case {case:?}: a ROA write before the enable must be refused for the state \
             {PENDING_ENABLE:?}, got {status} with body {body}"
        );

        let (status, body) = invoke(
            &router,
            "EnableIpamInternetRegistryAssociation",
            &enable_params(&association_id),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the enable to be served, got {status} with body {body}"
        );
        assert_eq!(
            element(&body, "state").as_deref(),
            Some(ENABLE_IN_PROGRESS),
            "case {case:?}: the enable answers the transient state, got body {body}"
        );
        assert_eq!(
            stored_state(&engine, &association_id).as_deref(),
            Some(ENABLE_IN_PROGRESS),
            "case {case:?}: the store holds the association in the transient state the enable \
             answered"
        );

        poll_until_state(case, &router, &association_id, ENABLE_COMPLETE).await;

        let (status, body) = create_registration(&router, &association_id, cidr).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a ROA write after the enable settles must be served, got {status} \
             with body {body}"
        );
    }
}

/// A second enable of the same association is refused for the state it reached, and a replay under
/// the same `ClientToken` answers the association it enabled instead of enabling it again.
#[tokio::test]
async fn one_client_token_names_one_enable() {
    let (router, engine) = emulator();
    let association_id = seed_association(&engine, PENDING_ENABLE);
    let token = "one-enable-token";

    let mut params = enable_params(&association_id);
    params.push(p("ClientToken", token));
    let (status, body) = invoke(
        &router,
        "EnableIpamInternetRegistryAssociation",
        &params,
    )
    .await;
    assert_eq!(
        status, 200,
        "the first enable must be served, got {status} with body {body}"
    );

    let case = "a replay under the same client token";
    let (status, replayed) = invoke(
        &router,
        "EnableIpamInternetRegistryAssociation",
        &params,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a replay is answered rather than refused, got {status} with body \
         {replayed}"
    );
    assert_eq!(
        element(&replayed, "ipamInternetRegistryAssociationId").as_deref(),
        Some(association_id.as_str()),
        "case {case:?}: the replay names the association the token enabled, got body {replayed}"
    );

    let case = "a second enable under a different token";
    let mut second = enable_params(&association_id);
    second.push(p("ClientToken", "another-enable-token"));
    let (status, body) = invoke(&router, "EnableIpamInternetRegistryAssociation", &second).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, INCORRECT_STATE),
        "case {case:?}: an association already being enabled does not admit a second enable, got \
         {status} with body {body}"
    );
}

/// Every operation addressed by an `IpamInternetRegistryAssociationId` refuses a value outside the
/// issued id form with `Malformed` and a well-formed unknown id with `NotFound`, both HTTP 400 —
/// and a `DryRun` request with `DryRunOperation`, never a server fault.
#[tokio::test]
async fn the_association_id_is_refused_in_both_classes_by_every_operation() {
    // The operations, each with the further parameters its own model requires. `DeltaJson` and the
    // BPKI details are values the id refusals must be answered BEFORE, which is what these rows
    // check.
    let operations: &[(&str, Vec<(String, String)>)] = &[
        (
            "GetIpamRoutingPolicyRegistrations",
            Vec::new(),
        ),
        ("GetIpamRouteOriginAuthorizations", Vec::new()),
        ("GetIpamRoutingPolicyRegistrationDeltas", Vec::new()),
        (
            "BatchModifyIpamRoutingPolicyRegistrations",
            vec![p(
                "DeltaJson",
                "{\"action\":\"create\",\"cidr\":\"192.0.2.0/24\",\"asns\":[\"64496\"]}",
            )],
        ),
        (
            "EnableIpamInternetRegistryAssociation",
            vec![
                p("RpkiVersion", "1"),
                p("ServiceUri", "https://rpki.example.net/rrdp/"),
                p("ChildHandle", "EXAMPLE-CHILD"),
                p("ParentHandle", "EXAMPLE-PARENT"),
                p("ParentBpkiTa", "MIIBIjANBgkqhkiG9w0BAQEFAAO"),
            ],
        ),
    ];

    // Each kind of value that is outside the form this service issues: another resource's prefix,
    // a bare word, a suffix that is not hexadecimal, a suffix of neither issued length, and the
    // empty string a `clientOptional` required member reaches a handler as.
    let malformed: &[(&str, &str)] = &[
        ("another resource's prefix", "ipam-ira-0aaaaaaaaaaaaaaaa"),
        ("a bare word", "not-an-association"),
        (
            "a suffix that is not hexadecimal",
            "ipam-ir-assoc-zzzzzzzzzzzzzzzzz",
        ),
        ("a suffix of the wrong length", "ipam-ir-assoc-00000"),
        ("the empty string", ""),
    ];

    for (action, extra) in operations {
        let (router, engine) = emulator();
        // One association the account really holds, so a refusal below is about the id the
        // request named rather than about an empty store.
        let held = seed_association(&engine, ENABLE_COMPLETE);

        for (form, id) in malformed {
            let mut params = vec![p("IpamInternetRegistryAssociationId", id)];
            params.extend(extra.iter().cloned());
            let (status, body) = invoke(&router, action, &params).await;
            let case = format!("{action} with {form}");
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, ASSOCIATION_ID_MALFORMED),
                "case {case:?}: expected HTTP 400 {ASSOCIATION_ID_MALFORMED}, got {status} with \
                 body {body}"
            );
            assert!(
                error_message(&body).contains(id),
                "case {case:?}: the refusal names the id the request sent, got {message:?}",
                message = error_message(&body)
            );

            // The SAME request as a dry run is answered for the CALLER instead: the flag is
            // answered before the id is read at all, so a malformed id does not pre-empt it.
            let mut params = vec![
                p("IpamInternetRegistryAssociationId", id),
                p("DryRun", "true"),
            ];
            params.extend(extra.iter().cloned());
            let (status, body) = invoke(&router, action, &params).await;
            let case = format!("{action} as a dry run with {form}");
            assert_eq!(
                (status, error_code(&body).as_str()),
                (DRY_RUN_STATUS, DRY_RUN_OPERATION),
                "case {case:?}: expected HTTP {DRY_RUN_STATUS} {DRY_RUN_OPERATION}, got {status} \
                 with body {body}"
            );
        }

        let mut params = vec![p("IpamInternetRegistryAssociationId", UNKNOWN_ASSOCIATION_ID)];
        params.extend(extra.iter().cloned());
        let (status, body) = invoke(&router, action, &params).await;
        let case = format!("{action} with a well-formed id the account holds nothing for");
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, ASSOCIATION_ID_NOT_FOUND),
            "case {case:?}: expected HTTP 400 {ASSOCIATION_ID_NOT_FOUND}, got {status} with body \
             {body}"
        );

        let mut params = vec![
            p("IpamInternetRegistryAssociationId", &held),
            p("DryRun", "true"),
        ];
        params.extend(extra.iter().cloned());
        let (status, body) = invoke(&router, action, &params).await;
        let case = format!("{action} as a dry run");
        assert_eq!(
            (status, error_code(&body).as_str()),
            (DRY_RUN_STATUS, DRY_RUN_OPERATION),
            "case {case:?}: expected HTTP {DRY_RUN_STATUS} {DRY_RUN_OPERATION}, got {status} with \
             body {body}"
        );
    }
}
