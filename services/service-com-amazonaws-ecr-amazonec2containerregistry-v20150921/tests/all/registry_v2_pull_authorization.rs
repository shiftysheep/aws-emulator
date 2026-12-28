// SPDX-License-Identifier: CC0-1.0

//! What a repository's own policy decides about a pull arriving on the Docker Registry v2
//! data plane, end to end over the wire.
//!
//! The RULE asserted over the table below: **a repository policy that explicitly DENIES the
//! pulling principal the manifest read a pull begins with (`ecr:BatchGetImage`) refuses that
//! pull on the registry endpoint, in the words AWS refuses a withheld grant with — so the
//! endpoint a `docker pull` talks to is no way around the policy the AWS API is held to —
//! while a policy that denies it nothing serves the pull.** A blob fetch is not that read:
//! it is the transfer the manifest read already authorised, which the recorded `docker pull`
//! of a repository whose policy denies that read still has served — so the rows below assert
//! it for the policies that say nothing about the layer download at all.
//!
//! The rows differ along what the rule generalises over: which principal the deny names (the
//! account, every principal), which action it covers (the manifest read itself, every action
//! of this service), what a statement that is not a deny of it decides (an allow, a deny of
//! another action, a deny naming another principal), and which method the pull uses.
//!
//! The second test carries the same rule to EVERY route of the plane: each one is authorized
//! as the AWS API call it is, so a deny of one call refuses that route and leaves the others
//! serving. The third is about the credential rather than the policy: a token this registry
//! cannot accept is refused the same way wherever it is presented.

use serde_json::json;

use crate::registry_v2_pull::{fetch, given_credential};
use crate::wire::{emulator, given_layer, ok, REGION, REGISTRY_ID};

/// The repository ARN the decision is taken on, spelled out here rather than imported so a
/// wrong resource in the decision fails this suite.
fn repository_arn(name: &str) -> String {
    format!("arn:aws:ecr:{REGION}:{REGISTRY_ID}:repository/{name}")
}

/// A repository policy with one statement: `effect` on `action` for `principal`. A
/// resource-based statement names WHO it is about, and leaving `Resource` out covers the
/// repository it is attached to.
fn policy(effect: &str, principal: &str, action: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "DecideThePull",
            "Effect": effect,
            "Principal": { "AWS": principal },
            "Action": action,
        }]
    })
    .to_string()
}

/// Create `repository`, push one image under `tag` and answer the digest of the blob that
/// image references — the blob a pull fetches once it holds the manifest.
///
/// `pub(crate)` where another suite of this target needs an image to pull.
pub(crate) async fn given_image(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    repository: &str,
    tag: &str,
) -> String {
    ok(
        router,
        case,
        "CreateRepository",
        &json!({"repositoryName": repository}),
    )
    .await;
    let config = format!("{repository}-config").into_bytes();
    let config_digest = given_layer(router, case, repository, &config).await;
    let manifest = json!({
        "schemaVersion": 2,
        "mediaType": "application/vnd.oci.image.manifest.v1+json",
        "config": {
            "mediaType": "application/vnd.oci.image.config.v1+json",
            "digest": config_digest.clone(),
            "size": config.len(),
        },
        // An image has to have at least one layer, and this one's is that same blob: a
        // manifest naming one blob as its configuration and as its only layer is what the
        // recorded probe images push.
        "layers": [{"digest": config_digest.clone(), "size": config.len()}],
    })
    .to_string();
    ok(
        router,
        case,
        "PutImage",
        &json!({
            "repositoryName": repository,
            "imageManifest": manifest,
            "imageTag": tag,
        }),
    )
    .await;
    config_digest
}

