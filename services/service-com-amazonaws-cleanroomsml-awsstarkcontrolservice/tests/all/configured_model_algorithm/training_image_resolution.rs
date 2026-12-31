// SPDX-License-Identifier: CC0-1.0

//! Whether the container image a `CreateConfiguredModelAlgorithm` names has to be in the
//! registry, end to end over HTTP.
//!
//! RULE: an algorithm is created "using a container image stored in an ECR repository", so
//! each container configuration's `imageUri` is resolved against the emulated registry it
//! addresses before anything is created: a path naming an image that repository does not hold
//! is refused with the modelled `ValidationException` (HTTP 400) reporting the lookup that
//! failed, the code and reason it answered and the registry and repository the path addressed,
//! nothing is created — the name never appears in `ListConfiguredModelAlgorithms` — and the
//! identical create succeeds once the image is pushed.
//!
//! The images these cases resolve against go in through Amazon ECR's OWN
//! `CreateRepository`/`PutImage`, over the SAME shared engine the Clean Rooms ML service is
//! built on and in this one process, so what a create resolves is what a push really put
//! there and no case reaches a network at all.
//!
//! The rows differ along what the rule generalises over: which container configuration carries
//! the path (the training one, the inference one, both), how the image is addressed (a tag
//! that was pushed, a tag that was not, a digest that was not), and what the path addresses (a
//! repository the registry holds, one it does not, a registry of another account).
//!
//! It is a child module of the suite beside it rather than a suite of its own because this
//! crate's `tests/all.rs` declares each suite by hand and the merge gate refuses a fix that
//! edits that file.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_cleanroomsml_awsstarkcontrolservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use super::{signed_call, Answer, ACCOUNT, REGION};

/// The repository the image these cases resolve against is pushed to.
const REPOSITORY: &str = "cleanrooms-ml/trainer";

/// The tag that IS pushed, and one that is not.
const PUSHED_TAG: &str = "v1";
const UNPUSHED_TAG: &str = "v2";

/// One emulator carrying Clean Rooms ML and Amazon ECR over one shared engine, with the
/// handle to that engine.
fn emulator_with_registry() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_ecr_amazonec2containerregistry_v20150921::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    (router, engine)
}

