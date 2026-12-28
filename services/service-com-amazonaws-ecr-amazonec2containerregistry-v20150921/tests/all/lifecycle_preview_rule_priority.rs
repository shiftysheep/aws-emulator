// SPDX-License-Identifier: CC0-1.0

//! Rule priority in a lifecycle policy evaluation, as a preview reports it.
//!
//! The rule under test: a lifecycle policy's rules are applied in ascending `rulePriority`,
//! and an image whose tags meet a rule's TAGGING requirements cannot be acted on by a rule
//! of lower priority — whether or not the rule that matched it acted on it itself — while a
//! lower-priority rule still counts those images towards its own `countType`. So swapping
//! two rules' priorities changes both which digests a preview reports and the
//! `appliedRulePriority` it reports for them.
//!
//! The first test drives [`state::evaluate_lifecycle_policy`] — the evaluation
//! `StartLifecyclePolicyPreview` stores — over a table of repositories whose rows differ
//! along what the rule generalises over: which rule has the higher priority, whether the
//! higher rule acts on anything at all, whether a rule selects by prefix or by pattern,
//! which count type and bounds it applies, whether the tag sets overlap, and which priority
//! numbers the document uses. The ages a `sinceImagePushed` row needs reach further back
//! than a test can wait, so those rows evaluate image records of a chosen age directly.
//!
//! The second test drives the same rule end to end over the wire, through
//! `StartLifecyclePolicyPreview`, `GetLifecyclePolicyPreview` and `DescribeImages`.
//!
//! The harness (`emulator`/`call`/`ok`) is the three functions each suite in this crate
//! owns: the crate's one integration-test target compiles every suite as a private module,
//! so they are not shared between suites.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_ecr_amazonec2containerregistry_v20150921::state;
use service_com_amazonaws_ecr_amazonec2containerregistry_v20150921::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service. It is what routes a request to ECR.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/ecr/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The `X-Amz-Target` prefix this service routes on (`OPERATIONS.md`, "Wire protocol").
const TARGET_PREFIX: &str = "AmazonEC2ContainerRegistry_V20150921";

/// `LifecyclePolicyText`'s modelled minimum length (`@length(min: 100, max: 30720)`), so
/// every policy this suite sends has to reach it.
const MIN_POLICY_LENGTH: usize = 100;

/// How long the wire test waits for the completion the clock owes a started preview
/// ([`state::LIFECYCLE_PREVIEW_DELAY`]) before giving up. Generous beside that span: the
/// test waits for the CONDITION, re-reading the preview until it reports it, and this is
/// only the guard that stops a broken emulator from hanging the suite.
const COMPLETION_DEADLINE: Duration = Duration::from_secs(30);

/// How long the wire test waits between two reads of a preview that is still running.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// One image of a table row: its label, the tags it carries and how long before `now` it
/// was pushed. A larger age is an older image.
struct Pushed {
    label: &'static str,
    tags: &'static [&'static str],
    age: Duration,
}

/// One row of the priority table: a repository, a policy, and the images the policy acts
/// on with the priority of the rule that claimed each.
struct PriorityCase {
    case: &'static str,
    images: Vec<Pushed>,
    rules: Value,
    acted: Vec<(&'static str, i32)>,
}

/// The digest a registry addresses a manifest by: `sha256:<hex>` over the manifest bytes.
/// Computed here independently of the crate's own helper.
fn manifest_digest(manifest: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("sha256:{}", hex::encode(Sha256::digest(manifest.as_bytes())))
}

/// The manifest document this suite pushes for `label`.
fn manifest_of(label: &str) -> String {
    format!("{{\"schemaVersion\":2,\"layers\":[{{\"size\":1}}],\"image\":\"{label}\"}}")
}

/// A policy document as the wire carries it: padded with trailing spaces, which JSON
/// ignores, up to [`MIN_POLICY_LENGTH`].
fn policy_text(rules: Value) -> String {
    let mut text = json!({"rules": rules}).to_string();
    while text.len() < MIN_POLICY_LENGTH {
        text.push(' ');
    }
    text
}

/// One rule: `{"rulePriority": .., "selection": {..}, "action": {"type": "expire"}}`.
fn expire_rule(priority: i32, selection: Value) -> Value {
    json!({
        "rulePriority": priority,
        "selection": selection,
        "action": {"type": "expire"},
    })
}

/// A `tagged` selection matching `patterns`, keeping the newest `keep` images it matched.
fn by_pattern(patterns: Value, keep: i64) -> Value {
    json!({
        "tagStatus": "tagged",
        "tagPatternList": patterns,
        "countType": "imageCountMoreThan",
        "countNumber": keep,
    })
}

/// A `tagged` selection matching `prefixes`, keeping the newest `keep` images it matched.
fn by_prefix(prefixes: Value, keep: i64) -> Value {
    json!({
        "tagStatus": "tagged",
        "tagPrefixList": prefixes,
        "countType": "imageCountMoreThan",
        "countNumber": keep,
    })
}

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

/// Call one operation of this service on the awsJson1_1 wire: `POST /` with
/// `X-Amz-Target: <prefix>.<operation>` and a JSON body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> Answer {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "api.ecr.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_EU_WEST_1)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// A successful call, or a panic naming the case and what came back instead.
async fn ok(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let answer = call(router, operation, body).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected HTTP 200 from {operation}, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body
}

fn at(value: &Value, pointer: &str) -> Value {
    value.pointer(pointer).cloned().unwrap_or(Value::Null)
}

/// The images a policy acts on, keyed by label: the `(appliedRulePriority, action type)` of
/// each image [`state::evaluate_lifecycle_policy`] claimed.
fn acted_by_label(
    images: &[Pushed],
    evaluated: &BTreeMap<String, state::PreviewedImage>,
) -> BTreeMap<&'static str, (i32, String)> {
    images
        .iter()
        .filter_map(|image| {
            let digest = manifest_digest(&manifest_of(image.label));
            evaluated.get(&digest).map(|result| {
                (
                    image.label,
                    (result.applied_rule_priority, result.action_type.clone()),
                )
            })
        })
        .collect()
}