#[tokio::test]
async fn a_repository_policy_deny_refuses_the_registry_pull_it_denies() {
    let router = emulator();
    let credential = given_credential(&router).await;
    let account = format!("arn:aws:iam::{REGISTRY_ID}:root");

    // (case, the policy document, whether the manifest read is refused, the read method,
    // whether the policy says anything about the LAYER DOWNLOAD a blob fetch is)
    let rows: Vec<(&str, Option<String>, bool, &str, bool)> = vec![
        ("no policy at all", None, false, "GET", false),
        (
            "a deny of the manifest read naming the account",
            Some(policy("Deny", &account, "ecr:BatchGetImage")),
            true,
            "GET",
            false,
        ),
        (
            "a deny of every action of this service, naming every principal",
            Some(policy("Deny", "*", "ecr:*")),
            true,
            "GET",
            true,
        ),
        (
            "a deny that reaches the HEAD a client probes a manifest with",
            Some(policy("Deny", "*", "ecr:BatchGetImage")),
            true,
            "HEAD",
            false,
        ),
        (
            "an allow of the manifest read",
            Some(policy("Allow", &account, "ecr:BatchGetImage")),
            false,
            "GET",
            false,
        ),
        (
            "a deny of another action, which says nothing about this read",
            Some(policy("Deny", &account, "ecr:PutImage")),
            false,
            "GET",
            false,
        ),
        (
            "a deny naming another account's principal",
            Some(policy("Deny", "arn:aws:iam::999999999999:root", "ecr:*")),
            false,
            "GET",
            false,
        ),
    ];

    for (index, (case, document, refused, method, covers_the_download)) in
        rows.iter().enumerate()
    {
        let repository = format!("pull-policy-{index}");
        let blob = given_image(&router, case, &repository, "v1").await;
        if let Some(document) = document {
            ok(
                &router,
                case,
                "SetRepositoryPolicy",
                // A policy that would lock the account out of setting another one is
                // refused unless the request says so — "use the force parameter to
                // override this exception" — and a deny of every action of this service is
                // exactly such a policy.
                &json!({
                    "repositoryName": repository,
                    "policyText": document,
                    "force": true,
                }),
            )
            .await;
        }

        let manifest = fetch(
            &router,
            method,
            &format!("/v2/{repository}/manifests/v1"),
            Some(&credential),
            None,
        )
        .await;
        if *refused {
            assert_eq!(
                manifest.status, 403,
                "case {case:?}: expected the denied pull to be refused, got {} with {:?}",
                manifest.status, manifest.body
            );
            assert_eq!(
                manifest.code(),
                "DENIED",
                "case {case:?}: expected the registry API's own code for a refused pull, got \
                 {:?}",
                manifest.body
            );
            // The refusal names the action that was withheld, the resource it was withheld
            // on and why — the sentence AWS refuses a withheld grant with.
            for named in [
                "ecr:BatchGetImage",
                &repository_arn(&repository),
                "with an explicit deny in a resource-based policy",
            ] {
                assert!(
                    manifest.body.contains(named),
                    "case {case:?}: expected the refusal to name {named:?}, got {:?}",
                    manifest.body
                );
            }
        } else {
            assert_eq!(
                manifest.status, 200,
                "case {case:?}: expected the pull to be served, got {} with {:?}",
                manifest.status, manifest.body
            );
        }

        // The blob is the transfer the manifest read already authorised: the recorded pull
        // of a repository whose policy denies that read still has its blob fetch served, so
        // it is asserted for the policies that say nothing about the layer download itself.
        if *covers_the_download {
            continue;
        }
        let fetched = fetch(
            &router,
            "GET",
            &format!("/v2/{repository}/blobs/{blob}"),
            Some(&credential),
            None,
        )
        .await;
        assert_eq!(
            fetched.status, 307,
            "case {case:?}: expected the blob fetch to be served, got {} with {:?}",
            fetched.status, fetched.body
        );
    }
}

/// What one route of this plane answers, as the table below reads it: the HTTP status a
/// request that is SERVED carries, and the ECR action the route authorizes.
struct Route {
    /// What this route is, named by every assertion about it.
    case: &'static str,
    /// The method a client reads it with.
    method: &'static str,
    /// The status a served request is answered with.
    served: u16,
    /// The fully qualified IAM action the route is a call of, which a deny of it refuses the
    /// route by and which the refusal then names.
    action: &'static str,
}

