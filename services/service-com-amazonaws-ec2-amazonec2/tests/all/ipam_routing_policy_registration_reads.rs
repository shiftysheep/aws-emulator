// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the ROA surface of an IPAM internet registry association —
//! `BatchModifyIpamRoutingPolicyRegistrations`, `GetIpamRoutingPolicyRegistrations`,
//! `GetIpamRouteOriginAuthorizations` and `GetIpamRoutingPolicyRegistrationDeltas` — driven over
//! `ec2Query` (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rules under test:
//!
//! * A batch modification APPLIES every change its `DeltaJson` names to the registrations of one
//!   association and records them as ONE delta: a change that publishes an authorization leaves
//!   the registration in the transient state its kind starts in with the clock owing the terminal
//!   one, and a `delete` withdraws the authorization the same way. The batch is all or nothing: a
//!   change that cannot be applied leaves every other registration untouched.
//! * A report of one association's registrations answers what the store holds for it, narrowed to
//!   the prefix the request names and paged in prefix order; a report of its Route Origin
//!   Authorizations answers one entry per (prefix, ASN) pair of the registrations the RPKI
//!   currently publishes; and a report of its deltas answers them in the chronological order the
//!   request asks for, narrowed to one delta id when it names one.
//!
//! The tables span what those rules generalise over: both address families and several prefix
//! lengths, one and several ASNs, a prefix named with its host bits set, each of the three
//! actions, a batch of one change and of several, and both chronological orders.

use ec2::ops::types::{
    IPAM_ROUTING_POLICY_REGISTRATION_DELTA_STATE_VALUES,
    IPAM_ROUTING_POLICY_REGISTRATION_STATE_VALUES, IpamRoutingPolicyRegistration,
};
use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, IpamRoutingPolicyRegistrationRecord,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{POLL_INTERVAL, call, element, emulator, error_code, poll_deadline};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The IPAM a seeded association belongs to.
const IPAM_ID: &str = "ipam-0123456789abcdef0";

/// The state an association must be in for a ROA write: the one
/// `EnableIpamInternetRegistryAssociation` leaves it in.
const ENABLE_COMPLETE: &str = "enable-complete";

/// The `IpamRoutingPolicyRegistrationState` a publication starts in, and the one the clock owes
/// it. Spelled out here rather than imported, so the service cannot make this suite pass by
/// agreeing with itself.
const CREATE_IN_PROGRESS: &str = "create-in-progress";
const CREATE_COMPLETE: &str = "create-complete";

/// The same pair for a change that re-publishes an authorization the association already holds.
const UPDATE_IN_PROGRESS: &str = "update-in-progress";
const UPDATE_COMPLETE: &str = "update-complete";

/// The same pair for a withdrawal.
const DELETE_IN_PROGRESS: &str = "delete-in-progress";
const DELETE_COMPLETE: &str = "delete-complete";

/// The `IpamRoutingPolicyRegistrationDeltaState` a delta starts in and the one the clock owes it.
const DELTA_PENDING: &str = "pending";
const DELTA_PUBLISHED: &str = "published";

/// EC2's code for a parameter value the service cannot read.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// EC2's code for an address range the request named that nothing is stored under.
const CIDR_NOT_FOUND: &str = "InvalidCidr.NotFound";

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

/// One call of `action` that must be served, as its body.
async fn served(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = invoke(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {action} to be served, got {status} with body {body}"
    );
    body
}

/// Seed one internet registry association whose delegated RPKI setup is enabled, and answer its
/// id. The store is seeded directly because an association in a chosen state is what these rows
/// need; the enable itself is covered by `ipam_internet_registry_enablement`.
fn seed_association(engine: &engine::InMemoryEngine) -> String {
    engine
        .state::<Ec2State>()
        .lock()
        .insert_ipam_internet_registry_association(
            ec2::ops::types::IpamInternetRegistryAssociation {
                ipam_id: Some(IPAM_ID.to_string()),
                ipam_region: Some(REGION.to_string()),
                rir: Some("arin".to_string()),
                organization_handle: Some("EXAMPLE-ORG".to_string()),
                state: Some(ENABLE_COMPLETE.to_string()),
                ..Default::default()
            },
        )
        .expect("the store holds the seeded association")
}

