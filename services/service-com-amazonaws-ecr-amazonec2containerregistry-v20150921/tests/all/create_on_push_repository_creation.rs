// SPDX-License-Identifier: CC0-1.0

//! Repository creation templates APPLIED: the repository a push creates, and the role a
//! template may be created or updated with, end to end over the wire.
//!
//! Every case goes through the router, so it exercises routing, deserialization, the
//! handler, the persisted state and serialization — the same path a client takes.
//!
//! Two rules are asserted here:
//!
//! 1. **A repository Amazon ECR creates on the account's behalf is created FROM the
//!    repository creation template associated with its name — the longest prefix covering
//!    that name, or `ROOT` where no other prefix does — whose `appliedFor` names the
//!    scenario it is being created in, and it carries that template's settings from the
//!    moment it exists.** So a layer upload opened against a name this registry holds no
//!    repository of creates it when a `CREATE_ON_PUSH` template covers that name, and is
//!    refused `RepositoryNotFoundException` when none does — including when the associated
//!    template applies to other scenarios alone. The rows differ along what the rule
//!    generalises over: how the prefix is spelled, how many namespace levels the pushed name
//!    carries, which settings the template defines, how many prefixes compete to cover one
//!    name, which plane the push arrives on, and which scenario creates the repository — a
//!    push, a first pull through a cache rule, or a replication copy.
//! 2. **A `customRoleArn` names the role Amazon ECR is to assume, and Amazon ECR assumes a
//!    ROLE: a value that is no IAM role ARN is refused `InvalidParameterException`, the
//!    create stores no template and the update leaves the stored role in place.** The rows
//!    differ along the kind of value: no ARN at all, another vendor's resource, another IAM
//!    resource type, a role ARN missing its name — and, on the accepting side, a role, a
//!    role with a path, and the empty value the member's `@length(0..2048)` admits.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::registry_v2_pull::given_credential;
use crate::wire::{
    call, call_until_in_region, emulator, ok, ok_in_region, refused, registry_host_in, REGION,
    REGISTRY_ID,
};

/// The error a push to a repository that does not exist is refused with.
const REPOSITORY_NOT_FOUND: &str = "RepositoryNotFoundException";

/// The error a member Amazon ECR will not store is refused with.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The sentence Amazon ECR refuses a member naming a role it cannot assume with.
const INVALID_ROLE_ARN: &str = "Invalid role ARN supplied in request.";

/// A role ARN of this account, the value `customRoleArn` is documented to carry ("The ARN of
/// the role to be assumed by Amazon ECR. This role must be in the same account as the
/// registry that you are configuring").
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/ecr-create-on-push";

/// A KMS key ARN matching `KmsKeyForRepositoryCreationTemplate`'s pattern
/// (`^$|arn:aws[a-z0-9-]*:kms:[a-z0-9-]+:[0-9]{12}:key\/[a-z0-9-]+$`).
const KMS_KEY_ARN: &str = "arn:aws:kms:eu-west-1:000000000000:key/abc-123";

/// The ARN of a repository of this emulator's registry, which is how ECR's tagging
/// operations address one.
fn repository_arn(name: &str) -> String {
    format!("arn:aws:ecr:{REGION}:{REGISTRY_ID}:repository/{name}")
}

/// The repository `name` as `DescribeRepositories` reports it, and `None` when this registry
/// holds none of that name.
async fn described(router: &MultiServiceRouter, name: &str) -> Option<Value> {
    let answer = call(
        router,
        "DescribeRepositories",
        &json!({"repositoryNames": [name]}),
    )
    .await;
    if answer.status != 200 {
        return None;
    }
    answer.body["repositories"]
        .as_array()
        .and_then(|repositories| repositories.first().cloned())
}

