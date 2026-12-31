// SPDX-License-Identifier: CC0-1.0

//! `DescribeServiceActionExecutionParameters` over the wire, driven as awsJson1_1 requests
//! through the same `MultiServiceRouter` the production emulator mounts.
//!
//! The rule under test: the operation reports, in declared order, one parameter per
//! parameter the self-service action's definition declares — its name, the type the
//! definition declares for it, and its DEFAULT values, which for a parameter of the special
//! `TARGET` type are the resources of the provisioned product the request names and for
//! every other parameter are the values the definition declares.
//!
//! Every assertion is about STORED state: what the read reports is checked against the
//! definition an earlier `CreateServiceAction` persisted, and the values generated for a
//! `TARGET` parameter against the resources CloudFormation — the service that owns them —
//! reports for the stack the launch stood up.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_portfolio, create_product_with_info, create_template_bucket,
    emulator_with_automation_and_launch_services, error_code, first_provisioning_artifact_id,
    message, seed_launch_path, stage_template, staged_template_url, DEFAULT_REGION,
};

/// How long a poll keeps looking for a condition the emulator's clock owes before it gives
/// up. Far longer than any span this emulator settles on, so a loaded or slow host cannot
/// fail a case a fast one passes: every loop below waits for the CONDITION, never for a
/// fixed time.
const POLL_DEADLINE: std::time::Duration = std::time::Duration::from_secs(90);

/// How long a poll waits between two looks.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(50);

/// `ProvisionedProductStatus`'s stable value, "ready to perform any operation"
/// (`smithy_query query="shape" shape="ProvisionedProductStatus"`: AVAILABLE,
/// UNDER_CHANGE, TAINTED, ERROR, PLAN_IN_PROGRESS).
const AVAILABLE: &str = "AVAILABLE";

/// The `OutputKey` a CloudFormation-backed launch reports its stack under, which is how a
/// case reaches the stack whose resources the launch stood up.
const STACK_ARN_OUTPUT: &str = "CloudformationStackARN";

/// The runbook every action below names: what the action RUNS is Systems Manager's work and
/// no part of what this read reports, so one document serves every case.
const DOCUMENT: &str = "ServiceCatalog-TouchResources";

/// Drive one CloudFormation request through the same router, as a client's own SDK sends
/// it: the query protocol that service speaks.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    pairs: &[(&str, &str)],
) -> (u16, String) {
    let mut form = ::form_urlencoded::Serializer::new(String::new());
    form.append_pair("Action", action);
    form.append_pair("Version", "2010-05-15");
    for (key, value) in pairs {
        form.append_pair(key, value);
    }
    let request = ::http::Request::builder()
        .method("POST")
        .uri(format!(
            "https://cloudformation.{DEFAULT_REGION}.amazonaws.com/"
        ))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTHARNESS/20260101/{DEFAULT_REGION}/\
                 cloudformation/aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(form.finish()))
        .expect("a well-formed CloudFormation request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let read = String::from_utf8_lossy(&response.into_body()).to_string();
    (status, read)
}

/// The text of the first `<tag>` of an XML body, or `None` when it carries none.
fn xml_value(body: &str, tag: &str) -> Option<String> {
    body.split(&format!("<{tag}>"))
        .nth(1)
        .and_then(|rest| rest.split(&format!("</{tag}>")).next())
        .map(str::to_string)
}

/// The `<member>` entries of the first `tag` list of an XML body, each as the XML it holds,
/// in wire order.
fn list_members(body: &str, tag: &str) -> Vec<String> {
    let Some(block) = body
        .split(&format!("<{tag}>"))
        .nth(1)
        .and_then(|rest| rest.split(&format!("</{tag}>")).next())
    else {
        return Vec::new();
    };
    block
        .split("<member")
        .skip(1)
        // The first entry of a list carries the envelope's `xmlns`, so the element is
        // matched by name and what it holds starts after its opening tag.
        .filter_map(|entry| entry.split_once('>'))
        .filter_map(|(_, held)| held.split("</member>").next())
        .map(str::to_string)
        .collect()
}

