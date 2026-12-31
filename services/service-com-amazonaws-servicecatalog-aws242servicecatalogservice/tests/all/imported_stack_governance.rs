// SPDX-License-Identifier: CC0-1.0

//! `ImportAsProvisionedProduct` over the wire, driven as awsJson1_1 requests through a
//! `MultiServiceRouter` carrying Service Catalog beside CloudFormation, the service that
//! owns a stack, and Systems Manager, the service that owns a parameter one of its
//! resources is.
//!
//! The rule under test: a provisioned product is backed by the deployment it was answered
//! with, whether that deployment was LAUNCHED for it or IMPORTED into it — so an import
//! adopts the existing stack its `PhysicalId` names, every later read of the provisioned
//! product reads THAT stack, and terminating it deletes that stack and with it the
//! resources the stack created in the services that own them, unless the termination asks
//! for the underlying resources to be retained.
//!
//! Each assertion is about state another service owns: the stack is created, read and
//! looked for through CloudFormation's own wire, and the parameter one of its resources is
//! is read through Systems Manager's.
//!
//! The rows differ along what the rule generalises over: how many resources the imported
//! stack holds and what shape their names take (a bare name, a name in a hierarchy), and
//! whether the termination retains the underlying resources. The refusals table differs
//! along WHICH of the import's resolutions fails — the product, the version, the stack, the
//! stack's status, the provisioned product's name, and a stack already governed — and the
//! statuses row covers an importable status the stack did not reach by being created.

use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_portfolio, create_product_with_info, create_template_bucket,
    emulator_with_automation_and_launch_services, error_code, first_provisioning_artifact_id,
    message, seed_launch_path, ssm, stage_template, staged_template_url, DEFAULT_REGION,
};

/// The `ProductType` of a CloudFormation-backed product, the only kind a CloudFormation
/// stack can be a deployment of (`smithy_query query="shape" shape="ProductType"`).
const CFN_PRODUCT: &str = "CLOUD_FORMATION_TEMPLATE";

/// The `ProvisionedProductType` of a provisioned product that IS one CloudFormation stack
/// (`ProvisionedProductDetail$Type`: "the supported values are CFN_STACK, CFN_STACKSET,
/// TERRAFORM_OPEN_SOURCE, TERRAFORM_CLOUD, and EXTERNAL").
const CFN_STACK: &str = "CFN_STACK";

/// The `RecordType` the record of an import carries: an import provisions nothing — it
/// adopts a deployment that already exists — so it is an operation of its own, named after
/// itself (`RecordDetail$RecordType` documents PROVISION_PRODUCT |
/// UPDATE_PROVISIONED_PRODUCT | TERMINATE_PROVISIONED_PRODUCT, and no more lists this one
/// than it lists the execution of a self-service action).
const RECORD_TYPE_IMPORT: &str = "IMPORT_AS_PROVISIONED_PRODUCT";

/// `RecordStatus`'s non-terminal first value, which the request that starts an operation
/// is answered in (`smithy_query query="shape" shape="RecordStatus"`).
const RECORD_STATUS_CREATED: &str = "CREATED";

/// `RecordStatus`'s terminal value for an operation that was carried out, which the clock
/// owes once the operation falls due.
const RECORD_STATUS_SUCCEEDED: &str = "SUCCEEDED";

/// The `Description` Service Catalog reports the adopted stack's own entry with, which is
/// the service's own fixed text rather than anything a template declares.
const STACK_ARN_OUTPUT_DESCRIPTION: &str = "The ARN of the launched Cloudformation Stack";

/// `ProvisionedProductStatus`'s stable value, which the clock owes once the import settles.
const AVAILABLE: &str = "AVAILABLE";

/// CloudFormation's `StackStatus` for a stack that finished being created — one of the
/// statuses an import may be performed from.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// CloudFormation's `StackStatus` for a stack that finished being updated — another of
/// them, which a stack reaches only by being changed after it was created.
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";

/// CloudFormation's `StackStatus` for a stack that finished being deleted, which is NOT
/// one of the statuses an import may be performed from.
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// The `OutputKey` Service Catalog reports a CloudFormation-backed provisioned product's
/// own deployment under, ahead of the outputs that stack's template declares.
const STACK_ARN_OUTPUT: &str = "CloudformationStackARN";

/// How long a poll keeps looking for a condition the emulator's clock owes before it gives
/// up. Far longer than any span this emulator settles on, so a loaded or slow host cannot
/// fail a case a fast one passes: the loop waits for the CONDITION, never for a fixed time.
const POLL_DEADLINE: Duration = Duration::from_secs(90);

/// How long a poll waits between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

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