/// Every route of the registry plane is authorized as the AWS API call it IS: a repository
/// policy that explicitly denies this principal that call refuses THAT route with the
/// registry API's `DENIED` document, in AWS's own words, and leaves the plane's other routes
/// serving — so no route of the endpoint is a way around the policy the API is held to, and
/// a deny of one call is not a deny of the others.
///
/// The rows differ along what the rule generalises over: which route is read (the manifest a
/// pull begins with, the blob it fetches next, the tag listing), which action a deny names
/// (each route's own, an action no route of this plane is, and every action of this service),
/// and whether the policy is in force at all — `DeleteRepositoryPolicy` restores every route
/// it had denied.
#[tokio::test]
async fn every_registry_route_authorizes_the_call_it_is() {
    let router = emulator();
    let credential = given_credential(&router).await;

    let routes: &[Route] = &[
        Route {
            case: "the manifest read a pull begins with",
            method: "GET",
            served: 200,
            action: "ecr:BatchGetImage",
        },
        Route {
            case: "the blob fetch a pull makes next",
            method: "GET",
            // A blob read is answered with the address its bytes are fetched from.
            served: 307,
            action: "ecr:GetDownloadUrlForLayer",
        },
        Route {
            case: "the tag listing",
            method: "GET",
            served: 200,
            action: "ecr:ListImages",
        },
    ];

    // (case, the action the deny names, which routes it refuses)
    let denials: Vec<(&str, &str, &str)> = vec![
        (
            "a deny of the route's own call",
            "the route's own",
            "only that route",
        ),
        (
            "a deny of an action no route of this plane is",
            "ecr:DescribeImages",
            "no route",
        ),
        (
            "a deny of every action of this service",
            "ecr:*",
            "every route",
        ),
    ];

    for (index, (case, denied, refuses)) in denials.iter().enumerate() {
        for (at, route) in routes.iter().enumerate() {
            // A fresh repository per probe: a policy that denies every action of this
            // service denies setting and deleting a policy too, so no repository is reused
            // once one is in force on it.
            let repository = format!("route-policy-{index}-{at}");
            let blob = given_image(&router, case, &repository, "v1").await;
            let path = match at {
                0 => format!("/v2/{repository}/manifests/v1"),
                1 => format!("/v2/{repository}/blobs/{blob}"),
                _ => format!("/v2/{repository}/tags/list"),
            };
            let action = if *denied == "the route's own" {
                route.action
            } else {
                denied
            };
            ok(
                &router,
                case,
                "SetRepositoryPolicy",
                // A policy that would lock the account out of setting another one is
                // refused unless the request says so — "use the force parameter to override
                // this exception".
                &json!({
                    "repositoryName": repository,
                    "policyText": policy("Deny", "*", action),
                    "force": true,
                }),
            )
            .await;
            let refused = match *refuses {
                "no route" => false,
                "every route" => true,
                _ => action == route.action,
            };
            let answered = fetch(&router, route.method, &path, Some(&credential), None).await;
            let case = format!("{case} on {}", route.case);
            if refused {
                assert_eq!(
                    answered.status, 403,
                    "case {case:?}: expected the denied call to be refused, got {} with {:?}",
                    answered.status, answered.body
                );
                assert_eq!(
                    answered.code(),
                    "DENIED",
                    "case {case:?}: expected the registry API's own code for a refused call, \
                     got {:?}",
                    answered.body
                );
                // The refusal names the action that was withheld, the resource it was
                // withheld on and why — the sentence AWS refuses a withheld grant with.
                for named in [
                    route.action,
                    &repository_arn(&repository),
                    "with an explicit deny in a resource-based policy",
                ] {
                    assert!(
                        answered.body.contains(named),
                        "case {case:?}: expected the refusal to name {named:?}, got {:?}",
                        answered.body
                    );
                }
            } else {
                assert_eq!(
                    answered.status, route.served,
                    "case {case:?}: expected the call to be served, got {} with {:?}",
                    answered.status, answered.body
                );
            }

            // The policy is what refuses, so deleting it restores the route it had denied —
            // except where it denies the delete itself, which is the lock-out `force` is
            // about.
            if *denied == "ecr:*" {
                continue;
            }
            ok(
                &router,
                &case,
                "DeleteRepositoryPolicy",
                &json!({"repositoryName": repository}),
            )
            .await;
            let restored = fetch(&router, route.method, &path, Some(&credential), None).await;
            assert_eq!(
                restored.status, route.served,
                "case {case:?}: expected the route to be served once the policy is gone, got \
                 {} with {:?}",
                restored.status, restored.body
            );
        }
    }
}

