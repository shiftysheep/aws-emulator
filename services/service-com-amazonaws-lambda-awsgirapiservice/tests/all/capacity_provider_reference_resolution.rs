// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the capacity provider a function may be configured to run on.
//!
//! RULE: a `CapacityProviderArn` is a REFERENCE to a capacity provider of this account — the
//! model marks the member as one (`CapacityProviderArn` carries an `arnReference` to
//! `AWS::Lambda::CapacityProvider`) — and a function that names it runs on that provider's
//! compute, so every write that stores the reference RESOLVES it first: a reference this
//! account holds no provider under is refused `ResourceNotFoundException` (HTTP 404) with
//! "Capacity provider not found: <arn>. Check that the ARN is correct and the capacity
//! provider exists in this Region.", and nothing is created or changed — so the function the
//! refused create named does not exist, a second attempt earns the same refusal rather than
//! a name conflict, and a refused update leaves the function configured as it was.
//!
//! The rows differ along what the rule generalises over: whether the account holds a
//! provider under the name the reference carries (never created, created, created and
//! deleted) and which Region, account and partition the reference names — and they are
//! driven through both write paths that accept the member, `CreateFunction` and
//! `UpdateFunctionConfiguration`, with the accepted rows read back through
//! `GetFunctionConfiguration`.
//!
//! Two further dimensions of the same class are driven beside them, because the rule is about
//! the REFERENCE and about nothing else in the request or the store: the SHAPE of the
//! configuration carrying it (which optional members of
//! `LambdaManagedInstancesCapacityProviderConfig` the request states beside the required
//! reference), and the placement the function ALREADY runs on when an update asks to move it
//! (none, or a provider this account holds — the refusal leaves either as it was).

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, make_update_due, package_bytes, router_on,
    zip_file, Answer, ACCOUNT, REGION, ROLE,
};

/// Where `CreateFunction` and the function reads are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where the capacity-provider operations are bound.
const CAPACITY_PROVIDERS_URI: &str = "/2025-11-30/capacity-providers";

/// A well-formed capacity-provider operator role ARN.
const OPERATOR_ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-capacity";

/// The provider this account holds in every row below.
const HELD: &str = "held-fleet";

/// The provider a row creates and then deletes.
const DELETED: &str = "retired-fleet";

/// The provider nothing ever creates.
const ABSENT: &str = "absent-fleet";

/// The error the model declares for a reference that resolves to nothing
/// (`smithy_query(query="operation", operation="CreateFunction,UpdateFunctionConfiguration")`:
/// `ResourceNotFoundException`, `httpError` 404).
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The class of fault a refusal of a request names, which every error body of this service
/// carries in its `Type` member.
const USER_FAULT: &str = "User";

/// The ARN a capacity provider of `name` carries in this account and Region.
fn provider_arn(name: &str) -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:capacity-provider:{name}")
}

/// The unqualified ARN a function of `name` carries.
fn function_arn(name: &str) -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:{name}")
}

/// The `CapacityProviderConfig` member that makes a function a Managed Instances one: the
/// model's `CapacityProviderConfig` carries exactly one
/// `LambdaManagedInstancesCapacityProviderConfig`, whose `CapacityProviderArn` is required.
pub(crate) fn capacity_provider_config(reference: &str) -> Value {
    json!({
        "LambdaManagedInstancesCapacityProviderConfig": { "CapacityProviderArn": reference },
    })
}

