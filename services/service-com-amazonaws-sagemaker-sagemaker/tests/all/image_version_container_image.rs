// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the REGISTRY PATH an image version reports: the
//! `ContainerImage` `DescribeImageVersion` answers with for a version created from a base
//! image.
//!
//! The RULE under test, over a TABLE of base images rather than one recorded call:
//!
//! > `DescribeImageVersionResponse$ContainerImage` is "The registry path of the container
//! > image that contains this image version" and `CreateImageVersionRequest$BaseImage` is
//! > "The registry path of the container image to use as the starting point for this
//! > version… an Amazon ECR URI in the following format:
//! > `<acct-id>.dkr.ecr.<region>.amazonaws.com/<repo-name[:tag] or [@digest]>`"
//! > (`smithy_query(query="doc",shape="DescribeImageVersionResponse",member="ContainerImage")`
//! > and the same on `CreateImageVersionRequest$BaseImage`). A registry path is DIALLED: a
//! > container client splits it on the first `/`, opens a connection to what precedes that
//! > `/` and asks it for the repository the rest names. So the reported path carries the
//! > repository the base image named, pinned to the content digest the registry holding the
//! > image reports — and an authority that really SERVES that repository to whoever is handed
//! > the value: for a base image addressing a registry of this emulator, the address Amazon
//! > ECR of this emulator publishes that registry's repositories at
//! > (`Repository$repositoryUri`), never the host AWS publishes its own registries under,
//! > which resolves at genuine Amazon ECR or at nothing at all. A base image addressing a
//! > registry this emulator serves no address for — another account's, a registry of the
//! > caller's own, a bare repository naming none — keeps the authority the caller wrote,
//! > because no address here serves that registry.
//!
//! The rows span what the rule generalises over: how the base image names the image inside
//! the repository (a tag, no tag at all, a digest already pinned), whether the repository is
//! namespaced, which registry the path addresses (this account's Amazon ECR registry in the
//! Region the call is signed for, the address Amazon ECR of this emulator published for the
//! repository, another Region's registry of this account holding nothing, another ACCOUNT's
//! registry, a registry of the caller's own carrying a port, and a bare repository naming no
//! registry at all), and whether the registry holding the image actually holds it.
//!
//! The authority a reported path has to carry is read off `Repository$repositoryUri` over
//! Amazon ECR's OWN API on the same engine, and the digest off the value that service ITSELF
//! minted for a pushed manifest, so this suite states "one registry, one address, one digest,
//! whichever service reports it" rather than comparing against values it composed. That the
//! reported path really is servable — the pull it exists to make possible — is the suite's
//! third test, which hands the value back to the registry exactly as a container client reads
//! it.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>` and Amazon
//! ECR's own target form, `awsJson1_1`) through the same `MultiServiceRouter` the production
//! router assembles, with the two services mounted on ONE engine. The harness is the one
//! `deployed_image_registry_is_served.rs` states, rather than a second copy of it.

use serde_json::{json, Value};

use crate::deployed_image_path_resolves_in_the_served_registry::{docker_login, registry_get};
use crate::deployed_image_registry_is_served::{is_image_digest, Emulator};

/// The canonical account id every emulator ARN carries (`engine::EMULATOR_ACCOUNT_ID`), which
/// is the account whose Amazon ECR registry this emulator serves.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// An account that is NOT the one this emulator's registry belongs to, for the row whose base
/// image addresses a registry this emulator holds nothing of.
const ANOTHER_ACCOUNT: &str = "210987654321";

/// The host AWS publishes `account`'s registry in `region` under — the spelling
/// `CreateImageVersionRequest$BaseImage` documents a base image in
/// (`<acct-id>.dkr.ecr.<region>.amazonaws.com/<repo-name[:tag] or [@digest]>`), and a name
/// nothing on the machine this emulator runs on resolves to this emulator.
fn registry_host(account: &str, region: &str) -> String {
    format!("{account}.dkr.ecr.{region}.amazonaws.com")
}