/// Seed one registration under `association_id`, in service.
fn seed_registration(
    engine: &engine::InMemoryEngine,
    association_id: &str,
    cidr: &str,
    asns: &[&str],
    max_length: Option<i32>,
) {
    engine
        .state::<Ec2State>()
        .lock()
        .insert_ipam_routing_policy_registration(
            association_id,
            IpamRoutingPolicyRegistrationRecord::in_state(
                IpamRoutingPolicyRegistration {
                    cidr: Some(cidr.to_string()),
                    asns: Some(asns.iter().map(|asn| (*asn).to_string()).collect()),
                    permit_more_specific_announcements: Some(false),
                    max_length,
                    description: None,
                    latest_delta_id: None,
                    state: None,
                },
                CREATE_COMPLETE,
            ),
        )
        .expect("the store holds the seeded registration");
}

/// The text of the `name` child element of `node`.
///
/// Read with a real XML parser rather than by scanning the body for a tag, because a reported
/// registration NESTS a list of its own (`asnSet`, whose entries are `item` elements too), so a
/// textual scan for `item` would split one registration in half.
fn child_text(node: roxmltree::Node<'_, '_>, name: &str) -> Option<String> {
    node.children()
        .find(|child| child.is_element() && child.tag_name().name() == name)
        .and_then(|child| child.text())
        .map(str::to_string)
}

/// The `members` of every item of the `set` element of `body`, in the order the response reported
/// them.
fn reported_items(case: &str, body: &str, set: &str, members: &[&str]) -> Vec<Vec<String>> {
    let document = roxmltree::Document::parse(body)
        .unwrap_or_else(|error| panic!("case {case:?}: {body} is not XML: {error}"));
    let Some(node) = document
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == set)
    else {
        return Vec::new();
    };
    node.children()
        .filter(roxmltree::Node::is_element)
        .map(|item| {
            members
                .iter()
                .map(|member| child_text(item, member).unwrap_or_default())
                .collect()
        })
        .collect()
}

/// Every `(cidr, state)` pair `GetIpamRoutingPolicyRegistrations` reports for `association_id`,
/// with `extra` form fields.
async fn reported_registrations(
    case: &str,
    router: &MultiServiceRouter,
    association_id: &str,
    extra: &[(String, String)],
) -> Vec<(String, String)> {
    let mut params = vec![p("IpamInternetRegistryAssociationId", association_id)];
    params.extend(extra.iter().cloned());
    let body = served(case, router, "GetIpamRoutingPolicyRegistrations", &params).await;
    reported_items(
        case,
        &body,
        "ipamRoutingPolicyRegistrationSet",
        &["cidr", "state"],
    )
    .into_iter()
    .map(|members| (members[0].clone(), members[1].clone()))
    .collect()
}

/// Every `(cidr, asn, maxLength)` triple `GetIpamRouteOriginAuthorizations` reports.
async fn reported_authorizations(
    case: &str,
    router: &MultiServiceRouter,
    association_id: &str,
) -> Vec<(String, String, String)> {
    let body = served(
        case,
        router,
        "GetIpamRouteOriginAuthorizations",
        &[p("IpamInternetRegistryAssociationId", association_id)],
    )
    .await;
    reported_items(
        case,
        &body,
        "ipamRouteOriginAuthorizationSet",
        &["cidr", "asn", "maxLength"],
    )
    .into_iter()
    .map(|members| {
        (
            members[0].clone(),
            members[1].clone(),
            members[2].clone(),
        )
    })
    .collect()
}

/// Every `(deltaId, state)` pair `GetIpamRoutingPolicyRegistrationDeltas` reports, with `extra`
/// form fields.
async fn reported_deltas(
    case: &str,
    router: &MultiServiceRouter,
    association_id: &str,
    extra: &[(String, String)],
) -> Vec<(String, String)> {
    let mut params = vec![p("IpamInternetRegistryAssociationId", association_id)];
    params.extend(extra.iter().cloned());
    let body = served(
        case,
        router,
        "GetIpamRoutingPolicyRegistrationDeltas",
        &params,
    )
    .await;
    reported_items(
        case,
        &body,
        "ipamRoutingPolicyRegistrationDeltaSet",
        &["deltaId", "state"],
    )
    .into_iter()
    .map(|members| (members[0].clone(), members[1].clone()))
    .collect()
}