/// `CreateCapacityProvider`, stating the required configuration alone.
async fn create_provider(router: &MultiServiceRouter, name: &str) {
    let created = json_call(
        router,
        "POST",
        CAPACITY_PROVIDERS_URI,
        &json!({
            "CapacityProviderName": name,
            "VpcConfig": { "SubnetIds": ["subnet-10000000"], "SecurityGroupIds": [] },
            "PermissionsConfig": { "CapacityProviderOperatorRoleArn": OPERATOR_ROLE },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        202,
        "setup: CreateCapacityProvider {name:?} must answer 202, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
}

/// `DeleteCapacityProvider` on `name`, which takes effect as it answers.
async fn delete_provider(router: &MultiServiceRouter, name: &str) {
    let deleted = json_call(
        router,
        "DELETE",
        &format!("{CAPACITY_PROVIDERS_URI}/{name}"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        deleted.status,
        202,
        "setup: DeleteCapacityProvider {name:?} must answer 202, got {} {}",
        deleted.status,
        String::from_utf8_lossy(&deleted.body)
    );
}

/// `CreateFunction` for `name`, naming `reference` as its capacity provider when the row
/// states one.
///
/// `pub(crate)` so the sibling suite that pins the whole REFUSAL ENVELOPE of such a write
/// (`crate::capacity_provider_placement_refusal_envelope`) drives the same request rather
/// than a copy of it that could disagree with this one.
pub(crate) async fn create_managed_function(
    router: &MultiServiceRouter,
    name: &str,
    reference: Option<&str>,
) -> Answer {
    create_function(router, &managed_function_body(name, reference, &json!({}))).await
}

/// The `CreateFunction` body of a function placed on `reference`, stating whatever optional
/// members of the managed-instances configuration `extras` names beside the required
/// reference — the ONE statement of the request shape every create below sends, so no two of
/// them can come to disagree about anything but the configuration under test.
fn managed_function_body(name: &str, reference: Option<&str>, extras: &Value) -> Value {
    let mut body = json!({
        "FunctionName": name,
        "Role": ROLE,
        "Runtime": "python3.13",
        "Handler": "index.handler",
        "Code": { "ZipFile": zip_file(&package_bytes(64)) },
    });
    if let Some(reference) = reference {
        let mut config = capacity_provider_config(reference);
        let nested = &mut config["LambdaManagedInstancesCapacityProviderConfig"];
        for (member, value) in extras.as_object().into_iter().flatten() {
            nested[member.as_str()] = value.clone();
        }
        body["CapacityProviderConfig"] = config;
    }
    body
}

/// `UpdateFunctionConfiguration` on `name`, asking for the capacity provider `reference`.
///
/// `pub(crate)` for the same reason as [`create_managed_function`].
pub(crate) async fn update_capacity_provider(
    router: &MultiServiceRouter,
    name: &str,
    reference: &str,
) -> Answer {
    json_call(
        router,
        "PUT",
        &format!("{FUNCTIONS_URI}/{name}/configuration"),
        &json!({ "CapacityProviderConfig": capacity_provider_config(reference) }),
    )
    .await
}

/// `GetFunctionConfiguration` on `name`.
async fn get_configuration(router: &MultiServiceRouter, name: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{FUNCTIONS_URI}/{name}/configuration"),
        &Value::Null,
    )
    .await
}

/// The `Message` member a `ResourceNotFoundException` body carries.
fn message(answer: &Answer) -> Option<String> {
    answer.string("Message").or_else(|| answer.string("message"))
}

/// The provider reference reported for `answer`'s function, or `None` when it names none.
fn reported_reference(answer: &Answer) -> Option<String> {
    answer.json()["CapacityProviderConfig"]["LambdaManagedInstancesCapacityProviderConfig"]
        ["CapacityProviderArn"]
        .as_str()
        .map(str::to_string)
}

/// Assert that `answer` is the not-found refusal of the reference `reference`.
fn assert_absent_provider(case: &str, operation: &str, answer: &Answer, reference: &str) {
    assert_eq!(
        answer.status,
        404,
        "case {case:?}: expected 404 from {operation}, got {} {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    assert!(
        answer.error_code().contains(RESOURCE_NOT_FOUND),
        "case {case:?}: expected {RESOURCE_NOT_FOUND} from {operation}, got {:?}",
        answer.error_code()
    );
    assert_eq!(
        answer.string("Type").as_deref(),
        Some(USER_FAULT),
        "case {case:?}: expected the {USER_FAULT} fault class from {operation}, got {}",
        String::from_utf8_lossy(&answer.body)
    );
    let expected = format!(
        "Capacity provider not found: {reference}. Check that the ARN is correct and the \
         capacity provider exists in this Region."
    );
    assert_eq!(
        message(answer).as_deref(),
        Some(expected.as_str()),
        "case {case:?}: expected the message {expected:?} from {operation}, got {}",
        String::from_utf8_lossy(&answer.body)
    );
}

/// Which provider a row's reference is built from.
pub(crate) enum Held {
    /// A provider created in this account and Region.
    Created,
    /// A provider created and then deleted, so the account holds it no longer.
    Deleted,
    /// A provider nothing ever created.
    Never,
}

/// One row: the reference a write offers, how it is built, and whether it resolves.
pub(crate) struct Row {
    pub(crate) case: &'static str,
    pub(crate) held: Held,
    /// The reference, built from the provider the row names.
    pub(crate) reference: fn(&str) -> String,
    pub(crate) resolves: bool,
}

/// The rows. Between them they cover a provider this account holds, one it never held, one
/// it held and deleted, and references naming the right provider name in another Region,
/// another account and another partition.
///
/// `pub(crate)` so the envelope suite named on [`create_managed_function`] judges the same
/// set of references this one does: the class the rule generalises over is stated once.
pub(crate) fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a provider this account holds",
            held: Held::Created,
            reference: provider_arn,
            resolves: true,
        },
        Row {
            case: "a provider nothing created",
            held: Held::Never,
            reference: provider_arn,
            resolves: false,
        },
        Row {
            case: "a provider this account held and deleted",
            held: Held::Deleted,
            reference: provider_arn,
            resolves: false,
        },
        Row {
            case: "a held provider's name in another Region",
            held: Held::Created,
            reference: |name| format!("arn:aws:lambda:eu-west-2:{ACCOUNT}:capacity-provider:{name}"),
            resolves: false,
        },
        Row {
            case: "a held provider's name under another account",
            held: Held::Created,
            reference: |name| {
                format!("arn:aws:lambda:{REGION}:123456789012:capacity-provider:{name}")
            },
            resolves: false,
        },
        Row {
            case: "a held provider's name in another partition",
            held: Held::Created,
            reference: |name| {
                format!("arn:aws-us-gov:lambda:{REGION}:{ACCOUNT}:capacity-provider:{name}")
            },
            resolves: false,
        },
    ]
}

