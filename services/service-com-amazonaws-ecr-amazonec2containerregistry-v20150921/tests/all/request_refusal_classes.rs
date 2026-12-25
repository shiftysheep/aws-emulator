// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal this registry answers a request it will not serve with, and in whose
//! words — the two halves a client dispatches on: the error CODE, and the sentence.
//!
//! Four rules are under test here, each applied over a table of inputs rather than over the
//! one request that showed it:
//!
//! 1. an image identifier carrying neither of its members addresses no image, so an
//!    operation that RESOLVES one answers the lookup miss (`ImageNotFoundException`, the
//!    sentence naming the identifier as sent with both members unset, the repository and
//!    the registry), while an operation that states its own non-empty requirement on the
//!    identifier refuses that PARAMETER before anything is resolved;
//! 2. a batch read that states its own non-empty requirement on the list of names it
//!    batches over refuses an empty list from that requirement — naming the list ECR
//!    publishes, with no bound in the clause — and answers one entry per DISTINCT name;
//! 3. a refusal states the limit it was held to and nothing the request carried: the tag
//!    count of a resource is one fixed sentence, a template's `resourceTags` is its own
//!    member's constraint, and a lifecycle policy repeating a rule priority is one of the
//!    closed set of validation failures ECR publishes;
//! 4. a continuation token this registry never minted is refused as that token, decided
//!    before the collection it would page is looked for.
//!
//! The wire harness is `crate::wire`'s: every case goes through the router, so each
//! exercises routing, deserialization, the handler, the persisted state and serialization —
//! the same path a client takes.

use serde_json::{json, Value};

use crate::wire::{at, call, emulator, ok, refused, REGISTRY_ID};

/// The error code ECR states an input it will not accept with.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The error code ECR states an identifier that resolves to no stored image with.
const IMAGE_NOT_FOUND: &str = "ImageNotFoundException";

/// The error code ECR states a tag count over the limit with.
const TOO_MANY_TAGS: &str = "TooManyTagsException";

/// How a member of a rendered `ImageIdentifier` reads when the request carried none.
const UNSET_MEMBER: &str = "null";

/// The maximum number of tags a repository may carry ("The maximum number of tags that can
/// be applied to a repository is 50", `TooManyTagsException`'s own documentation).
const MAX_TAGS: usize = 50;

/// The template every refused parameter of this service is stated in, spelled out here
/// rather than imported so a wrong frame in the implementation fails these tests.
fn clause(parameter: &str, constraint: &str) -> String {
    format!("Invalid parameter at '{parameter}' failed to satisfy constraint: '{constraint}'")
}

/// The sentence a repository holding no image the request addressed is reported with: the
/// identifier as the request sent it, then the repository and the registry it was looked
/// for in.
fn image_not_found_message(repository: &str, digest: &str, tag: &str) -> String {
    format!(
        "The image with imageId {{imageDigest:'{digest}', imageTag:'{tag}'}} does not exist \
         within the repository with name '{repository}' in the registry with id \
         '{REGISTRY_ID}'"
    )
}

/// Create `repository` in this account's registry.
async fn given_repository(router: &smithy_server_runtime::MultiServiceRouter, name: &str) {
    ok(
        router,
        name,
        "CreateRepository",
        &json!({"repositoryName": name}),
    )
    .await;
}

/// `count` distinct tags, as the wire carries them (`Tag`'s members are `Key` and `Value`).
fn tags(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| json!({"Key": format!("k{index:03}"), "Value": "v"}))
            .collect(),
    )
}

// ---------------------------------------------------------------------------
// 1. An identifier carrying neither member
// ---------------------------------------------------------------------------