/// Look again until the registration for `cidr` reports `wanted`, or [`poll_deadline`] passes:
/// what is waited on is the STATE the report carries, never a span of time.
async fn poll_until_registration_state(
    case: &str,
    router: &MultiServiceRouter,
    association_id: &str,
    cidr: &str,
    wanted: &str,
) {
    let deadline = std::time::Instant::now() + poll_deadline();
    loop {
        let reported = reported_registrations(case, router, association_id, &[]).await;
        if reported
            .iter()
            .any(|(held, state)| held == cidr && state == wanted)
        {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the registration for {cidr} never reached {wanted:?}, last reported \
             {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The state words this suite asserts on are the model's own, so a row cannot pin a word the API
/// does not have.
#[test]
fn the_asserted_state_words_are_the_models_own() {
    for word in [
        CREATE_IN_PROGRESS,
        CREATE_COMPLETE,
        UPDATE_IN_PROGRESS,
        UPDATE_COMPLETE,
        DELETE_IN_PROGRESS,
        DELETE_COMPLETE,
    ] {
        assert!(
            IPAM_ROUTING_POLICY_REGISTRATION_STATE_VALUES.contains(&word),
            "expected {word:?} to be a member of the modelled registration catalog, which carries \
             {catalog:?}",
            catalog = IPAM_ROUTING_POLICY_REGISTRATION_STATE_VALUES
        );
    }
    for word in [DELTA_PENDING, DELTA_PUBLISHED] {
        assert!(
            IPAM_ROUTING_POLICY_REGISTRATION_DELTA_STATE_VALUES.contains(&word),
            "expected {word:?} to be a member of the modelled delta catalog, which carries \
             {catalog:?}",
            catalog = IPAM_ROUTING_POLICY_REGISTRATION_DELTA_STATE_VALUES
        );
    }
}

/// A batch applies every change it names, records them as one delta, and the three reports answer
/// what it left behind.
#[tokio::test]
async fn a_batch_publishes_every_authorization_it_names() {
    // Each row is a batch of changes — one of them and several, both address families, several
    // prefix lengths, one and three ASNs, with and without a maximum length, and a prefix named
    // with its host bits set — paired with the registrations the store must then hold.
    struct Row {
        case: &'static str,
        delta_json: &'static str,
        /// `(cidr, asns, maxLength)` as the report must answer them.
        expected: &'static [(&'static str, &'static [&'static str], &'static str)],
    }
    let rows = [
        Row {
            case: "one change, one asn, an ipv4 /24 with an explicit maximum length",
            delta_json: "{\"action\":\"create\",\"cidr\":\"192.0.2.0/24\",\
                         \"asns\":[\"64496\"],\"maxLength\":28}",
            expected: &[("192.0.2.0/24", &["64496"], "28")],
        },
        Row {
            case: "three changes across both families, a prefix with host bits set, no maximum",
            delta_json: "[{\"action\":\"create\",\"cidr\":\"198.51.100.37/22\",\
                         \"asns\":[\"64496\",\"64497\",\"65536\"]},\
                         {\"action\":\"create\",\"cidr\":\"2001:db8::/48\",\"asns\":[\"65551\"]},\
                         {\"action\":\"create\",\"cidr\":\"203.0.113.0/24\",\"asns\":[\"64511\"],\
                         \"maxLength\":32}]",
            expected: &[
                ("198.51.100.0/22", &["64496", "64497", "65536"], "22"),
                ("2001:db8::/48", &["65551"], "48"),
                ("203.0.113.0/24", &["64511"], "32"),
            ],
        },
    ];

    for row in rows {
        let case = row.case;
        let (router, engine) = emulator();
        let association_id = seed_association(&engine);

        let body = served(
            case,
            &router,
            "BatchModifyIpamRoutingPolicyRegistrations",
            &[
                p("IpamInternetRegistryAssociationId", &association_id),
                p("DeltaJson", row.delta_json),
            ],
        )
        .await;
        let delta_id = element(&body, "deltaId").unwrap_or_default();
        assert!(
            !delta_id.is_empty(),
            "case {case:?}: the batch answers the delta it recorded, got body {body}"
        );
        assert_eq!(
            element(&body, "state").as_deref(),
            Some(DELTA_PENDING),
            "case {case:?}: a delta AWS hands back is not published yet, got body {body}"
        );

        // Every change is in the store, in the transient state its kind starts in.
        let reported = reported_registrations(case, &router, &association_id, &[]).await;
        let expected_transient: Vec<(String, String)> = row
            .expected
            .iter()
            .map(|(cidr, _, _)| ((*cidr).to_string(), CREATE_IN_PROGRESS.to_string()))
            .collect();
        assert_eq!(
            reported, expected_transient,
            "case {case:?}: expected the batch to leave {expected_transient:?}, got {reported:?}"
        );

        // Nothing is published in the RPKI until the publication settles.
        let published = reported_authorizations(case, &router, &association_id).await;
        assert!(
            published.is_empty(),
            "case {case:?}: an authorization still being published is not in the RPKI, got \
             {published:?}"
        );

        for (cidr, _, _) in row.expected {
            poll_until_registration_state(case, &router, &association_id, cidr, CREATE_COMPLETE)
                .await;
        }

        // One authorization per (prefix, ASN) pair, each carrying the registration's own maximum
        // length — the prefix's own when the change named none.
        let mut wanted: Vec<(String, String, String)> = row
            .expected
            .iter()
            .flat_map(|(cidr, asns, max_length)| {
                asns.iter().map(move |asn| {
                    (
                        (*cidr).to_string(),
                        (*asn).to_string(),
                        (*max_length).to_string(),
                    )
                })
            })
            .collect();
        wanted.sort();
        let mut published = reported_authorizations(case, &router, &association_id).await;
        published.sort();
        assert_eq!(
            published, wanted,
            "case {case:?}: expected the RPKI to publish {wanted:?}, got {published:?}"
        );

        // The delta the batch recorded is the one the history reports, and it reaches `published`.
        let deltas = reported_deltas(case, &router, &association_id, &[]).await;
        assert_eq!(
            deltas.len(),
            1,
            "case {case:?}: one batch records one delta, got {deltas:?}"
        );
        assert_eq!(
            deltas[0].0, delta_id,
            "case {case:?}: the history names the delta the batch answered, got {deltas:?}"
        );
        assert_eq!(
            deltas[0].1, DELTA_PUBLISHED,
            "case {case:?}: the clock publishes the delta, got {deltas:?}"
        );
    }
}

/// A batch change that re-publishes an authorization the association already holds moves it
/// through the UPDATE states, and a `delete` withdraws it — after which the RPKI publishes it no
/// more.
#[tokio::test]
async fn a_batch_updates_and_withdraws_what_the_association_holds() {
    for (case, action, transient, terminal) in [
        (
            "a change that re-publishes a held authorization",
            "update",
            UPDATE_IN_PROGRESS,
            UPDATE_COMPLETE,
        ),
        (
            "a change that withdraws a held authorization",
            "delete",
            DELETE_IN_PROGRESS,
            DELETE_COMPLETE,
        ),
    ] {
        let (router, engine) = emulator();
        let association_id = seed_association(&engine);
        seed_registration(
            &engine,
            &association_id,
            "192.0.2.0/24",
            &["64496"],
            Some(24),
        );
        // A second registration the change must not touch, which is what makes the batch's reach
        // observable.
        seed_registration(
            &engine,
            &association_id,
            "203.0.113.0/24",
            &["64511"],
            Some(24),
        );

        let delta_json = format!(
            "{{\"action\":\"{action}\",\"cidr\":\"192.0.2.0/24\",\"asns\":[\"64497\"]}}"
        );
        served(
            case,
            &router,
            "BatchModifyIpamRoutingPolicyRegistrations",
            &[
                p("IpamInternetRegistryAssociationId", &association_id),
                p("DeltaJson", &delta_json),
            ],
        )
        .await;

        let reported = reported_registrations(case, &router, &association_id, &[]).await;
        assert_eq!(
            reported,
            vec![
                ("192.0.2.0/24".to_string(), transient.to_string()),
                ("203.0.113.0/24".to_string(), CREATE_COMPLETE.to_string()),
            ],
            "case {case:?}: expected only the named prefix to move, got {reported:?}"
        );

        poll_until_registration_state(case, &router, &association_id, "192.0.2.0/24", terminal)
            .await;

        let published = reported_authorizations(case, &router, &association_id).await;
        let holds_the_prefix = published
            .iter()
            .any(|(cidr, _, _)| cidr == "192.0.2.0/24");
        assert_eq!(
            holds_the_prefix,
            action == "update",
            "case {case:?}: a withdrawn authorization leaves the RPKI and an updated one stays in \
             it, got {published:?}"
        );
        if action == "update" {
            assert!(
                published
                    .iter()
                    .any(|(cidr, asn, _)| cidr == "192.0.2.0/24" && asn == "64497"),
                "case {case:?}: the update publishes the ASNs it named, got {published:?}"
            );
        }
    }
}

/// What a batch refuses, and that it leaves the association untouched when it does.
#[tokio::test]
async fn a_batch_that_cannot_be_applied_changes_nothing() {
    struct Row {
        case: &'static str,
        delta_json: &'static str,
        code: &'static str,
    }
    let rows = [
        Row {
            case: "a DeltaJson that is not JSON at all",
            delta_json: "not json",
            code: INVALID_PARAMETER_VALUE,
        },
        Row {
            case: "a change naming an action outside the three",
            delta_json: "{\"action\":\"publish\",\"cidr\":\"192.0.2.0/24\",\"asns\":[\"64496\"]}",
            code: INVALID_PARAMETER_VALUE,
        },
        Row {
            case: "a change whose cidr is no address prefix",
            delta_json: "{\"action\":\"create\",\"cidr\":\"not-a-prefix\",\"asns\":[\"64496\"]}",
            code: INVALID_PARAMETER_VALUE,
        },
        Row {
            case: "a change whose asns entry is no ASN",
            delta_json: "{\"action\":\"create\",\"cidr\":\"192.0.2.0/24\",\"asns\":[\"zero\"]}",
            code: INVALID_PARAMETER_VALUE,
        },
        Row {
            case: "a publication authorizing no ASN at all",
            delta_json: "{\"action\":\"create\",\"cidr\":\"192.0.2.0/24\",\"asns\":[]}",
            code: INVALID_PARAMETER_VALUE,
        },
        Row {
            case: "a maximum length shorter than the prefix",
            delta_json: "{\"action\":\"create\",\"cidr\":\"192.0.2.0/24\",\
                         \"asns\":[\"64496\"],\"maxLength\":16}",
            code: INVALID_PARAMETER_VALUE,
        },
        Row {
            case: "a withdrawal of a prefix the association holds no registration for",
            delta_json: "{\"action\":\"delete\",\"cidr\":\"198.18.0.0/15\",\"asns\":[]}",
            code: CIDR_NOT_FOUND,
        },
        Row {
            case: "a batch whose LAST change is the one that cannot be applied",
            delta_json: "[{\"action\":\"create\",\"cidr\":\"203.0.113.0/24\",\
                         \"asns\":[\"64496\"]},\
                         {\"action\":\"delete\",\"cidr\":\"198.18.0.0/15\",\"asns\":[]}]",
            code: CIDR_NOT_FOUND,
        },
    ];

    for row in rows {
        let case = row.case;
        let (router, engine) = emulator();
        let association_id = seed_association(&engine);
        seed_registration(
            &engine,
            &association_id,
            "192.0.2.0/24",
            &["64496"],
            Some(24),
        );
        let before = reported_registrations(case, &router, &association_id, &[]).await;

        let (status, body) = invoke(
            &router,
            "BatchModifyIpamRoutingPolicyRegistrations",
            &[
                p("IpamInternetRegistryAssociationId", &association_id),
                p("DeltaJson", row.delta_json),
            ],
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, row.code),
            "case {case:?}: expected HTTP 400 {code}, got {status} with body {body}",
            code = row.code
        );

        let after = reported_registrations(case, &router, &association_id, &[]).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused batch writes nothing, got {after:?}"
        );
        let deltas = reported_deltas(case, &router, &association_id, &[]).await;
        assert!(
            deltas.is_empty(),
            "case {case:?}: a refused batch records no delta, got {deltas:?}"
        );
    }
}

/// The registration report narrows to the prefix the request names and pages in prefix order, and
/// a prefix that is no address range is refused rather than compared.
#[tokio::test]
async fn the_registration_report_filters_and_pages() {
    let (router, engine) = emulator();
    let association_id = seed_association(&engine);
    for (cidr, asns) in [
        ("192.0.2.0/24", &["64496"][..]),
        ("198.51.100.0/22", &["64497", "65536"][..]),
        ("203.0.113.0/24", &["64511"][..]),
    ] {
        seed_registration(&engine, &association_id, cidr, asns, None);
    }

    let case = "every registration of the association";
    let reported = reported_registrations(case, &router, &association_id, &[]).await;
    assert_eq!(
        reported
            .iter()
            .map(|(cidr, _)| cidr.as_str())
            .collect::<Vec<_>>(),
        vec!["192.0.2.0/24", "198.51.100.0/22", "203.0.113.0/24"],
        "case {case:?}: expected prefix order, got {reported:?}"
    );

    // One prefix, named with its host bits set: the same registration, since the store keys them
    // by the canonical prefix.
    for (case, named) in [
        ("the prefix as the store keys it", "198.51.100.0/22"),
        ("the same prefix with host bits set", "198.51.100.37/22"),
    ] {
        let reported =
            reported_registrations(case, &router, &association_id, &[p("Cidr", named)]).await;
        assert_eq!(
            reported,
            vec![(
                "198.51.100.0/22".to_string(),
                CREATE_COMPLETE.to_string()
            )],
            "case {case:?}: expected the one registration for that prefix, got {reported:?}"
        );
    }

    // Paging: a page the limit filled carries a token, and the walk resumes strictly after it.
    let case = "a page of one";
    let body = served(
        case,
        &router,
        "GetIpamRoutingPolicyRegistrations",
        &[
            p("IpamInternetRegistryAssociationId", &association_id),
            p("MaxResults", "1"),
        ],
    )
    .await;
    let token = element(&body, "nextToken").unwrap_or_default();
    assert!(
        !token.is_empty(),
        "case {case:?}: a page with more behind it carries a token, got body {body}"
    );
    let resumed = reported_registrations(
        case,
        &router,
        &association_id,
        &[p("MaxResults", "1"), p("NextToken", &token)],
    )
    .await;
    assert_eq!(
        resumed,
        vec![(
            "198.51.100.0/22".to_string(),
            CREATE_COMPLETE.to_string()
        )],
        "case {case:?}: the walk resumes after the prefix the token names, got {resumed:?}"
    );

    let case = "a Cidr that is no address range";
    let (status, body) = invoke(
        &router,
        "GetIpamRoutingPolicyRegistrations",
        &[
            p("IpamInternetRegistryAssociationId", &association_id),
            p("Cidr", "not-a-prefix"),
        ],
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, INVALID_PARAMETER_VALUE),
        "case {case:?}: expected HTTP 400 {INVALID_PARAMETER_VALUE}, got {status} with body {body}"
    );
}