/// An image record of a chosen age, carrying the tags the row gives it.
fn image_record(image: &Pushed, now: SystemTime) -> state::ImageRecord {
    let manifest = manifest_of(image.label);
    let mut record = state::ImageRecord::pushed(
        manifest_digest(&manifest),
        manifest,
        None,
        now - image.age,
    );
    record.tags = image.tags.iter().map(|tag| (*tag).to_string()).collect();
    record
}

/// The three images the two overlapping tag families are taken of: the oldest carries one
/// tag of each family, the next the same pair, and the newest only the second family's.
fn two_tag_families() -> Vec<Pushed> {
    vec![
        Pushed {
            label: "oldest",
            tags: &["gold-1", "alpha-1"],
            age: Duration::from_secs(300),
        },
        Pushed {
            label: "middle",
            tags: &["gold-2", "alpha-2"],
            age: Duration::from_secs(200),
        },
        Pushed {
            label: "newest",
            tags: &["alpha-3"],
            age: Duration::from_secs(100),
        },
    ]
}

/// A rule's tagging requirements shield the images they match from every rule of lower
/// priority, and a lower-priority rule still counts those images towards its own count.
#[test]
fn a_rule_shields_the_images_it_matched_from_every_lower_priority_rule() {
    let now = SystemTime::now();
    let cases = vec![
        PriorityCase {
            case: "the higher rule's family is shielded from the lower rule",
            images: two_tag_families(),
            rules: json!([
                expire_rule(1, by_pattern(json!(["gold*"]), 1)),
                expire_rule(2, by_pattern(json!(["alpha*"]), 1)),
            ]),
            // Only the older of the two gold images: the newer one is the one that rule
            // keeps, and the lower alpha rule may not take it.
            acted: vec![("oldest", 1)],
        },
        PriorityCase {
            case: "the same two rules with their priorities swapped",
            images: two_tag_families(),
            rules: json!([
                expire_rule(1, by_pattern(json!(["alpha*"]), 1)),
                expire_rule(2, by_pattern(json!(["gold*"]), 1)),
            ]),
            // Now the alpha rule speaks first, so it claims both images beyond the newest
            // one it matched, and the gold rule is left with nothing.
            acted: vec![("oldest", 1), ("middle", 1)],
        },
        PriorityCase {
            case: "a higher rule that acts on nothing still shields what it matched",
            images: two_tag_families(),
            rules: json!([
                expire_rule(1, by_pattern(json!(["gold*"]), 5)),
                expire_rule(2, by_pattern(json!(["alpha*"]), 1)),
            ]),
            acted: vec![],
        },
        PriorityCase {
            case: "tag prefixes shield exactly as tag patterns do, at any priority number",
            images: two_tag_families(),
            rules: json!([
                expire_rule(3, by_prefix(json!(["gold"]), 1)),
                expire_rule(8, by_prefix(json!(["alpha"]), 1)),
            ]),
            acted: vec![("oldest", 3)],
        },
        PriorityCase {
            case: "rules selecting disjoint tag sets each act on their own images",
            images: vec![
                Pushed {
                    label: "prod-old",
                    tags: &["prod-1"],
                    age: Duration::from_secs(400),
                },
                Pushed {
                    label: "prod-new",
                    tags: &["prod-2"],
                    age: Duration::from_secs(300),
                },
                Pushed {
                    label: "beta-old",
                    tags: &["beta-1"],
                    age: Duration::from_secs(200),
                },
                Pushed {
                    label: "beta-new",
                    tags: &["beta-2"],
                    age: Duration::from_secs(100),
                },
            ],
            rules: json!([
                expire_rule(1, by_pattern(json!(["prod*"]), 1)),
                expire_rule(2, by_pattern(json!(["beta*"]), 1)),
            ]),
            acted: vec![("prod-old", 1), ("beta-old", 2)],
        },
        PriorityCase {
            case: "a catch-all rule cannot take the images the rule above it matched",
            images: vec![
                Pushed {
                    label: "bare-old",
                    tags: &[],
                    age: Duration::from_secs(300),
                },
                Pushed {
                    label: "bare-new",
                    tags: &[],
                    age: Duration::from_secs(200),
                },
                Pushed {
                    label: "tagged",
                    tags: &["prod-1"],
                    age: Duration::from_secs(100),
                },
            ],
            rules: json!([
                expire_rule(
                    1,
                    json!({
                        "tagStatus": "untagged",
                        "countType": "imageCountMoreThan",
                        "countNumber": 1,
                    }),
                ),
                expire_rule(
                    2,
                    json!({
                        "tagStatus": "any",
                        "countType": "imageCountMoreThan",
                        "countNumber": 1,
                    }),
                ),
            ]),
            acted: vec![("bare-old", 1)],
        },
        PriorityCase {
            case: "a lower rule counting days may not expire a shielded image either",
            images: vec![
                Pushed {
                    label: "oldest",
                    tags: &["gold-1", "alpha-1"],
                    // Well past the one day the lower rule counts.
                    age: Duration::from_secs(10 * 24 * 60 * 60),
                },
                Pushed {
                    label: "newest",
                    tags: &["alpha-3"],
                    age: Duration::from_secs(9 * 24 * 60 * 60),
                },
            ],
            rules: json!([
                expire_rule(1, by_pattern(json!(["gold*"]), 5)),
                expire_rule(
                    2,
                    json!({
                        "tagStatus": "tagged",
                        "tagPatternList": ["alpha*"],
                        "countType": "sinceImagePushed",
                        "countUnit": "days",
                        "countNumber": 1,
                    }),
                ),
            ]),
            acted: vec![("newest", 2)],
        },
        PriorityCase {
            case: "one rule on its own acts on every image beyond the newest it matched",
            images: two_tag_families(),
            rules: json!([expire_rule(1, by_pattern(json!(["alpha*"]), 1))]),
            acted: vec![("oldest", 1), ("middle", 1)],
        },
    ];

    for PriorityCase {
        case,
        images,
        rules,
        acted,
    } in cases
    {
        let parsed = state::parse_lifecycle_policy(&policy_text(rules))
            .unwrap_or_else(|fault| panic!("case {case:?}: the policy is well formed: {fault:?}"));
        let stored: BTreeMap<String, state::ImageRecord> = images
            .iter()
            .map(|image| {
                let record = image_record(image, now);
                (record.digest.clone(), record)
            })
            .collect();

        let evaluated = state::evaluate_lifecycle_policy(&parsed, &stored, now);
        let expected: BTreeMap<&str, (i32, String)> = acted
            .iter()
            .map(|(label, priority)| (*label, (*priority, "EXPIRE".to_string())))
            .collect();
        assert_eq!(
            acted_by_label(&images, &evaluated),
            expected,
            "case {case:?}: expected the policy to act on {expected:?}, got {:?}",
            acted_by_label(&images, &evaluated)
        );
        assert_eq!(
            evaluated.len(),
            acted.len(),
            "case {case:?}: the evaluation reports one entry per acted-on image, got {:?}",
            evaluated.keys().collect::<Vec<_>>()
        );
    }
}

