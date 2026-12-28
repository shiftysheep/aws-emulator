// SPDX-License-Identifier: CC0-1.0

//! What Amazon ECR tells a deployer about the container images of a task definition Amazon
//! ECS has just admitted, driven end to end over the wire with Amazon ECR mounted beside
//! Amazon ECS on one engine — every repository, image and revision created through the OWNING
//! service's own API, and every reference read back off the registered revision rather than
//! remembered from the request.
//!
//! The rules under test:
//!
//! * Amazon ECS admits a revision whose container images the registry does not hold yet, so
//!   Amazon ECR is the component that reports which of a revision's references are still
//!   unpushed;
//! * an Amazon ECR lookup that resolves to no stored image is refused with
//!   `ImageNotFoundException` (HTTP 400) whose message states the `ImageIdentifier` the
//!   REQUEST addressed the image by — both members spelled out, a member the request did not
//!   carry rendered as the bare literal `null` — beside the repository the request named and
//!   the registry id that holds it, so each refusal is attributable to the container whose
//!   reference earned it;
//! * `BatchGetImage` resolves an identifier by that same rule and reports an entry that
//!   resolves to nothing as a `failures` entry echoing the identifier AS REQUESTED, rather
//!   than refusing the whole batch.
//!
//! The rows differ along what the rules generalise over: the FORM of the reference the
//! revision declares (`repository-url/image:tag` and `repository-url/image@digest`, the two
//! forms `ContainerDefinition$image` documents), the form of the tag in it, which members the
//! identifier the gate derives from it carries, whether the repository holds any image at all,
//! and whether the repository exists — so each row asks the registry by a different identifier
//! and must be told about that identifier.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{ecr, ecr_refusal, emulator_with_ecr_and_iam, list, ok, string, ACCOUNT};
use crate::task_lifecycle::container;

/// How a member of a rendered `ImageIdentifier` reads when the request carried none: Amazon
/// ECR spells an absent member as the bare literal `null`.
const UNSET_MEMBER: &str = "null";

/// The repository the revision's references below mostly name, which the registry is given one
/// image of.
const APP_REPOSITORY: &str = "deploygate-app";

/// A repository created and then left EMPTY — the state a repository is in between its create
/// and its first push.
const EMPTY_REPOSITORY: &str = "deploygate-sidecar";

/// A repository name this registry is never asked to create.
const ABSENT_REPOSITORY: &str = "deploygate-absent";

/// The tag the one image this registry holds carries.
const PUSHED_TAG: &str = "2.0";

/// A Docker image manifest V2 schema 2 referencing no blob: what is under test is which
/// references the registry resolves, not the blobs an image is built from.
const MANIFEST: &str = concat!(
    r#"{"schemaVersion":2,"#,
    r#""mediaType":"application/vnd.docker.distribution.manifest.v2+json","#,
    r#""layers":[{"size":1}]}"#
);

/// A manifest this suite never pushes, so the digest it hashes to is a well-formed content
/// digest that addresses no stored image: a reference by digest then misses on the IDENTIFIER
/// rather than on the digest's form.
const UNPUSHED_MANIFEST: &str = concat!(
    r#"{"schemaVersion":2,"#,
    r#""mediaType":"application/vnd.oci.image.manifest.v1+json"}"#
);

/// What the registry answers for one container's reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Expected {
    /// The registry holds the image the reference names.
    Served,
    /// The repository exists and holds no image the reference names.
    ImageMissing,
    /// The registry holds no such repository at all.
    RepositoryMissing,
}

/// The digest of `manifest` in the `sha256:<hex>` form a registry addresses a manifest by.
fn manifest_digest(manifest: &str) -> String {
    use sha2::{Digest, Sha256};

    format!("sha256:{}", hex::encode(Sha256::digest(manifest.as_bytes())))
}

/// The wording Amazon ECR refuses an unresolvable `imageId` with, written out literally rather
/// than imported from the registry crate, so a wrong message in the implementation fails this
/// suite. `digest` and `tag` read exactly as the message states them, so each case states the
/// identifier its own request sent.
fn image_not_found_message(digest: &str, tag: &str, repository: &str) -> String {
    format!(
        "The image with imageId {{imageDigest:'{digest}', imageTag:'{tag}'}} does not exist \
         within the repository with name '{repository}' in the registry with id '{ACCOUNT}'"
    )
}

