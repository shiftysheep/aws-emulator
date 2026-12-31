// SPDX-License-Identifier: CC0-1.0

//! What an `ECR`/`Source` action of a pipeline that lives outside the Region an unsigned
//! request defaults to DOES — over the wire each service speaks, with request authentication
//! ON, so every call the execution plane makes for an action's work is signed and judged the
//! way the assembled emulator signs and judges it.
//!
//! RULE: every call this service makes into another emulated service for an action's work is
//! addressed at the endpoint of the REGION it is signed for, so a source action resolves and
//! delivers its source in whatever Region the pipeline lives in. A SigV4 credential scope
//! names the Region whose endpoint a request was built for, so a call signed for one Region
//! and addressed at another Region's endpoint presents a scope that endpoint does not sign
//! under and is answered about its authorization header rather than served — a refusal of
//! this emulator's OWN call, which would leave the action `Failed` with `errorDetails` and
//! no artifact at all. The rule holds for every source provider the execution plane reads
//! through: the sibling suites assert it for `S3` and `CodeCommit` sources, and these rows
//! assert it for the Amazon ECR registry — the action reaches `Succeeded` with NO
//! `errorDetails`, reports the digest of the image THAT Region's registry holds, and the
//! `imageDetail.json` artifact it produces is written to and readable from the artifact
//! store of that same Region.
//!
//! The rows differ along what the rule generalises over: the Region the pipeline, its
//! artifact store and its registry all live in — the default one and two others — together
//! with the tag the declaration states (including none, which sources the default the action
//! documents). Everything else is held constant.
//!
//! The harness is the one the `reported_failure_and_source_read_in_the_signed_region` suite
//! builds (signed requests in any Region, with CodePipeline, Amazon S3, AWS KMS and Amazon
//! ECR on one engine), so these rows drive the same emulator rather than a second copy of it.

use std::io::Read as _;

use serde_json::{json, Value};

use crate::image_and_build_actions::manifest_of;
use crate::reported_failure_and_source_read_in_the_signed_region::{
    settled_action, settled_execution, Emulator, DEFAULT_REGION, ROLE_ARN,
};

/// The artifact the source action of every pipeline here produces.
const ARTIFACT: &str = "ImageArt";

/// The stage and the action that produce it.
const SOURCE_STAGE: &str = "Fetch";
/// See [`SOURCE_STAGE`].
const SOURCE_ACTION: &str = "Image";

/// The stage and the action that DELIVER it again: an Amazon S3 deploy action reads the
/// artifact back out of the store, so what it delivers is the document the source action
/// really wrote there.
const DELIVERY_STAGE: &str = "Publish";
/// See [`DELIVERY_STAGE`].
const DELIVERY_ACTION: &str = "Dep";

/// The name of the document an Amazon ECR source action's output artifact carries, as AWS
/// documents it for that action ("the `imageDetail.json` file").
const IMAGE_DETAIL_FILE: &str = "imageDetail.json";

/// The account id every registry of this emulator is identified by
/// ([`engine::emulator_account_id`]), which the document's `RegistryId` and the host of its
/// `ImageURI` carry.
fn account() -> &'static str {
    ::engine::emulator_account_id()
}

/// The declaration each row creates: an Amazon ECR source stage resolving `repository` — at
/// `tag` where the row states one — into [`ARTIFACT`], and a stage after it delivering that
/// artifact to `bucket` under `delivered`, with the artifact store in that same bucket.
fn declaration(
    name: &str,
    bucket: &str,
    repository: &str,
    tag: Option<&str>,
    delivered: &str,
) -> Value {
    let mut configuration = json!({"RepositoryName": repository});
    if let Some(tag) = tag {
        configuration["ImageTag"] = Value::String(tag.to_string());
    }
    json!({"pipeline": {
        "name": name,
        "roleArn": ROLE_ARN,
        "artifactStore": {"type": "S3", "location": bucket},
        "stages": [
            {
                "name": SOURCE_STAGE,
                "actions": [{
                    "name": SOURCE_ACTION,
                    "actionTypeId": {
                        "category": "Source",
                        "owner": "AWS",
                        "provider": "ECR",
                        "version": "1",
                    },
                    "configuration": configuration,
                    "outputArtifacts": [{"name": ARTIFACT}],
                }],
            },
            {
                "name": DELIVERY_STAGE,
                "actions": [{
                    "name": DELIVERY_ACTION,
                    "actionTypeId": {
                        "category": "Deploy",
                        "owner": "AWS",
                        "provider": "S3",
                        "version": "1",
                    },
                    "configuration": {
                        "BucketName": bucket,
                        "ObjectKey": delivered,
                        "Extract": "false",
                    },
                    "inputArtifacts": [{"name": ARTIFACT}],
                }],
            },
        ],
    }})
}

/// Push one image manifest into `repository` of the registry in `region`, and answer the
/// digest that registry stored it under.
async fn push(
    emulator: &Emulator,
    region: &str,
    repository: &str,
    manifest: &str,
    tag: &str,
) -> String {
    let pushed = emulator
        .ecr(
            region,
            "PutImage",
            &json!({
                "repositoryName": repository,
                "imageManifest": manifest,
                "imageTag": tag,
            }),
        )
        .await;
    pushed["image"]["imageId"]["imageDigest"]
        .as_str()
        .unwrap_or_else(|| panic!("the push reports the digest it stored, got {pushed}"))
        .to_string()
}