/// The provider a function is already running on when the update below asks to move it onto
/// the reference a row names: a second provider of this account, so the placement the refusal
/// has to leave standing is one the store actually holds.
const INCUMBENT: &str = "incumbent-fleet";

/// The provider a row's reference is built from, standing it up (and tearing it down) as
/// the row asks.
///
/// `pub(crate)` for the same reason as [`rows`].
pub(crate) async fn given_provider(router: &MultiServiceRouter, held: &Held) -> &'static str {
    match held {
        Held::Created => {
            create_provider(router, HELD).await;
            HELD
        }
        Held::Deleted => {
            create_provider(router, DELETED).await;
            delete_provider(router, DELETED).await;
            DELETED
        }
        Held::Never => ABSENT,
    }
}

#[tokio::test]
async fn a_create_resolves_the_capacity_provider_it_names() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let provider = given_provider(&router, &row.held).await;
        let reference = (row.reference)(provider);
        let name = format!("capacity-reference-{index}");

        let created = create_managed_function(&router, &name, Some(&reference)).await;
        if row.resolves {
            assert_eq!(
                created.status,
                201,
                "case {case:?}: expected 201 from CreateFunction, got {} {}",
                created.status,
                String::from_utf8_lossy(&created.body)
            );
            make_activation_due(&engine);
            let read = get_configuration(&router, &name).await;
            assert_eq!(
                (read.status, reported_reference(&read)),
                (200, Some(reference.clone())),
                "case {case:?}: expected the stored reference to be reported, got {} {}",
                read.status,
                String::from_utf8_lossy(&read.body)
            );
            continue;
        }

        assert_absent_provider(case, "CreateFunction", &created, &reference);

        // Nothing was created, so the function the refused create named does not exist:
        // the read of it is the not-found of a function, and a second attempt earns the
        // provider refusal again rather than a name conflict.
        let read = get_configuration(&router, &name).await;
        assert_eq!(
            read.status,
            404,
            "case {case:?}: expected 404 from GetFunctionConfiguration, got {} {}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        assert_eq!(
            message(&read),
            Some(format!("Function not found: {}", function_arn(&name))),
            "case {case:?}: expected the function not-found sentence, got {}",
            String::from_utf8_lossy(&read.body)
        );
        let retried = create_managed_function(&router, &name, Some(&reference)).await;
        assert_absent_provider(case, "the retried CreateFunction", &retried, &reference);
    }
}

