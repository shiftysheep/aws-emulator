// SPDX-License-Identifier: CC0-1.0

//! What every operation that resolves a cluster by `ClusterArn` answers when this
//! endpoint's Region holds no cluster under the ARN the request carried, driven end to
//! end over the same `MultiServiceRouter` the emulator serves from (the shared
//! `kafka_harness`).
//!
//! RULE under test: a call that acts on a cluster of the CALLER'S OWN account resolves
//! the reference it was handed and reports one this endpoint's Region holds no cluster
//! under as the absence it is — HTTP 404 `NotFoundException`, the service's one fixed
//! not-found sentence, the member that carried the reference named in
//! `invalidParameter` — whichever part of the cluster the call acts on, the
//! connectivity its clients reach it over included. The permission such a call rests on
//! is the caller's own identity-based document, which is in force whether or not the
//! cluster exists, so an absent cluster is never reported as a decision about
//! permissions; and because it is not, the code the caller reads back is one the
//! operation's own modelled error set declares, which is what an SDK's typed
//! exception dispatch can match.
//!
//! The rows differ along what the rule generalises over: the OPERATION that resolves
//! the reference (every cluster-addressed operation of this service whose model
//! declares `NotFoundException`, reading and writing, in both API versions and under
//! all three URI prefixes the model binds them to), crossed with the way this endpoint
//! comes to hold no cluster under the ARN (a name never created, another identifier
//! under a created name, a cluster created and then deleted, and a live cluster's own
//! ARN seen from another Region's endpoint). Each row carries the error codes its
//! operation's model declares, read from this crate's Smithy model with
//! `smithy_query(query="operation",operation="<op>",
//! model_path="services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json")`.
//!
//! The boundaries are pinned beside it: an ARN of ANOTHER ACCOUNT names a resource
//! this endpoint can hold neither a record nor a policy of, so a call over it reaches
//! no grant and IS the authorization refusal, and the cluster this endpoint DOES hold
//! is served by every one of the same calls.

use serde_json::{json, Value};

use crate::kafka_harness::{
    pct, poll_until_active, poll_until_deleted, ClusterRequest, Emulator, Reply, ACCOUNT, REGION,
};

/// The status, wire code and whole sentence this service reports a resource it does
/// not hold with, written out here rather than read from the service so a drift in its
/// own constants fails this suite. The apostrophe is U+2019, as the service writes it.
const NOT_FOUND_STATUS: u16 = 404;
const NOT_FOUND_CODE: &str = "NotFoundException";
const RESOURCE_NOT_FOUND: &str = "The requested resource doesn\u{2019}t exist.";

/// The member that carried the reference, by the name the wire gives it.
const CLUSTER_ARN_MEMBER: &str = "clusterArn";

/// The status and wire code an authorization refusal carries, which the
/// another-account boundary below pins. This service's model declares no shape for it:
/// the decision is taken ahead of the service by the layer that answers
/// `AccessDeniedException` for every AWS API alike.
const ACCESS_DENIED_STATUS: u16 = 403;
const ACCESS_DENIED_CODE: &str = "AccessDeniedException";

/// An account this emulator does not serve.
const OTHER_ACCOUNT: &str = "999999999999";

/// Another Region's endpoint, for the row that addresses a live cluster from an
/// endpoint that holds no record of it.
const OTHER_REGION: &str = "eu-west-1";

/// A `CurrentVersion` of the shape this service mints, so a row that carries one is
/// answered about its target rather than about the member's own form.
const VERSION_TOKEN: &str = "K3AEGXETSR30VB";

/// One operation that resolves a cluster by ARN: the route the model binds it to (the
/// ARN goes where `{}` is), the body it carries — all members present and legal, so a
/// row exercises the target rather than the request — and the error codes its own
/// modelled error set declares.
struct Resolver {
    operation: &'static str,
    method: &'static str,
    uri: &'static str,
    body: Option<Value>,
    modelled_errors: &'static [&'static str],
}

impl Resolver {
    /// This row's request URI for `arn`, percent-encoded into the path label the model
    /// binds `ClusterArn` to.
    fn uri_for(&self, arn: &str) -> String {
        self.uri.replace("{}", &pct(arn))
    }
}