/// One row of the table: the base image a version is created from, and what the member it is
/// reported as has to carry.
struct Case {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    /// The Region every call of the row is signed for.
    region: &'static str,
    /// The base image the version is created from.
    base_image: String,
    /// `<authority>/<repository>` the reported path has to carry, ahead of the digest.
    prefix: String,
    /// The digest the reported path has to pin, where Amazon ECR of this emulator holds the
    /// image; `None` where nothing here holds it, and then only the FORM of the digest is
    /// held to.
    digest: Option<String>,
    /// Whether the registry the reported path names is one this emulator ANSWERS, which is
    /// true exactly for the rows whose base image addresses a registry of this emulator.
    served: bool,
}

/// The authority Amazon ECR of this emulator publishes `repository` of `region`'s registry
/// at: the part of `Repository$repositoryUri` ahead of the repository's own name, which is
/// the address a client that pushed an image here was handed.
async fn published_authority(
    emulator: &Emulator,
    case: &str,
    region: &str,
    repository: &str,
) -> String {
    let uri = emulator
        .published_repository_uri(case, region, repository)
        .await;
    uri.split_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: expected <authority>/<repository>, got {uri:?}"))
        .0
        .to_string()
}

/// The rows the rule is asserted over (the module docs state what they span), each with the
/// image it needs pushed to Amazon ECR of this emulator already.
async fn cases(emulator: &Emulator) -> Vec<Case> {
    let tagged = emulator
        .push_image("a tagged path", "us-west-2", "inference", "1")
        .await;
    let untagged = emulator
        .push_image("no tag at all", "eu-west-1", "team/inference", "latest")
        .await;
    let pinned = emulator
        .push_image("a pinned digest", "ap-southeast-2", "pinned-inference", "3")
        .await;
    let published = emulator
        .push_image("the published address", "us-east-1", "published-inference", "2")
        .await;
    let published_uri = emulator
        .published_repository_uri("the published address", "us-east-1", "published-inference")
        .await;
    // A repository of the Region whose registry holds none of the images below, pushed only so
    // the address that Region's registry publishes its repositories at can be read off Amazon
    // ECR's own API the same way every other row's is.
    emulator
        .push_image("an absent repository", "eu-central-1", "probe-inference", "1")
        .await;

    // The address Amazon ECR of this emulator publishes each Region's repositories at, read off
    // that service's own API: the address a client that pushed an image here was handed, and so
    // the authority the reported path has to carry for a registry of this emulator.
    let west = published_authority(emulator, "a tagged path", "us-west-2", "inference").await;
    let ireland =
        published_authority(emulator, "no tag at all", "eu-west-1", "team/inference").await;
    let sydney =
        published_authority(emulator, "a pinned digest", "ap-southeast-2", "pinned-inference")
            .await;
    let frankfurt =
        published_authority(emulator, "an absent repository", "eu-central-1", "probe-inference")
            .await;

    vec![
        Case {
            case: "the registry host AWS publishes, named by tag",
            region: "us-west-2",
            base_image: format!("{}/inference:1", registry_host(ACCOUNT, "us-west-2")),
            prefix: format!("{west}/inference"),
            digest: Some(tagged.digest),
            served: true,
        },
        Case {
            case: "a namespaced repository named with no tag at all",
            region: "eu-west-1",
            base_image: format!("{}/team/inference", registry_host(ACCOUNT, "eu-west-1")),
            prefix: format!("{ireland}/team/inference"),
            digest: Some(untagged.digest),
            served: true,
        },
        Case {
            case: "a base image that already pins the digest the registry minted",
            region: "ap-southeast-2",
            base_image: format!(
                "{}/pinned-inference@{}",
                registry_host(ACCOUNT, "ap-southeast-2"),
                pinned.digest
            ),
            prefix: format!("{sydney}/pinned-inference"),
            digest: Some(pinned.digest),
            served: true,
        },
        Case {
            // The base image already carries the address the registry publishes, so the
            // reported path carries that same address: the rewrite is idempotent.
            case: "the address Amazon ECR of this emulator published for the repository",
            region: "us-east-1",
            base_image: format!("{published_uri}:2"),
            prefix: published_uri,
            digest: Some(published.digest),
            served: true,
        },
        Case {
            // An Amazon ECR registry is one account's in ONE Region, so this addresses a
            // registry of this emulator that holds no such repository: the address is still
            // that registry's own.
            case: "another Region's registry of this account, which holds no such repository",
            region: "us-west-2",
            base_image: format!("{}/absent-inference:1", registry_host(ACCOUNT, "eu-central-1")),
            prefix: format!("{frankfurt}/absent-inference"),
            digest: None,
            served: true,
        },
        Case {
            // A registry of another account is one this emulator serves no address for, so
            // there is no address of this emulator to report it at.
            case: "another account's Amazon ECR registry",
            region: "us-west-2",
            base_image: format!(
                "{}/team/inference:1",
                registry_host(ANOTHER_ACCOUNT, "us-west-2")
            ),
            prefix: format!("{}/team/inference", registry_host(ANOTHER_ACCOUNT, "us-west-2")),
            digest: None,
            served: false,
        },
        Case {
            case: "a registry of the caller's own, carrying a port",
            region: "us-west-2",
            base_image: "registry.example.com:5000/team/inference:v1.2".to_string(),
            prefix: "registry.example.com:5000/team/inference".to_string(),
            digest: None,
            served: false,
        },
        Case {
            case: "a bare repository naming no registry at all",
            region: "us-west-2",
            base_image: "inference:7".to_string(),
            prefix: "inference".to_string(),
            digest: None,
            served: false,
        },
    ]
}