/// One configuration shape a create may carry: the case, and the optional members the
/// request states beside the required `CapacityProviderArn`.
///
/// Source for the members and their published bounds:
/// `smithy_query(query="shape", shape="LambdaManagedInstancesCapacityProviderConfig")` —
/// `PerExecutionEnvironmentMaxConcurrency` (`@range` 1..1600) and
/// `ExecutionEnvironmentMemoryGiBPerVCpu` (`@range` 2..8), both optional.
fn configuration_shapes() -> Vec<(&'static str, Value)> {
    vec![
        ("the reference alone", json!({})),
        (
            "the smallest per-environment concurrency",
            json!({ "PerExecutionEnvironmentMaxConcurrency": 1 }),
        ),
        (
            "the largest per-environment concurrency",
            json!({ "PerExecutionEnvironmentMaxConcurrency": 1600 }),
        ),
        (
            "the smallest memory per vCPU, with a concurrency between the bounds",
            json!({
                "PerExecutionEnvironmentMaxConcurrency": 800,
                "ExecutionEnvironmentMemoryGiBPerVCpu": 2,
            }),
        ),
        (
            "the largest memory per vCPU",
            json!({ "ExecutionEnvironmentMemoryGiBPerVCpu": 8 }),
        ),
    ]
}

/// `CreateFunction` for `name`, naming `reference` and whatever optional members of the
/// managed-instances configuration `extras` states.
async fn create_with_configuration(
    router: &MultiServiceRouter,
    name: &str,
    reference: &str,
    extras: &Value,
) -> Answer {
    create_function(
        router,
        &managed_function_body(name, Some(reference), extras),
    )
    .await
}