/// Every cluster-addressed operation of this service whose model declares
/// `NotFoundException`, with that declared error set.
fn resolvers() -> Vec<Resolver> {
    vec![
        Resolver {
            operation: "UpdateConnectivity",
            method: "PUT",
            uri: "/v1/clusters/{}/connectivity",
            body: Some(json!({
                "currentVersion": VERSION_TOKEN,
                "connectivityInfo": { "publicAccess": { "type": "SERVICE_PROVIDED_EIPS" } },
            })),
            modelled_errors: &[
                "BadRequestException",
                "ForbiddenException",
                "InternalServerErrorException",
                "NotFoundException",
                "ServiceUnavailableException",
                "UnauthorizedException",
            ],
        },
        Resolver {
            operation: "DescribeCluster",
            method: "GET",
            uri: "/v1/clusters/{}",
            body: None,
            modelled_errors: &[
                "BadRequestException",
                "ForbiddenException",
                "InternalServerErrorException",
                "NotFoundException",
                "UnauthorizedException",
            ],
        },
        Resolver {
            operation: "DescribeClusterV2",
            method: "GET",
            uri: "/api/v2/clusters/{}",
            body: None,
            modelled_errors: &[
                "BadRequestException",
                "ForbiddenException",
                "InternalServerErrorException",
                "NotFoundException",
                "UnauthorizedException",
            ],
        },
        Resolver {
            operation: "ListNodes",
            method: "GET",
            uri: "/v1/clusters/{}/nodes",
            body: None,
            modelled_errors: &[
                "BadRequestException",
                "ForbiddenException",
                "InternalServerErrorException",
                "NotFoundException",
            ],
        },
        Resolver {
            operation: "ListScramSecrets",
            method: "GET",
            uri: "/v1/clusters/{}/scram-secrets",
            body: None,
            modelled_errors: &[
                "BadRequestException",
                "ForbiddenException",
                "InternalServerErrorException",
                "NotFoundException",
                "ServiceUnavailableException",
                "TooManyRequestsException",
                "UnauthorizedException",
            ],
        },
        Resolver {
            operation: "UpdateClusterKafkaVersion",
            method: "PUT",
            uri: "/v1/clusters/{}/version",
            body: Some(json!({
                "currentVersion": VERSION_TOKEN,
                "targetKafkaVersion": "3.6.0",
            })),
            modelled_errors: &[
                "BadRequestException",
                "ForbiddenException",
                "InternalServerErrorException",
                "NotFoundException",
                "ServiceUnavailableException",
                "TooManyRequestsException",
                "UnauthorizedException",
            ],
        },
    ]
}

/// Assert `reply` reported the absence of the target, in the one answer the rule
/// requires, with a code `modelled_errors` declares and nothing of `reference` in the
/// sentence.
fn assert_reported_absent(
    reply: &Reply,
    case: &str,
    reference: &str,
    modelled_errors: &[&str],
) {
    assert_eq!(
        (reply.status, reply.error_code(), reply.error_message()),
        (NOT_FOUND_STATUS, NOT_FOUND_CODE, RESOURCE_NOT_FOUND),
        "case {case:?}: expected {NOT_FOUND_STATUS} {NOT_FOUND_CODE} {RESOURCE_NOT_FOUND:?}, \
         got {} {}",
        reply.status,
        reply.body
    );
    assert_eq!(
        reply.at("/invalidParameter").as_str(),
        Some(CLUSTER_ARN_MEMBER),
        "case {case:?}: expected the refusal to name {CLUSTER_ARN_MEMBER} at fault, got {}",
        reply.body
    );
    assert!(
        !reply.error_message().contains(reference),
        "case {case:?}: the sentence carries no part of the request, got {:?}",
        reply.error_message()
    );
    assert!(
        modelled_errors.contains(&reply.error_code()),
        "case {case:?}: expected a code the operation models ({modelled_errors:?}), got {:?}",
        reply.error_code()
    );
}

