// SPDX-License-Identifier: CC0-1.0

//! The WORDS and the CLASS of this registry's control-plane refusals — end to end over the
//! wire.
//!
//! Five rules, one suite each. Each is about what a client reads off a refusal rather than
//! about whether the call is refused at all, so each table asserts the whole message (or the
//! whole class) over a SET of inputs the rule covers, the reported instance being one row:
//!
//! 1. an unusable TAG parameter is refused in one fixed sentence, whatever about the tag
//!    made it unusable and whichever operation wrote the tags — the sentence carries no
//!    limit, no key and no value;
//! 2. a lifecycle `tagPatternList` entry carries at most four wildcards; a fifth is refused
//!    in the constraint ECR states for the class, and the stored policy is left as it was;
//! 3. a lifecycle policy whose catch-all rule is evaluated before another is refused in a
//!    sentence that carries NEITHER of the two rule priorities;
//! 4. a layer part whose declared range does not describe the blob it carries names the two
//!    sizes that disagree — the size the range claims and the size of the blob;
//! 5. an `imageId` whose tag and digest name two DIFFERENT stored images is a refused
//!    parameter rather than a missing image, wherever a single identifier is resolved,
//!    while a batch still reports it per entry;
//! 6. a repository creation template may not name the doubly-encrypted KMS posture, and a
//!    refused create or update stores nothing.
//!
//! The wire harness is `crate::wire`'s: every case goes through the router, so each
//! exercises routing, deserialization, the handlers, the persisted state and serialization
//! — the same path a client takes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{at, emulator, given_layer, ok, refused, REGISTRY_ID};

// ---------------------------------------------------------------------------
// 1. An unusable tag parameter
// ---------------------------------------------------------------------------

/// The limits `InvalidTagParameterException` is DOCUMENTED with ("Tag keys can have a
/// maximum character length of 128 characters, and tag values can have a maximum length of
/// 256 characters"), spelled out here rather than imported so a change to the constants the
/// handler reads fails this suite.
const MAX_TAG_KEY_LEN: usize = 128;
/// See [`MAX_TAG_KEY_LEN`].
const MAX_TAG_VALUE_LEN: usize = 256;

/// The sentence Amazon ECR answers that error with: wholly fixed text, carrying neither of
/// the limits above nor any part of the request.
const TAG_PARAMETERS_INVALID: &str = "Tag parameters are invalid";

/// The ARN of a repository of this registry, as `TagResource` addresses one.
fn repository_arn(name: &str) -> String {
    format!("arn:aws:ecr:eu-west-1:{REGISTRY_ID}:repository/{name}")
}

/// A `tags` list as the wire carries it: the model names the members `Key` and `Value`.
fn tags_json(pairs: &[(String, String)]) -> Value {
    Value::Array(
        pairs
            .iter()
            .map(|(key, value)| json!({"Key": key, "Value": value}))
            .collect(),
    )
}