/// An image and its first version, created from `base_image` in `region`: the resource every
/// row of this suite reads back.
async fn create_version(emulator: &Emulator, case: &Case, image_name: &str, token: &str) {
    emulator
        .sagemaker(
            case.case,
            case.region,
            "CreateImage",
            &json!({
                "ImageName": image_name,
                "RoleArn": format!("arn:aws:iam::{ACCOUNT}:role/service-role/SageMakerRole"),
            }),
        )
        .await;
    emulator
        .sagemaker(
            case.case,
            case.region,
            "CreateImageVersion",
            &json!({
                "ImageName": image_name,
                "BaseImage": case.base_image,
                "ClientToken": token,
            }),
        )
        .await;
}

/// What `DescribeImageVersion` answers for the first version of `image_name`.
async fn describe(emulator: &Emulator, case: &str, region: &str, image_name: &str) -> Value {
    emulator
        .sagemaker(
            case,
            region,
            "DescribeImageVersion",
            &json!({ "ImageName": image_name, "Version": 1 }),
        )
        .await
}

/// The `ContainerImage` of a described version.
fn container_image(case: &str, described: &Value) -> String {
    described
        .get("ContainerImage")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a ContainerImage, got {described}"))
        .to_string()
}

/// RULE: the registry path an image version is reported with carries the repository the base
/// image named, at the address the registry holding it is reached at — the one Amazon ECR of
/// this emulator publishes that registry's repositories at, for a base image addressing a
/// registry of this emulator, and the authority the caller wrote for one addressing a registry
/// this emulator serves no address for — pinned to the digest the registry reports; and the
/// base image itself is echoed as the caller wrote it.
#[tokio::test]
async fn an_image_version_reports_its_image_at_the_address_its_registry_is_reached_at() {
    let emulator = Emulator::new();
    for (index, case) in cases(&emulator).await.into_iter().enumerate() {
        let image_name = format!("probeimage{index}");
        create_version(&emulator, &case, &image_name, &format!("token-{index}")).await;

        let described = describe(&emulator, case.case, case.region, &image_name).await;
        // The path the caller supplied is reported as the caller wrote it: `BaseImage` is
        // "The registry path of the container image to use as the starting point for this
        // version", not a value the service composes.
        assert_eq!(
            described.get("BaseImage").and_then(Value::as_str),
            Some(case.base_image.as_str()),
            "case {:?}: expected BaseImage {:?} echoed verbatim, got {described}",
            case.case,
            case.base_image
        );

        let reported = container_image(case.case, &described);
        let (prefix, digest) = reported.rsplit_once('@').unwrap_or_else(|| {
            panic!(
                "case {:?}: expected <registry>/<repository>@<digest>, got {reported:?}",
                case.case
            )
        });
        assert_eq!(
            prefix, case.prefix,
            "case {:?}: expected the repository at the address its registry is reached at \
             ({:?}), got {prefix:?} in {reported:?}",
            case.case, case.prefix
        );
        assert!(
            is_image_digest(digest),
            "case {:?}: expected a sha256 digest of 64 hex digits, got {digest:?} in \
             {reported:?}",
            case.case
        );
        if let Some(minted) = case.digest.as_deref() {
            assert_eq!(
                digest, minted,
                "case {:?}: expected the digest Amazon ECR minted for the pushed image \
                 ({minted:?}), got {digest:?}",
                case.case
            );
        }
    }
}