/// The wording Amazon ECR refuses a repository this registry does not hold with — the other
/// verdict a deploy gate reading a revision's references has to tell apart.
fn repository_not_found_message(repository: &str) -> String {
    format!(
        "The repository with name '{repository}' does not exist in the registry with id \
         '{ACCOUNT}'"
    )
}

/// How the refusal for `identifier` must read: the members the request carried, and `null` for
/// the one it did not.
fn expected_message(repository: &str, identifier: &Value) -> String {
    image_not_found_message(
        identifier["imageDigest"].as_str().unwrap_or(UNSET_MEMBER),
        identifier["imageTag"].as_str().unwrap_or(UNSET_MEMBER),
        repository,
    )
}

/// What a deploy gate reads out of a container's image reference before asking the registry
/// about it: the repository of this account's registry the reference names, and the
/// `ImageIdentifier` addressing the image inside it — a `repository-url/image:tag` reference
/// asks by `imageTag` and a `repository-url/image@digest` one by `imageDigest`, the two forms
/// `ContainerDefinition$image` documents.
fn asked_identifier(image: &str) -> (String, Value) {
    let (_, path) = image
        .split_once('/')
        .unwrap_or_else(|| panic!("the reference {image:?} must name a registry host"));
    if let Some((repository, digest)) = path.split_once('@') {
        return (repository.to_string(), json!({ "imageDigest": digest }));
    }
    let (repository, tag) = path
        .rsplit_once(':')
        .unwrap_or_else(|| panic!("the reference {image:?} must carry a tag"));
    (repository.to_string(), json!({ "imageTag": tag }))
}

/// Create `name` in this account's registry through Amazon ECR's own API and answer the
/// `Repository$repositoryUri` that registry published for it — "the URI for the repository",
/// which is what a client composes a container's image reference from.
async fn repository(router: &MultiServiceRouter, name: &str, case: &str) -> String {
    let created = ecr(
        router,
        "CreateRepository",
        json!({ "repositoryName": name }),
        case,
    )
    .await;
    string(&created["repository"], "repositoryUri", case)
}

/// Push [`MANIFEST`] into `name` under `tag` through Amazon ECR's own API and answer the digest
/// the registry registered it under.
async fn push(router: &MultiServiceRouter, name: &str, tag: &str, case: &str) -> String {
    let pushed = ecr(
        router,
        "PutImage",
        json!({
            "repositoryName": name,
            "imageManifest": MANIFEST,
            "imageTag": tag,
        }),
        case,
    )
    .await;
    string(&pushed["image"]["imageId"], "imageDigest", case)
}

/// The registry host of `uri`, so a reference naming a repository the registry does not hold is
/// composed exactly as one naming a repository it does.
fn registry_host(uri: &str) -> String {
    uri.rsplit_once('/')
        .unwrap_or_else(|| panic!("the repository URI {uri:?} must name a host and a repository"))
        .0
        .to_string()
}