/// The same rule over every SHAPE the managed-instances configuration can take: the
/// reference is resolved whatever optional members the configuration states beside it, so a
/// create naming a provider this account does not hold is refused and stores nothing whether
/// it also states a per-environment concurrency, a memory per vCPU, both or neither — and a
/// create naming a held provider is served for each of those same shapes.
///
/// Only the resolution is judged here: which of those optional members a served create
/// reports back is the subject of the open issue about the members `CreateFunction` drops,
/// not of the reference the write resolves.
#[tokio::test]
async fn a_create_resolves_the_reference_whatever_else_the_configuration_states() {
    for (index, (case, extras)) in configuration_shapes().into_iter().enumerate() {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        create_provider(&router, HELD).await;

        // The same configuration shape, once naming a provider nothing created and once
        // naming the one this account holds.
        let absent_name = format!("capacity-shape-absent-{index}");
        let absent_reference = provider_arn(ABSENT);
        let refused =
            create_with_configuration(&router, &absent_name, &absent_reference, &extras).await;
        assert_absent_provider(case, "CreateFunction", &refused, &absent_reference);
        let read = get_configuration(&router, &absent_name).await;
        assert_eq!(
            read.status,
            404,
            "case {case:?}: a refused create must store no function, yet reading \
             {absent_name:?} answered {} {}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );

        let held_name = format!("capacity-shape-held-{index}");
        let held_reference = provider_arn(HELD);
        let served =
            create_with_configuration(&router, &held_name, &held_reference, &extras).await;
        assert_eq!(
            served.status,
            201,
            "case {case:?}: a create naming a held provider must answer 201, got {} {}",
            served.status,
            String::from_utf8_lossy(&served.body)
        );
        make_activation_due(&engine);
        let read = get_configuration(&router, &held_name).await;
        assert_eq!(
            (read.status, reported_reference(&read)),
            (200, Some(held_reference.clone())),
            "case {case:?}: expected the stored reference to be reported, got {} {}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
    }
}

/// The same rule over a function that is ALREADY placed on a provider: the reference an
/// update names is resolved before the stored configuration is rewritten, so an unresolvable
/// one earns the refusal and leaves the function running on the provider it already ran on —
/// the placement is neither cleared nor replaced — while a reference that resolves moves it.
///
/// The rows above drive the update from "no provider at all"; this one drives it from a
/// placement the store holds, which is the other half of "nothing is changed": a refusal that
/// dropped the incumbent placement would leave a Managed Instances function running on
/// nothing, which no caller asked for.
#[tokio::test]
async fn an_update_refused_leaves_the_placement_the_function_already_ran_on() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let provider = given_provider(&router, &row.held).await;
        let reference = (row.reference)(provider);
        let name = format!("capacity-replacement-{index}");

        // The placement the function already runs on, which is a provider of this account
        // whatever the row's own reference resolves to.
        create_provider(&router, INCUMBENT).await;
        let incumbent = provider_arn(INCUMBENT);
        let created = create_managed_function(&router, &name, Some(&incumbent)).await;
        assert_eq!(
            created.status,
            201,
            "case {case:?}: the setup CreateFunction must answer 201, got {} {}",
            created.status,
            String::from_utf8_lossy(&created.body)
        );
        make_update_due(&engine);

        let updated = update_capacity_provider(&router, &name, &reference).await;
        let expected = if row.resolves {
            // A reference that resolves moves the function onto it, so the row that resolves
            // tells a refusal that changes nothing apart from an update that changes nothing.
            assert_eq!(
                updated.status,
                200,
                "case {case:?}: expected 200 from UpdateFunctionConfiguration, got {} {}",
                updated.status,
                String::from_utf8_lossy(&updated.body)
            );
            reference.clone()
        } else {
            assert_absent_provider(case, "UpdateFunctionConfiguration", &updated, &reference);
            incumbent.clone()
        };

        make_update_due(&engine);
        let read = get_configuration(&router, &name).await;
        assert_eq!(
            (read.status, reported_reference(&read)),
            (200, Some(expected.clone())),
            "case {case:?}: expected the function to run on {expected:?}, got {} {}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
    }
}

#[tokio::test]
async fn an_update_resolves_the_capacity_provider_it_names() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let provider = given_provider(&router, &row.held).await;
        let reference = (row.reference)(provider);
        let name = format!("capacity-update-{index}");

        // A function that runs on no capacity provider at all, which the update below asks
        // to place on one.
        let created = create_managed_function(&router, &name, None).await;
        assert_eq!(
            created.status,
            201,
            "case {case:?}: expected 201 from CreateFunction, got {} {}",
            created.status,
            String::from_utf8_lossy(&created.body)
        );
        make_update_due(&engine);

        let updated = update_capacity_provider(&router, &name, &reference).await;
        if row.resolves {
            assert_eq!(
                updated.status,
                200,
                "case {case:?}: expected 200 from UpdateFunctionConfiguration, got {} {}",
                updated.status,
                String::from_utf8_lossy(&updated.body)
            );
            make_update_due(&engine);
            let read = get_configuration(&router, &name).await;
            assert_eq!(
                (read.status, reported_reference(&read)),
                (200, Some(reference.clone())),
                "case {case:?}: expected the stored reference to be reported, got {} {}",
                read.status,
                String::from_utf8_lossy(&read.body)
            );
            continue;
        }

        assert_absent_provider(case, "UpdateFunctionConfiguration", &updated, &reference);

        // The refusal changed nothing: the function still runs on no capacity provider.
        let read = get_configuration(&router, &name).await;
        assert_eq!(
            (read.status, reported_reference(&read)),
            (200, None),
            "case {case:?}: expected the refusal to change nothing, got {} {}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
    }
}