/// The text of the entry `path` of the archive `bytes` holds.
fn archived(case: &str, bytes: &[u8], path: &str) -> String {
    let mut archive = ::zip::ZipArchive::new(::std::io::Cursor::new(bytes.to_vec()))
        .unwrap_or_else(|error| panic!("case {case:?}: the artifact must be an archive: {error}"));
    let mut entry = archive
        .by_name(path)
        .unwrap_or_else(|error| panic!("case {case:?}: the archive must carry {path}: {error}"));
    let mut text = String::new();
    entry
        .read_to_string(&mut text)
        .unwrap_or_else(|error| panic!("case {case:?}: the entry {path} must be read: {error}"));
    text
}

/// RULE: an `ECR`/`Source` action resolves the image of the registry in the Region its
/// execution's calls are signed for, and writes that image's `imageDetail.json` into the
/// artifact store of that same Region — so the action reaches `Succeeded` with no
/// `errorDetails` of this emulator's own making, reports the image's digest as the revision
/// it ran, and the delivered document names the image, the repository, the registry and the
/// Region it came from.
#[tokio::test]
async fn an_ecr_source_action_resolves_its_image_in_the_region_it_is_signed_for() {
    // (case, the Region everything lives in, the tag the declaration states, the tag the
    // image is pushed under). "ImageTag … if not specified, the value defaults to `latest`"
    // (the Amazon ECR source action's `ImageTag` configuration parameter), which the row
    // stating no tag sources.
    let rows: [(&str, &str, Option<&str>, &str); 3] = [
        (
            "the Region an unsigned request defaults to",
            DEFAULT_REGION,
            Some("release"),
            "release",
        ),
        (
            "another Region of the same partition, sourcing the default tag",
            "us-west-2",
            None,
            "latest",
        ),
        (
            "a Region on another continent",
            "eu-central-1",
            Some("2026.01.1-rc"),
            "2026.01.1-rc",
        ),
    ];

    let emulator = Emulator::new();
    for (index, (case, region, declared_tag, pushed_tag)) in rows.into_iter().enumerate() {
        let bucket = format!("image-store-{index}");
        let repository = format!("images-{index}");
        let pipeline = format!("ecr-sourced-{index}");
        let delivered = format!("out/detail-{index}.zip");

        emulator.bucket(region, &bucket).await;
        emulator
            .ecr(region, "CreateRepository", &json!({"repositoryName": repository}))
            .await;
        // Two images in the repository, so the one the action sources is the one the TAG
        // names rather than whichever the registry happens to hold.
        push(
            &emulator,
            region,
            &repository,
            &manifest_of(&format!("other-{index}")),
            "other",
        )
        .await;
        let digest = push(
            &emulator,
            region,
            &repository,
            &manifest_of(&format!("sourced-{index}")),
            pushed_tag,
        )
        .await;

        emulator
            .cp_ok(
                region,
                "CreatePipeline",
                &declaration(&pipeline, &bucket, &repository, declared_tag, &delivered),
            )
            .await;

        // The source action RESOLVED its image: it reports the outcome of that read rather
        // than a refusal of this emulator's own call, so it carries no error details at all
        // and names the image it resolved as its external execution.
        let reported =
            settled_action(&emulator, case, region, &pipeline, SOURCE_STAGE, SOURCE_ACTION).await;
        let latest = &reported["latestExecution"];
        assert_eq!(
            (
                latest["status"].clone(),
                latest["errorDetails"].clone(),
                latest["externalExecutionId"].clone(),
            ),
            (json!("Succeeded"), Value::Null, json!(digest)),
            "case {case:?}: the source action resolves the image of this Region's registry, \
             got {reported}"
        );

        // And the whole execution ran, which the stage after the source could only do with
        // the artifact that action wrote into the store of this Region.
        let (_, status) = settled_execution(&emulator, case, region, &pipeline).await;
        assert_eq!(
            status, "Succeeded",
            "case {case:?}: the execution runs both stages in {region}"
        );

        // The artifact, as the deploy action delivered it: the `imageDetail.json` document
        // of the image THIS Region's registry holds — its digest, its repository, the
        // registry it came from and the URI that addresses it, whose host names the Region
        // the read was served in.
        let (status, bytes) = emulator.get_object(region, &bucket, &delivered).await;
        assert_eq!(
            status,
            200,
            "case {case:?}: the delivered artifact must be readable in {region}, got {status} \
             with {}",
            String::from_utf8_lossy(&bytes)
        );
        let text = archived(case, &bytes, IMAGE_DETAIL_FILE);
        let document: Value = serde_json::from_str(&text)
            .unwrap_or_else(|error| panic!("case {case:?}: {IMAGE_DETAIL_FILE} is JSON: {error}"));
        let registry = account();
        assert_eq!(
            (
                document["ImageDigest"].clone(),
                document["RepositoryName"].clone(),
                document["RegistryId"].clone(),
                document["ImageURI"].clone(),
                document["ImageTags"].clone(),
            ),
            (
                json!(digest),
                json!(repository),
                json!(registry),
                json!(format!(
                    "{registry}.dkr.ecr.{region}.amazonaws.com/{repository}@{digest}"
                )),
                json!([pushed_tag]),
            ),
            "case {case:?}: the delivered document names the image of this Region's \
             registry, got {document}"
        );
    }
}