/// RULE: no path a registry of this emulator holds is announced on a host AWS publishes its
/// own registries under — such a host resolves at genuine Amazon ECR or at nothing at all —
/// and the path one read reports is the path every later read of that version reports.
#[tokio::test]
async fn an_image_versions_registry_is_an_address_this_emulator_answers() {
    let emulator = Emulator::new();
    for (index, case) in cases(&emulator).await.into_iter().enumerate() {
        let image_name = format!("stableimage{index}");
        create_version(&emulator, &case, &image_name, &format!("stable-token-{index}")).await;

        let described = describe(&emulator, case.case, case.region, &image_name).await;
        let reported = container_image(case.case, &described);
        // The REGISTRY component of a reference, and `None` for one naming no registry at all
        // (a bare repository, which addresses a registry client's own default registry): there
        // is no authority in such a value to keep or to replace.
        let registry = reported.split_once('/').map(|(authority, _)| authority);
        if case.served {
            let aws_published = registry.is_some_and(|authority| {
                authority.contains(".dkr.ecr.") && authority.ends_with(".amazonaws.com")
            });
            assert!(
                !aws_published,
                "case {:?}: expected no host AWS publishes a registry under in the reported \
                 path, got {reported:?}",
                case.case
            );
        } else {
            // A registry this emulator serves no address for keeps the caller's own authority:
            // substituting one would announce this emulator's registry as the holder of an
            // image it holds nothing of.
            let specified = case.base_image.split_once('/').map(|(authority, _)| authority);
            assert_eq!(
                registry, specified,
                "case {:?}: expected the registry the base image names ({specified:?}), got \
                 {registry:?} in {reported:?}",
                case.case
            );
        }

        // One resolution, replayed: a second read of the same version reports the same path.
        let again = describe(&emulator, case.case, case.region, &image_name).await;
        let again = container_image(case.case, &again);
        assert_eq!(
            again, reported,
            "case {:?}: expected every read of the version to report {reported:?}, got \
             {again:?}",
            case.case
        );
    }
}

/// RULE: the reported path is one a container client can PULL — read the way such a client
/// reads it, the authority the path names serves the repository's manifest at the digest the
/// path pins.
///
/// The rows are this suite's own, restricted to the ones whose image Amazon ECR of this
/// emulator holds — for every such row the registry holding it is the one the call is signed
/// for, which is the Region the `docker login` credential that plane authorises itself with is
/// minted in.
#[tokio::test]
async fn the_reported_path_is_pulled_back_at_the_registry_it_names() {
    let emulator = Emulator::new();
    for (index, case) in cases(&emulator)
        .await
        .into_iter()
        .filter(|case| case.digest.is_some())
        .enumerate()
    {
        let image_name = format!("pulledimage{index}");
        create_version(&emulator, &case, &image_name, &format!("pulled-token-{index}")).await;

        let described = describe(&emulator, case.case, case.region, &image_name).await;
        let reported = container_image(case.case, &described);
        let (authority, held) = reported.split_once('/').unwrap_or_else(|| {
            panic!(
                "case {:?}: expected <registry>/<repository>@<digest>, got {reported:?}",
                case.case
            )
        });
        let (repository, digest) = held.rsplit_once('@').unwrap_or_else(|| {
            panic!(
                "case {:?}: expected <repository>@<digest>, got {held:?}",
                case.case
            )
        });

        let credential = docker_login(&emulator, case.case, case.region).await;
        let path = format!("/v2/{repository}/manifests/{digest}");
        let served = registry_get(&emulator, authority, &path, Some(&credential)).await;
        assert_eq!(
            served.status, 200,
            "case {:?}: expected the registry at {authority:?} to serve {path:?}, got {} with \
             {:?}",
            case.case, served.status, served.body
        );
        assert_eq!(
            served.content_digest, digest,
            "case {:?}: expected the manifest the path pins ({digest:?}) from {path:?}, got \
             {:?}",
            case.case, served.content_digest
        );
    }
}
