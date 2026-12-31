// SPDX-License-Identifier: CC0-1.0

//! WHO a Basic credential on the Docker Registry v2 data plane has to speak for, end to end over
//! the wire.
//!
//! RULE: an ECR authorization token decodes to the pair `AWS:<password>`
//! (`AuthorizationData$authorizationToken`, "for private registry authentication using `docker
//! login`"), and BOTH halves are the credential: the registry serves a request presenting that
//! pair and refuses one that pairs the same password with any other user name — the password
//! alone authorises nothing. Such a request is told to authenticate: HTTP 401 with ECR's own
//! plain sentence, the `Basic` challenge naming the registry endpoint it has to authenticate at,
//! no content digest header, and not a byte of what the repository holds.
//!
//! The rows differ along what the rule generalises over: which user name is presented beside a
//! password this registry really minted — another principal's name, the empty name, and the
//! published name in another case — and which route of the plane is addressed.
//!
//! The refusal body and the challenge are the service's recorded behaviour, so both are spelled
//! out literally here.

use serde_json::json;

use crate::registry_v2_pull::{fetch, given_credential};
use crate::registry_v2_pull_authorization::given_image;
use crate::wire::{emulator, registry_host_in, ok, REGION};

/// The user half of the pair ECR issues an authorization token under: the `docker login
/// --username AWS` ECR documents.
const AUTHORIZATION_TOKEN_USER: &str = "AWS";

/// The body ECR refuses an unauthenticated `/v2` request with.
const NOT_AUTHORIZED_BODY: &str = "Not Authorized\n";

/// The password half of the credential this registry issued, read back out of the token a client
/// presents: the token IS the base64 of `user:password`.
fn presented_password(credential: &str) -> String {
    let token = credential
        .strip_prefix("Basic ")
        .expect("the issued credential is presented in the Basic scheme");
    let decoded = ::aws_smithy_types::base64::decode(token)
        .expect("an issued authorization token is base64");
    let pair = String::from_utf8(decoded).expect("an issued authorization token decodes to text");
    pair.split_once(':')
        .expect("an issued authorization token decodes to a user:password pair")
        .1
        .to_string()
}

/// `user:password` presented the way a container client presents a Basic credential.
fn basic(user: &str, password: &str) -> String {
    format!(
        "Basic {}",
        ::aws_smithy_types::base64::encode(format!("{user}:{password}"))
    )
}

#[tokio::test]
async fn a_credential_under_another_user_name_reaches_no_repository() {
    let router = emulator();
    let credential = given_credential(&router).await;
    let password = presented_password(&credential);
    let repository = "credential-user-probe";
    let blob = given_image(&router, "seed", repository, "v1").await;

    let manifest_path = format!("/v2/{repository}/manifests/v1");
    let blob_path = format!("/v2/{repository}/blobs/{blob}");
    let tags_path = format!("/v2/{repository}/tags/list");
    // (case, the route addressed, the method it is read with)
    let routes: Vec<(&str, &str, &str)> = vec![
        ("the manifest read a pull begins with", &manifest_path, "GET"),
        ("the manifest probe a client makes", &manifest_path, "HEAD"),
        ("the blob fetch a pull makes next", &blob_path, "GET"),
        ("the tag listing", &tags_path, "GET"),
        ("the version check", "/v2/", "GET"),
    ];

    // (case, the user name presented beside the registry's own password)
    let users: Vec<(&str, &str)> = vec![
        ("another principal's name", "puller"),
        ("the root user name", "root"),
        ("the empty user name", ""),
        ("the published name in another case", "aws"),
    ];

    let challenge = format!(
        "Basic realm=\"https://{}/\",service=\"ecr.amazonaws.com\"",
        registry_host_in(REGION)
    );

    for (user_case, user) in &users {
        let presented = basic(user, &password);
        for (route_case, path, method) in &routes {
            let case = format!("{user_case} on {route_case}");
            let refused = fetch(&router, method, path, Some(&presented), None).await;
            assert_eq!(
                (refused.status, refused.body.as_str()),
                (401, NOT_AUTHORIZED_BODY),
                "case {case:?}: expected the authenticate refusal, got {} with {:?}",
                refused.status,
                refused.body
            );
            assert_eq!(
                refused.challenge, challenge,
                "case {case:?}: expected the challenge to name where to authenticate, got {:?}",
                refused.challenge
            );
            assert!(
                refused.content_digest.is_empty(),
                "case {case:?}: a refused request is told nothing about the content, got the \
                 digest {:?}",
                refused.content_digest
            );
            assert!(
                !refused.body.contains("schemaVersion"),
                "case {case:?}: a refused request must be served no manifest, got {:?}",
                refused.body
            );
        }
    }

    // The very same password under the user name ECR issues it for reaches every one of those
    // routes, so the refusals above are about WHO the credential speaks for.
    let honoured = basic(AUTHORIZATION_TOKEN_USER, &password);
    for (route_case, path, method) in &routes {
        let served = fetch(&router, method, path, Some(&honoured), None).await;
        assert!(
            (200..400).contains(&served.status),
            "case {route_case:?}: the published user name must reach the route, got {} with {:?}",
            served.status,
            served.body
        );
    }

    // And the repository is still there to be read, so nothing above was refused for want of
    // content.
    let listed = ok(
        &router,
        "the repository the probes addressed",
        "ListImages",
        &json!({"repositoryName": repository}),
    )
    .await;
    assert_eq!(
        listed["imageIds"].as_array().map(Vec::len),
        Some(1),
        "expected the probed repository to still hold its image, got {listed}"
    );
}
