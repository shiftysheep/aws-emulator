// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the lineage SageMaker AUTO-TRACKS when a model is deployed to an
//! endpoint, driven over the real wire path (SageMaker, Amazon S3 and IAM mounted on ONE
//! shared engine, the way the router mounts every service), so what is asserted is what a
//! client sees.
//!
//! THE RULE UNDER TEST: deploying a model to an endpoint records the deployment's lineage by
//! itself — without any `CreateArtifact`, `CreateAction`, `CreateContext` or `AddAssociation`
//! call of the caller's — so that, for every deployment:
//!
//! * `ListArtifacts` reports one artifact per DISTINCT thing the deployment stands up: the
//!   model each variant hosts, named by its own ARN, the model data that model is served from
//!   and each container image that runs it, every artifact carrying that thing's URI as its
//!   `Source` and its kind as its `ArtifactType`;
//! * `ListActions` reports one action for the deployment, of the deployment type, whose
//!   `Source` names the endpoint deployed to;
//! * `ListContexts` reports one context for that endpoint, of the endpoint type, whose
//!   `Source` names it too; and
//! * `ListAssociations` reports exactly the edges joining them: every artifact to the action,
//!   and the action to the context.
//!
//! The rows span what the rule generalises over: how many things a deployment stands up (a
//! model and its image, a model whose data lives in Amazon S3 as well, two models with two
//! images, two models with model data of their own) and whether two variants stand up the SAME
//! model, which is ONE artifact per thing rather than two. A second test covers a REDEPLOYMENT
//! over an endpoint already tracked, which adds its own action and edges and reuses the
//! endpoint's node.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::model_artifact_admission::{trust_for, Emulator, ACCOUNT, REGION};

/// The service principal a SageMaker execution role's trust document admits.
const SERVICE_PRINCIPAL: &str = service_com_amazonaws_sagemaker_sagemaker::state::SERVICE_PRINCIPAL;

/// The `ArtifactType` of an auto-tracked container image, as the service records it
/// (`state::deployment_lineage::IMAGE_ARTIFACT_TYPE`).
const IMAGE_TYPE: &str = "Image";

/// The `ArtifactType` of an auto-tracked model or its model data (`state::MODEL_ARTIFACT_TYPE`).
const MODEL_TYPE: &str = "Model";

/// The `ActionType` of the auto-tracked deployment (`state::MODEL_DEPLOYMENT_ACTION_TYPE`).
const DEPLOYMENT_ACTION_TYPE: &str = "ModelDeployment";

/// The `ContextType` of the auto-tracked endpoint (`state::ENDPOINT_CONTEXT_TYPE`).
const ENDPOINT_CONTEXT_TYPE: &str = "Endpoint";

/// The edge an upstream artifact has to the deployment action, and the one the action has to
/// the endpoint's context: both members of the modelled `AssociationEdgeType` enum
/// (`smithy_query(query="shape",shape="AssociationEdgeType")`).
const CONTRIBUTED_TO: &str = "ContributedTo";
const ASSOCIATED_WITH: &str = "AssociatedWith";

/// The bucket every row's model data lives in, and the role the models are read as.
const BUCKET: &str = "lineage-artifacts";
const ROLE: &str = "lineage-reader";

/// The bytes a staged model archive holds; nothing asserts on them.
const ARCHIVE: &str = "a model archive";

/// A page wide enough to hold every entity a row creates, so no assertion depends on a
/// listing's documented default page size.
const WHOLE_PAGE: i64 = 100;

/// How long a deployment is waited for before a case fails, and how often it is looked at.
/// What is waited for is the CONDITION, re-read in a loop, so a loaded host cannot fail a case
/// the clock would have served.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);
const SETTLE_POLL: Duration = Duration::from_millis(25);

/// One model a row registers: its name, the container image it runs, and whether it also
/// carries model data (which is staged in Amazon S3, since `CreateModel` refuses a location
/// holding no object).
struct ModelSpec {
    name: &'static str,
    image: &'static str,
    model_data: bool,
}

/// One deployment the rule is asserted over: the models it registers and, per production
/// variant, the model that variant hosts.
struct Row {
    case: &'static str,
    models: Vec<ModelSpec>,
    /// The model each variant hosts, in variant order; a name may repeat, which is two
    /// variants standing up ONE model.
    variants: Vec<&'static str>,
}