/// One call to Amazon ECR's own control plane (awsJson1_1), answered with the status and the
/// JSON body: the SigV4 credential scope is the routing key, so this one names `ecr` where
/// the Clean Rooms ML harness names `cleanrooms-ml`.
async fn ecr_call(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: Value,
) -> (u16, Value) {
    let host = format!("api.ecr.{region}.amazonaws.com");
    let request = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/ecr/aws4_request, \
                 SignedHeaders=host, Signature=abc"
            ),
        )
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AmazonEC2ContainerRegistry_V20150921.{operation}"),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the registry request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Push one image to `REPOSITORY` under `tag`, through the registry's own API, and answer the
/// manifest digest it minted. The manifest declares no layer blob, so the push needs no layer
/// upload behind it.
async fn push_image(router: &MultiServiceRouter, region: &str, tag: &str) -> String {
    let (status, body) = ecr_call(
        router,
        region,
        "CreateRepository",
        json!({ "repositoryName": REPOSITORY }),
    )
    .await;
    assert!(
        status == 200 || body["__type"].as_str().unwrap_or_default().contains("AlreadyExists"),
        "CreateRepository {REPOSITORY:?} failed: {status} with {body:?}"
    );
    let manifest = json!({
        "schemaVersion": 2,
        "mediaType": "application/vnd.docker.distribution.manifest.v2+json",
        "layers": [{ "size": 1 }],
    })
    .to_string();
    let (status, body) = ecr_call(
        router,
        region,
        "PutImage",
        json!({
            "repositoryName": REPOSITORY,
            "imageTag": tag,
            "imageManifest": manifest,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "PutImage {REPOSITORY:?}:{tag} failed: {status} with {body:?}"
    );
    body.pointer("/image/imageId/imageDigest")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("expected PutImage to mint a digest, got {body:?}"))
        .to_string()
}

/// The registry path of `repository` in `region` for `account`, addressing `selector` (a
/// `:tag` or an `@digest`, or nothing at all).
fn image_uri(account: &str, region: &str, repository: &str, selector: &str) -> String {
    format!("{account}.dkr.ecr.{region}.amazonaws.com/{repository}{selector}")
}

/// `CreateConfiguredModelAlgorithm` carrying `container` as `member`.
async fn create_with_image(
    router: &MultiServiceRouter,
    name: &str,
    member: &str,
    image_uri: &str,
) -> Answer {
    signed_call(
        router,
        REGION,
        "POST",
        "/configured-model-algorithms",
        Some(json!({
            "name": name,
            "roleArn": format!("arn:aws:iam::{ACCOUNT}:role/CleanRoomsMLRole"),
            member: { "imageUri": image_uri },
        })),
    )
    .await
}

/// The algorithm ARNs `ListConfiguredModelAlgorithms` reports.
async fn listed(router: &MultiServiceRouter) -> Vec<String> {
    let answer = signed_call(
        router,
        REGION,
        "GET",
        "/configured-model-algorithms",
        None,
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "ListConfiguredModelAlgorithms answered {} with {:?}",
        answer.status, answer.body
    );
    answer.body["configuredModelAlgorithms"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|summary| {
            summary["configuredModelAlgorithmArn"]
                .as_str()
                .map(str::to_string)
        })
        .collect()
}

/// A create naming an image the repository does not hold is refused and creates nothing; one
/// naming an image it holds is created; and a path this emulator can say nothing about is
/// created too.
#[tokio::test]
async fn a_create_resolves_its_container_image_against_the_registry() {
    let (router, _engine) = emulator_with_registry();
    let digest = push_image(&router, REGION, PUSHED_TAG).await;
    // A digest nothing was pushed under, in the same shape a manifest digest has.
    let absent_digest = format!("sha256:{}", "0".repeat(64));

    // (case, which container carries the path, the path, the repository the refusal names —
    //  or `None` when the create is admitted)
    let rows: Vec<(&str, &str, String, Option<&str>)> = vec![
        (
            "the training container, naming the tag that was pushed",
            "trainingContainerConfig",
            image_uri(ACCOUNT, REGION, REPOSITORY, &format!(":{PUSHED_TAG}")),
            None,
        ),
        (
            "the training container, naming the digest that was pushed",
            "trainingContainerConfig",
            image_uri(ACCOUNT, REGION, REPOSITORY, &format!("@{digest}")),
            None,
        ),
        (
            "the training container, naming a tag that was not pushed",
            "trainingContainerConfig",
            image_uri(ACCOUNT, REGION, REPOSITORY, &format!(":{UNPUSHED_TAG}")),
            Some(REPOSITORY),
        ),
        (
            "the inference container, naming a tag that was not pushed",
            "inferenceContainerConfig",
            image_uri(ACCOUNT, REGION, REPOSITORY, &format!(":{UNPUSHED_TAG}")),
            Some(REPOSITORY),
        ),
        (
            "the training container, naming a digest that was not pushed",
            "trainingContainerConfig",
            image_uri(ACCOUNT, REGION, REPOSITORY, &format!("@{absent_digest}")),
            Some(REPOSITORY),
        ),
        (
            "a tag of a repository this registry does not hold",
            "trainingContainerConfig",
            image_uri(ACCOUNT, REGION, "never-created", &format!(":{PUSHED_TAG}")),
            None,
        ),
        (
            "a registry of another account",
            "trainingContainerConfig",
            image_uri(
                "210987654321",
                REGION,
                REPOSITORY,
                &format!(":{UNPUSHED_TAG}"),
            ),
            None,
        ),
        (
            "a registry of another Region, which holds no such repository",
            "trainingContainerConfig",
            image_uri(ACCOUNT, "eu-west-1", REPOSITORY, &format!(":{PUSHED_TAG}")),
            None,
        ),
    ];

    let mut created = Vec::new();
    for (index, (case, member, uri, refused)) in rows.into_iter().enumerate() {
        let name = format!("image-case-{index}");
        let answered = create_with_image(&router, &name, member, &uri).await;
        match refused {
            Some(repository) => {
                assert_eq!(
                    (answered.status, answered.error_code()),
                    (400, "ValidationException"),
                    "case {case:?}: expected the modelled refusal, got {} with {:?}",
                    answered.status,
                    answered.body
                );
                let expected = format!(
                    "Failed to call ecr:BatchGetImage with reason : ImageNotFound-Requested \
                     image not found, on registry ID: {ACCOUNT}, repository name: \
                     {repository}. Please provide a valid Image URI."
                );
                let stated = answered.at("message").as_str().unwrap_or_default().to_string();
                assert_eq!(
                    stated, expected,
                    "case {case:?}: expected {expected:?}, got {stated:?}"
                );
            }
            None => {
                assert_eq!(
                    answered.status, 200,
                    "case {case:?}: expected the create to succeed, got {} with {:?}",
                    answered.status, answered.body
                );
                created.push(
                    answered
                        .at("configuredModelAlgorithmArn")
                        .as_str()
                        .expect("a created algorithm answers its ARN")
                        .to_string(),
                );
            }
        }
        // A refused create wrote nothing: the listing reports exactly the admitted ones.
        let mut held = listed(&router).await;
        held.sort();
        let mut expected = created.clone();
        expected.sort();
        assert_eq!(
            held, expected,
            "case {case:?}: expected the listing to report only the admitted creates"
        );
    }
}

/// The identical create that was refused succeeds once the tag is pushed, and the algorithm
/// it then mints reports the path it was given.
#[tokio::test]
async fn the_same_create_succeeds_once_the_image_is_pushed() {
    let (router, _engine) = emulator_with_registry();
    push_image(&router, REGION, PUSHED_TAG).await;
    let uri = image_uri(ACCOUNT, REGION, REPOSITORY, &format!(":{UNPUSHED_TAG}"));

    let refused = create_with_image(&router, "push-then-create", "trainingContainerConfig", &uri)
        .await;
    assert_eq!(
        (refused.status, refused.error_code()),
        (400, "ValidationException"),
        "the create must be refused before the tag is pushed, got {} with {:?}",
        refused.status,
        refused.body
    );
    assert_eq!(
        listed(&router).await,
        Vec::<String>::new(),
        "a refused create must leave the account holding no algorithm"
    );

    push_image(&router, REGION, UNPUSHED_TAG).await;

    let created = create_with_image(&router, "push-then-create", "trainingContainerConfig", &uri)
        .await;
    assert_eq!(
        created.status, 200,
        "the identical create must succeed once the tag is pushed, got {} with {:?}",
        created.status, created.body
    );
    let arn = created
        .at("configuredModelAlgorithmArn")
        .as_str()
        .expect("a created algorithm answers its ARN")
        .to_string();
    let read = super::get_algorithm(&router, REGION, &arn).await;
    assert_eq!(
        read.status, 200,
        "the created algorithm must be readable, got {} with {:?}",
        read.status, read.body
    );
    assert_eq!(
        read.at("trainingContainerConfig/imageUri").as_str(),
        Some(uri.as_str()),
        "the read must report the image path the create carried, got {:?}",
        read.body
    );
    assert_eq!(
        listed(&router).await,
        vec![arn],
        "the listing must report the algorithm the create minted"
    );
}