/// Start a preview and read it back until the completion the clock owes it is there.
async fn completed_preview(
    router: &MultiServiceRouter,
    case: &str,
    repository: &str,
    rules: Value,
) -> Value {
    let started = ok(
        router,
        case,
        "StartLifecyclePolicyPreview",
        &json!({
            "repositoryName": repository,
            "lifecyclePolicyText": policy_text(rules),
        }),
    )
    .await;
    assert_eq!(
        at(&started, "/status"),
        json!(state::PREVIEW_STATUS_IN_PROGRESS),
        "case {case:?}: a preview that has just started is running, got {:?}",
        at(&started, "/status")
    );

    let read = json!({"repositoryName": repository});
    let deadline = Instant::now() + COMPLETION_DEADLINE;
    loop {
        let preview = ok(router, case, "GetLifecyclePolicyPreview", &read).await;
        if at(&preview, "/status") == json!(state::PREVIEW_STATUS_COMPLETE) {
            return preview;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the preview never completed, last status {:?}",
            at(&preview, "/status")
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The reported `(imageDigest, appliedRulePriority, action type)` rows of a preview.
fn preview_rows(body: &Value) -> BTreeMap<String, (i64, String)> {
    body["previewResults"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|result| {
            (
                result["imageDigest"].as_str().unwrap_or_default().to_string(),
                (
                    result["appliedRulePriority"].as_i64().unwrap_or_default(),
                    at(result, "/action/type")
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                ),
            )
        })
        .collect()
}

/// Over the wire: a completed preview reports the priority-ordered selection, swapping the
/// two priorities changes it, and the preview expires nothing.
#[tokio::test]
async fn a_preview_reports_the_priority_ordered_selection_and_expires_nothing() {
    let router = emulator();
    let repository = "preview-rule-priority";
    ok(
        &router,
        "the repository",
        "CreateRepository",
        &json!({"repositoryName": repository}),
    )
    .await;

    // Oldest push first, each image under every tag it carries: a second push of the same
    // manifest under another tag adds that tag to the image already stored, and the record
    // keeps the instant of the push that stored it — so push order is recency order.
    let images = two_tag_families();
    for image in &images {
        for tag in image.tags {
            ok(
                &router,
                image.label,
                "PutImage",
                &json!({
                    "repositoryName": repository,
                    "imageManifest": manifest_of(image.label),
                    "imageTag": tag,
                }),
            )
            .await;
        }
    }
    let digest_of = |label: &str| manifest_digest(&manifest_of(label));

    // The higher-priority rule matches the two gold-tagged images, so the lower alpha rule
    // may take neither of them.
    let gold_first = completed_preview(
        &router,
        "gold at the higher priority",
        repository,
        json!([
            expire_rule(1, by_pattern(json!(["gold*"]), 1)),
            expire_rule(2, by_pattern(json!(["alpha*"]), 1)),
        ]),
    )
    .await;
    assert_eq!(
        preview_rows(&gold_first),
        BTreeMap::from([(digest_of("oldest"), (1, "EXPIRE".to_string()))]),
        "case {:?}: expected only the older gold image at priority 1, got {:?}",
        "gold at the higher priority",
        at(&gold_first, "/previewResults")
    );
    assert_eq!(
        at(&gold_first, "/summary/expiringImageTotalCount"),
        json!(1),
        "case {:?}: expected one expiring image, got {:?}",
        "gold at the higher priority",
        at(&gold_first, "/summary")
    );

    // With the priorities swapped the alpha rule speaks first, and the reported set and
    // the priority reported for it change with it.
    let alpha_first = completed_preview(
        &router,
        "alpha at the higher priority",
        repository,
        json!([
            expire_rule(1, by_pattern(json!(["alpha*"]), 1)),
            expire_rule(2, by_pattern(json!(["gold*"]), 1)),
        ]),
    )
    .await;
    assert_eq!(
        preview_rows(&alpha_first),
        BTreeMap::from([
            (digest_of("oldest"), (1, "EXPIRE".to_string())),
            (digest_of("middle"), (1, "EXPIRE".to_string())),
        ]),
        "case {:?}: expected the two oldest alpha-matching images at priority 1, got {:?}",
        "alpha at the higher priority",
        at(&alpha_first, "/previewResults")
    );
    assert_eq!(
        at(&alpha_first, "/summary/expiringImageTotalCount"),
        json!(2),
        "case {:?}: expected two expiring images, got {:?}",
        "alpha at the higher priority",
        at(&alpha_first, "/summary")
    );

    // A preview is a dry run: every image is still in the repository afterwards.
    let described = ok(
        &router,
        "the repository after two previews",
        "DescribeImages",
        &json!({"repositoryName": repository}),
    )
    .await;
    let mut remaining: Vec<String> = described["imageDetails"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|detail| detail["imageDigest"].as_str().unwrap_or_default().to_string())
        .collect();
    remaining.sort();
    let mut pushed: Vec<String> = images.iter().map(|image| digest_of(image.label)).collect();
    pushed.sort();
    assert_eq!(
        remaining, pushed,
        "case {:?}: a preview expires nothing, got {remaining:?}",
        "the repository after two previews"
    );
}