/// A template standing two buckets up, so the provisioned product has resources of its own
/// for a `TARGET` parameter to name — and more than one of them, so the generated value is
/// a list rather than a single id.
fn template_for(buckets: &[String]) -> String {
    let resources: serde_json::Map<String, Value> = buckets
        .iter()
        .enumerate()
        .map(|(index, bucket)| {
            (
                format!("Data{index}"),
                json!({"Type": "AWS::S3::Bucket", "Properties": {"BucketName": bucket}}),
            )
        })
        .collect();
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "A staged product template",
        "Resources": resources,
    })
    .to_string()
}

/// One launched provisioned product: the product and version it was provisioned from, its
/// own id, and the stack its launch stood up.
struct Launched {
    product_id: String,
    provisioning_artifact_id: String,
    provisioned_product_id: String,
    stack: String,
}

/// Provision one product whose version names `template` through its own portfolio, wait for
/// the launch to settle, and answer what it stood up.
async fn launch(router: &MultiServiceRouter, name: &str, key: &str, template: &str) -> Launched {
    create_template_bucket(router).await;
    stage_template(router, key, template).await;
    let portfolio_id =
        create_portfolio(router, &format!("{name}-portfolio"), "acme", &[], name).await;
    let product_id = create_product_with_info(
        router,
        &format!("{name}-product"),
        "CLOUD_FORMATION_TEMPLATE",
        &json!({"LoadTemplateFromURL": staged_template_url(key)}),
        name,
    )
    .await;
    seed_launch_path(router, &product_id, &portfolio_id).await;
    let provisioning_artifact_id = first_provisioning_artifact_id(router, &product_id).await;
    let (status, provisioned) = call(
        router,
        "ProvisionProduct",
        &json!({
            "ProductId": product_id,
            "ProvisioningArtifactId": provisioning_artifact_id,
            "ProvisionedProductName": format!("{name}-stack"),
            "ProvisionToken": format!("{name}-provision"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "provisioning {name}: expected 200, got {status} with {provisioned}"
    );
    let provisioned_product_id = provisioned["RecordDetail"]["ProvisionedProductId"]
        .as_str()
        .unwrap_or_else(|| panic!("provisioning {name}: no ProvisionedProductId in {provisioned}"))
        .to_string();
    provisioned_product_settles_to(router, name, &provisioned_product_id, AVAILABLE).await;
    let stack = launched_stack(router, name, &provisioned_product_id).await;
    Launched {
        product_id,
        provisioning_artifact_id,
        provisioned_product_id,
        stack,
    }
}

/// Look at the provisioned product until it reports `wanted`, or the deadline passes.
async fn provisioned_product_settles_to(
    router: &MultiServiceRouter,
    case: &str,
    provisioned_product_id: &str,
    wanted: &str,
) {
    let started = std::time::Instant::now();
    loop {
        let (status, described) = call(
            router,
            "DescribeProvisionedProduct",
            &json!({"Id": provisioned_product_id}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeProvisionedProduct: expected 200, got {status} with \
             {described}"
        );
        let detail = described["ProvisionedProductDetail"].clone();
        if detail["Status"].as_str() == Some(wanted) {
            return;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected the provisioned product to reach {wanted}, last reported \
             {detail}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The stack one provisioned product's launch stood up, as Service Catalog's own report of
/// what that launch produced names it.
async fn launched_stack(
    router: &MultiServiceRouter,
    case: &str,
    provisioned_product_id: &str,
) -> String {
    let (status, read) = call(
        router,
        "GetProvisionedProductOutputs",
        &json!({"ProvisionedProductId": provisioned_product_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetProvisionedProductOutputs: expected 200, got {status} with {read}"
    );
    read["Outputs"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no Outputs list in {read}"))
        .iter()
        .find(|output| output["OutputKey"].as_str() == Some(STACK_ARN_OUTPUT))
        .and_then(|output| output["OutputValue"].as_str())
        .unwrap_or_else(|| panic!("case {case:?}: no {STACK_ARN_OUTPUT} output in {read}"))
        .to_string()
}

/// The physical ids of the resources CloudFormation holds for `stack`, in the order it
/// reports them: the resources BEHIND the provisioned product, read from the service that
/// owns them rather than from the template the case staged.
async fn stack_resource_ids(router: &MultiServiceRouter, case: &str, stack: &str) -> Vec<String> {
    let (status, described) =
        cloudformation(router, "DescribeStackResources", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeStackResources({stack}): expected 200, got {status} with \
         {described}"
    );
    list_members(&described, "StackResources")
        .iter()
        .filter_map(|member| xml_value(member, "PhysicalResourceId"))
        .collect()
}

/// Create one `SSM_AUTOMATION` self-service action declaring `parameters` and answer the id
/// the service minted.
///
/// The definition keys are the model's own (`smithy_query query="shape"
/// shape="ServiceActionDefinitionKey"`: Name, Version, AssumeRole, Parameters), and
/// `DefinitionType` is the one value `ServiceActionDefinitionType` admits.
async fn create_service_action_declaring(
    router: &MultiServiceRouter,
    name: &str,
    parameters: Option<&str>,
    token: &str,
) -> String {
    let mut definition = json!({"Name": DOCUMENT, "Version": "1"});
    if let Some(parameters) = parameters {
        definition["Parameters"] = json!(parameters);
    }
    let (status, created) = call(
        router,
        "CreateServiceAction",
        &json!({
            "Name": name,
            "DefinitionType": "SSM_AUTOMATION",
            "Definition": definition,
            "IdempotencyToken": token,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateServiceAction {name}: expected 200, got {status} with {created}"
    );
    created["ServiceActionDetail"]["ServiceActionSummary"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateServiceAction {name}: no Id in {created}"))
        .to_string()
}

/// Associate one self-service action with one product version, asserting it succeeded.
async fn associate(
    router: &MultiServiceRouter,
    product_id: &str,
    provisioning_artifact_id: &str,
    service_action_id: &str,
) {
    let (status, body) = call(
        router,
        "AssociateServiceActionWithProvisioningArtifact",
        &json!({
            "ProductId": product_id,
            "ProvisioningArtifactId": provisioning_artifact_id,
            "ServiceActionId": service_action_id,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "associating {service_action_id} with {provisioning_artifact_id}: expected 200, got \
         {status} with {body}"
    );
}

/// One `DescribeServiceActionExecutionParameters` request.
async fn describe_parameters(
    router: &MultiServiceRouter,
    provisioned_product_id: &str,
    service_action_id: &str,
) -> (u16, Value) {
    call(
        router,
        "DescribeServiceActionExecutionParameters",
        &json!({
            "ProvisionedProductId": provisioned_product_id,
            "ServiceActionId": service_action_id,
        }),
    )
    .await
}

/// What a row expects for one reported parameter's `DefaultValues`.
enum ExpectedDefaults {
    /// The provisioned product's own resources, as CloudFormation reports them: the value
    /// Service Catalog generates for a parameter of the special `TARGET` type.
    ProvisionedResources,
    /// Exactly these values, in this order.
    Values(&'static [&'static str]),
}

/// One parameter a row expects the read to report.
struct ExpectedParameter {
    name: &'static str,
    /// The `Type` the answer reports, or `None` for a parameter the definition declares no
    /// type for, which the answer then carries no type for either.
    r#type: Option<&'static str>,
    defaults: ExpectedDefaults,
}

/// One row of the declared-parameter table: the `Parameters` document the action's
/// definition carries, and the parameters the read must report for it.
struct ParameterCase {
    case: &'static str,
    /// The definition's `Parameters` key — "the list of parameters in JSON format" — or
    /// `None` for an action whose definition declares none at all.
    declared: Option<&'static str>,
    expected: &'static [ExpectedParameter],
}

/// The read reports the parameters the action's definition declares, in declared order, each
/// with the default values Service Catalog resolves for it.
#[tokio::test]
async fn reported_execution_parameters_are_the_declared_ones_with_their_resolved_defaults() {
    // Rows differ along WHAT the definition declares: nothing, a parameter of the special
    // `TARGET` type (whose defaults Service Catalog generates from the provisioned product,
    // overriding any the definition declares for it), a plain parameter with declared
    // defaults, a plain parameter with none, several parameters of both kinds, and a
    // parameter the definition declares no type for.
    let cases = [
        ParameterCase {
            case: "a definition declaring no parameters",
            declared: None,
            expected: &[],
        },
        ParameterCase {
            case: "an empty parameter list",
            declared: Some("[]"),
            expected: &[],
        },
        ParameterCase {
            case: "one TARGET parameter",
            declared: Some(r#"[{"Name":"Targets","Type":"TARGET"}]"#),
            expected: &[ExpectedParameter {
                name: "Targets",
                r#type: Some("TARGET"),
                defaults: ExpectedDefaults::ProvisionedResources,
            }],
        },
        ParameterCase {
            case: "a TARGET parameter the definition also declares defaults for",
            declared: Some(
                r#"[{"Name":"Targets","Type":"TARGET","DefaultValues":["declared-for-a-target"]}]"#,
            ),
            expected: &[ExpectedParameter {
                name: "Targets",
                r#type: Some("TARGET"),
                defaults: ExpectedDefaults::ProvisionedResources,
            }],
        },
        ParameterCase {
            case: "a plain parameter with declared defaults",
            declared: Some(
                r#"[{"Name":"Message","Type":"TEXT_VALUE","DefaultValues":["first","second"]}]"#,
            ),
            expected: &[ExpectedParameter {
                name: "Message",
                r#type: Some("TEXT_VALUE"),
                defaults: ExpectedDefaults::Values(&["first", "second"]),
            }],
        },
        ParameterCase {
            case: "a plain parameter with no declared defaults",
            declared: Some(r#"[{"Name":"Message","Type":"TEXT_VALUE"}]"#),
            expected: &[ExpectedParameter {
                name: "Message",
                r#type: Some("TEXT_VALUE"),
                defaults: ExpectedDefaults::Values(&[]),
            }],
        },
        ParameterCase {
            case: "both kinds, in declared order",
            declared: Some(
                r#"[{"Name":"Message","Type":"TEXT_VALUE","DefaultValues":["only"]},
                    {"Name":"Targets","Type":"TARGET"}]"#,
            ),
            expected: &[
                ExpectedParameter {
                    name: "Message",
                    r#type: Some("TEXT_VALUE"),
                    defaults: ExpectedDefaults::Values(&["only"]),
                },
                ExpectedParameter {
                    name: "Targets",
                    r#type: Some("TARGET"),
                    defaults: ExpectedDefaults::ProvisionedResources,
                },
            ],
        },
        ParameterCase {
            case: "a parameter the definition declares no type for",
            declared: Some(r#"[{"Name":"Message","DefaultValues":["only"]}]"#),
            expected: &[ExpectedParameter {
                name: "Message",
                r#type: None,
                defaults: ExpectedDefaults::Values(&["only"]),
            }],
        },
    ];

    // One emulator and one launch for the whole table: every row reads the SAME provisioned
    // product, so what differs between two answers is only what the action declares.
    let router = emulator_with_automation_and_launch_services();
    let buckets = [
        "service-action-parameters-one".to_string(),
        "service-action-parameters-two".to_string(),
    ];
    let launched = launch(
        &router,
        "parameters",
        "parameters.template.json",
        &template_for(&buckets),
    )
    .await;
    let resources = stack_resource_ids(&router, "the launch", &launched.stack).await;
    assert_eq!(
        resources.len(),
        buckets.len(),
        "the launch must stand up one resource per template resource, got {resources:?}"
    );

    for (index, case) in cases.iter().enumerate() {
        let action_id = create_service_action_declaring(
            &router,
            &format!("touch-{index}"),
            case.declared,
            &format!("action-{index}"),
        )
        .await;
        associate(
            &router,
            &launched.product_id,
            &launched.provisioning_artifact_id,
            &action_id,
        )
        .await;

        let (status, read) =
            describe_parameters(&router, &launched.provisioned_product_id, &action_id).await;
        assert_eq!(
            status, 200,
            "case {}: expected HTTP 200, got {status} with {read}",
            case.case
        );
        let expected: Vec<Value> = case
            .expected
            .iter()
            .map(|parameter| {
                let values: Vec<String> = match &parameter.defaults {
                    ExpectedDefaults::ProvisionedResources => resources.clone(),
                    ExpectedDefaults::Values(values) => {
                        values.iter().map(|value| value.to_string()).collect()
                    }
                };
                let mut entry = json!({"Name": parameter.name, "DefaultValues": values});
                if let Some(declared_type) = parameter.r#type {
                    entry["Type"] = json!(declared_type);
                }
                entry
            })
            .collect();
        assert_eq!(
            read["ServiceActionParameters"],
            Value::Array(expected.clone()),
            "case {}: expected {expected:?}, got {read}",
            case.case
        );
    }
}

/// One row of the unresolved-resource table: how the request addresses the two resources,
/// and the sentence that request is refused with.
struct NotFoundCase {
    case: &'static str,
    /// The provisioned product the request names: `None` for the one the case provisioned.
    provisioned_product_id: Option<&'static str>,
    /// Whether the action the request names is created at all, and whether it is associated
    /// with the provisioned product's own version.
    action: ActionUnderTest,
}

/// Which action a not-found row asks about.
enum ActionUnderTest {
    /// An id no stored action answers to.
    Unknown(&'static str),
    /// A stored action associated with NONE of the provisioned product's versions.
    Unassociated,
}

/// A request naming a resource that resolves to nothing — the provisioned product, the
/// action, or an action that is not available on that provisioned product — is refused with
/// the modelled not-found, and the sentence names what could not be resolved.
#[tokio::test]
async fn an_unresolved_resource_is_refused_with_the_modelled_not_found() {
    let cases = [
        NotFoundCase {
            case: "an unknown provisioned product",
            provisioned_product_id: Some("pp-notprovisioned"),
            action: ActionUnderTest::Unassociated,
        },
        NotFoundCase {
            case: "an unknown self-service action",
            provisioned_product_id: None,
            action: ActionUnderTest::Unknown("act-nosuchaction"),
        },
        NotFoundCase {
            case: "an action associated with none of the provisioned product's versions",
            provisioned_product_id: None,
            action: ActionUnderTest::Unassociated,
        },
    ];

    let router = emulator_with_automation_and_launch_services();
    let launched = launch(
        &router,
        "unresolved",
        "unresolved.template.json",
        &template_for(&["service-action-parameters-unresolved".to_string()]),
    )
    .await;
    // One stored action that is associated with nothing: the row that asks about the
    // provisioned product must fail on the provisioned product, and the row that asks about
    // the association must fail on the association.
    let unassociated_id =
        create_service_action_declaring(&router, "unassociated", None, "unassociated").await;

    for case in cases {
        let provisioned_product_id = case
            .provisioned_product_id
            .unwrap_or(&launched.provisioned_product_id);
        let (service_action_id, expected) = match case.action {
            // An action nothing stores is associated with no version of the provisioned
            // product either, so it takes the association's own refusal: what this read
            // asks about is the ASSOCIATION, not the action's existence.
            ActionUnderTest::Unknown(id) => (
                id.to_string(),
                format!(
                    "ServiceAction: {id} is not associated with ProvisionedProduct \
                     {provisioned_product_id}"
                ),
            ),
            ActionUnderTest::Unassociated => (
                unassociated_id.clone(),
                format!(
                    "ServiceAction: {unassociated_id} is not associated with ProvisionedProduct \
                     {provisioned_product_id}"
                ),
            ),
        };
        // The provisioned product is resolved first, so a row naming an unknown one is
        // refused for that whatever the action it names.
        let expected = match case.provisioned_product_id {
            Some(id) => format!("ProvisionedProduct not found: {id}"),
            None => expected,
        };

        let (status, refused) =
            describe_parameters(&router, provisioned_product_id, &service_action_id).await;
        assert_eq!(
            status, 400,
            "case {}: expected HTTP 400, got {status} with {refused}",
            case.case
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {}: expected the modelled not-found, got {refused}",
            case.case
        );
        assert_eq!(
            message(&refused),
            expected,
            "case {}: unexpected refusal wording, got {refused}",
            case.case
        );
    }
}