/// The table: one row per shape of what a deployment stands up.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one variant, a container image and no model data",
            models: vec![ModelSpec {
                name: "lineage-image-only",
                image: "registry.example.com/inference:1",
                model_data: false,
            }],
            variants: vec!["lineage-image-only"],
        },
        Row {
            case: "one variant whose model is served from model data",
            models: vec![ModelSpec {
                name: "lineage-with-data",
                image: "registry.example.com/inference:2",
                model_data: true,
            }],
            variants: vec!["lineage-with-data"],
        },
        Row {
            case: "two variants, one model of each kind",
            models: vec![
                ModelSpec {
                    name: "lineage-held-in-image",
                    image: "registry.example.com/held:1",
                    model_data: false,
                },
                ModelSpec {
                    name: "lineage-from-data",
                    image: "registry.example.com/from-data:1",
                    model_data: true,
                },
            ],
            variants: vec!["lineage-held-in-image", "lineage-from-data"],
        },
        Row {
            case: "two variants hosting two models with different images",
            models: vec![
                ModelSpec {
                    name: "lineage-first",
                    image: "registry.example.com/first:1",
                    model_data: false,
                },
                ModelSpec {
                    name: "lineage-second",
                    image: "registry.example.com/second:1",
                    model_data: false,
                },
            ],
            variants: vec!["lineage-first", "lineage-second"],
        },
        Row {
            case: "two variants hosting the SAME model, which is one image",
            models: vec![ModelSpec {
                name: "lineage-shared",
                image: "registry.example.com/shared:1",
                model_data: false,
            }],
            variants: vec!["lineage-shared", "lineage-shared"],
        },
        Row {
            case: "two models each carrying model data of their own",
            models: vec![
                ModelSpec {
                    name: "lineage-data-a",
                    image: "registry.example.com/a:1",
                    model_data: true,
                },
                ModelSpec {
                    name: "lineage-data-b",
                    image: "registry.example.com/b:1",
                    model_data: true,
                },
            ],
            variants: vec!["lineage-data-a", "lineage-data-b"],
        },
    ]
}

/// The Amazon S3 location one model's data is staged at.
fn model_data_uri(model: &str) -> String {
    format!("s3://{BUCKET}/models/{model}/model.tar.gz")
}

/// One lineage artifact as the tests compare it: the kind of thing it stands for and the URI
/// that identifies it.
type Source = (String, String);

/// One edge as the tests compare it: the pair that is its identity plus its type.
type Edge = (String, String, String);

/// An ARN this service mints for `kind`.
fn arn_of(kind: &str, resource: &str) -> String {
    format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:{kind}/{resource}")
}