/// Amazon ECS admits a revision whose images were never pushed, and every one of those
/// references is then refused by Amazon ECR naming the identifier the gate asked by — while the
/// one reference the registry does hold resolves.
///
/// The rows differ along the reference's form (by tag and by digest), the tag's form, whether
/// the repository holds another image or none, and whether the repository exists at all.
#[tokio::test]
async fn every_unpushed_image_of_a_revision_is_refused_naming_the_identifier_it_was_asked_by() {
    let case = "a revision whose images are not all pushed";
    let router = emulator_with_ecr_and_iam();

    let app_uri = repository(&router, APP_REPOSITORY, case).await;
    let empty_uri = repository(&router, EMPTY_REPOSITORY, case).await;
    let absent_uri = format!("{}/{ABSENT_REPOSITORY}", registry_host(&app_uri));
    // The registry holds exactly ONE image, of the app repository, under `PUSHED_TAG`.
    let pushed_digest = push(&router, APP_REPOSITORY, PUSHED_TAG, case).await;
    let unpushed_digest = manifest_digest(UNPUSHED_MANIFEST);

    // (container name, the reference the revision declares, what the registry answers for it)
    let declared: Vec<(&str, String, Expected)> = vec![
        // The reported instance: a tag of a repository that holds another image.
        ("app", format!("{app_uri}:1.0"), Expected::ImageMissing),
        (
            "shipped",
            format!("{app_uri}:{PUSHED_TAG}"),
            Expected::Served,
        ),
        (
            "tooling",
            format!("{app_uri}:release-1.2_3"),
            Expected::ImageMissing,
        ),
        // `ImageTag` is `@length(1..300)` (`smithy_query(query="shape", shape="ImageTag")`), so
        // a one-character tag is well formed and reaches the lookup.
        ("migrate", format!("{app_uri}:1"), Expected::ImageMissing),
        (
            "sidecar",
            format!("{empty_uri}:latest"),
            Expected::ImageMissing,
        ),
        (
            "bydigest",
            format!("{app_uri}@{unpushed_digest}"),
            Expected::ImageMissing,
        ),
        (
            "shippedbydigest",
            format!("{app_uri}@{pushed_digest}"),
            Expected::Served,
        ),
        (
            "absentrepository",
            format!("{absent_uri}:1.0"),
            Expected::RepositoryMissing,
        ),
    ];

    // Amazon ECS admits the revision whatever the registry holds: the references are the
    // deployer's to resolve, not the scheduler's to validate at registration.
    let registered = ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": "deploygate",
            "containerDefinitions": declared
                .iter()
                .map(|(name, image, _)| container(name, image))
                .collect::<Vec<Value>>(),
        }),
        case,
    )
    .await;
    let revision = string(&registered["taskDefinition"], "taskDefinitionArn", case);

    // The references the gate enumerates are the ones the REVISION reports, read back through
    // the operation that describes it.
    let described = ok(
        &router,
        "DescribeTaskDefinition",
        json!({ "taskDefinition": revision }),
        case,
    )
    .await;
    let containers = list(&described["taskDefinition"], "containerDefinitions", case);
    assert_eq!(
        containers.len(),
        declared.len(),
        "case {case:?}: expected the revision to report every container, got {described}"
    );

    let mut refusals: Vec<String> = Vec::new();
    for reported in &containers {
        let name = string(reported, "name", case);
        let image = string(reported, "image", case);
        let (expected_reference, expectation) = declared
            .iter()
            .find(|(declared_name, _, _)| *declared_name == name)
            .map(|(_, reference, expectation)| (reference.clone(), *expectation))
            .unwrap_or_else(|| panic!("case {case:?}: an unexpected container {name:?}"));
        assert_eq!(
            image, expected_reference,
            "case {name:?}: expected the revision to report the reference \
             {expected_reference:?}, got {image:?}"
        );

        let (repository_name, identifier) = asked_identifier(&image);
        let request = json!({
            "repositoryName": repository_name,
            "imageIds": [identifier.clone()],
        });
        match expectation {
            Expected::Served => {
                let answer = ecr(&router, "DescribeImages", request, &name).await;
                let details = list(&answer, "imageDetails", &name);
                let reported_digest = details
                    .first()
                    .map(|detail| string(detail, "imageDigest", &name))
                    .unwrap_or_else(|| panic!("case {name:?}: expected one image, got {answer}"));
                assert_eq!(
                    reported_digest, pushed_digest,
                    "case {name:?}: expected the stored digest {pushed_digest:?}, got \
                     {reported_digest:?}"
                );
            }
            Expected::ImageMissing => {
                let (code, message) = ecr_refusal(&router, "DescribeImages", request, &name).await;
                assert_eq!(
                    code, "ImageNotFoundException",
                    "case {name:?}: expected ImageNotFoundException, got {code:?} with \
                     {message:?}"
                );
                let expected = expected_message(&repository_name, &identifier);
                assert_eq!(
                    message, expected,
                    "case {name:?}: expected the message {expected:?}, got {message:?}"
                );
                refusals.push(message);
            }
            Expected::RepositoryMissing => {
                let (code, message) = ecr_refusal(&router, "DescribeImages", request, &name).await;
                assert_eq!(
                    code, "RepositoryNotFoundException",
                    "case {name:?}: expected RepositoryNotFoundException, got {code:?} with \
                     {message:?}"
                );
                let expected = repository_not_found_message(&repository_name);
                assert_eq!(
                    message, expected,
                    "case {name:?}: expected the message {expected:?}, got {message:?}"
                );
            }
        }
    }

    let unpushed = declared
        .iter()
        .filter(|(_, _, expectation)| *expectation == Expected::ImageMissing)
        .count();
    assert_eq!(
        refusals.len(),
        unpushed,
        "case {case:?}: expected every unpushed reference to earn a refusal, got \
         {refusals:?}"
    );
    // Each refusal states the reference it was asked by, so no two containers of the revision
    // earn the same sentence and a gate can attribute each failure to its own container.
    let distinct: BTreeSet<&String> = refusals.iter().collect();
    assert_eq!(
        distinct.len(),
        refusals.len(),
        "case {case:?}: expected one distinct refusal per unpushed reference, got {refusals:?}"
    );
}