/// The `StackStatus` CloudFormation reports for `stack`, or `None` when it holds no such
/// stack at all.
async fn stack_status(router: &MultiServiceRouter, stack: &str) -> Option<String> {
    let (status, body) = cloudformation(router, "DescribeStacks", &[("StackName", stack)]).await;
    match status {
        200 => xml_value(&body, "StackStatus"),
        _ => None,
    }
}

/// Look at the stack `stack` until CloudFormation reports `wanted`, or the deadline
/// passes.
async fn stack_settles_to(router: &MultiServiceRouter, case: &str, stack: &str, wanted: &str) {
    let started = std::time::Instant::now();
    loop {
        let reported = stack_status(router, stack).await;
        if reported.as_deref() == Some(wanted) {
            return;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected stack {stack} to reach {wanted}, last reported {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look at the provisioned product `name` until it reports `wanted`, or the deadline
/// passes.
async fn provisioned_product_settles_to(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    wanted: &str,
) {
    let started = std::time::Instant::now();
    loop {
        let (status, body) =
            call(router, "DescribeProvisionedProduct", &json!({"Name": name})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected provisioned product {name} to be described, got {status} \
             with {body}"
        );
        let reported = body["ProvisionedProductDetail"]["Status"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no provisioned product Status in {body}"))
            .to_string();
        if reported == wanted {
            return;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected provisioned product {name} to reach {wanted}, last reported \
             {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A CloudFormation template declaring one `AWS::SSM::Parameter` per name in `parameters`,
/// each under exactly that name, plus one output per parameter carrying the name
/// CloudFormation reports for it.
///
/// `AWS::SSM::Parameter`'s `Name`, `Type` and `Value` are `PutParameter`'s own members, so
/// a stack declaring one holds a real Parameter Store parameter once it is created — which
/// is what makes the parameter a resource a teardown of the stack has to remove.
fn template_with(description: &str, parameters: &[&str]) -> String {
    let resources: serde_json::Map<String, Value> = parameters
        .iter()
        .enumerate()
        .map(|(at, name)| {
            (
                format!("Param{at}"),
                json!({
                    "Type": "AWS::SSM::Parameter",
                    "Properties": {
                        "Name": name,
                        "Type": "String",
                        "Value": format!("value of {name}"),
                    },
                }),
            )
        })
        .collect();
    let outputs: serde_json::Map<String, Value> = parameters
        .iter()
        .enumerate()
        .map(|(at, _)| {
            (
                format!("Param{at}Name"),
                json!({"Value": {"Ref": format!("Param{at}")}}),
            )
        })
        .collect();
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": description,
        "Resources": resources,
        "Outputs": outputs,
    })
    .to_string()
}

/// Create one stack from `template` through CloudFormation's own wire and answer the id it
/// minted for it, once that stack reports [`CREATE_COMPLETE`].
async fn create_stack(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, created) = cloudformation(
        router,
        "CreateStack",
        &[("StackName", stack_name), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CloudFormation to create the stack {stack_name}, got {status} \
         with {created}"
    );
    let stack_id = xml_value(&created, "StackId")
        .unwrap_or_else(|| panic!("case {case:?}: no StackId in {created}"));
    stack_settles_to(router, case, &stack_id, CREATE_COMPLETE).await;
    stack_id
}

/// The names Systems Manager resolves among `names`, and the ones it reports as
/// unresolvable, as `GetParameters` answers them.
async fn parameters_resolved(
    router: &MultiServiceRouter,
    case: &str,
    names: &[&str],
) -> (Vec<String>, Vec<String>) {
    let (status, read) = ssm(router, "GetParameters", &json!({"Names": names})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected Systems Manager to answer GetParameters, got {status} with {read}"
    );
    let reported = |member: &str, pick: fn(&Value) -> Option<&str>| -> Vec<String> {
        read[member]
            .as_array()
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(|entry| pick(entry).map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    (
        reported("Parameters", |entry| entry["Name"].as_str()),
        reported("InvalidParameters", Value::as_str),
    )
}

/// Look for the parameters `names` until Systems Manager resolves NONE of them — every one
/// reported among the unresolvable names and nothing at all among the resolved — or the
/// deadline passes.
async fn parameters_stop_resolving(router: &MultiServiceRouter, case: &str, names: &[&str]) {
    let started = std::time::Instant::now();
    loop {
        let (resolved, invalid) = parameters_resolved(router, case, names).await;
        if resolved.is_empty() && invalid.len() == names.len() {
            return;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected Systems Manager to stop holding {names:?}, last answered \
             Parameters {resolved:?} and InvalidParameters {invalid:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One import this suite drives end to end.
struct Import<'a> {
    case: &'a str,
    /// The label the product, the provisioned product and the staged template are named
    /// after, so one row cannot collide with another.
    label: &'a str,
    /// The Parameter Store parameters the imported stack declares, under exactly these
    /// names.
    parameters: &'a [&'a str],
    /// Whether the termination asks for the underlying resources to be retained: "when true,
    /// Service Catalog stops managing the specified provisioned product without deleting the
    /// underlying resources".
    retain_physical_resources: bool,
}

/// An imported provisioned product is backed by the stack the import adopted: its outputs
/// are that stack's, and terminating it deletes that stack and the resources the stack
/// created — unless the termination retains the underlying resources.
#[tokio::test]
async fn an_imported_stack_is_the_provisioned_products_own_deployment() {
    let rows = [
        Import {
            case: "one parameter at a bare name",
            label: "sc-import-alpha",
            parameters: &["sim-import-alpha"],
            retain_physical_resources: false,
        },
        Import {
            case: "two parameters, one of them in a hierarchy",
            label: "sc-import-beta",
            parameters: &["sim-import-beta", "/sim/import/beta-nested"],
            retain_physical_resources: false,
        },
        Import {
            case: "the termination retains the underlying resources",
            label: "sc-import-gamma",
            parameters: &["sim-import-gamma"],
            retain_physical_resources: true,
        },
    ];

    for row in rows {
        let case = row.case;
        let router = emulator_with_automation_and_launch_services();
        create_template_bucket(&router).await;

        // The product version the stack is imported AS names the very template the stack
        // was created from: "import of the resource requires that the CloudFormation stack
        // template matches the associated Service Catalog product provisioning artifact".
        let template = template_with(case, row.parameters);
        stage_template(&router, row.label, &template).await;
        let product_id = create_product_with_info(
            &router,
            row.label,
            CFN_PRODUCT,
            &json!({"LoadTemplateFromURL": staged_template_url(row.label)}),
            &format!("{}-product", row.label),
        )
        .await;
        let artifact_id = first_provisioning_artifact_id(&router, &product_id).await;
        let portfolio_id =
            create_portfolio(&router, row.label, "acme", &[], &format!("{}-pf", row.label)).await;
        seed_launch_path(&router, &product_id, &portfolio_id).await;

        // The resource this import adopts: a stack nothing of Service Catalog's stood up,
        // created through CloudFormation's own wire and holding a real Parameter Store
        // parameter per declaration.
        let stack_id = create_stack(
            &router,
            case,
            &format!("{}-stack", row.label),
            &template,
        )
        .await;
        let (resolved, invalid) = parameters_resolved(&router, case, row.parameters).await;
        assert_eq!(
            resolved.len(),
            row.parameters.len(),
            "case {case:?}: expected the created stack to hold {:?}, got Parameters {resolved:?} \
             and InvalidParameters {invalid:?}",
            row.parameters
        );

        // The import itself: accepted in the non-terminal record status, for the product and
        // version it names.
        let token = format!("{}-import", row.label);
        let request = json!({
            "ProductId": product_id,
            "ProvisioningArtifactId": artifact_id,
            "ProvisionedProductName": row.label,
            "PhysicalId": stack_id,
            "IdempotencyToken": token,
        });
        let (status, imported) = call(&router, "ImportAsProvisionedProduct", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the import of {stack_id} to be accepted, got {status} with \
             {imported}"
        );
        let detail = &imported["RecordDetail"];
        assert_eq!(
            detail["ProvisionedProductName"].as_str(),
            Some(row.label),
            "case {case:?}: expected the record to name {}, got {detail}",
            row.label
        );
        assert_eq!(
            detail["RecordType"].as_str(),
            Some(RECORD_TYPE_IMPORT),
            "case {case:?}: expected the record type {RECORD_TYPE_IMPORT}, got {detail}"
        );
        assert_eq!(
            detail["ProvisionedProductType"].as_str(),
            Some(CFN_STACK),
            "case {case:?}: expected the provisioned product type {CFN_STACK}, got {detail}"
        );
        assert_eq!(
            detail["Status"].as_str(),
            Some(RECORD_STATUS_CREATED),
            "case {case:?}: expected the record status {RECORD_STATUS_CREATED}, got {detail}"
        );
        let record_id = detail["RecordId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no RecordId in {imported}"))
            .to_string();

        // "If multiple requests differ only by the idempotency token, the same response is
        // returned for each repeated request": the repeat replays the record rather than
        // importing the stack a second time.
        let (status, replayed) = call(&router, "ImportAsProvisionedProduct", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the repeated import to replay, got {status} with {replayed}"
        );
        assert_eq!(
            replayed["RecordDetail"]["RecordId"].as_str(),
            Some(record_id.as_str()),
            "case {case:?}: expected the repeat to replay {record_id}, got {replayed}"
        );

        provisioned_product_settles_to(&router, case, row.label, AVAILABLE).await;

        // What the provisioned product is BACKED BY, read back through this service's own
        // read of it: the stack the import adopted, which is CloudFormation's own handle for
        // it rather than anything this call composed.
        let (status, outputs) = call(
            &router,
            "GetProvisionedProductOutputs",
            &json!({"ProvisionedProductName": row.label}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the outputs of {}, got {status} with {outputs}",
            row.label
        );
        let stack_output = outputs["Outputs"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no Outputs in {outputs}"))
            .iter()
            .find(|output| output["OutputKey"].as_str() == Some(STACK_ARN_OUTPUT))
            .unwrap_or_else(|| panic!("case {case:?}: no {STACK_ARN_OUTPUT} in {outputs}"));
        assert_eq!(
            stack_output["OutputValue"].as_str(),
            Some(stack_id.as_str()),
            "case {case:?}: expected the imported stack {stack_id} to be the deployment, got \
             {stack_output}"
        );

        // The termination: what it does to the stack behind the provisioned product is what
        // `RetainPhysicalResources` asks for.
        let (status, terminated) = call(
            &router,
            "TerminateProvisionedProduct",
            &json!({
                "ProvisionedProductName": row.label,
                "TerminateToken": format!("{}-terminate", row.label),
                "RetainPhysicalResources": row.retain_physical_resources,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the termination of {} to be accepted, got {status} with \
             {terminated}",
            row.label
        );

        if row.retain_physical_resources {
            // "Service Catalog stops managing the specified provisioned product without
            // deleting the underlying resources": the stack is left exactly where it was, and
            // every parameter it created still resolves.
            assert_eq!(
                stack_status(&router, &stack_id).await.as_deref(),
                Some(CREATE_COMPLETE),
                "case {case:?}: expected the retained stack {stack_id} to be left standing"
            );
            let (resolved, invalid) = parameters_resolved(&router, case, row.parameters).await;
            assert_eq!(
                resolved.len(),
                row.parameters.len(),
                "case {case:?}: expected the retained parameters {:?} to keep resolving, got \
                 Parameters {resolved:?} and InvalidParameters {invalid:?}",
                row.parameters
            );
            continue;
        }

        // The termination tore the imported stack down, so CloudFormation reports it
        // deleted...
        stack_settles_to(&router, case, &stack_id, DELETE_COMPLETE).await;
        // ...and the parameters that stack created are gone from Parameter Store: a name
        // Systems Manager no longer holds is reported among the unresolvable ones rather
        // than served as an existing parameter.
        parameters_stop_resolving(&router, case, row.parameters).await;
    }
}

/// Every resolution an import makes, and what it is refused with when that resolution
/// fails.
#[tokio::test]
async fn an_import_is_refused_for_what_it_cannot_govern() {
    let case = "the import's resolutions";
    let router = emulator_with_automation_and_launch_services();
    create_template_bucket(&router).await;

    let label = "sc-import-refusals";
    let template = template_with(case, &["sim-import-refusals"]);
    stage_template(&router, label, &template).await;
    let product_id = create_product_with_info(
        &router,
        label,
        CFN_PRODUCT,
        &json!({"LoadTemplateFromURL": staged_template_url(label)}),
        &format!("{label}-product"),
    )
    .await;
    let artifact_id = first_provisioning_artifact_id(&router, &product_id).await;
    let portfolio_id = create_portfolio(&router, label, "acme", &[], &format!("{label}-pf")).await;
    seed_launch_path(&router, &product_id, &portfolio_id).await;
    let stack_id = create_stack(&router, case, &format!("{label}-stack"), &template).await;

    /// One import request, as a row of the table below sends it.
    fn import(
        product_id: &str,
        artifact_id: &str,
        name: &str,
        physical_id: &str,
        token: &str,
    ) -> Value {
        json!({
            "ProductId": product_id,
            "ProvisioningArtifactId": artifact_id,
            "ProvisionedProductName": name,
            "PhysicalId": physical_id,
            "IdempotencyToken": token,
        })
    }

    // A product this catalog does not hold: the import resolves the product first, so
    // nothing about the stack is asked.
    let unknown_product = "prod-notacatalogue1";
    let (status, refused) = call(
        &router,
        "ImportAsProvisionedProduct",
        &import(
            unknown_product,
            &artifact_id,
            "sc-import-unknown-product",
            &stack_id,
            "t-unknown-product",
        ),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "ResourceNotFoundException"),
        "case {case:?}: expected an unknown product to be refused as not found, got {status} \
         with {refused}"
    );
    assert_eq!(
        message(&refused),
        format!("Product {unknown_product} not found."),
        "case {case:?}: expected the product lookup's own sentence, got {refused}"
    );

    // A version of no product of this catalog, addressed by its id.
    let unknown_artifact = "pa-notaversion12";
    let (status, refused) = call(
        &router,
        "ImportAsProvisionedProduct",
        &import(
            &product_id,
            unknown_artifact,
            "sc-import-unknown-version",
            &stack_id,
            "t-unknown-version",
        ),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "ResourceNotFoundException"),
        "case {case:?}: expected an unknown version to be refused as not found, got {status} \
         with {refused}"
    );
    assert_eq!(
        message(&refused),
        format!("ProvisioningArtifact not found for id: {unknown_artifact}"),
        "case {case:?}: expected the version lookup's own sentence, got {refused}"
    );

    // A stack CloudFormation does not hold: the import has no deployment to govern, so it
    // reports the stack lookup that failed rather than minting a provisioned product
    // nothing stands behind.
    let unknown_stack =
        format!("arn:aws:cloudformation:{DEFAULT_REGION}:000000000000:stack/nothing/0");
    let (status, refused) = call(
        &router,
        "ImportAsProvisionedProduct",
        &import(
            &product_id,
            &artifact_id,
            "sc-import-unknown-stack",
            &unknown_stack,
            "t-unknown-stack",
        ),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "ResourceNotFoundException"),
        "case {case:?}: expected an unheld stack to be refused as not found, got {status} with \
         {refused}"
    );
    assert_eq!(
        message(&refused),
        format!("No stack named {unknown_stack} exists."),
        "case {case:?}: expected the stack lookup's own sentence, got {refused}"
    );

    // The import that succeeds, which the two duplicate rows below are weighed against.
    let (status, imported) = call(
        &router,
        "ImportAsProvisionedProduct",
        &import(&product_id, &artifact_id, label, &stack_id, "t-import"),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the import of {stack_id} to be accepted, got {status} with \
         {imported}"
    );
    let provisioned_product_id = imported["RecordDetail"]["ProvisionedProductId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no ProvisionedProductId in {imported}"))
        .to_string();

    // `ProvisionedProductName` "must be unique for the Amazon Web Services account".
    let (status, refused) = call(
        &router,
        "ImportAsProvisionedProduct",
        &import(&product_id, &artifact_id, label, &stack_id, "t-same-name"),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "DuplicateResourceException"),
        "case {case:?}: expected a name this account holds to be refused as a duplicate, got \
         {status} with {refused}"
    );
    assert_eq!(
        message(&refused),
        format!("A provisioned product with the name {label} already exists."),
        "case {case:?}: expected the name collision's own sentence, got {refused}"
    );

    // One stack stands behind ONE provisioned product: importing it again under another
    // name would leave two provisioned products governing one deployment. The resource the
    // request named is already ASSOCIATED WITH SERVICE CATALOG, which is what the request
    // got wrong about it; the refusal names that resource and nothing of this service's own.
    let (status, refused) = call(
        &router,
        "ImportAsProvisionedProduct",
        &import(
            &product_id,
            &artifact_id,
            "sc-import-again",
            &stack_id,
            "t-same-stack",
        ),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "InvalidParametersException"),
        "case {case:?}: expected a stack already governed to be refused about the resource it \
         names, got {status} with {refused}"
    );
    assert_eq!(
        message(&refused),
        format!(
            "Resource with physical id {stack_id} has already been associated with Service \
             Catalog."
        ),
        "case {case:?}: expected the already-associated sentence, got {refused}"
    );
    assert!(
        !message(&refused).contains(&provisioned_product_id),
        "case {case:?}: expected the refusal to name no provisioned product of this service's \
         own, got {refused}"
    );

    // A stack in a status an import cannot be performed from — one that has been deleted is
    // not a deployment anything can govern. Its own declarations name parameters of their
    // own: Parameter Store holds one parameter per name, so two stacks of one account cannot
    // both declare the same one.
    let gone_template = template_with(case, &["sim-import-refusals-gone"]);
    let gone = create_stack(&router, case, &format!("{label}-gone"), &gone_template).await;
    let (status, deleted) = cloudformation(&router, "DeleteStack", &[("StackName", &gone)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the stack {gone} to be deleted, got {status} with {deleted}"
    );
    stack_settles_to(&router, case, &gone, DELETE_COMPLETE).await;
    let (status, refused) = call(
        &router,
        "ImportAsProvisionedProduct",
        &import(
            &product_id,
            &artifact_id,
            "sc-import-deleted-stack",
            &gone,
            "t-deleted-stack",
        ),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "InvalidStateException"),
        "case {case:?}: expected a deleted stack to be refused as an invalid state, got {status} \
         with {refused}"
    );
    let reported = message(&refused);
    assert!(
        reported.contains(&gone) && reported.contains(DELETE_COMPLETE),
        "case {case:?}: expected the refusal to name {gone} and its status {DELETE_COMPLETE}, got \
         {reported:?}"
    );
}

/// An importable status the stack did not reach by being created: a stack CHANGED since it
/// was created reports `UPDATE_COMPLETE`, which is one of the statuses an import is
/// performed from, so adopting it works exactly as adopting a freshly created one does.
#[tokio::test]
async fn a_stack_updated_since_its_creation_is_importable() {
    let case = "a stack in UPDATE_COMPLETE";
    let router = emulator_with_automation_and_launch_services();
    create_template_bucket(&router).await;

    let label = "sc-import-updated";
    let parameter = "sim-import-updated";
    let created = template_with(case, &[parameter]);
    // The change: the same parameter under a second name, which the update adds.
    let changed = template_with(case, &[parameter, "/sim/import/updated-second"]);
    stage_template(&router, label, &changed).await;
    let product_id = create_product_with_info(
        &router,
        label,
        CFN_PRODUCT,
        &json!({"LoadTemplateFromURL": staged_template_url(label)}),
        &format!("{label}-product"),
    )
    .await;
    let artifact_id = first_provisioning_artifact_id(&router, &product_id).await;
    let portfolio_id = create_portfolio(&router, label, "acme", &[], &format!("{label}-pf")).await;
    seed_launch_path(&router, &product_id, &portfolio_id).await;

    let stack_id = create_stack(&router, case, &format!("{label}-stack"), &created).await;
    let (status, updated) = cloudformation(
        &router,
        "UpdateStack",
        &[("StackName", &stack_id), ("TemplateBody", &changed)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the stack {stack_id} to be updated, got {status} with {updated}"
    );
    stack_settles_to(&router, case, &stack_id, UPDATE_COMPLETE).await;

    let (status, imported) = call(
        &router,
        "ImportAsProvisionedProduct",
        &json!({
            "ProductId": product_id,
            "ProvisioningArtifactId": artifact_id,
            "ProvisionedProductName": label,
            "PhysicalId": stack_id,
            "IdempotencyToken": format!("{label}-import"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected a stack in {UPDATE_COMPLETE} to be importable, got {status} with \
         {imported}"
    );
    provisioned_product_settles_to(&router, case, label, AVAILABLE).await;

    // ...and terminating it removes the stack the update left, with both of the parameters
    // it then declared.
    let (status, terminated) = call(
        &router,
        "TerminateProvisionedProduct",
        &json!({
            "ProvisionedProductName": label,
            "TerminateToken": format!("{label}-terminate"),
            "RetainPhysicalResources": false,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the termination to be accepted, got {status} with {terminated}"
    );
    stack_settles_to(&router, case, &stack_id, DELETE_COMPLETE).await;
    parameters_stop_resolving(&router, case, &[parameter, "/sim/import/updated-second"]).await;
}

/// A resource this account already governs is refused about the RESOURCE THE REQUEST NAMED:
/// the sentence is fixed text reporting that the resource is already associated with
/// Service Catalog, and its one variable part is the `PhysicalId` the request carried,
/// taken verbatim — whichever handle of the stack that value is, and whichever handle the
/// import that governs it named it by. Which provisioned product governs the resource is
/// this service's own bookkeeping and is not part of the refusal.
#[tokio::test]
async fn a_resource_already_governed_is_refused_about_the_resource_the_request_named() {
    // The rows differ along the FORM of the `PhysicalId` the refused request names the
    // already-governed stack by — the id CloudFormation minted for it (the handle
    // `PhysicalId` "only currently supports", an ARN) and the name it holds it under, which
    // addresses the same stack — so the sentence is held to the request's own value rather
    // than to any handle this service resolved.
    let case = "a resource already under Service Catalog management";
    let router = emulator_with_automation_and_launch_services();
    create_template_bucket(&router).await;

    for (row, by_name) in [false, true].into_iter().enumerate() {
        let label = format!("sc-import-governed-{row}");
        let template = template_with(case, &[&format!("sim-import-governed-{row}")]);
        stage_template(&router, &label, &template).await;
        let product_id = create_product_with_info(
            &router,
            &label,
            CFN_PRODUCT,
            &json!({"LoadTemplateFromURL": staged_template_url(&label)}),
            &format!("{label}-product"),
        )
        .await;
        let artifact_id = first_provisioning_artifact_id(&router, &product_id).await;
        let portfolio_id =
            create_portfolio(&router, &label, "acme", &[], &format!("{label}-pf")).await;
        seed_launch_path(&router, &product_id, &portfolio_id).await;

        // The stack, adopted once by its minted id: from here on this account governs it.
        let stack_name = format!("{label}-stack");
        let stack_id = create_stack(&router, case, &stack_name, &template).await;
        let (status, imported) = call(
            &router,
            "ImportAsProvisionedProduct",
            &json!({
                "ProductId": product_id,
                "ProvisioningArtifactId": artifact_id,
                "ProvisionedProductName": label,
                "PhysicalId": stack_id,
                "IdempotencyToken": format!("{label}-import"),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?} row {row}: expected the import of {stack_id} to be accepted, got \
             {status} with {imported}"
        );
        let provisioned_product_id = imported["RecordDetail"]["ProvisionedProductId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?} row {row}: no ProvisionedProductId in {imported}")
            })
            .to_string();

        // The second import of that same stack, named by this row's handle of it.
        let physical_id = match by_name {
            true => stack_name.clone(),
            false => stack_id.clone(),
        };
        let (status, refused) = call(
            &router,
            "ImportAsProvisionedProduct",
            &json!({
                "ProductId": product_id,
                "ProvisioningArtifactId": artifact_id,
                "ProvisionedProductName": format!("{label}-again"),
                "PhysicalId": physical_id,
                "IdempotencyToken": format!("{label}-import-again"),
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "InvalidParametersException"),
            "case {case:?} row {row}: expected the second import of {physical_id} to be refused \
             about the resource it names, got {status} with {refused}"
        );
        assert_eq!(
            message(&refused),
            format!(
                "Resource with physical id {physical_id} has already been associated with \
                 Service Catalog."
            ),
            "case {case:?} row {row}: expected the already-associated sentence to name the \
             request's own PhysicalId, got {refused}"
        );
        assert!(
            !message(&refused).contains(&provisioned_product_id),
            "case {case:?} row {row}: expected the refusal to name no provisioned product of \
             this service's own, got {refused}"
        );
    }
}

/// The record of an import reports the stack it ADOPTED as that request's output, and
/// keeps reporting it once the provisioned product and the stack are gone: what a request
/// produced is what it did to the DEPLOYMENT it was performed on, which the record itself
/// holds — the stack under [`STACK_ARN_OUTPUT`], described by
/// [`STACK_ARN_OUTPUT_DESCRIPTION`], ahead of the outputs the stack's own template
/// declares. The record of the TERMINATION of that provisioned product reports the same
/// deployment, which is what that request was performed on.
#[tokio::test]
async fn the_record_of_an_import_reports_the_adopted_stack_as_its_output() {
    // Rows differ along how the request NAMES the stack (by the name CloudFormation holds
    // it under, by the id it minted for it) and along how many outputs that stack's own
    // template declares (none, one, two), so neither the entry nor its position is read
    // off one shape of stack.
    let rows: [(&str, bool, &[&str]); 3] = [
        ("named by its stack name, no template output", true, &[]),
        (
            "named by its stack id, one template output",
            false,
            &["sim-import-record-one"],
        ),
        (
            "named by its stack name, two template outputs",
            true,
            &["sim-import-record-two", "/sim/import/record-nested"],
        ),
    ];

    for (row, (case, by_name, parameters)) in rows.iter().enumerate() {
        let case = *case;
        let label = format!("sc-import-record-{row}");
        let router = emulator_with_automation_and_launch_services();
        create_template_bucket(&router).await;

        let template = template_with(case, parameters);
        stage_template(&router, &label, &template).await;
        let product_id = create_product_with_info(
            &router,
            &label,
            CFN_PRODUCT,
            &json!({"LoadTemplateFromURL": staged_template_url(&label)}),
            &format!("{label}-product"),
        )
        .await;
        let artifact_id = first_provisioning_artifact_id(&router, &product_id).await;
        let portfolio_id =
            create_portfolio(&router, &label, "acme", &[], &format!("{label}-pf")).await;
        seed_launch_path(&router, &product_id, &portfolio_id).await;

        let stack_name = format!("{label}-stack");
        let stack_id = create_stack(&router, case, &stack_name, &template).await;
        let physical_id = match by_name {
            true => stack_name.clone(),
            false => stack_id.clone(),
        };
        let (status, imported) = call(
            &router,
            "ImportAsProvisionedProduct",
            &json!({
                "ProductId": product_id,
                "ProvisioningArtifactId": artifact_id,
                "ProvisionedProductName": label,
                "PhysicalId": physical_id,
                "IdempotencyToken": format!("{label}-import"),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the import of {physical_id} to be accepted, got {status} \
             with {imported}"
        );
        let record_id = imported["RecordDetail"]["RecordId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no RecordId in {imported}"))
            .to_string();

        // The import's completion is owed by the clock, and the outputs of a request are
        // reported once that request has succeeded: the read waits for the CONDITION — the
        // record reporting the terminal status — rather than for any span.
        let started = std::time::Instant::now();
        let described = loop {
            let (status, described) =
                call(&router, "DescribeRecord", &json!({"Id": record_id})).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the import record to be described, got {status} with \
                 {described}"
            );
            let reported = described["RecordDetail"]["Status"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no record Status in {described}"))
                .to_string();
            if reported == RECORD_STATUS_SUCCEEDED {
                break described;
            }
            assert!(
                started.elapsed() < POLL_DEADLINE,
                "case {case:?}: expected the import record to reach {RECORD_STATUS_SUCCEEDED}, \
                 last reported {reported:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        };

        let outputs = described["RecordOutputs"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no RecordOutputs in {described}"))
            .clone();
        let stack_output = outputs
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: no first RecordOutput in {described}"));
        assert_eq!(
            stack_output["OutputKey"].as_str(),
            Some(STACK_ARN_OUTPUT),
            "case {case:?}: expected the adopted stack to be reported first, got {described}"
        );
        assert_eq!(
            stack_output["OutputValue"].as_str(),
            Some(stack_id.as_str()),
            "case {case:?}: expected the stack {stack_id} the import adopted, got {stack_output}"
        );
        assert_eq!(
            stack_output["Description"].as_str(),
            Some(STACK_ARN_OUTPUT_DESCRIPTION),
            "case {case:?}: unexpected description of the adopted stack, got {stack_output}"
        );
        // The outputs the stack's own template declares follow the stack itself, so the
        // record reports one entry per declared output beside it.
        assert_eq!(
            outputs.len(),
            parameters.len() + 1,
            "case {case:?}: expected the adopted stack beside its {} template outputs, got \
             {described}",
            parameters.len()
        );

        // A record OUTLIVES the provisioned product it is about — "this operation does not
        // delete any records associated with the provisioned product" — so what the import
        // PRODUCED is still reported once the provisioned product is gone, whether the
        // termination left the underlying resources standing or tore them down.
        let retain = row % 2 == 0;
        let (status, terminated) = call(
            &router,
            "TerminateProvisionedProduct",
            &json!({
                "ProvisionedProductName": label,
                "TerminateToken": format!("{label}-terminate"),
                "RetainPhysicalResources": retain,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the termination to be accepted, got {status} with \
             {terminated}"
        );
        let termination_record_id = terminated["RecordDetail"]["RecordId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no RecordId in {terminated}"))
            .to_string();
        let started = std::time::Instant::now();
        loop {
            let (status, read) = call(
                &router,
                "DescribeProvisionedProduct",
                &json!({"Name": label}),
            )
            .await;
            if status == 400 {
                break;
            }
            assert!(
                started.elapsed() < POLL_DEADLINE,
                "case {case:?}: expected the terminated provisioned product to stop existing, \
                 last read {read}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }

        let (status, after) = call(&router, "DescribeRecord", &json!({"Id": record_id})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the import record to outlive the provisioned product, got \
             {status} with {after}"
        );
        let after_outputs = after["RecordOutputs"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no RecordOutputs in {after}"));
        let stack_output = after_outputs.first().unwrap_or_else(|| {
            panic!("case {case:?}: no RecordOutput after the termination in {after}")
        });
        assert_eq!(
            (
                stack_output["OutputKey"].as_str(),
                stack_output["OutputValue"].as_str(),
                stack_output["Description"].as_str(),
            ),
            (
                Some(STACK_ARN_OUTPUT),
                Some(stack_id.as_str()),
                Some(STACK_ARN_OUTPUT_DESCRIPTION),
            ),
            "case {case:?}: expected the record to keep reporting the stack it adopted, got \
             {after}"
        );

        // The record of the TERMINATION reports the deployment that request was performed
        // on as well: what a request did to the deployment is what its record reports,
        // whatever became of the deployment afterwards.
        let (status, terminated_record) = call(
            &router,
            "DescribeRecord",
            &json!({"Id": termination_record_id}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the termination record to be described, got {status} with \
             {terminated_record}"
        );
        let torn_down = terminated_record["RecordOutputs"]
            .as_array()
            .and_then(|outputs| outputs.first())
            .unwrap_or_else(|| {
                panic!("case {case:?}: no RecordOutput on the termination's record in \
                        {terminated_record}")
            });
        assert_eq!(
            (
                torn_down["OutputKey"].as_str(),
                torn_down["OutputValue"].as_str(),
                torn_down["Description"].as_str(),
            ),
            (
                Some(STACK_ARN_OUTPUT),
                Some(stack_id.as_str()),
                Some(STACK_ARN_OUTPUT_DESCRIPTION),
            ),
            "case {case:?}: expected the termination's record to report the stack it was \
             performed on, got {terminated_record}"
        );
    }
}