/// An `imageId` carrying neither an `imageDigest` nor an `imageTag` addresses no image, so
/// every operation that RESOLVES one answers the same lookup miss it answers for an
/// identifier naming nothing stored — and the sentence renders both members unset.
///
/// The rows differ along what the rule generalises over: the operation that resolves the
/// identifier (a single `imageId` and a list's entry), and whether the repository holds
/// images at all — the identifier addresses nothing either way.
#[tokio::test]
async fn an_identifier_carrying_neither_member_resolves_to_a_lookup_miss() {
    let router = emulator();
    given_repository(&router, "holds-an-image").await;
    given_repository(&router, "holds-nothing").await;
    crate::image_storage_class_identification::given_tagged_image(
        &router,
        "seed",
        "holds-an-image",
        "only",
        "v1",
    )
    .await;

    // The operations that resolve ONE identifier, each refusing the whole call.
    let single: [&str; 4] = [
        "DescribeImageScanFindings",
        "DescribeImageSigningStatus",
        "DescribeImageReplicationStatus",
        "StartImageScan",
    ];

    for repository in ["holds-an-image", "holds-nothing"] {
        let expected = image_not_found_message(repository, UNSET_MEMBER, UNSET_MEMBER);
        for operation in single {
            let case = format!("{operation} on {repository}");
            let body = refused(
                &router,
                &case,
                operation,
                &json!({"repositoryName": repository, "imageId": {}}),
                IMAGE_NOT_FOUND,
            )
            .await;
            assert_eq!(
                body["message"].as_str().unwrap_or_default(),
                expected,
                "case {case:?}: expected the lookup miss {expected:?}, got {body:?}"
            );
        }

        // And the same resolution for an ENTRY of a list of identifiers: one entry that
        // addresses nothing refuses the read it was named in.
        let case = format!("DescribeImages on {repository}");
        let body = refused(
            &router,
            &case,
            "DescribeImages",
            &json!({"repositoryName": repository, "imageIds": [{}]}),
            IMAGE_NOT_FOUND,
        )
        .await;
        assert_eq!(
            body["message"].as_str().unwrap_or_default(),
            expected,
            "case {case:?}: expected the lookup miss {expected:?}, got {body:?}"
        );
    }
}