/// A tag longer than a tag may be is refused in the one fixed sentence, by every operation
/// that writes a resource's tags, and no pair of the request is applied.
///
/// The rows differ along what the rule generalises over: WHICH half of the pair is too long,
/// by how much it passes its bound (one character past it, and far past it), how many pairs
/// the request carries and where the offending one sits in the list — crossed with the two
/// operations that write a repository's tags. One character INSIDE each bound closes the
/// table: a tag at its maximum is stored, so the refusals are about the bound and not about
/// tagging at all.
#[tokio::test]
async fn an_unusable_tag_is_refused_in_one_fixed_sentence() {
    let router = emulator();
    let ok_key = "k".repeat(MAX_TAG_KEY_LEN);
    let ok_value = "v".repeat(MAX_TAG_VALUE_LEN);
    let long_key = "k".repeat(MAX_TAG_KEY_LEN + 1);
    let far_too_long_key = "k".repeat(MAX_TAG_KEY_LEN * 4);
    let long_value = "v".repeat(MAX_TAG_VALUE_LEN + 1);
    let far_too_long_value = "v".repeat(MAX_TAG_VALUE_LEN * 4);

    // (case, the pairs the request carries)
    let refused_rows: Vec<(&str, Vec<(String, String)>)> = vec![
        (
            "a key one character past its maximum",
            vec![(long_key.clone(), "v".to_string())],
        ),
        (
            "a key far past its maximum",
            vec![(far_too_long_key, "v".to_string())],
        ),
        (
            "a value one character past its maximum",
            vec![("k".to_string(), long_value.clone())],
        ),
        (
            "a value far past its maximum",
            vec![("k".to_string(), far_too_long_value)],
        ),
        (
            "an over-long key behind two usable pairs",
            vec![
                ("env".to_string(), "prod".to_string()),
                ("team".to_string(), "core".to_string()),
                (long_key.clone(), "v".to_string()),
            ],
        ),
        (
            "an over-long value ahead of a usable pair",
            vec![
                ("k".to_string(), long_value),
                ("env".to_string(), "prod".to_string()),
            ],
        ),
    ];

    for (index, (case, pairs)) in refused_rows.iter().enumerate() {
        // Each row gets its own repository, so what the tagging paths did is read off a
        // resource no other row touched.
        let name = format!("tag-refusal-{index}");

        // The create refuses the list, and creates nothing: the repository is not there to
        // be read afterwards.
        let created = refused(
            &router,
            case,
            "CreateRepository",
            &json!({"repositoryName": name, "tags": tags_json(pairs)}),
            "InvalidTagParameterException",
        )
        .await;
        assert_eq!(
            created["message"].as_str(),
            Some(TAG_PARAMETERS_INVALID),
            "case {case:?}: CreateRepository must answer the fixed sentence, got {created:?}"
        );
        refused(
            &router,
            case,
            "DescribeRepositories",
            &json!({"repositoryNames": [name]}),
            "RepositoryNotFoundException",
        )
        .await;

        // And `TagResource` refuses the same list with the same sentence, applying no pair
        // of it to a repository that does exist.
        ok(
            &router,
            case,
            "CreateRepository",
            &json!({"repositoryName": name}),
        )
        .await;
        let tagged = refused(
            &router,
            case,
            "TagResource",
            &json!({"resourceArn": repository_arn(&name), "tags": tags_json(pairs)}),
            "InvalidTagParameterException",
        )
        .await;
        assert_eq!(
            tagged["message"].as_str(),
            Some(TAG_PARAMETERS_INVALID),
            "case {case:?}: TagResource must answer the fixed sentence, got {tagged:?}"
        );
        let listed = ok(
            &router,
            case,
            "ListTagsForResource",
            &json!({"resourceArn": repository_arn(&name)}),
        )
        .await;
        assert_eq!(
            listed["tags"],
            json!([]),
            "case {case:?}: a refused list applies no pair of itself, got {listed:?}"
        );
    }

    // The admitted side: a key at its maximum and a value at its maximum are stored, so the
    // rows above are refused for passing the bound.
    let name = "tag-at-the-bound";
    ok(
        &router,
        name,
        "CreateRepository",
        &json!({
            "repositoryName": name,
            "tags": tags_json(&[(ok_key.clone(), ok_value.clone())]),
        }),
    )
    .await;
    let listed = ok(
        &router,
        name,
        "ListTagsForResource",
        &json!({"resourceArn": repository_arn(name)}),
    )
    .await;
    assert_eq!(
        listed["tags"],
        json!([{"Key": ok_key, "Value": ok_value}]),
        "a tag at each bound is stored, got {listed:?}"
    );
}

// ---------------------------------------------------------------------------
// 2. and 3. The lifecycle policy document
// ---------------------------------------------------------------------------

/// `LifecyclePolicyText`'s modelled minimum length (`@length(min: 100, max: 30720)`), which
/// every document this suite sends has to reach so the HANDLER is what reads it.
const MIN_POLICY_LENGTH: usize = 100;

/// The wildcard bound ECR publishes for one `tagPatternList` entry ("There is a maximum of
/// four wildcards (*) per string", the lifecycle policy's `tagPatternList`), spelled out
/// here rather than imported.
const MAX_TAG_PATTERN_WILDCARDS: usize = 4;

/// The whole refusal of a document, as ECR frames every refused parameter: the
/// API-documented label of the member carrying the document, and the constraint it failed.
fn lifecycle_clause(constraint: &str) -> String {
    format!("Invalid parameter at 'LifecyclePolicyText' failed to satisfy constraint: '{constraint}'")
}