/// Whether `arn` is an `artifact/<id>` ARN of this account and Region whose id is the opaque
/// 32-digit lowercase hex form such an ARN carries (`ArtifactArn`'s modelled pattern is
/// `^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:artifact/`).
fn is_artifact_arn(arn: &str) -> bool {
    let prefix = format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:artifact/");
    arn.strip_prefix(&prefix).is_some_and(|id| {
        id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

/// A string member of `value`, or the empty string when it carries none.
fn field(value: &Value, member: &str) -> String {
    value
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The `Source.SourceUri` a summary reports.
fn source_uri(summary: &Value) -> String {
    summary
        .get("Source")
        .map(|source| field(source, "SourceUri"))
        .unwrap_or_default()
}

/// Every summary one listing reports, read off a page wide enough to hold the lot.
async fn listed(emulator: &Emulator, case: &str, target: &str, member: &str) -> Vec<Value> {
    let answered = emulator
        .sagemaker_ok(case, target, &json!({ "MaxResults": WHOLE_PAGE }))
        .await;
    answered
        .get(member)
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: {target} must report {member}, got {answered}"))
        .clone()
}

/// Stage the role, the bucket and the model data of `row`, register its models, and deploy an
/// endpoint hosting its variants; answer the endpoint's ARN.
async fn deploy(emulator: &Emulator, row: &Row, endpoint: &str, config: &str) -> String {
    let role = emulator
        .given_role(ROLE, &trust_for(SERVICE_PRINCIPAL))
        .await;
    emulator.given_s3_read_grant(ROLE).await;
    emulator.given_bucket(BUCKET).await;

    for model in &row.models {
        let mut container = json!({ "Image": model.image });
        if model.model_data {
            let uri = model_data_uri(model.name);
            emulator
                .given_object(
                    BUCKET,
                    &format!("models/{}/model.tar.gz", model.name),
                    ARCHIVE,
                )
                .await;
            container["ModelDataUrl"] = json!(uri);
        }
        emulator
            .sagemaker_ok(
                row.case,
                "CreateModel",
                &json!({
                    "ModelName": model.name,
                    "ExecutionRoleArn": role,
                    "PrimaryContainer": container,
                }),
            )
            .await;
    }

    let variants: Vec<Value> = row
        .variants
        .iter()
        .enumerate()
        .map(|(index, model)| {
            json!({
                "VariantName": format!("variant{index}"),
                "ModelName": model,
                "InitialInstanceCount": 1,
                "InstanceType": "ml.m5.large",
            })
        })
        .collect();
    emulator
        .sagemaker_ok(
            row.case,
            "CreateEndpointConfig",
            &json!({ "EndpointConfigName": config, "ProductionVariants": variants }),
        )
        .await;
    let created = emulator
        .sagemaker_ok(
            row.case,
            "CreateEndpoint",
            &json!({ "EndpointName": endpoint, "EndpointConfigName": config }),
        )
        .await;
    field(&created, "EndpointArn")
}

/// The sources `row`'s deployment stands up, as the rule says the graph records them: per model
/// a variant hosts, the model itself, the model data it serves (where it has any) and the image
/// that runs it — each named once.
fn expected_sources(row: &Row) -> BTreeSet<Source> {
    let mut sources = BTreeSet::new();
    for variant in &row.variants {
        let model = row
            .models
            .iter()
            .find(|model| &model.name == variant)
            .expect("every variant hosts a model the row registers");
        sources.insert((MODEL_TYPE.to_string(), arn_of("model", model.name)));
        if model.model_data {
            sources.insert((MODEL_TYPE.to_string(), model_data_uri(model.name)));
        }
        sources.insert((IMAGE_TYPE.to_string(), model.image.to_string()));
    }
    sources
}

/// Wait until `endpoint` reports `InService`, which its create owes it.
async fn await_in_service(emulator: &Emulator, case: &str, endpoint: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = emulator
            .sagemaker_ok(case, "DescribeEndpoint", &json!({ "EndpointName": endpoint }))
            .await;
        let status = field(&described, "EndpointStatus");
        if status == "InService" {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the endpoint must reach InService, last read {status:?}"
        );
        tokio::time::sleep(SETTLE_POLL).await;
    }
}

/// RULE (the whole graph of one deployment): a deployment auto-tracks one artifact per distinct
/// thing it stands up, one action for itself, one context for the endpoint, and the edges
/// joining them — and every entity reads back through its own `Describe`.
#[tokio::test]
async fn a_deployment_auto_tracks_its_artifacts_action_context_and_edges() {
    for row in rows() {
        let emulator = Emulator::new();
        // Nothing is tracked before a deployment: the graph these assertions describe is the
        // deployment's own doing.
        for (target, member) in [
            ("ListArtifacts", "ArtifactSummaries"),
            ("ListActions", "ActionSummaries"),
            ("ListContexts", "ContextSummaries"),
            ("ListAssociations", "AssociationSummaries"),
        ] {
            let before = listed(&emulator, row.case, target, member).await;
            assert!(
                before.is_empty(),
                "case {:?}: {target} must report nothing before any deployment, got {before:?}",
                row.case
            );
        }

        let endpoint_arn = deploy(&emulator, &row, "lineage-endpoint", "lineage-config").await;
        assert_eq!(
            endpoint_arn,
            arn_of("endpoint", "lineage-endpoint"),
            "case {:?}: the deployment must answer the endpoint's ARN",
            row.case
        );

        // The artifacts: one per distinct thing the deployment stands up, each carrying that
        // thing's URI and kind, under an opaque `artifact/<id>` ARN.
        let artifacts = listed(&emulator, row.case, "ListArtifacts", "ArtifactSummaries").await;
        let reported: BTreeSet<Source> = artifacts
            .iter()
            .map(|summary| (field(summary, "ArtifactType"), source_uri(summary)))
            .collect();
        assert_eq!(
            reported,
            expected_sources(&row),
            "case {:?}: ListArtifacts must report one artifact per distinct thing the \
             deployment stands up, got {artifacts:?}",
            row.case
        );
        for summary in &artifacts {
            let arn = field(summary, "ArtifactArn");
            assert!(
                is_artifact_arn(&arn),
                "case {:?}: an auto-tracked artifact must carry this account's \
                 artifact/<id> ARN, got {arn:?}",
                row.case
            );
            let described = emulator
                .sagemaker_ok(row.case, "DescribeArtifact", &json!({ "ArtifactArn": arn }))
                .await;
            assert_eq!(
                (field(&described, "ArtifactType"), source_uri(&described)),
                (field(summary, "ArtifactType"), source_uri(summary)),
                "case {:?}: the artifact must read back as the listing reports it, got \
                 {described:?}",
                row.case
            );
        }

        // The action: exactly one, of the deployment type, sourced at the endpoint.
        let actions = listed(&emulator, row.case, "ListActions", "ActionSummaries").await;
        assert_eq!(
            actions.len(),
            1,
            "case {:?}: one deployment must track one action, got {actions:?}",
            row.case
        );
        let action_arn = field(&actions[0], "ActionArn");
        let action_name = field(&actions[0], "ActionName");
        assert_eq!(
            (
                field(&actions[0], "ActionType"),
                source_uri(&actions[0]),
                action_arn.clone()
            ),
            (
                DEPLOYMENT_ACTION_TYPE.to_string(),
                endpoint_arn.clone(),
                arn_of("action", &action_name)
            ),
            "case {:?}: the action must name the deployment type, the endpoint it deployed to \
             and its own ARN, got {:?}",
            row.case,
            actions[0]
        );
        let described_action = emulator
            .sagemaker_ok(
                row.case,
                "DescribeAction",
                &json!({ "ActionName": action_name }),
            )
            .await;
        assert_eq!(
            (
                field(&described_action, "ActionType"),
                source_uri(&described_action)
            ),
            (DEPLOYMENT_ACTION_TYPE.to_string(), endpoint_arn.clone()),
            "case {:?}: the action must read back as the listing reports it, got \
             {described_action:?}",
            row.case
        );

        // The context: exactly one, of the endpoint type, named and sourced for the endpoint.
        let contexts = listed(&emulator, row.case, "ListContexts", "ContextSummaries").await;
        assert_eq!(
            contexts.len(),
            1,
            "case {:?}: one endpoint must have one context, got {contexts:?}",
            row.case
        );
        let context_arn = field(&contexts[0], "ContextArn");
        assert_eq!(
            (
                field(&contexts[0], "ContextType"),
                source_uri(&contexts[0]),
                context_arn.clone()
            ),
            (
                ENDPOINT_CONTEXT_TYPE.to_string(),
                endpoint_arn.clone(),
                arn_of("context", "lineage-endpoint")
            ),
            "case {:?}: the context must name the endpoint type, the endpoint and its own ARN, \
             got {:?}",
            row.case,
            contexts[0]
        );
        let described_context = emulator
            .sagemaker_ok(
                row.case,
                "DescribeContext",
                &json!({ "ContextName": field(&contexts[0], "ContextName") }),
            )
            .await;
        assert_eq!(
            (
                field(&described_context, "ContextType"),
                source_uri(&described_context)
            ),
            (ENDPOINT_CONTEXT_TYPE.to_string(), endpoint_arn.clone()),
            "case {:?}: the context must read back as the listing reports it, got \
             {described_context:?}",
            row.case
        );

        // The edges: every artifact to the action, and the action to the context.
        let mut expected_edges: BTreeSet<Edge> = artifacts
            .iter()
            .map(|summary| {
                (
                    field(summary, "ArtifactArn"),
                    action_arn.clone(),
                    CONTRIBUTED_TO.to_string(),
                )
            })
            .collect();
        expected_edges.insert((
            action_arn.clone(),
            context_arn.clone(),
            ASSOCIATED_WITH.to_string(),
        ));
        let associations =
            listed(&emulator, row.case, "ListAssociations", "AssociationSummaries").await;
        let reported_edges: BTreeSet<Edge> = associations
            .iter()
            .map(|summary| {
                (
                    field(summary, "SourceArn"),
                    field(summary, "DestinationArn"),
                    field(summary, "AssociationType"),
                )
            })
            .collect();
        assert_eq!(
            reported_edges, expected_edges,
            "case {:?}: ListAssociations must report every artifact's edge to the action and \
             the action's edge to the context, got {associations:?}",
            row.case
        );

        // A listing is a READ: looking again reports the same graph rather than growing it.
        let again = listed(&emulator, row.case, "ListAssociations", "AssociationSummaries").await;
        assert_eq!(
            again, associations,
            "case {:?}: reading the graph must not change it",
            row.case
        );
    }
}

/// RULE (a redeployment): deploying another configuration over an endpoint tracks THAT
/// deployment — its own action, the artifacts of what it stands up and the edges joining them
/// — and reuses the endpoint's own node rather than minting a second one for it.
#[tokio::test]
async fn a_redeployment_adds_its_own_action_and_keeps_the_endpoints_context() {
    let row = Row {
        case: "a redeployment over a tracked endpoint",
        models: vec![
            ModelSpec {
                name: "redeploy-first",
                image: "registry.example.com/first:1",
                model_data: false,
            },
            ModelSpec {
                name: "redeploy-second",
                image: "registry.example.com/second:1",
                model_data: false,
            },
        ],
        variants: vec!["redeploy-first"],
    };
    let emulator = Emulator::new();
    let endpoint_arn = deploy(&emulator, &row, "redeploy-endpoint", "redeploy-config").await;

    let first_actions = listed(&emulator, row.case, "ListActions", "ActionSummaries").await;
    let first_contexts = listed(&emulator, row.case, "ListContexts", "ContextSummaries").await;
    assert_eq!(
        (first_actions.len(), first_contexts.len()),
        (1, 1),
        "case {:?}: the first deployment tracks one action and one context, got \
         {first_actions:?} {first_contexts:?}",
        row.case
    );
    let first_action_arn = field(&first_actions[0], "ActionArn");
    let context_arn = field(&first_contexts[0], "ContextArn");

    // A deployment can only be started over an endpoint that is serving.
    await_in_service(&emulator, row.case, "redeploy-endpoint").await;
    emulator
        .sagemaker_ok(
            row.case,
            "CreateEndpointConfig",
            &json!({
                "EndpointConfigName": "redeploy-config-2",
                "ProductionVariants": [{
                    "VariantName": "variant0",
                    "ModelName": "redeploy-second",
                    "InitialInstanceCount": 1,
                    "InstanceType": "ml.m5.large",
                }],
            }),
        )
        .await;
    emulator
        .sagemaker_ok(
            row.case,
            "UpdateEndpoint",
            &json!({
                "EndpointName": "redeploy-endpoint",
                "EndpointConfigName": "redeploy-config-2",
            }),
        )
        .await;

    // The second deployment is its own action; the endpoint keeps the ONE context it had.
    let actions = listed(&emulator, row.case, "ListActions", "ActionSummaries").await;
    assert_eq!(
        actions.len(),
        2,
        "case {:?}: a redeployment must track a second action, got {actions:?}",
        row.case
    );
    for summary in &actions {
        assert_eq!(
            (field(summary, "ActionType"), source_uri(summary)),
            (DEPLOYMENT_ACTION_TYPE.to_string(), endpoint_arn.clone()),
            "case {:?}: every deployment action names the deployment type and its endpoint, \
             got {summary:?}",
            row.case
        );
    }
    let second_action_arn = actions
        .iter()
        .map(|summary| field(summary, "ActionArn"))
        .find(|arn| arn != &first_action_arn)
        .expect("the redeployment's action is one of the two reported");
    let contexts = listed(&emulator, row.case, "ListContexts", "ContextSummaries").await;
    assert_eq!(
        contexts
            .iter()
            .map(|summary| field(summary, "ContextArn"))
            .collect::<Vec<_>>(),
        vec![context_arn.clone()],
        "case {:?}: the endpoint keeps one context across deployments, got {contexts:?}",
        row.case
    );

    // Each deployment's artifact is joined to ITS action, and each action to the endpoint.
    let artifacts = listed(&emulator, row.case, "ListArtifacts", "ArtifactSummaries").await;
    let artifact_of = |image: &str| {
        artifacts
            .iter()
            .find(|summary| source_uri(summary) == image)
            .map(|summary| field(summary, "ArtifactArn"))
            .unwrap_or_else(|| panic!("an artifact for {image} must be tracked, got {artifacts:?}"))
    };
    let expected_edges: BTreeSet<Edge> = [
        (
            artifact_of(&arn_of("model", "redeploy-first")),
            first_action_arn.clone(),
            CONTRIBUTED_TO.to_string(),
        ),
        (
            artifact_of("registry.example.com/first:1"),
            first_action_arn.clone(),
            CONTRIBUTED_TO.to_string(),
        ),
        (
            artifact_of(&arn_of("model", "redeploy-second")),
            second_action_arn.clone(),
            CONTRIBUTED_TO.to_string(),
        ),
        (
            artifact_of("registry.example.com/second:1"),
            second_action_arn.clone(),
            CONTRIBUTED_TO.to_string(),
        ),
        (
            first_action_arn.clone(),
            context_arn.clone(),
            ASSOCIATED_WITH.to_string(),
        ),
        (
            second_action_arn.clone(),
            context_arn.clone(),
            ASSOCIATED_WITH.to_string(),
        ),
    ]
    .into_iter()
    .collect();
    let associations = listed(&emulator, row.case, "ListAssociations", "AssociationSummaries").await;
    let reported_edges: BTreeSet<Edge> = associations
        .iter()
        .map(|summary| {
            (
                field(summary, "SourceArn"),
                field(summary, "DestinationArn"),
                field(summary, "AssociationType"),
            )
        })
        .collect();
    assert_eq!(
        reported_edges, expected_edges,
        "case {:?}: each deployment's edges must join its own artifact and action to the \
         endpoint's context, got {associations:?}",
        row.case
    );
}