/// RULE: every operation that resolves a cluster of the caller's own account reports an
/// ARN this endpoint's Region holds no cluster under as the absence it is, in one
/// answer, with a code its own model declares.
#[tokio::test]
async fn every_cluster_resolver_reports_an_absent_cluster_as_the_absence() {
    let emulator = Emulator::new();
    // A cluster this endpoint really holds: the row served from another Region
    // addresses it, and the controls at the end are served for it.
    let live = emulator
        .create_ok(&ClusterRequest::named("absence-reported-live"))
        .await;
    let live_version = poll_until_active(&emulator, &live, "the created cluster").await;

    // A cluster created and then DELETED: this endpoint holds no cluster under its ARN
    // any more, which the rule covers exactly as a name never created.
    let deleted = emulator
        .create_ok(&ClusterRequest::named("absence-reported-deleted"))
        .await;
    let deleted_version = poll_until_active(&emulator, &deleted, "the cluster to delete").await;
    let removed = emulator
        .call(
            "DELETE",
            &format!(
                "/v1/clusters/{}?currentVersion={}",
                pct(&deleted),
                deleted_version
            ),
            None,
        )
        .await;
    assert_eq!(
        removed.status, 200,
        "case \"deleted\": expected DeleteCluster to be accepted, got {} {}",
        removed.status, removed.body
    );
    // The delete is asynchronous: the cluster reports `DELETING` and stays
    // resolvable until the clock owes its removal, so the absence this row is
    // about is waited for.
    poll_until_deleted(&emulator, &deleted, "deleted").await;

    // Every way this endpoint comes to hold no cluster under a well-formed cluster ARN
    // of the caller's own account, as `(case, ARN, the endpoint's Region)`.
    let targets: Vec<(&str, String, &str)> = vec![
        (
            "never-created",
            format!(
                "arn:aws:kafka:{REGION}:{ACCOUNT}:cluster/absence-reported-never/\
                 11111111-2222-4333-8444-555555555555-1"
            ),
            REGION,
        ),
        (
            "another-identifier-under-a-created-name",
            format!(
                "arn:aws:kafka:{REGION}:{ACCOUNT}:cluster/absence-reported-live/\
                 99999999-8888-4777-8666-555555555555-7"
            ),
            REGION,
        ),
        ("deleted", deleted.clone(), REGION),
        ("another-region", live.clone(), OTHER_REGION),
    ];

    for (target_case, target, region) in &targets {
        for resolver in resolvers() {
            let case = format!("{target_case}/{}", resolver.operation);
            let reply = emulator
                .call_in(
                    region,
                    resolver.method,
                    &resolver.uri_for(target),
                    resolver.body.clone(),
                )
                .await;
            assert_reported_absent(&reply, &case, target, resolver.modelled_errors);
        }
    }

    // The BOUNDARY: the same ARN forms in an account this emulator does not serve name
    // a resource it can hold neither a record nor a policy of, so every one of those
    // calls reaches no grant and is refused as unauthorized instead of being told what
    // the registry holds.
    for (target_case, target, region) in &targets {
        let foreign = target.replace(ACCOUNT, OTHER_ACCOUNT);
        for resolver in resolvers() {
            let case = format!("{target_case}/another-account/{}", resolver.operation);
            let reply = emulator
                .call_in(
                    region,
                    resolver.method,
                    &resolver.uri_for(&foreign),
                    resolver.body.clone(),
                )
                .await;
            assert_eq!(
                (reply.status, reply.error_code()),
                (ACCESS_DENIED_STATUS, ACCESS_DENIED_CODE),
                "case {case:?}: expected {ACCESS_DENIED_STATUS} {ACCESS_DENIED_CODE}, got {} {}",
                reply.status,
                reply.body
            );
        }
    }

    // CONTROL: the cluster this endpoint DOES hold is reported to each of those calls
    // as the cluster it is — neither absent nor a decision about permissions — so the
    // rows above are answers about the target rather than about a service refusing
    // everything. What each call then makes of the request is its own suite's; the
    // connectivity writer is followed through here, accepted and read back through the
    // cluster's own reader once the clock has made its change due.
    for resolver in resolvers() {
        let body = resolver.body.as_ref().map(|body| {
            let mut body = body.clone();
            body["currentVersion"] = json!(live_version);
            body
        });
        let reply = emulator
            .call(resolver.method, &resolver.uri_for(&live), body)
            .await;
        assert_ne!(
            (reply.status, reply.error_code()),
            (NOT_FOUND_STATUS, NOT_FOUND_CODE),
            "case \"a cluster this endpoint holds\"/{}: a cluster this endpoint holds must not \
             be reported absent, got {}",
            resolver.operation,
            reply.body
        );
        assert_ne!(
            reply.error_code(),
            ACCESS_DENIED_CODE,
            "case \"a cluster this endpoint holds\"/{}: the call must reach the cluster, got {} \
             {}",
            resolver.operation,
            reply.status,
            reply.body
        );
        if resolver.operation == "UpdateConnectivity" {
            assert_eq!(
                reply.status, 200,
                "case \"a cluster this endpoint holds\"/UpdateConnectivity: expected the update \
                 to be accepted, got {} {}",
                reply.status, reply.body
            );
            let settled = poll_until_active(&emulator, &live, "the accepted update").await;
            assert_ne!(
                settled, live_version,
                "case \"a cluster this endpoint holds\": an accepted update must move the \
                 cluster's version, got {settled:?}"
            );
            let described = emulator.describe(&live).await;
            assert_eq!(
                described.at("/clusterInfo/brokerNodeGroupInfo/connectivityInfo/publicAccess/type"),
                &json!("SERVICE_PROVIDED_EIPS"),
                "case \"a cluster this endpoint holds\": expected the applied connectivity to \
                 read back, got {}",
                described.body
            );
        }
    }
}