/// A lifecycle policy document of one `rules` entry, padded to the modelled minimum length
/// through its `description` — a member the format ignores, so the padding does not change
/// what the policy says.
fn policy_text(rules: Value) -> String {
    let mut document = json!({"rules": rules});
    let mut text = document.to_string();
    if text.len() < MIN_POLICY_LENGTH {
        let padding = MIN_POLICY_LENGTH - text.len();
        document["rules"][0]["description"] = json!("x".repeat(padding));
        text = document.to_string();
    }
    assert!(
        text.len() >= MIN_POLICY_LENGTH,
        "a test document must reach the modelled minimum of {MIN_POLICY_LENGTH} characters, \
         got {}",
        text.len()
    );
    text
}

/// One `tagged` rule selecting on `patterns`.
fn tag_pattern_rule(patterns: Value) -> Value {
    json!([{
        "rulePriority": 1,
        "selection": {
            "tagStatus": "tagged",
            "tagPatternList": patterns,
            "countType": "imageCountMoreThan",
            "countNumber": 3,
        },
        "action": {"type": "expire"},
    }])
}

/// A `tagPatternList` entry carrying more wildcards than a pattern may is refused in the
/// constraint ECR states for the class, by both operations that read a lifecycle document,
/// and the policy already stored stays exactly as it was.
///
/// The rows differ along what the rule generalises over: how many wildcards the entry
/// carries past the bound (one past it, several past it), where the wildcards sit in the
/// pattern (between the literals, at both ends, all together), how many entries the list
/// carries and where the offending one sits in it. Every number of wildcards up to the bound
/// closes the table: a pattern at the bound is stored, so the refusals are about the bound.
#[tokio::test]
async fn a_tag_pattern_past_the_wildcard_bound_is_refused_and_stores_nothing() {
    let router = emulator();
    let name = "lifecycle-wildcards";
    ok(
        &router,
        name,
        "CreateRepository",
        &json!({"repositoryName": name}),
    )
    .await;

    // A policy the registry does hold, so every refusal below can be shown to have changed
    // nothing: one pattern at the published bound.
    let stored = policy_text(tag_pattern_rule(json!(["a*b*c*d*"])));
    let put = ok(
        &router,
        "a pattern at the bound",
        "PutLifecyclePolicy",
        &json!({"repositoryName": name, "lifecyclePolicyText": stored}),
    )
    .await;
    let stored_as_reported = put["lifecyclePolicyText"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    // (case, the tagPatternList the rule carries)
    let rows: Vec<(&str, Value)> = vec![
        (
            // The reported instance: five wildcards between the literals.
            "five wildcards in one pattern",
            json!(["rel*a*b*c*d*"]),
        ),
        (
            "many more wildcards than the bound",
            json!(["*a*b*c*d*e*f*g*"]),
        ),
        (
            "five wildcards at the ends of the pattern",
            json!(["**release**x*"]),
        ),
        (
            "five consecutive wildcards",
            json!(["release*****"]),
        ),
        (
            "a second entry past the bound",
            json!(["prod*", "beta*1*2*3*4*"]),
        ),
        (
            "the first of several entries past the bound",
            json!(["beta*1*2*3*4*", "prod*"]),
        ),
    ];

    let expected = lifecycle_clause(&format!(
        "Lifecycle policy validation failure: Invalid tag pattern provided. Total number of \
         * must not exceed {MAX_TAG_PATTERN_WILDCARDS}"
    ));
    for (case, patterns) in rows {
        let text = policy_text(tag_pattern_rule(patterns));
        for operation in ["PutLifecyclePolicy", "StartLifecyclePolicyPreview"] {
            let case = format!("{case} on {operation}");
            let body = refused(
                &router,
                &case,
                operation,
                &json!({"repositoryName": name, "lifecyclePolicyText": text}),
                "InvalidParameterException",
            )
            .await;
            assert_eq!(
                body["message"].as_str(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {body:?}"
            );
        }
        // Nothing of the refused document reached the registry: the policy it already held
        // is the one it still reports.
        let got = ok(
            &router,
            case,
            "GetLifecyclePolicy",
            &json!({"repositoryName": name}),
        )
        .await;
        assert_eq!(
            got["lifecyclePolicyText"].as_str(),
            Some(stored_as_reported.as_str()),
            "case {case:?}: a refused document must leave the stored policy untouched, got \
             {got:?}"
        );
    }

    // The admitted side: every count of wildcards up to the bound is stored.
    for wildcards in 0..=MAX_TAG_PATTERN_WILDCARDS {
        let case = format!("{wildcards} wildcards in one pattern");
        let pattern = format!("release{}", "*x".repeat(wildcards));
        assert_eq!(
            pattern.matches('*').count(),
            wildcards,
            "case {case:?}: the row must carry {wildcards} wildcards, got {pattern:?}"
        );
        let text = policy_text(tag_pattern_rule(json!([pattern])));
        let answer = ok(
            &router,
            &case,
            "PutLifecyclePolicy",
            &json!({"repositoryName": name, "lifecyclePolicyText": text}),
        )
        .await;
        assert!(
            answer["lifecyclePolicyText"].is_string(),
            "case {case:?}: a pattern inside the bound is stored, got {answer:?}"
        );
    }
}

/// A policy whose `tagStatus=ANY` rule is evaluated before another is refused in the
/// constraint ECR states for the class — a sentence that carries NEITHER rule priority, so
/// a client keying on it matches every such policy.
///
/// The rows differ along what the rule generalises over: which priorities the two rules
/// carry (adjacent, far apart, the catch-all first in the document and last in it) and how
/// many rules the policy holds. Nothing of the document may appear in the sentence, which is
/// what the shared `expected` asserts for every row.
#[tokio::test]
async fn a_catch_all_rule_evaluated_early_is_refused_without_naming_its_priorities() {
    let router = emulator();
    let name = "lifecycle-catch-all";
    ok(
        &router,
        name,
        "CreateRepository",
        &json!({"repositoryName": name}),
    )
    .await;

    let catch_all = |priority: i64| {
        json!({
            "rulePriority": priority,
            "selection": {
                "tagStatus": "any",
                "countType": "imageCountMoreThan",
                "countNumber": 10,
            },
            "action": {"type": "expire"},
        })
    };
    let tagged = |priority: i64| {
        json!({
            "rulePriority": priority,
            "selection": {
                "tagStatus": "tagged",
                "tagPrefixList": ["prod"],
                "countType": "imageCountMoreThan",
                "countNumber": 5,
            },
            "action": {"type": "expire"},
        })
    };

    // (case, the rules the document declares)
    let rows: Vec<(&str, Value)> = vec![
        (
            "adjacent priorities, the catch-all first in the document",
            json!([catch_all(1), tagged(2)]),
        ),
        (
            // The reported instance's priorities: 2 ahead of 4.
            "priorities 2 and 4, the catch-all first",
            json!([catch_all(2), tagged(4)]),
        ),
        (
            "priorities far apart, the catch-all last in the document",
            json!([tagged(900), catch_all(7)]),
        ),
        (
            "three rules, the catch-all in the middle",
            json!([tagged(1), catch_all(2), tagged(3)]),
        ),
    ];

    let expected = lifecycle_clause(
        "Lifecycle policy validation failure: Rule for tagStatus=ANY must have the lowest \
         priority per storage class.",
    );
    for (case, rules) in rows {
        let text = policy_text(rules);
        for operation in ["PutLifecyclePolicy", "StartLifecyclePolicyPreview"] {
            let case = format!("{case} on {operation}");
            let body = refused(
                &router,
                &case,
                operation,
                &json!({"repositoryName": name, "lifecyclePolicyText": text}),
                "InvalidParameterException",
            )
            .await;
            let message = body["message"].as_str().unwrap_or_default();
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    // The admitted side: the same two rules with the catch-all evaluated LAST are stored.
    let text = policy_text(json!([tagged(1), catch_all(2)]));
    ok(
        &router,
        "the catch-all evaluated last",
        "PutLifecyclePolicy",
        &json!({"repositoryName": name, "lifecyclePolicyText": text}),
    )
    .await;
}

// ---------------------------------------------------------------------------
// 4. A layer part whose range does not describe its blob
// ---------------------------------------------------------------------------

/// `len` layer bytes depending on `seed`, so two parts do not carry the same bytes.
fn layer_bytes(seed: usize, len: usize) -> Vec<u8> {
    (0..len)
        .map(|index| u8::try_from((index * 7 + seed * 13 + 5) % 256).unwrap_or_default())
        .collect()
}

/// A part whose declared range spans a different number of bytes than the blob it carries is
/// refused naming the two sizes that disagree: the size the range CLAIMS and the size of the
/// blob the request carried.
///
/// The rows differ along what the rule generalises over: whether the range claims more bytes
/// than the blob carries or fewer, by how much they differ (one byte, many), where the range
/// starts, and the degenerate end of the class — an empty blob under a range of two bytes.
/// The matching part closes the table: the same range over the blob it does describe is
/// accepted, so the refusals are about the disagreement. A request whose first byte is not
/// BEFORE its last declares no part at all and is refused as an invalid parameter instead —
/// see `layer_upload_parameter_refusals.rs`.
#[tokio::test]
async fn a_part_whose_range_misstates_its_size_names_both_sizes() {
    let router = emulator();

    // (case, partFirstByte, partLastByte, how many bytes the blob carries)
    let rows: Vec<(&str, i64, i64, usize)> = vec![
        // The reported instance's shape: a range claiming one byte more than the blob.
        ("a range of one byte more than the blob", 0, 10, 10),
        ("a range of one byte fewer than the blob", 0, 8, 10),
        ("a range of many bytes more than the blob", 0, 999, 10),
        ("an empty blob under a two-byte range", 0, 1, 0),
        ("a two-byte blob under a three-byte range past byte 0", 5, 7, 2),
    ];

    for (index, (case, first, last, size)) in rows.into_iter().enumerate() {
        // One repository and one upload per row, so no row depends on what another sent.
        let repository = format!("part-size-{index}");
        ok(
            &router,
            case,
            "CreateRepository",
            &json!({"repositoryName": repository}),
        )
        .await;
        let opened = ok(
            &router,
            case,
            "InitiateLayerUpload",
            &json!({"repositoryName": repository}),
        )
        .await;
        let upload_id = opened["uploadId"].as_str().unwrap_or_default().to_string();
        let bytes = layer_bytes(index, size);

        let body = refused(
            &router,
            case,
            "UploadLayerPart",
            &json!({
                "repositoryName": repository,
                "uploadId": upload_id,
                "partFirstByte": first,
                "partLastByte": last,
                "layerPartBlob": Value::String(aws_smithy_types::base64::encode(&bytes)),
            }),
            "InvalidLayerPartException",
        )
        .await;
        // The claim is how many bytes the closed range spans; a range that ends before it
        // begins spans none.
        let claimed = (last - first + 1).max(0);
        let expected = format!(
            "Provided layer part size {claimed} does not match the blob size {size}"
        );
        assert_eq!(
            body["message"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {body:?}"
        );
    }

    // The admitted side: a range that DOES describe its blob is accepted.
    let repository = "part-size-matching";
    ok(
        &router,
        "the matching part",
        "CreateRepository",
        &json!({"repositoryName": repository}),
    )
    .await;
    let opened = ok(
        &router,
        "the matching part",
        "InitiateLayerUpload",
        &json!({"repositoryName": repository}),
    )
    .await;
    let upload_id = opened["uploadId"].as_str().unwrap_or_default().to_string();
    let bytes = layer_bytes(99, 10);
    let accepted = ok(
        &router,
        "the matching part",
        "UploadLayerPart",
        &json!({
            "repositoryName": repository,
            "uploadId": upload_id,
            "partFirstByte": 0,
            "partLastByte": 9,
            "layerPartBlob": Value::String(aws_smithy_types::base64::encode(&bytes)),
        }),
    )
    .await;
    assert_eq!(
        accepted["lastByteReceived"],
        json!(9),
        "a part whose range describes its blob is accepted, got {accepted:?}"
    );
}

// ---------------------------------------------------------------------------
// 5. An imageId whose two members contradict each other
// ---------------------------------------------------------------------------

/// The whole refusal of such a pair: the frame ECR states a refused parameter in when the
/// value at fault is the request's parameter as a whole, and the constraint for the class.
const TAG_DIGEST_MISMATCH: &str =
    "Invalid parameter failed to satisfy constraint: 'Given tag does not map to the given \
     digest'";

/// Push an image built on one layer into `repository` under `tag`, and answer its digest.
async fn given_image(
    router: &MultiServiceRouter,
    case: &str,
    repository: &str,
    tag: &str,
) -> String {
    let content = format!("{repository}/{tag}");
    let layer = given_layer(router, case, repository, content.as_bytes()).await;
    let manifest = json!({
        "schemaVersion": 2,
        "mediaType": "application/vnd.oci.image.manifest.v1+json",
        "layers": [{
            "mediaType": "application/vnd.oci.image.layer.v1.tar+gzip",
            "digest": layer,
            "size": content.len(),
        }],
    })
    .to_string();
    let pushed = ok(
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
    at(&pushed, "/image/imageId/imageDigest")
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// An `imageId` carrying a tag and a digest that each name a stored image, but not the same
/// one, is refused as the PARAMETER it is — nothing is absent — wherever this registry
/// resolves a single identifier, in the one fixed constraint for the class.
///
/// The rows differ along what the rule generalises over: which of the stored images each
/// half names (so the pair disagrees in either direction) and which operation resolves the
/// identifier, including the list-valued `imageIds` of `DescribeImages`. The batch side
/// closes the table: an operation that reports a failure PER ENTRY still classifies the same
/// pair as `ImageTagDoesNotMatchDigest` rather than refusing the call.
#[tokio::test]
async fn a_tag_that_does_not_map_to_the_digest_is_a_refused_parameter() {
    let router = emulator();
    let repository = "tag-digest-mismatch";
    ok(
        &router,
        repository,
        "CreateRepository",
        &json!({"repositoryName": repository}),
    )
    .await;
    let first = given_image(&router, "the first image", repository, "one").await;
    let second = given_image(&router, "the second image", repository, "two").await;

    // (case, the contradictory identifier)
    let rows: Vec<(&str, Value)> = vec![
        (
            "the first image's digest with the second one's tag",
            json!({"imageDigest": first.clone(), "imageTag": "two"}),
        ),
        (
            "the second image's digest with the first one's tag",
            json!({"imageDigest": second.clone(), "imageTag": "one"}),
        ),
    ];

    for (case, image_id) in &rows {
        // Every operation that takes ONE identifier, plus the list-valued one: the rule
        // belongs to the resolution rather than to any operation.
        let requests: Vec<(&str, Value)> = vec![
            (
                "DescribeImages",
                json!({"repositoryName": repository, "imageIds": [image_id.clone()]}),
            ),
            (
                "DescribeImageScanFindings",
                json!({"repositoryName": repository, "imageId": image_id.clone()}),
            ),
            (
                "DescribeImageReplicationStatus",
                json!({"repositoryName": repository, "imageId": image_id.clone()}),
            ),
            (
                "DescribeImageSigningStatus",
                json!({"repositoryName": repository, "imageId": image_id.clone()}),
            ),
            (
                "StartImageScan",
                json!({"repositoryName": repository, "imageId": image_id.clone()}),
            ),
            (
                "UpdateImageStorageClass",
                json!({
                    "repositoryName": repository,
                    "imageId": image_id.clone(),
                    "targetStorageClass": "ARCHIVE",
                }),
            ),
        ];
        for (operation, request) in requests {
            let case = format!("{case} on {operation}");
            let body = refused(
                &router,
                &case,
                operation,
                &request,
                "InvalidParameterException",
            )
            .await;
            assert_eq!(
                body["message"].as_str(),
                Some(TAG_DIGEST_MISMATCH),
                "case {case:?}: expected {TAG_DIGEST_MISMATCH:?}, got {body:?}"
            );
        }

        // The batch side: the same pair is one failed ENTRY, classified in its own right,
        // and the call itself succeeds.
        let answer = ok(
            &router,
            case,
            "BatchGetImage",
            &json!({"repositoryName": repository, "imageIds": [image_id.clone()]}),
        )
        .await;
        assert_eq!(
            at(&answer, "/failures/0/failureCode"),
            json!("ImageTagDoesNotMatchDigest"),
            "case {case:?}: a batch reports the pair per entry, got {answer:?}"
        );
    }

    // The admitted side: each stored image still resolves by the pair it really carries.
    for (tag, digest) in [("one", &first), ("two", &second)] {
        let answer = ok(
            &router,
            tag,
            "DescribeImages",
            &json!({
                "repositoryName": repository,
                "imageIds": [{"imageDigest": digest, "imageTag": tag}],
            }),
        )
        .await;
        assert_eq!(
            at(&answer, "/imageDetails/0/imageDigest").as_str(),
            Some(digest.as_str()),
            "case {tag:?}: the pair an image really carries resolves to it, got {answer:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// 6. The encryption posture a repository creation template may name
// ---------------------------------------------------------------------------

/// A KMS key ARN matching `KmsKeyForRepositoryCreationTemplate`'s pattern.
const TEMPLATE_KMS_KEY: &str = "arn:aws:kms:eu-west-1:000000000000:key/abc-123";

/// The whole refusal of a template naming the doubly-encrypted KMS posture: the
/// configuration is the parameter at fault, and the constraint states the posture that is
/// not supported.
const DSSE_REFUSAL: &str = "Invalid parameter at 'encryptionConfiguration' failed to satisfy \
                            constraint: 'Invalid encryption configuration: KMS_DSSE \
                            encryption is not supported.'";

/// A repository creation template may name only the two encryption types its own member is
/// documented for: the doubly-encrypted KMS posture is refused, and the refused create or
/// update stores nothing.
///
/// The rows differ along what the rule generalises over: whether a key accompanies the
/// posture (a key ARN, the empty string that names none, no member at all) crossed with the
/// two operations that write a template's encryption configuration — a create, which must
/// store no template at all, and an update, which must leave the stored template exactly as
/// it was. The two postures a template may name close the table.
#[tokio::test]
async fn a_creation_template_refuses_the_doubly_encrypted_kms_posture() {
    // (case, the encryptionConfiguration the request carries)
    let rows: Vec<(&str, Value)> = vec![
        (
            // The reported instance: the posture alone.
            "KMS_DSSE with no key",
            json!({"encryptionType": "KMS_DSSE"}),
        ),
        (
            "KMS_DSSE with a key ARN",
            json!({"encryptionType": "KMS_DSSE", "kmsKey": TEMPLATE_KMS_KEY}),
        ),
        (
            "KMS_DSSE with the empty key the pattern admits",
            json!({"encryptionType": "KMS_DSSE", "kmsKey": ""}),
        ),
    ];

    for (case, configuration) in rows {
        let router = emulator();
        let prefix = "team/app";

        // The create is refused, and the registry holds no template for the prefix.
        let created = refused(
            &router,
            case,
            "CreateRepositoryCreationTemplate",
            &json!({
                "prefix": prefix,
                "appliedFor": ["CREATE_ON_PUSH"],
                "encryptionConfiguration": configuration,
            }),
            "InvalidParameterException",
        )
        .await;
        assert_eq!(
            created["message"].as_str(),
            Some(DSSE_REFUSAL),
            "case {case:?}: expected {DSSE_REFUSAL:?}, got {created:?}"
        );
        let listed = ok(
            &router,
            case,
            "DescribeRepositoryCreationTemplates",
            &json!({}),
        )
        .await;
        assert_eq!(
            listed["repositoryCreationTemplates"],
            json!([]),
            "case {case:?}: a refused create stores no template, got {listed:?}"
        );

        // And an update of a template the registry does hold is refused the same way,
        // leaving the stored posture untouched.
        ok(
            &router,
            case,
            "CreateRepositoryCreationTemplate",
            &json!({
                "prefix": prefix,
                "appliedFor": ["CREATE_ON_PUSH"],
                "encryptionConfiguration": {"encryptionType": "KMS", "kmsKey": TEMPLATE_KMS_KEY},
            }),
        )
        .await;
        let updated = refused(
            &router,
            case,
            "UpdateRepositoryCreationTemplate",
            &json!({"prefix": prefix, "encryptionConfiguration": configuration}),
            "InvalidParameterException",
        )
        .await;
        assert_eq!(
            updated["message"].as_str(),
            Some(DSSE_REFUSAL),
            "case {case:?}: expected {DSSE_REFUSAL:?}, got {updated:?}"
        );
        let stored = ok(
            &router,
            case,
            "DescribeRepositoryCreationTemplates",
            &json!({"prefixes": [prefix]}),
        )
        .await;
        assert_eq!(
            at(&stored, "/repositoryCreationTemplates/0/encryptionConfiguration"),
            json!({"encryptionType": "KMS", "kmsKey": TEMPLATE_KMS_KEY}),
            "case {case:?}: a refused update leaves the stored posture, got {stored:?}"
        );
    }

    // The admitted side: the two postures a template may name are stored.
    for configuration in [
        json!({"encryptionType": "AES256"}),
        json!({"encryptionType": "KMS", "kmsKey": TEMPLATE_KMS_KEY}),
    ] {
        let router = emulator();
        let answer = ok(
            &router,
            "an accepted posture",
            "CreateRepositoryCreationTemplate",
            &json!({
                "prefix": "team/app",
                "appliedFor": ["CREATE_ON_PUSH"],
                "encryptionConfiguration": configuration,
            }),
        )
        .await;
        assert_eq!(
            at(&answer, "/repositoryCreationTemplate/encryptionConfiguration"),
            configuration,
            "the postures a template may name are stored, got {answer:?}"
        );
    }
}