/// `UpdateImageStorageClass` states its OWN non-empty requirement on the identifier it
/// takes: an empty one is refused as that parameter — named by the identifier SHAPE, with
/// the fixed clause — before any repository or image is resolved.
///
/// The rows differ along what the rule generalises over: the storage class asked for,
/// whether the request names the registry explicitly, and whether the repository it names
/// exists at all — the parameter is refused ahead of every one of those lookups.
#[tokio::test]
async fn an_operation_requiring_a_non_empty_identifier_refuses_the_parameter() {
    let router = emulator();
    given_repository(&router, "transition-target").await;

    let expected = clause("imageIdentifier", "must not be empty");
    // (case, the request)
    let rows: Vec<(&str, Value)> = vec![
        (
            "archiving an image of a repository that exists",
            json!({
                "repositoryName": "transition-target",
                "imageId": {},
                "targetStorageClass": "ARCHIVE",
            }),
        ),
        (
            "restoring an image of a repository that exists",
            json!({
                "repositoryName": "transition-target",
                "imageId": {},
                "targetStorageClass": "STANDARD",
            }),
        ),
        (
            "the registry named explicitly",
            json!({
                "repositoryName": "transition-target",
                "registryId": REGISTRY_ID,
                "imageId": {},
                "targetStorageClass": "ARCHIVE",
            }),
        ),
        (
            // The parameter is refused ahead of the repository lookup, so a repository
            // this registry does not hold is not what the caller is told about.
            "a repository this registry does not hold",
            json!({
                "repositoryName": "never-created",
                "imageId": {},
                "targetStorageClass": "ARCHIVE",
            }),
        ),
    ];

    for (case, request) in rows {
        let body = refused(
            &router,
            case,
            "UpdateImageStorageClass",
            &request,
            INVALID_PARAMETER,
        )
        .await;
        assert_eq!(
            body["message"].as_str().unwrap_or_default(),
            expected,
            "case {case:?}: expected the clause {expected:?}, got {body:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// 2. The list a batch read batches over
// ---------------------------------------------------------------------------

/// `BatchGetRepositoryScanningConfiguration` states its own requirement that the list of
/// names it batches over name something: an empty list is refused as EMPTY, naming the list
/// ECR publishes and stating no bound — while the list's modelled MAXIMUM and MINIMUM are the
/// model's, stated by the walk about the `Member` at the member the request spells.
///
/// The rows differ along what the rule generalises over: how many names the list carries
/// (none, one, the most it admits, one past that) crossed with which read is called.
#[tokio::test]
async fn an_empty_batch_name_list_is_refused_as_empty() {
    /// The most names this read admits
    /// (`smithy_query(query="shape", shape="ScanningConfigurationRepositoryNameList")`:
    /// `@length(min: 1, max: 25)`).
    const MAX_NAMES: usize = 25;

    let router = emulator();
    given_repository(&router, "scanned").await;

    let names = |count: usize| -> Value {
        Value::Array((0..count).map(|index| json!(format!("r{index:03}"))).collect())
    };

    // The empty list: ECR's own emptiness refusal, naming the list it publishes.
    let expected = clause("RepositoryNameList", "Must not be empty");
    let body = refused(
        &router,
        "no names at all",
        "BatchGetRepositoryScanningConfiguration",
        &json!({"repositoryNames": []}),
        INVALID_PARAMETER,
    )
    .await;
    assert_eq!(
        body["message"].as_str().unwrap_or_default(),
        expected,
        "case {:?}: expected the emptiness clause {expected:?}, got {body:?}",
        "no names at all"
    );

    // One name, and the most the list admits, are both served: the emptiness rule refuses
    // nothing a list with names in it asks for.
    for (case, count) in [("one name", 1), ("the most the list admits", MAX_NAMES)] {
        let served = ok(
            &router,
            case,
            "BatchGetRepositoryScanningConfiguration",
            &json!({"repositoryNames": names(count)}),
        )
        .await;
        assert_eq!(
            at(&served, "/scanningConfigurations")
                .as_array()
                .map(Vec::len)
                .unwrap_or_default()
                + at(&served, "/failures")
                    .as_array()
                    .map(Vec::len)
                    .unwrap_or_default(),
            count,
            "case {case:?}: every distinct name is answered once, got {served:?}"
        );
    }

    // One name past the maximum is the MODEL's bound on this read's own list of names, which
    // ECR publishes no name for: the walk states it about the `Member` whose value broke it,
    // at the wire member the request spells.
    let over = clause(
        "repositoryNames",
        &format!("Member must have length less than or equal to {MAX_NAMES}"),
    );
    let body = refused(
        &router,
        "one name past the maximum",
        "BatchGetRepositoryScanningConfiguration",
        &json!({"repositoryNames": names(MAX_NAMES + 1)}),
        INVALID_PARAMETER,
    )
    .await;
    assert_eq!(
        body["message"].as_str().unwrap_or_default(),
        over,
        "case {:?}: expected the ceiling clause {over:?}, got {body:?}",
        "one name past the maximum"
    );

    // And the list's MINIMUM is the model's, stated by the walk against the member the
    // request carries: a read that states no emptiness requirement of its own keeps it.
    let modelled = clause(
        "repositoryNames",
        "Member must have length greater than or equal to 1",
    );
    let body = refused(
        &router,
        "an empty name list on a listing",
        "DescribeRepositories",
        &json!({"repositoryNames": []}),
        INVALID_PARAMETER,
    )
    .await;
    assert_eq!(
        body["message"].as_str().unwrap_or_default(),
        modelled,
        "case {:?}: expected the modelled minimum {modelled:?}, got {body:?}",
        "an empty name list on a listing"
    );
}

/// A repository has ONE scanning configuration, so a batch read answers one entry per
/// DISTINCT name it was given, in the order the request first names it — a repeated name
/// is not a second answer.
///
/// The rows differ along what the rule generalises over: how often a name repeats, where
/// the repeats sit in the list, how many distinct names there are, and whether the repeated
/// name resolves to a repository at all.
#[tokio::test]
async fn a_repeated_name_is_answered_once() {
    let router = emulator();
    for name in ["alpha", "bravo"] {
        given_repository(&router, name).await;
    }

    // (case, the names sent, the configurations expected in order, the failures expected)
    let rows: Vec<(&str, Value, Vec<&str>, Vec<&str>)> = vec![
        (
            "one name twice",
            json!(["alpha", "alpha"]),
            vec!["alpha"],
            vec![],
        ),
        (
            "one name three times",
            json!(["alpha", "alpha", "alpha"]),
            vec!["alpha"],
            vec![],
        ),
        (
            "two names, the first repeated around the second",
            json!(["alpha", "bravo", "alpha"]),
            vec!["alpha", "bravo"],
            vec![],
        ),
        (
            "two names, each sent twice",
            json!(["bravo", "alpha", "bravo", "alpha"]),
            vec!["bravo", "alpha"],
            vec![],
        ),
        (
            "a name no repository answers to, twice",
            json!(["ghost", "ghost"]),
            vec![],
            vec!["ghost"],
        ),
        (
            "a stored name and an absent one, both repeated",
            json!(["alpha", "ghost", "alpha", "ghost"]),
            vec!["alpha"],
            vec!["ghost"],
        ),
    ];

    for (case, names, configured, failed) in rows {
        let served = ok(
            &router,
            case,
            "BatchGetRepositoryScanningConfiguration",
            &json!({"repositoryNames": names}),
        )
        .await;
        let reported: Vec<String> = at(&served, "/scanningConfigurations")
            .as_array()
            .map(|entries| {
                entries
                    .iter()
                    .map(|entry| entry["repositoryName"].as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            reported, configured,
            "case {case:?}: expected one configuration per distinct repository, got {served:?}"
        );
        let failures: Vec<String> = at(&served, "/failures")
            .as_array()
            .map(|entries| {
                entries
                    .iter()
                    .map(|entry| entry["repositoryName"].as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            failures, failed,
            "case {case:?}: expected one failure per distinct name that resolves to nothing, \
             got {served:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// 3. A limit, stated as the limit
// ---------------------------------------------------------------------------

/// The tag count of a resource is refused with ONE fixed sentence: it names neither the
/// number of tags the request would leave nor the limit it passed.
///
/// The rows differ along what the rule generalises over: which operation carried the tags
/// (a create, and an update of a resource already carrying some), and how far past the
/// limit the request went. The limit itself is a ceiling and not a trap, so the last
/// admissible count is still served.
#[tokio::test]
async fn the_tag_count_refusal_states_one_fixed_sentence() {
    /// The whole sentence, spelled out here rather than imported so a computed message in
    /// the implementation fails this test.
    const EXCEEDS: &str = "The number of tags exceeds the limit";

    let router = emulator();

    // The last admissible count is served, on the create that carries the tags.
    ok(
        &router,
        "a create at the limit",
        "CreateRepository",
        &json!({"repositoryName": "at-the-limit", "tags": tags(MAX_TAGS)}),
    )
    .await;

    // (case, the operation, the request)
    let rows: Vec<(String, &str, Value)> = vec![
        (
            format!("a create carrying {} tags", MAX_TAGS + 1),
            "CreateRepository",
            json!({"repositoryName": "one-too-many", "tags": tags(MAX_TAGS + 1)}),
        ),
        (
            format!("a create carrying {} tags", MAX_TAGS + 10),
            "CreateRepository",
            json!({"repositoryName": "ten-too-many", "tags": tags(MAX_TAGS + 10)}),
        ),
        (
            "one tag past a resource already at the limit".to_string(),
            "TagResource",
            json!({
                "resourceArn": format!(
                    "arn:aws:ecr:{}:{REGISTRY_ID}:repository/at-the-limit",
                    crate::wire::REGION
                ),
                "tags": [{"Key": "one-too-many", "Value": "v"}],
            }),
        ),
    ];

    for (case, operation, request) in rows {
        let body = refused(&router, &case, operation, &request, TOO_MANY_TAGS).await;
        let message = body["message"].as_str().unwrap_or_default();
        assert_eq!(
            message, EXCEEDS,
            "case {case:?}: expected the fixed sentence {EXCEEDS:?}, got {body:?}"
        );
        assert!(
            !message.chars().any(char::is_numeric),
            "case {case:?}: the sentence states no count and no limit, got {message:?}"
        );
    }

    // The refused create stored nothing: the name it asked for still names no repository.
    let answer = call(
        &router,
        "DescribeRepositories",
        &json!({"repositoryNames": ["one-too-many"]}),
    )
    .await;
    assert_eq!(
        answer.error_code(),
        "RepositoryNotFoundException",
        "a refused create must store no repository, got {:?}",
        answer.body
    );
}

/// A repository creation template's `resourceTags` is refused as a constraint of THAT
/// member: the clause names the member and the number of resource tags it may not exceed,
/// and never the repository tag guard's own sentence.
///
/// The rows differ along what the rule generalises over: the operation carrying the list (a
/// create and an update), and how far past the limit the list goes. The last admissible
/// count is still accepted.
#[tokio::test]
async fn a_templates_resource_tags_are_refused_at_their_own_member() {
    let router = emulator();
    let expected = clause(
        "resourceTags",
        &format!("must not exceed {MAX_TAGS} resource tags"),
    );

    // The last admissible count is accepted, and leaves a template an update can carry a
    // refused list to.
    ok(
        &router,
        "a template at the limit",
        "CreateRepositoryCreationTemplate",
        &json!({
            "prefix": "at-the-limit",
            "appliedFor": ["CREATE_ON_PUSH"],
            "resourceTags": tags(MAX_TAGS),
        }),
    )
    .await;

    // (case, the operation, the request)
    let rows: Vec<(String, &str, Value)> = vec![
        (
            format!("a create carrying {} resource tags", MAX_TAGS + 1),
            "CreateRepositoryCreationTemplate",
            json!({
                "prefix": "one-too-many",
                "appliedFor": ["CREATE_ON_PUSH"],
                "resourceTags": tags(MAX_TAGS + 1),
            }),
        ),
        (
            format!("a create carrying {} resource tags", MAX_TAGS + 25),
            "CreateRepositoryCreationTemplate",
            json!({
                "prefix": "far-too-many",
                "appliedFor": ["REPLICATION"],
                "resourceTags": tags(MAX_TAGS + 25),
            }),
        ),
        (
            format!("an update carrying {} resource tags", MAX_TAGS + 1),
            "UpdateRepositoryCreationTemplate",
            json!({
                "prefix": "at-the-limit",
                "resourceTags": tags(MAX_TAGS + 1),
            }),
        ),
    ];

    for (case, operation, request) in rows {
        let body = refused(&router, &case, operation, &request, INVALID_PARAMETER).await;
        assert_eq!(
            body["message"].as_str().unwrap_or_default(),
            expected,
            "case {case:?}: expected the member's own clause {expected:?}, got {body:?}"
        );
    }

    // The refused create stored no template: the prefix it named still names none.
    let listed = ok(
        &router,
        "after the refusals",
        "DescribeRepositoryCreationTemplates",
        &json!({"prefixes": ["one-too-many"]}),
    )
    .await;
    assert_eq!(
        at(&listed, "/repositoryCreationTemplates"),
        json!([]),
        "a refused create must store no template, got {listed:?}"
    );
}

/// The modelled minimum length of `lifecyclePolicyText`
/// (`smithy_query(query="shape", shape="LifecyclePolicyText")`: `@length(min: 100, max:
/// 30720)`). A shorter document is refused at the boundary, so every document below is
/// padded past it with trailing whitespace, which a JSON parser ignores.
const MIN_LIFECYCLE_POLICY_TEXT_LEN: usize = 100;

/// A lifecycle document carrying `rules`, padded past the modelled minimum.
fn lifecycle_document(rules: Value) -> String {
    let mut text = json!({"rules": rules}).to_string();
    while text.len() < MIN_LIFECYCLE_POLICY_TEXT_LEN {
        text.push(' ');
    }
    text
}

/// The smallest rule the policy format accepts, at `priority`.
fn rule_at(priority: i64) -> Value {
    json!({
        "rulePriority": priority,
        "selection": {
            "tagStatus": "any",
            "countType": "imageCountMoreThan",
            "countNumber": 5,
        },
        "action": {"type": "expire"},
    })
}

/// A lifecycle policy whose rules do not carry distinct priorities is refused with one of
/// the closed set of validation failures ECR publishes for the policy format: the clause
/// names the rule that was broken and no priority value.
///
/// The rows differ along what the rule generalises over: which priority repeats, how many
/// rules carry it, and how many rules the document holds — crossed with both operations
/// that validate a lifecycle document.
#[tokio::test]
async fn a_policy_repeating_a_rule_priority_states_one_fixed_clause() {
    let router = emulator();
    given_repository(&router, "policy-target").await;

    let expected = clause(
        "LifecyclePolicyText",
        "Lifecycle policy validation failure: Duplicate priority in multiple rules",
    );

    // (case, the repeated priority, the rules of the document)
    let rows: Vec<(&str, i64, Value)> = vec![
        (
            "two rules sharing priority 1",
            1,
            json!([rule_at(1), rule_at(1)]),
        ),
        (
            "two rules sharing priority 3",
            3,
            json!([rule_at(3), rule_at(3)]),
        ),
        (
            "three rules sharing priority 7",
            7,
            json!([rule_at(7), rule_at(7), rule_at(7)]),
        ),
        (
            "a distinct priority ahead of a repeated one",
            4,
            json!([rule_at(2), rule_at(4), rule_at(4)]),
        ),
    ];

    for (case, priority, rules) in rows {
        let document = lifecycle_document(rules);
        for operation in ["PutLifecyclePolicy", "StartLifecyclePolicyPreview"] {
            let case = format!("{case} on {operation}");
            let body = refused(
                &router,
                &case,
                operation,
                &json!({
                    "repositoryName": "policy-target",
                    "lifecyclePolicyText": document,
                }),
                INVALID_PARAMETER,
            )
            .await;
            let message = body["message"].as_str().unwrap_or_default();
            assert_eq!(
                message, expected,
                "case {case:?}: expected the published clause {expected:?}, got {body:?}"
            );
            assert!(
                !message.contains(&priority.to_string()),
                "case {case:?}: the clause states no priority value, got {message:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// 4. A continuation token, judged before the collection it pages
// ---------------------------------------------------------------------------

/// A continuation token this registry never minted is refused as THAT token — the
/// pagination parameter and the constraint it failed — and the refusal is decided before
/// the collection the token would page is looked for: a corrupt token and a collection that
/// is not there are opposite instructions to a paging caller.
///
/// The rows differ along what the rule generalises over: the shape of the token (characters
/// no token carries, a truncated token, a token whose bytes are not text), the operation
/// paging the collection, and whether that collection exists at all.
#[tokio::test]
async fn a_token_this_registry_never_minted_is_refused_before_the_collection() {
    let router = emulator();
    given_repository(&router, "no-preview").await;
    given_repository(&router, "has-a-preview").await;
    crate::image_storage_class_identification::given_tagged_image(
        &router,
        "seed",
        "has-a-preview",
        "preview",
        "v1",
    )
    .await;
    ok(
        &router,
        "a preview to page",
        "StartLifecyclePolicyPreview",
        &json!({
            "repositoryName": "has-a-preview",
            "lifecyclePolicyText": lifecycle_document(json!([rule_at(1)])),
        }),
    )
    .await;
    // An image that exists and was never scanned: the findings of a scan that was never
    // run are the collection a page of them would come from.
    given_repository(&router, "never-scanned").await;
    crate::image_storage_class_identification::given_tagged_image(
        &router,
        "seed",
        "never-scanned",
        "unscanned",
        "v1",
    )
    .await;

    let expected = clause("NextToken", "Invalid next token provided");
    let tokens: [(&str, &str); 3] = [
        ("characters no token carries", "not-a-token"),
        ("a truncated token", "616"),
        ("a token whose bytes are not text", "ff"),
    ];

    // (the collection paged, the operation, the rest of the request)
    let paged: Vec<(&str, &str, Value)> = vec![
        (
            "a preview that was never started",
            "GetLifecyclePolicyPreview",
            json!({"repositoryName": "no-preview"}),
        ),
        (
            "a preview that was started",
            "GetLifecyclePolicyPreview",
            json!({"repositoryName": "has-a-preview"}),
        ),
        (
            "the findings of a scan that was never run",
            "DescribeImageScanFindings",
            json!({"repositoryName": "never-scanned", "imageId": {"imageTag": "v1"}}),
        ),
    ];

    for (shape, token) in tokens {
        for (collection, operation, rest) in &paged {
            let case = format!("{shape} on {collection}");
            let mut request = rest.clone();
            request["nextToken"] = json!(token);
            let body = refused(&router, &case, operation, &request, INVALID_PARAMETER).await;
            let message = body["message"].as_str().unwrap_or_default();
            assert_eq!(
                message, expected,
                "case {case:?}: expected the token's own clause {expected:?}, got {body:?}"
            );
            assert!(
                !message.contains(token),
                "case {case:?}: the refusal must not echo the token {token:?}, got {message:?}"
            );
        }
    }

    // And without a token the collection's own absence is what the caller is told about,
    // so the two answers stay distinct.
    let answer = call(
        &router,
        "GetLifecyclePolicyPreview",
        &json!({"repositoryName": "no-preview"}),
    )
    .await;
    assert_eq!(
        answer.error_code(),
        "LifecyclePolicyPreviewNotFoundException",
        "a request carrying no token is answered about the missing preview, got {:?}",
        answer.body
    );
}