/// The delta history answers the chronological order the request asks for and narrows to one
/// delta id.
#[tokio::test]
async fn the_delta_history_is_ordered_and_narrowed() {
    let (router, engine) = emulator();
    let association_id = seed_association(&engine);

    // Three batches, each recording one delta, so the history has an order to report.
    let mut minted: Vec<String> = Vec::new();
    for cidr in ["192.0.2.0/24", "198.51.100.0/22", "203.0.113.0/24"] {
        let body = served(
            "a batch that records a delta",
            &router,
            "BatchModifyIpamRoutingPolicyRegistrations",
            &[
                p("IpamInternetRegistryAssociationId", &association_id),
                p(
                    "DeltaJson",
                    &format!("{{\"action\":\"create\",\"cidr\":\"{cidr}\",\"asns\":[\"64496\"]}}"),
                ),
            ],
        )
        .await;
        minted.push(element(&body, "deltaId").unwrap_or_default());
    }

    for (case, order, expected) in [
        ("no chronological order, which reads forward", None, minted.clone()),
        ("forward", Some("forward"), minted.clone()),
        ("reverse", Some("reverse"), {
            let mut reversed = minted.clone();
            reversed.reverse();
            reversed
        }),
    ] {
        let extra: Vec<(String, String)> = order
            .into_iter()
            .map(|order| p("ChronologicalOrder", order))
            .collect();
        let reported = reported_deltas(case, &router, &association_id, &extra).await;
        assert_eq!(
            reported
                .iter()
                .map(|(delta_id, _)| delta_id.clone())
                .collect::<Vec<_>>(),
            expected,
            "case {case:?}: expected the history in that order, got {reported:?}"
        );
    }

    let case = "narrowed to one delta id";
    let wanted = minted[1].clone();
    let reported =
        reported_deltas(case, &router, &association_id, &[p("DeltaId", &wanted)]).await;
    assert_eq!(
        reported.len(),
        1,
        "case {case:?}: expected the one delta the id names, got {reported:?}"
    );
    assert_eq!(
        reported[0].0, wanted,
        "case {case:?}: expected the delta {wanted}, got {reported:?}"
    );

    let case = "a time range that ends before it starts";
    let (status, body) = invoke(
        &router,
        "GetIpamRoutingPolicyRegistrationDeltas",
        &[
            p("IpamInternetRegistryAssociationId", &association_id),
            p("StartTime", "2026-01-02T00:00:00Z"),
            p("EndTime", "2026-01-01T00:00:00Z"),
        ],
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "InvalidParameterCombination"),
        "case {case:?}: expected HTTP 400 InvalidParameterCombination, got {status} with body \
         {body}"
    );
}