/// The `(Key, Value)` pairs `ListTagsForResource` reports for the repository `name`.
async fn listed_tags(router: &MultiServiceRouter, case: &str, name: &str) -> Vec<(String, String)> {
    let body = ok(
        router,
        case,
        "ListTagsForResource",
        &json!({"resourceArn": repository_arn(name)}),
    )
    .await;
    body["tags"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a tags list, got {body:?}"))
        .iter()
        .map(|tag| {
            (
                tag["Key"].as_str().unwrap_or_default().to_string(),
                tag["Value"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// One row of the create-on-push table: the template the registry holds and the push made
/// under it, with the settings the created repository must then report.
struct Push {
    /// What this row is about, named by every assertion it makes.
    case: &'static str,
    /// The `CreateRepositoryCreationTemplate` request the registry is given.
    template: Value,
    /// The repository the push addresses, which no `CreateRepository` ever created.
    repository: &'static str,
    /// The `imageTagMutability` the created repository must report.
    mutability: &'static str,
    /// The `imageTagMutabilityExclusionFilters` it must report, `Value::Null` for none.
    filters: Value,
    /// The `encryptionConfiguration` it must report.
    encryption: Value,
    /// The metadata tags it must carry, which are the template's `resourceTags`.
    tags: Vec<(&'static str, &'static str)>,
}

fn create_on_push_rows() -> Vec<Push> {
    vec![
        Push {
            case: "an immutable template with resource tags",
            template: json!({
                "prefix": "prod",
                "appliedFor": ["CREATE_ON_PUSH"],
                "imageTagMutability": "IMMUTABLE",
                "customRoleArn": ROLE_ARN,
                "resourceTags": [
                    {"Key": "env", "Value": "prod"},
                    {"Key": "team", "Value": "platform"},
                ],
            }),
            repository: "prod/service",
            mutability: "IMMUTABLE",
            filters: Value::Null,
            encryption: json!({"encryptionType": "AES256"}),
            tags: vec![("env", "prod"), ("team", "platform")],
        },
        Push {
            case: "a prefix written with its assumed trailing slash, pushed several levels deep",
            template: json!({
                "prefix": "stage/",
                "appliedFor": ["CREATE_ON_PUSH", "REPLICATION"],
                "imageTagMutability": "MUTABLE_WITH_EXCLUSION",
                "imageTagMutabilityExclusionFilters": [
                    {"filterType": "WILDCARD", "filter": "release-*"},
                ],
            }),
            repository: "stage/team/app",
            mutability: "MUTABLE_WITH_EXCLUSION",
            filters: json!([{"filterType": "WILDCARD", "filter": "release-*"}]),
            encryption: json!({"encryptionType": "AES256"}),
            tags: Vec::new(),
        },
        Push {
            case: "ROOT, which covers every name of the registry",
            template: json!({
                "prefix": "ROOT",
                "appliedFor": ["CREATE_ON_PUSH"],
                "imageTagMutability": "IMMUTABLE_WITH_EXCLUSION",
                "imageTagMutabilityExclusionFilters": [
                    {"filterType": "WILDCARD", "filter": "nightly-*"},
                ],
                "resourceTags": [{"Key": "owner", "Value": "registry"}],
            }),
            repository: "anything/at/all",
            mutability: "IMMUTABLE_WITH_EXCLUSION",
            filters: json!([{"filterType": "WILDCARD", "filter": "nightly-*"}]),
            encryption: json!({"encryptionType": "AES256"}),
            tags: vec![("owner", "registry")],
        },
        Push {
            case: "a template defining KMS encryption, applying to every scenario",
            template: json!({
                "prefix": "secure",
                "appliedFor": ["REPLICATION", "PULL_THROUGH_CACHE", "CREATE_ON_PUSH"],
                "encryptionConfiguration": {"encryptionType": "KMS", "kmsKey": KMS_KEY_ARN},
            }),
            repository: "secure/app",
            mutability: "MUTABLE",
            filters: Value::Null,
            encryption: json!({"encryptionType": "KMS", "kmsKey": KMS_KEY_ARN}),
            tags: Vec::new(),
        },
        Push {
            case: "a template defining nothing but the scenario it applies to",
            template: json!({"prefix": "plain", "appliedFor": ["CREATE_ON_PUSH"]}),
            repository: "plain/app",
            mutability: "MUTABLE",
            filters: Value::Null,
            encryption: json!({"encryptionType": "AES256"}),
            tags: Vec::new(),
        },
    ]
}

#[tokio::test]
async fn a_push_under_a_create_on_push_template_creates_the_repository_from_it() {
    for row in create_on_push_rows() {
        let case = row.case;
        // One registry per row: what covers a name is the registry's whole set of
        // templates, so each row states its own.
        let router = emulator();
        ok(
            &router,
            case,
            "CreateRepositoryCreationTemplate",
            &row.template,
        )
        .await;
        assert!(
            described(&router, row.repository).await.is_none(),
            "case {case:?}: the template alone creates no repository"
        );

        let opened = ok(
            &router,
            case,
            "InitiateLayerUpload",
            &json!({"repositoryName": row.repository}),
        )
        .await;
        assert!(
            opened["uploadId"].as_str().is_some_and(|id| !id.is_empty()),
            "case {case:?}: the push must be opened against the repository it created, got \
             {opened:?}"
        );

        let repository = described(&router, row.repository).await.unwrap_or_else(|| {
            panic!("case {case:?}: the push must have created {}", row.repository)
        });
        assert_eq!(
            repository["imageTagMutability"].as_str(),
            Some(row.mutability),
            "case {case:?}: expected the template's imageTagMutability {:?}, got {repository:?}",
            row.mutability
        );
        assert_eq!(
            repository["imageTagMutabilityExclusionFilters"], row.filters,
            "case {case:?}: expected the template's exclusion filters {:?}, got {repository:?}",
            row.filters
        );
        assert_eq!(
            repository["encryptionConfiguration"], row.encryption,
            "case {case:?}: expected the template's encryption {:?}, got {repository:?}",
            row.encryption
        );
        assert_eq!(
            repository["repositoryName"].as_str(),
            Some(row.repository),
            "case {case:?}: the created repository is the one pushed to, got {repository:?}"
        );

        let expected: Vec<(String, String)> = row
            .tags
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        let tags = listed_tags(&router, case, row.repository).await;
        assert_eq!(
            tags, expected,
            "case {case:?}: expected the template's resourceTags {expected:?}, got {tags:?}"
        );
    }
}

#[tokio::test]
async fn the_repository_a_push_created_takes_the_image_that_pushed_it() {
    let router = emulator();
    let repository = "builds/api";
    ok(
        &router,
        "the template",
        "CreateRepositoryCreationTemplate",
        &json!({
            "prefix": "builds",
            "appliedFor": ["CREATE_ON_PUSH"],
            "imageTagMutability": "IMMUTABLE",
        }),
    )
    .await;

    // The push that creates it: the layer upload, then the manifest that completes it.
    ok(
        &router,
        "the first upload",
        "InitiateLayerUpload",
        &json!({"repositoryName": repository}),
    )
    .await;
    let manifest = r#"{"schemaVersion":2,"layers":[{"size":1}],"image":"created-on-push"}"#;
    let pushed = ok(
        &router,
        "the manifest",
        "PutImage",
        &json!({
            "repositoryName": repository,
            "imageManifest": manifest,
            "imageTag": "v1",
        }),
    )
    .await;
    let digest = pushed["image"]["imageId"]["imageDigest"]
        .as_str()
        .unwrap_or_else(|| panic!("PutImage must report the digest it stored, got {pushed:?}"))
        .to_string();

    let served = ok(
        &router,
        "the image",
        "BatchGetImage",
        &json!({"repositoryName": repository, "imageIds": [{"imageTag": "v1"}]}),
    )
    .await;
    assert_eq!(
        served["images"][0]["imageManifest"].as_str(),
        Some(manifest),
        "the created repository serves the image pushed into it, got {served:?}"
    );
    assert_eq!(
        served["images"][0]["imageId"]["imageDigest"].as_str(),
        Some(digest.as_str()),
        "the served image is the one the push stored, got {served:?}"
    );

    // The template's posture is the created repository's own: an IMMUTABLE repository does
    // not let the tag move to another image.
    let moved = call(
        &router,
        "PutImage",
        &json!({
            "repositoryName": repository,
            "imageManifest": r#"{"schemaVersion":2,"layers":[{"size":1}],"image":"second"}"#,
            "imageTag": "v1",
        }),
    )
    .await;
    assert_eq!(
        moved.error_code(),
        "ImageTagAlreadyExistsException",
        "the template's IMMUTABLE setting holds on the repository it created, got {:?}",
        moved.body
    );
}

#[tokio::test]
async fn the_longest_prefix_covering_a_name_is_the_template_it_is_created_from() {
    let router = emulator();
    // Three prefixes, each applying to create-on-push, with a setting that says which one a
    // created repository came from.
    for (prefix, mutability) in [
        ("ROOT", "MUTABLE"),
        ("team", "IMMUTABLE"),
        ("team/platform", "MUTABLE_WITH_EXCLUSION"),
    ] {
        let mut request = json!({
            "prefix": prefix,
            "appliedFor": ["CREATE_ON_PUSH"],
            "imageTagMutability": mutability,
        });
        if mutability == "MUTABLE_WITH_EXCLUSION" {
            request["imageTagMutabilityExclusionFilters"] =
                json!([{"filterType": "WILDCARD", "filter": "release-*"}]);
        }
        ok(
            &router,
            prefix,
            "CreateRepositoryCreationTemplate",
            &request,
        )
        .await;
    }

    // (the pushed name, the setting of the template that covers it)
    let cases = [
        ("team/platform/api", "MUTABLE_WITH_EXCLUSION"),
        ("team/billing/api", "IMMUTABLE"),
        ("other/api", "MUTABLE"),
        // The prefix is a NAMESPACE: `team` does not cover `teamwork/...`, and the name
        // `team` itself is not under `team/`.
        ("teamwork/api", "MUTABLE"),
    ];
    for (name, expected) in cases {
        ok(
            &router,
            name,
            "InitiateLayerUpload",
            &json!({"repositoryName": name}),
        )
        .await;
        let repository = described(&router, name)
            .await
            .unwrap_or_else(|| panic!("case {name:?}: the push must have created {name}"));
        assert_eq!(
            repository["imageTagMutability"].as_str(),
            Some(expected),
            "case {name:?}: expected the {expected} template to be the one applied, got \
             {repository:?}"
        );
    }
}

/// One row of the refusal table: the templates the registry holds, and the name a push of
/// which no template covers.
struct Uncovered {
    case: &'static str,
    templates: Vec<Value>,
    repository: &'static str,
}

#[tokio::test]
async fn a_push_no_create_on_push_template_covers_is_refused_as_an_absent_repository() {
    let rows = vec![
        Uncovered {
            case: "a registry holding no template at all",
            templates: Vec::new(),
            repository: "prod/service",
        },
        Uncovered {
            case: "a template of that prefix applying to replication alone",
            templates: vec![json!({
                "prefix": "prod",
                "appliedFor": ["REPLICATION"],
                "imageTagMutability": "IMMUTABLE",
                "customRoleArn": ROLE_ARN,
            })],
            repository: "prod/app",
        },
        Uncovered {
            case: "a template of that prefix applying to the pull through cache alone",
            templates: vec![json!({"prefix": "mirror", "appliedFor": ["PULL_THROUGH_CACHE"]})],
            repository: "mirror/library/alpine",
        },
        Uncovered {
            case: "a name under no template's prefix",
            templates: vec![json!({"prefix": "prod", "appliedFor": ["CREATE_ON_PUSH"]})],
            repository: "staging/app",
        },
        Uncovered {
            case: "the name that is the prefix itself, which is not under it",
            templates: vec![json!({"prefix": "prod", "appliedFor": ["CREATE_ON_PUSH"]})],
            repository: "prod",
        },
        Uncovered {
            case: "a ROOT template applying to replication alone, which covers the name for \
                   another scenario",
            templates: vec![json!({"prefix": "ROOT", "appliedFor": ["REPLICATION"]})],
            repository: "anything/app",
        },
        Uncovered {
            case: "the longest covering prefix applies to another scenario, and a shorter one \
                   does not stand in for it",
            templates: vec![
                json!({"prefix": "team", "appliedFor": ["CREATE_ON_PUSH"]}),
                json!({"prefix": "team/platform", "appliedFor": ["REPLICATION"]}),
            ],
            repository: "team/platform/api",
        },
    ];

    for row in &rows {
        let case = row.case;
        let router = emulator();
        for template in &row.templates {
            ok(
                &router,
                case,
                "CreateRepositoryCreationTemplate",
                template,
            )
            .await;
        }

        let body = refused(
            &router,
            case,
            "InitiateLayerUpload",
            &json!({"repositoryName": row.repository}),
            REPOSITORY_NOT_FOUND,
        )
        .await;
        assert_eq!(
            body["message"].as_str(),
            Some(
                format!(
                    "The repository with name '{}' does not exist in the registry with id \
                     '{REGISTRY_ID}'",
                    row.repository
                )
                .as_str()
            ),
            "case {case:?}: expected the absent-repository wording, got {body:?}"
        );
        assert!(
            described(&router, row.repository).await.is_none(),
            "case {case:?}: the refused push must have created nothing"
        );
    }
}

#[tokio::test]
async fn a_registry_plane_push_under_a_create_on_push_template_creates_the_repository() {
    let router = emulator();
    let credential = given_credential(&router).await;
    ok(
        &router,
        "the template",
        "CreateRepositoryCreationTemplate",
        &json!({
            "prefix": "prod",
            "appliedFor": ["CREATE_ON_PUSH"],
            "imageTagMutability": "IMMUTABLE",
            "resourceTags": [{"Key": "env", "Value": "prod"}],
        }),
    )
    .await;

    // (case, the repository the `/v2` upload addresses, the status it is answered)
    let cases = [
        ("a name the template covers", "prod/app", 202),
        ("a name no template covers", "staging/app", 404),
    ];
    for (case, repository, status) in cases {
        let request = ::http::Request::builder()
            .method("POST")
            .uri(format!("/v2/{repository}/blobs/uploads/"))
            .header("host", registry_host_in(REGION))
            .header("authorization", credential.clone())
            .body(Bytes::new())
            .expect("the test request is well formed");
        let answered = router.dispatch(request).await;
        assert_eq!(
            answered.status().as_u16(),
            status,
            "case {case:?}: expected the registry plane to answer {status} for {repository}, got \
             {}",
            answered.status()
        );
    }

    let created = described(&router, "prod/app")
        .await
        .unwrap_or_else(|| panic!("the registry-plane push must have created prod/app"));
    assert_eq!(
        created["imageTagMutability"].as_str(),
        Some("IMMUTABLE"),
        "the created repository carries the template's setting, got {created:?}"
    );
    let tags = listed_tags(&router, "the registry plane push", "prod/app").await;
    assert_eq!(
        tags,
        vec![("env".to_string(), "prod".to_string())],
        "the created repository carries the template's resourceTags, got {tags:?}"
    );
    assert!(
        described(&router, "staging/app").await.is_none(),
        "the refused registry-plane push must have created nothing"
    );
}

/// The repository a first pull through a cache rule creates is created from the template that
/// applies to THAT scenario, exactly as a push's is created from its own.
#[tokio::test]
async fn the_repository_a_pull_through_cache_creates_carries_its_template() {
    let router = emulator();
    ok(
        &router,
        "the template",
        "CreateRepositoryCreationTemplate",
        &json!({
            "prefix": "ptc-public",
            "appliedFor": ["PULL_THROUGH_CACHE"],
            "imageTagMutability": "IMMUTABLE",
            "resourceTags": [{"Key": "origin", "Value": "upstream"}],
        }),
    )
    .await;
    ok(
        &router,
        "the rule",
        "CreatePullThroughCacheRule",
        &json!({
            "ecrRepositoryPrefix": "ptc-public",
            "upstreamRegistry": "ecr-public",
            "upstreamRegistryUrl": "public.ecr.aws",
        }),
    )
    .await;

    // The first read through the rule caches the upstream image, which is what creates the
    // repository it is cached into.
    let repository = "ptc-public/docker/library/hello-world";
    let served = ok(
        &router,
        "the first read",
        "BatchGetImage",
        &json!({"repositoryName": repository, "imageIds": [{"imageTag": "latest"}]}),
    )
    .await;
    assert_eq!(
        served["failures"],
        json!([]),
        "the first read through the rule must serve the cached image, got {served:?}"
    );

    let created = described(&router, repository)
        .await
        .unwrap_or_else(|| panic!("the cached read must have created {repository}"));
    assert_eq!(
        created["imageTagMutability"].as_str(),
        Some("IMMUTABLE"),
        "the cache repository carries the template's setting, got {created:?}"
    );
    let tags = listed_tags(&router, "the cache repository", repository).await;
    assert_eq!(
        tags,
        vec![("origin".to_string(), "upstream".to_string())],
        "the cache repository carries the template's resourceTags, got {tags:?}"
    );
}

/// The repository replication creates at a destination registry is created from the template
/// that applies to THAT scenario; a repository the caller creates with its own request takes
/// its settings from that request instead.
#[tokio::test]
async fn the_repository_replication_creates_carries_its_template() {
    const DESTINATION: &str = "us-east-2";
    let repository = "mirror/app";
    let router = emulator();
    ok(
        &router,
        "the template",
        "CreateRepositoryCreationTemplate",
        &json!({
            "prefix": "mirror",
            "appliedFor": ["REPLICATION"],
            "imageTagMutability": "IMMUTABLE",
            "resourceTags": [{"Key": "copy", "Value": "true"}],
        }),
    )
    .await;
    ok_in_region(
        &router,
        "the configuration",
        REGION,
        "PutReplicationConfiguration",
        &json!({
            "replicationConfiguration": {
                "rules": [{
                    "destinations": [{"region": DESTINATION, "registryId": REGISTRY_ID}],
                }],
            },
        }),
    )
    .await;

    // The source repository is the caller's own create, so the template does not shape it.
    let source = ok_in_region(
        &router,
        "the source repository",
        REGION,
        "CreateRepository",
        &json!({"repositoryName": repository}),
    )
    .await;
    assert_eq!(
        source["repository"]["imageTagMutability"].as_str(),
        Some("MUTABLE"),
        "a repository the caller creates takes its settings from the request, got {source:?}"
    );
    ok_in_region(
        &router,
        "the push",
        REGION,
        "PutImage",
        &json!({
            "repositoryName": repository,
            "imageManifest": r#"{"schemaVersion":2,"layers":[{"size":1}],"image":"replicated"}"#,
            "imageTag": "v1",
        }),
    )
    .await;

    // The copy is made at the instant the clock owes it, so this waits for the CONDITION —
    // the destination holding the repository — rather than for a span of wall clock.
    let delivered = call_until_in_region(
        &router,
        "the copy",
        DESTINATION,
        "DescribeRepositories",
        &json!({"repositoryNames": [repository]}),
        |answer| answer.status == 200,
    )
    .await;
    assert_eq!(
        delivered.body["repositories"][0]["imageTagMutability"].as_str(),
        Some("IMMUTABLE"),
        "the replicated repository carries the template's setting, got {:?}",
        delivered.body
    );
    let listed = ok_in_region(
        &router,
        "the copy's tags",
        DESTINATION,
        "ListTagsForResource",
        &json!({
            "resourceArn":
                format!("arn:aws:ecr:{DESTINATION}:{REGISTRY_ID}:repository/{repository}"),
        }),
    )
    .await;
    assert_eq!(
        listed["tags"],
        json!([{"Key": "copy", "Value": "true"}]),
        "the replicated repository carries the template's resourceTags, got {listed:?}"
    );
}

/// One row of the `customRoleArn` table: the value, and whether Amazon ECR can assume what it
/// names.
struct RoleValue {
    case: &'static str,
    value: Value,
    assumable: bool,
}

fn custom_role_arn_rows() -> Vec<RoleValue> {
    vec![
        RoleValue {
            case: "a role of this account",
            value: json!(ROLE_ARN),
            assumable: true,
        },
        RoleValue {
            case: "a role carrying a path",
            value: json!("arn:aws:iam::000000000000:role/team/platform/ecr-template"),
            assumable: true,
        },
        RoleValue {
            // `customRoleArn` is modelled `@length(0..2048)`, so the empty string is a value
            // the member may hold, and it names no role: ECR then uses its service-linked
            // role.
            case: "the empty value, which names no role at all",
            value: json!(""),
            assumable: true,
        },
        RoleValue {
            case: "an IAM user, which Amazon ECR cannot assume",
            value: json!("arn:aws:iam::000000000000:user/deployer"),
            assumable: false,
        },
        RoleValue {
            case: "an IAM policy, which is no principal",
            value: json!("arn:aws:iam::000000000000:policy/ecr-template"),
            assumable: false,
        },
        RoleValue {
            case: "another vendor's resource",
            value: json!("arn:aws:s3:::ecr-template"),
            assumable: false,
        },
        RoleValue {
            case: "no ARN at all",
            value: json!("ecr-template"),
            assumable: false,
        },
        RoleValue {
            case: "a role ARN missing its name",
            value: json!("arn:aws:iam::000000000000:role/"),
            assumable: false,
        },
        RoleValue {
            case: "an assumed-role session rather than the role itself",
            value: json!("arn:aws:sts::000000000000:assumed-role/ecr-template/session"),
            assumable: false,
        },
    ]
}

#[tokio::test]
async fn a_template_is_created_only_with_a_custom_role_arn_amazon_ecr_can_assume() {
    for (index, row) in custom_role_arn_rows().into_iter().enumerate() {
        let case = row.case;
        let router = emulator();
        let prefix = format!("role-{index}");
        let request = json!({
            "prefix": prefix,
            "appliedFor": ["CREATE_ON_PUSH"],
            "customRoleArn": row.value,
        });

        if row.assumable {
            let created = ok(
                &router,
                case,
                "CreateRepositoryCreationTemplate",
                &request,
            )
            .await;
            assert_eq!(
                created["repositoryCreationTemplate"]["customRoleArn"], row.value,
                "case {case:?}: the stored template reports the role it was created with, got \
                 {created:?}"
            );
            continue;
        }

        let body = refused(
            &router,
            case,
            "CreateRepositoryCreationTemplate",
            &request,
            INVALID_PARAMETER,
        )
        .await;
        assert_eq!(
            body["message"].as_str(),
            Some(INVALID_ROLE_ARN),
            "case {case:?}: expected the invalid-role wording, got {body:?}"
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
            "case {case:?}: the refused create must have stored no template, got {listed:?}"
        );
    }
}

#[tokio::test]
async fn an_update_to_a_custom_role_arn_amazon_ecr_cannot_assume_keeps_the_stored_role() {
    for (index, row) in custom_role_arn_rows().into_iter().enumerate() {
        let case = row.case;
        let router = emulator();
        let prefix = format!("role-{index}");
        // A template already bound to a role ECR can assume, so what an update of it is
        // refused for is the value it carries.
        ok(
            &router,
            case,
            "CreateRepositoryCreationTemplate",
            &json!({
                "prefix": prefix,
                "appliedFor": ["CREATE_ON_PUSH"],
                "customRoleArn": ROLE_ARN,
            }),
        )
        .await;

        let request = json!({"prefix": prefix, "customRoleArn": row.value});
        if row.assumable {
            let updated = ok(
                &router,
                case,
                "UpdateRepositoryCreationTemplate",
                &request,
            )
            .await;
            assert_eq!(
                updated["repositoryCreationTemplate"]["customRoleArn"], row.value,
                "case {case:?}: the update stores the role it names, got {updated:?}"
            );
            continue;
        }

        let body = refused(
            &router,
            case,
            "UpdateRepositoryCreationTemplate",
            &request,
            INVALID_PARAMETER,
        )
        .await;
        assert_eq!(
            body["message"].as_str(),
            Some(INVALID_ROLE_ARN),
            "case {case:?}: expected the invalid-role wording, got {body:?}"
        );
        let listed = ok(
            &router,
            case,
            "DescribeRepositoryCreationTemplates",
            &json!({"prefixes": [prefix]}),
        )
        .await;
        assert_eq!(
            listed["repositoryCreationTemplates"][0]["customRoleArn"].as_str(),
            Some(ROLE_ARN),
            "case {case:?}: the refused update must leave the stored role in place, got \
             {listed:?}"
        );
    }
}