/// A credential this registry cannot accept as one of its own is refused the same way on
/// every route of the plane, and told the one thing ECR tells such a client: the token it
/// presented is not a valid one, which is the signal to fetch another — distinct from the
/// refusal of a request that presented NO credential at all, whose body is ECR's own plain
/// sentence under a `401` challenge.
///
/// The rows differ along what the rule generalises over: which route is addressed (each one
/// of this plane, including the push endpoints) and which method reads it.
#[tokio::test]
async fn an_unreadable_credential_is_refused_the_same_way_on_every_route() {
    let router = emulator();
    let credential = given_credential(&router).await;
    let repository = "credential-on-every-route";
    let blob = given_image(&router, "seed", repository, "v1").await;

    // A well-formed Basic credential carrying a password this registry never minted: what a
    // client presents once the token it holds is not one of this registry's.
    let invalid = format!(
        "Basic {}",
        ::aws_smithy_types::base64::encode("AWS:not-a-valid-ecr-password")
    );

    // (case, method, path)
    let routes: Vec<(&str, &str, String)> = vec![
        ("the version check", "GET", "/v2/".to_string()),
        (
            "a manifest read",
            "GET",
            format!("/v2/{repository}/manifests/v1"),
        ),
        (
            "a manifest probe",
            "HEAD",
            format!("/v2/{repository}/manifests/v1"),
        ),
        (
            "a blob fetch",
            "GET",
            format!("/v2/{repository}/blobs/{blob}"),
        ),
        (
            "the tag listing",
            "GET",
            format!("/v2/{repository}/tags/list"),
        ),
        (
            "opening a blob upload session",
            "POST",
            format!("/v2/{repository}/blobs/uploads/"),
        ),
    ];

    for (case, method, path) in &routes {
        let refused = fetch(&router, method, path, Some(&invalid), None).await;
        assert_eq!(
            (refused.status, refused.code(), refused.message()),
            (
                400,
                "DENIED".to_string(),
                "Your Authorization Token is invalid.".to_string()
            ),
            "case {case:?}: expected the invalid-credential refusal, got {} with {:?}",
            refused.status,
            refused.body
        );
        assert!(
            refused.challenge.is_empty(),
            "case {case:?}: a credential to CORRECT is not challenged for another, got {:?}",
            refused.challenge
        );

        // The same address, presenting nothing: ECR's own plain sentence under a challenge,
        // which is what tells the two refusals apart.
        let unauthenticated = fetch(&router, method, path, None, None).await;
        assert_eq!(
            (unauthenticated.status, unauthenticated.body.as_str()),
            (401, "Not Authorized\n"),
            "case {case:?}: expected the no-credential refusal, got {} with {:?}",
            unauthenticated.status,
            unauthenticated.body
        );
        assert!(
            unauthenticated.challenge.starts_with("Basic realm="),
            "case {case:?}: the no-credential refusal names where to authenticate, got {:?}",
            unauthenticated.challenge
        );
    }

    // The credential this registry DID mint reaches the same addresses, so the refusals
    // above are about the credential rather than about the routes being closed.
    for (case, method, path) in &routes {
        let served = fetch(&router, method, path, Some(&credential), None).await;
        assert!(
            (200..400).contains(&served.status),
            "case {case:?}: the issued credential must reach the route, got {} with {:?}",
            served.status,
            served.body
        );
    }
}