/// The batch a pull makes resolves identifiers by the same rule and reports an entry that
/// resolves to nothing per ENTRY: the batch answers 200, `images` carries the entries the
/// registry serves, and each `failures` entry echoes the identifier as the request sent it.
///
/// The rows differ along which members the entry carries and along why it resolves to nothing:
/// a tag nothing carries, a well-formed digest nothing was pushed under, a stored digest beside
/// a tag no image carries, and an entry the registry does serve.
#[tokio::test]
async fn batch_get_image_echoes_each_unresolved_entry_as_the_request_sent_it() {
    let case = "a batch over a revision's references";
    let router = emulator_with_ecr_and_iam();
    repository(&router, APP_REPOSITORY, case).await;
    let pushed_digest = push(&router, APP_REPOSITORY, PUSHED_TAG, case).await;
    let unpushed_digest = manifest_digest(UNPUSHED_MANIFEST);

    let unresolved: Vec<(&str, Value)> = vec![
        ("a tag nothing carries", json!({ "imageTag": "1.0" })),
        (
            "a digest nothing was pushed under",
            json!({ "imageDigest": unpushed_digest }),
        ),
        (
            "a stored digest beside a tag nothing carries",
            json!({ "imageDigest": pushed_digest.clone(), "imageTag": "1.0" }),
        ),
    ];
    let served = json!({ "imageTag": PUSHED_TAG });

    let mut image_ids: Vec<Value> = unresolved
        .iter()
        .map(|(_, identifier)| identifier.clone())
        .collect();
    image_ids.push(served.clone());

    let answer = ecr(
        &router,
        "BatchGetImage",
        json!({
            "repositoryName": APP_REPOSITORY,
            "imageIds": image_ids,
        }),
        case,
    )
    .await;

    let images = list(&answer, "images", case);
    assert_eq!(
        images.len(),
        1,
        "case {case:?}: expected only the entry the registry serves in images, got {answer}"
    );
    assert_eq!(
        images[0]["imageId"],
        json!({ "imageDigest": pushed_digest, "imageTag": PUSHED_TAG }),
        "case {case:?}: expected the served entry to report the stored identifier, got {answer}"
    );

    let failures = list(&answer, "failures", case);
    assert_eq!(
        failures.len(),
        unresolved.len(),
        "case {case:?}: expected one failure per unresolved entry, got {answer}"
    );
    for (index, (row, identifier)) in unresolved.iter().enumerate() {
        let failure = &failures[index];
        assert_eq!(
            failure["imageId"], *identifier,
            "case {row:?}: expected the entry echoed as sent, got {failure}"
        );
        assert_eq!(
            failure["failureCode"],
            json!("ImageNotFound"),
            "case {row:?}: expected the ImageNotFound failure code, got {failure}"
        );
        assert_eq!(
            failure["failureReason"],
            json!("Requested image not found"),
            "case {row:?}: expected the reason for an absent image, got {failure}"
        );
    }
}
