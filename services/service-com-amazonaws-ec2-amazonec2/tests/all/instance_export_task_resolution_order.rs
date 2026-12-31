// SPDX-License-Identifier: CC0-1.0

//! WHICH fault `CreateInstanceExportTask` reports first, end to end over the ec2Query wire.
//!
//! RULE: EC2 resolves the resource a request is OF before it answers for the request's own
//! parameter values, so a request that both names an instance this account holds none of and
//! carries a value outside a modelled catalog is refused for the INSTANCE. `InstanceId`,
//! `TargetEnvironment` and `ExportToS3Task` are all `@required`
//! (`smithy_query(query="operation",operation="CreateInstanceExportTask")`) and the operation
//! models no errors at all, so the code and the sentence are the recorded ones: EC2's
//! `InvalidParameter`, stating that the instance id provided does not exist and what the
//! caller is to do about it, with the id echoed from the request.
//!
//! Answering the nested constraint first tells a client the wrong thing is wrong: it fixes the
//! container format, retries, and is refused again for the instance it never corrected.
//!
//! Once the instance DOES resolve, the constraint is what the request is refused for — which is
//! the other half of the rule, and what keeps this from being "the instance decides
//! everything".
//!
//! The rows span what the rule generalises over: WHICH nested member carries the value outside
//! its catalog (the container format, the target environment, both at once), whether the
//! request carries one at all, and whether the instance the request names resolves.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code};
use super::wire::{param, Param};

/// The Region the instance of this suite runs in, and the Region every call is signed for.
const REGION: &str = "us-west-2";

/// An AMI id of the right FORM for the launch that seeds the instance: which image the
/// instance came from has nothing to do with the refusals under test.
const AMI: &str = "ami-0123456789abcdef0";

/// An instance id of the FORM EC2 issues that this account holds no instance for.
const ABSENT_INSTANCE: &str = "i-0000000000deadbee";

/// EC2's code for a parameter this operation cannot accept, which is how the VM export surface
/// reports an instance id that resolves to nothing.
const INVALID_PARAMETER: &str = "InvalidParameter";

/// The code the framework's constraint walk answers a value outside a declared value set with.
const BOUNDARY_ENUM_VIOLATION: &str = "InvalidParameterValue";

/// One call through the shared harness.
async fn api(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// The sentence EC2 words for an instance id this account holds no instance for, with `id`
/// echoed from the request.
fn absent_instance_sentence(id: &str) -> String {
    format!("The instance ID provided ({id}) does not exist. Please make sure the ID is correct.")
}

/// Launch one instance in `REGION` and answer its id.
async fn launch(router: &MultiServiceRouter) -> String {
    let (status, body) = api(
        router,
        "RunInstances",
        &[
            param("ImageId", AMI),
            param("MinCount", "1"),
            param("MaxCount", "1"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "the launch that seeds the instance must be served, got {status} with {body}"
    );
    element(&body, "instanceId").unwrap_or_else(|| panic!("expected an instanceId in {body}"))
}

/// Which instance a row names.
#[derive(Clone, Copy)]
enum Instance {
    /// An id of the right form the account holds no instance for.
    Absent,
    /// The instance this suite launched.
    Running,
}

/// One row: the nested values the request carries, which instance it names, and the refusal it
/// earns.
struct Row {
    case: &'static str,
    /// The `ExportToS3.ContainerFormat` field, when the row carries one.
    container_format: Option<&'static str>,
    /// The `TargetEnvironment` field.
    target_environment: &'static str,
    instance: Instance,
    /// The code the call must be refused with.
    code: &'static str,
}

/// The rows the rule is asserted over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            // The recorded case: a container format outside `[ova]` beside an instance id the
            // account holds nothing for.
            case: "a container format outside its catalog, and an absent instance",
            container_format: Some("OVA"),
            target_environment: "vmware",
            instance: Instance::Absent,
            code: INVALID_PARAMETER,
        },
        Row {
            case: "a target environment outside its catalog, and an absent instance",
            container_format: None,
            target_environment: "VMWARE",
            instance: Instance::Absent,
            code: INVALID_PARAMETER,
        },
        Row {
            case: "both nested values outside their catalogs, and an absent instance",
            container_format: Some("OVA"),
            target_environment: "CITRIX",
            instance: Instance::Absent,
            code: INVALID_PARAMETER,
        },
        Row {
            case: "every value inside its catalog, and an absent instance",
            container_format: Some("ova"),
            target_environment: "vmware",
            instance: Instance::Absent,
            code: INVALID_PARAMETER,
        },
        Row {
            case: "no container format at all, and an absent instance",
            container_format: None,
            target_environment: "microsoft",
            instance: Instance::Absent,
            code: INVALID_PARAMETER,
        },
        Row {
            // The other half: the instance resolves, so the nested constraint is what is left
            // to answer for.
            case: "a container format outside its catalog, and a running instance",
            container_format: Some("OVA"),
            target_environment: "vmware",
            instance: Instance::Running,
            code: BOUNDARY_ENUM_VIOLATION,
        },
        Row {
            case: "a target environment outside its catalog, and a running instance",
            container_format: None,
            target_environment: "VMWARE",
            instance: Instance::Running,
            code: BOUNDARY_ENUM_VIOLATION,
        },
    ]
}

/// The instance a request names is resolved before the request's own parameter values are
/// judged — and judged once it resolves.
#[tokio::test]
async fn the_instance_an_export_names_is_resolved_before_its_nested_values() {
    let (router, _engine) = super::ec2_query::emulator();
    let running = launch(&router).await;

    for row in rows() {
        let case = row.case;
        let instance_id = match row.instance {
            Instance::Absent => ABSENT_INSTANCE.to_string(),
            Instance::Running => running.clone(),
        };
        let mut params = vec![
            param("InstanceId", &instance_id),
            param("TargetEnvironment", row.target_environment),
            param("ExportToS3.S3Bucket", "exports"),
            param("ExportToS3.DiskImageFormat", "vmdk"),
        ];
        if let Some(container_format) = row.container_format {
            params.push(param("ExportToS3.ContainerFormat", container_format));
        }

        let (status, body) = api(&router, "CreateInstanceExportTask", &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the call to be refused, got {status} with {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, row.code,
            "case {case:?}: expected the code {:?}, got {code:?} in {body}",
            row.code
        );
        let message = element(&body, "Message").unwrap_or_default();
        match row.code {
            INVALID_PARAMETER => assert_eq!(
                message,
                absent_instance_sentence(&instance_id),
                "case {case:?}: expected the sentence EC2 words for an absent instance, got \
                 {message:?}"
            ),
            // The constraint report names the member at fault rather than the instance: a
            // client that reaches this one has an instance and a value to fix.
            _ => assert!(
                !message.contains(&instance_id),
                "case {case:?}: a constraint report names the member, not the instance, got \
                 {message:?}"
            ),
        }
    }
}
