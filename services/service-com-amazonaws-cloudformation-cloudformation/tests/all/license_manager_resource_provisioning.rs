// SPDX-License-Identifier: CC0-1.0

//! AWS License Manager's three resource types a stack declares, end to end: the license
//! configuration, the license and the grant exist in THAT service under the identifier it
//! minted, the values each type publishes are the ones that service reported, a changed
//! declaration reaches the configuration where it stands, deleting the stack takes the
//! resources away — and a declaration that service refuses fails the RESOURCE and rolls the
//! stack back rather than being refused at submit.
//!
//! RULE: a resource type AWS publishes is one a template may declare, and a declaration of it is
//! DEPLOYED by calling the service that owns the type — so `Ref` resolves to the handle that
//! service reports for the resource, `Fn::GetAtt` carries what that service reported, and a
//! refusal of the owning create is the resource provider's own failure on the resource, never
//! the `Template format error: Unrecognized resource types` refusal a type CloudFormation does
//! not know is answered with.
//!
//! The deploy rows differ along what the rule generalises over: which of the three types the
//! stack declares, how the resource is configured (the dimension a configuration counts by, how
//! many entitlements a license carries, how many operations a grant allows), how many tags the
//! declaration gives the resource, and which published return value the output reads.
//!
//! Everything goes over the wire each service speaks through the router this suite builds — the
//! CloudFormation calls over its awsQuery wire, the AWS License Manager calls over that
//! service's own `awsJson1_1` wire — so what is asserted is what a client that deploys the
//! template and then calls AWS License Manager observes.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, failed_resource_reason, member, physical_resource_id, quoted_and_class,
    settled_stack, settled_stack_status, stack_event_reasons, xml_text, REGION,
};
use crate::stack_lifecycle::output_value;

/// The three resource types under test.
const LICENSE_CONFIGURATION: &str = "AWS::LicenseManager::LicenseConfiguration";
const LICENSE: &str = "AWS::LicenseManager::License";
const GRANT: &str = "AWS::LicenseManager::Grant";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which is what the defect this suite pins answered for a type AWS publishes — so no row of any
/// table here may ever see it.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// That service's signing name, which is also its ARN namespace and its endpoint prefix (that
/// model's `sigv4Name` / `awsService.arnNamespace`).
const LICENSE_MANAGER: &str = "license-manager";

/// The `X-Amz-Target` prefix that service's operations are named under (its own service shape,
/// `AWSLicenseManager`).
const TARGET_PREFIX: &str = "AWSLicenseManager";

/// The `HandlerErrorCode` class a provider files a refused REQUEST under, which is what the
/// owning create's `InvalidParameterValueException` is reported as.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The account another account's principal ARN names, for the grant rows: a grant shares a
/// license with a principal that is not the emulator's own account.
const GRANTEE_ACCOUNT: &str = "arn:aws:iam::111122223333:root";

/// The `Issuer` every license row declares, and the window it is valid in. `Validity` is a
/// `DatetimeRange` of ISO-8601 instants, and the window is fixed text rather than a reading of
/// the clock, so no row of this suite depends on how fast the host runs.
const ISSUER_NAME: &str = "sim2real-publisher";
const VALID_FROM: &str = "2026-01-01T00:00:00Z";
const VALID_UNTIL: &str = "2027-01-01T00:00:00Z";

/// CloudFormation, and AWS License Manager, which OWNS the declared types — on ONE engine, as
/// `core/router/src/lib.rs` mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_licensemanager_awslicensemanager::EmulatedService::new(engine),
    );
    router
}

/// One AWS License Manager call over the `awsJson1_1` wire its model declares.
async fn license_manager(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let host = format!("{LICENSE_MANAGER}.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{LICENSE_MANAGER}/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed AWS License Manager request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Submit `template` as `stack_name` and answer the `CreateStack` body: a type AWS publishes is
/// ADMITTED, so this never sees the template-format refusal — which is exactly the defect this
/// suite pins.
async fn submitted(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = create_stack(router, stack_name, template, &[]).await;
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected a type Amazon Web Services publishes to be recognised, got {body}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    body
}

/// The `Entitlements` entry a license declares, as the template writes it.
fn entitlement(name: &str, unit: &str, max_count: Option<i64>) -> Value {
    let mut entry = json!({ "Name": name, "Unit": unit });
    if let Some(count) = max_count {
        entry["MaxCount"] = json!(count);
        entry["AllowCheckIn"] = json!(true);
    }
    entry
}

/// The `Properties` of one declared license, which every license row and every grant row shares
/// the shape of.
fn license_properties(name: &str, entitlements: Value) -> Value {
    json!({
        "LicenseName": name,
        "ProductName": "sim2real-product",
        "ProductSKU": "sim2real-sku",
        "Issuer": { "Name": ISSUER_NAME },
        "HomeRegion": REGION,
        "Validity": { "Begin": VALID_FROM, "End": VALID_UNTIL },
        "Entitlements": entitlements,
        "Beneficiary": GRANTEE_ACCOUNT,
        "ConsumptionConfiguration": {
            "RenewType": "None",
            "ProvisionalConfiguration": { "MaxTimeToLiveInMinutes": 60 },
        },
    })
}

/// One row of the deploy table: what the stack declares and what the owning service must then
/// report for it.
struct Deploy {
    case: &'static str,
    resource_type: &'static str,
    /// The declared properties, less the name the row's own identity carries.
    properties: Value,
}

/// The `Fn::GetAtt` attributes one type publishes, which the deploy table reads one output per.
///
/// Source: each type's own "Return values" section, read against the members that service's own
/// read of the resource reports — the identity it minted beside the read-only values it decided
/// for the resource.
fn published_attributes(resource_type: &str) -> &'static [&'static str] {
    match resource_type {
        LICENSE_CONFIGURATION => &[
            "LicenseConfigurationArn",
            "LicenseConfigurationId",
            "OwnerAccountId",
            "Status",
        ],
        LICENSE => &["LicenseArn", "Version"],
        _ => &["GrantArn", "Version"],
    }
}

fn deploy_rows() -> Vec<Deploy> {
    vec![
        Deploy {
            case: "a license configuration counting instances, with a hard limit and two tags",
            resource_type: LICENSE_CONFIGURATION,
            properties: json!({
                "Name": "seats-by-instance",
                "Description": "declared by a template",
                "LicenseCountingType": "Instance",
                "LicenseCount": 20,
                "LicenseCountHardLimit": true,
                "Tags": [
                    { "Key": "owner", "Value": "estate" },
                    { "Key": "tier", "Value": "prod" },
                ],
            }),
        },
        Deploy {
            case: "a license configuration counting vCPUs, with a rule and no tag at all",
            resource_type: LICENSE_CONFIGURATION,
            properties: json!({
                "Name": "seats-by-vcpu",
                "LicenseCountingType": "vCPU",
                "LicenseCount": 8,
                "LicenseRules": ["#minimumVcpus=2"],
                "DisassociateWhenNotFound": true,
            }),
        },
        Deploy {
            case: "a license carrying one counted entitlement",
            resource_type: LICENSE,
            properties: Value::Null,
        },
        Deploy {
            case: "a license carrying two entitlements, one of them unbounded",
            resource_type: LICENSE,
            properties: Value::Null,
        },
    ]
}

/// The entitlement list a license row declares: the row index decides how many, which is what
/// the rule generalises over.
fn row_entitlements(row_index: usize) -> Value {
    if row_index.is_multiple_of(2) {
        json!([entitlement("seats", "Count", Some(10))])
    } else {
        json!([
            entitlement("seats", "Count", Some(10)),
            entitlement("support", "None", None),
        ])
    }
}

/// One declared resource as the `Resources` entry a template carries it as.
fn declaration(row: &Deploy, row_index: usize) -> Value {
    let properties = if row.resource_type == LICENSE {
        license_properties(
            &format!("sim2real-license-{row_index}"),
            row_entitlements(row_index),
        )
    } else {
        row.properties.clone()
    };
    json!({ "Type": row.resource_type, "Properties": properties })
}

/// That service's own read of ONE resource of any of the three types, by the identifier it
/// minted.
async fn read_back(
    router: &MultiServiceRouter,
    resource_type: &str,
    identifier: &str,
) -> (u16, Value) {
    let (operation, member_name) = read_call(resource_type);
    license_manager(router, operation, &json!({ member_name: identifier })).await
}

/// The read of one type and the member it addresses a resource by.
fn read_call(resource_type: &str) -> (&'static str, &'static str) {
    match resource_type {
        LICENSE_CONFIGURATION => ("GetLicenseConfiguration", "LicenseConfigurationArn"),
        LICENSE => ("GetLicense", "LicenseArn"),
        _ => ("GetGrant", "GrantArn"),
    }
}

/// The record one read answers, which the two VERSIONED types report inside a member of their
/// own and a license configuration reports at the top level.
fn record(resource_type: &str, read: &Value) -> Value {
    match resource_type {
        LICENSE => read.get("License").cloned().unwrap_or(Value::Null),
        GRANT => read.get("Grant").cloned().unwrap_or(Value::Null),
        _ => read.clone(),
    }
}

/// The sentence a refusal carries, under either member spelling.
fn message(body: &Value) -> String {
    for member_name in ["message", "Message"] {
        if let Some(text) = body.get(member_name).and_then(Value::as_str) {
            return text.to_string();
        }
    }
    String::new()
}

/// RULE: a template declaring any `AWS::LicenseManager::*` type is admitted, the resource is
/// created in AWS License Manager itself, the stack publishes the identifier that service minted
/// as `Ref` and every value the type publishes as `Fn::GetAtt` is the one that service reports
/// for the resource, and `DeleteStack` takes the resource away.
#[tokio::test(flavor = "current_thread")]
async fn a_declared_license_manager_resource_is_created_read_back_and_deleted_in_that_service() {
    for (row_index, row) in deploy_rows().iter().enumerate() {
        let router = emulator();
        let case = row.case;
        let stack = format!("license-manager-deploy-{row_index}");
        let attributes = published_attributes(row.resource_type);
        let mut outputs = json!({ "Ref": { "Value": { "Ref": "R" } } });
        for attribute in attributes {
            outputs[*attribute] = json!({ "Value": { "Fn::GetAtt": ["R", attribute] } });
        }
        let template = json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": { "R": declaration(row, row_index) },
            "Outputs": outputs,
        })
        .to_string();

        submitted(&router, case, &stack, &template).await;
        let reached = settled_stack_status(case, &router, REGION, &stack).await;
        assert_eq!(
            reached,
            "CREATE_COMPLETE",
            "case {case:?}: expected the create to complete, got {reached} with failure reasons \
             {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );
        let described = settled_stack(case, &router, REGION, &stack).await;

        // `Ref` publishes the identifier that service minted, which is the handle its own read
        // of the resource takes.
        let published_ref = output_value(&described, "Ref").unwrap_or_default();
        assert!(
            published_ref.starts_with(&format!("arn:aws:{LICENSE_MANAGER}:")),
            "case {case:?}: expected Ref to publish the ARN that service minted, got \
             {published_ref:?}"
        );
        let (status, read) = read_back(&router, row.resource_type, &published_ref).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected AWS License Manager to hold {published_ref}, got {status} \
             with {read}"
        );
        let reported = record(row.resource_type, &read);
        let (_, identity_member) = read_call(row.resource_type);
        assert_eq!(
            reported.get(identity_member).and_then(Value::as_str),
            Some(published_ref.as_str()),
            "case {case:?}: expected the read to report {published_ref}, got {read}"
        );

        // ...and every value the type publishes is the one that service reports for the resource,
        // never a stand-in a naming rule computed.
        for attribute in attributes {
            let published = output_value(&described, attribute).unwrap_or_default();
            let answered = reported
                .get(*attribute)
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert_eq!(
                published, answered,
                "case {case:?}: expected Fn::GetAtt {attribute} to publish what that service \
                 reports, got {published:?} against {read}"
            );
            assert!(
                !published.is_empty(),
                "case {case:?}: expected a value for {attribute}, got none in {read}"
            );
        }

        // The resource's physical id IS that identifier, so a client reading the stack's
        // resources reaches the same resource.
        let recorded = physical_resource_id(&router, case, &stack, "R").await;
        assert_eq!(
            recorded, published_ref,
            "case {case:?}: expected the resource's physical id to be the identifier that service \
             minted, got {recorded:?}"
        );

        // Deleting the stack takes the resource away: a license configuration is REMOVED, while
        // a license is a record that survives its own delete and reports the deletion instead.
        let (delete_status, delete_body) =
            call(&router, "DeleteStack", &[member("StackName", &stack)]).await;
        assert_eq!(
            delete_status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {delete_status} with \
             {delete_body}"
        );
        let deleted = settled_stack(case, &router, REGION, &stack).await;
        let settled = xml_text(&deleted, "StackStatus").unwrap_or_default();
        assert!(
            settled.is_empty() || settled == "DELETE_COMPLETE",
            "case {case:?}: expected the delete to complete, got {settled:?} with reasons {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );
        assert_deleted(case, &router, row.resource_type, &published_ref).await;
    }
}

/// That service no longer serves the resource `identifier` names: a license configuration is
/// REMOVED, so its read answers the refusal this service states for an ARN it resolves to
/// nothing; a license and a grant are records that survive their own delete, so the read reports
/// one in a deletion status.
async fn assert_deleted(
    case: &str,
    router: &MultiServiceRouter,
    resource_type: &str,
    identifier: &str,
) {
    let (status, read) = read_back(router, resource_type, identifier).await;
    let Some((status_member, statuses)) = deletion_statuses(resource_type) else {
        assert_eq!(
            status, 400,
            "case {case:?}: expected AWS License Manager to hold {identifier} no longer, got \
             {status} with {read}"
        );
        assert!(
            !message(&read).is_empty(),
            "case {case:?}: expected that service's own sentence for a resource it does not hold, \
             got {read}"
        );
        return;
    };
    assert_eq!(
        status, 200,
        "case {case:?}: expected a record that survives its own delete to still be reported, got \
         {status} with {read}"
    );
    let reported = record(resource_type, &read);
    let reached = reported
        .get(status_member)
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert!(
        statuses.contains(&reached),
        "case {case:?}: expected {identifier} in one of {statuses:?}, got {reached:?} in {read}"
    );
}

/// The member one type's read reports its status under and the statuses a record carries once a
/// delete has been accepted for it, or `None` for the type whose record its delete REMOVES.
fn deletion_statuses(resource_type: &str) -> Option<(&'static str, &'static [&'static str])> {
    match resource_type {
        LICENSE => Some(("Status", &["PENDING_DELETE", "DELETED"])),
        GRANT => Some(("GrantStatus", &["PENDING_DELETE", "DELETED"])),
        _ => None,
    }
}

/// One row of the quoted-scalar table: the case, the type, the declared properties, and the
/// members the owning service's own read must then report with the values they must carry.
struct Quoted {
    case: &'static str,
    resource_type: &'static str,
    properties: Value,
    reported: Vec<(&'static str, Value)>,
}

/// RULE: a template's scalar is TEXT wherever its author quoted it, while the member of the
/// owning create it reaches is modelled as a number or a boolean — so a declaration stating one
/// as text reaches that member as the type it really is, and the owning service reports the
/// value the template asked for rather than refusing the request.
///
/// The rows differ along which type carries the quoted scalar and how deep in the declaration it
/// sits: a license configuration's own count and switch, and the count and window nested inside a
/// license's entitlement and consumption configuration.
#[tokio::test(flavor = "current_thread")]
async fn a_quoted_number_or_boolean_reaches_the_member_as_the_type_it_is_modelled_as() {
    // (the case, the type, the declared properties, the members the read must report and the
    // values they must carry)
    let rows: Vec<Quoted> = vec![
        Quoted {
            case: "a license configuration whose count and hard limit are quoted",
            resource_type: LICENSE_CONFIGURATION,
            properties: json!({
                "Name": "seats-quoted",
                "LicenseCountingType": "Instance",
                "LicenseCount": "20",
                "LicenseCountHardLimit": "true",
                "DisassociateWhenNotFound": "false",
            }),
            reported: vec![
                ("LicenseCount", json!(20)),
                ("LicenseCountHardLimit", json!(true)),
                ("DisassociateWhenNotFound", json!(false)),
            ],
        },
        Quoted {
            case: "a license whose nested entitlement count and window are quoted",
            resource_type: LICENSE,
            properties: {
                let mut properties = license_properties(
                    "sim2real-quoted",
                    json!([{
                        "Name": "seats",
                        "Unit": "Count",
                        "MaxCount": "10",
                        "AllowCheckIn": "true",
                        "Overage": "false",
                    }]),
                );
                properties["ConsumptionConfiguration"] = json!({
                    "RenewType": "None",
                    "ProvisionalConfiguration": { "MaxTimeToLiveInMinutes": "60" },
                });
                properties
            },
            reported: vec![(
                "Entitlements",
                json!([{
                    "Name": "seats",
                    "Unit": "Count",
                    "MaxCount": 10,
                    "AllowCheckIn": true,
                    "Overage": false,
                }]),
            )],
        },
    ];

    for (row_index, row) in rows.into_iter().enumerate() {
        let Quoted {
            case,
            resource_type,
            properties,
            reported: expected,
        } = row;
        let router = emulator();
        let stack = format!("license-manager-quoted-{row_index}");
        let template = json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": { "R": { "Type": resource_type, "Properties": properties }},
        })
        .to_string();

        submitted(&router, case, &stack, &template).await;
        let reached = settled_stack_status(case, &router, REGION, &stack).await;
        assert_eq!(
            reached,
            "CREATE_COMPLETE",
            "case {case:?}: expected the create to complete, got {reached} with failure reasons \
             {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );

        let identifier = physical_resource_id(&router, case, &stack, "R").await;
        let (status, read) = read_back(&router, resource_type, &identifier).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected AWS License Manager to hold {identifier}, got {status} with \
             {read}"
        );
        let reported = record(resource_type, &read);
        for (member_name, value) in expected {
            assert_eq!(
                reported.get(member_name),
                Some(&value),
                "case {case:?}: expected the read to report {member_name}={value}, got {read}"
            );
        }
    }
}

/// RULE: a changed declaration of a resource whose owning service publishes an update for it
/// reaches the resource WHERE IT STANDS — the identifier the stack published does not move and
/// that service's own read reports the new configuration.
///
/// The rows differ along which updatable property the second declaration restates.
#[tokio::test(flavor = "current_thread")]
async fn a_changed_license_configuration_declaration_is_applied_in_place() {
    for (row_index, (case, changed)) in [
        (
            "a changed description",
            json!({ "Description": "restated by a template" }),
        ),
        ("a changed licence count", json!({ "LicenseCount": 50 })),
        (
            "a changed rule list",
            json!({ "LicenseRules": ["#minimumVcpus=4"] }),
        ),
        (
            "a changed name, which that service's own update takes",
            json!({ "Name": "seats-renamed" }),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let router = emulator();
        let stack = format!("license-manager-update-{row_index}");
        let base = json!({
            "Name": "seats-by-vcpu",
            "Description": "declared by a template",
            "LicenseCountingType": "vCPU",
            "LicenseCount": 8,
            "LicenseRules": ["#minimumVcpus=2"],
        });
        let template = |properties: &Value| {
            json!({
                "AWSTemplateFormatVersion": "2010-09-09",
                "Resources": { "R": {
                    "Type": LICENSE_CONFIGURATION,
                    "Properties": properties,
                }},
                "Outputs": { "Ref": { "Value": { "Ref": "R" } } },
            })
            .to_string()
        };

        submitted(&router, case, &stack, &template(&base)).await;
        let reached = settled_stack_status(case, &router, REGION, &stack).await;
        assert_eq!(
            reached,
            "CREATE_COMPLETE",
            "case {case:?}: expected the create to complete, got {reached} with failure reasons \
             {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );
        let created_arn = physical_resource_id(&router, case, &stack, "R").await;

        let mut restated = base.clone();
        for (property, value) in changed.as_object().expect("a changed property document") {
            restated[property.as_str()] = value.clone();
        }
        let (update_status, update_body) = call(
            &router,
            "UpdateStack",
            &[
                member("StackName", &stack),
                member("TemplateBody", &template(&restated)),
            ],
        )
        .await;
        assert_eq!(
            update_status, 200,
            "case {case:?}: expected HTTP 200 from UpdateStack, got {update_status} with \
             {update_body}"
        );
        let updated = settled_stack_status(case, &router, REGION, &stack).await;
        assert_eq!(
            updated,
            "UPDATE_COMPLETE",
            "case {case:?}: expected the update to complete, got {updated} with failure reasons \
             {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );

        // The resource was changed where it stands rather than replaced: the identifier the
        // stack publishes is the one the create answered.
        let updated_arn = physical_resource_id(&router, case, &stack, "R").await;
        assert_eq!(
            updated_arn, created_arn,
            "case {case:?}: expected the change to reach the configuration in place, got a new \
             identifier {updated_arn:?} against {created_arn:?}"
        );

        // ...and that service's own read reports what the second declaration asked for.
        let (status, read) = read_back(&router, LICENSE_CONFIGURATION, &updated_arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected AWS License Manager to hold {updated_arn}, got {status} with \
             {read}"
        );
        for (property, value) in changed.as_object().expect("a changed property document") {
            assert_eq!(
                read.get(property.as_str()),
                Some(value),
                "case {case:?}: expected the read to report {property}={value}, got {read}"
            );
        }
    }
}

/// The tags AWS License Manager holds on the resource `arn` names.
async fn held_tags(router: &MultiServiceRouter, arn: &str) -> Vec<(String, String)> {
    let (status, answered) = license_manager(
        router,
        "ListTagsForResource",
        &json!({ "ResourceArn": arn }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from ListTagsForResource for {arn}, got {status} with {answered}"
    );
    answered
        .get("Tags")
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .map(|tag| {
                    (
                        tag.get("Key")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        tag.get("Value")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: the tags a stack's resource carries are its own declaration's beside the stack-level
/// tags CloudFormation propagates and the three records CloudFormation keeps about a resource it
/// manages, and a deployment that states them DIFFERENTLY states them for the resource the stack
/// already has — so a key it no longer gives the resource comes off and one it re-values is
/// re-valued, through the owning service's own tagging calls.
///
/// The rows differ along how the second deployment changes the set: a value re-stated, a key
/// added, and a key dropped.
#[tokio::test(flavor = "current_thread")]
async fn the_tags_of_a_license_manager_resource_follow_the_declaration() {
    for (row_index, (case, second, expected)) in [
        (
            "a declared tag re-valued",
            json!([{ "Key": "tier", "Value": "staging" }]),
            vec![("tier", "staging")],
        ),
        (
            "a declared tag added beside the first",
            json!([
                { "Key": "tier", "Value": "prod" },
                { "Key": "owner", "Value": "estate" },
            ]),
            vec![("tier", "prod"), ("owner", "estate")],
        ),
        ("every declared tag dropped", json!([]), vec![]),
    ]
    .into_iter()
    .enumerate()
    {
        let router = emulator();
        let stack = format!("license-manager-retag-{row_index}");
        let template = |tags: &Value| {
            json!({
                "AWSTemplateFormatVersion": "2010-09-09",
                "Resources": { "R": {
                    "Type": LICENSE_CONFIGURATION,
                    "Properties": {
                        "Name": "seats-tagged",
                        "LicenseCountingType": "Instance",
                        "LicenseCount": 4,
                        "Tags": tags,
                    },
                }},
            })
            .to_string()
        };
        let stack_tag = [
            member("Tags.member.1.Key", "sim2real"),
            member("Tags.member.1.Value", &stack),
        ];

        let (status, body) = create_stack(
            &router,
            &stack,
            &template(&json!([{ "Key": "tier", "Value": "prod" }])),
            &stack_tag,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {body}"
        );
        let reached = settled_stack_status(case, &router, REGION, &stack).await;
        assert_eq!(
            reached,
            "CREATE_COMPLETE",
            "case {case:?}: expected the create to complete, got {reached} with failure reasons \
             {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );
        let arn = physical_resource_id(&router, case, &stack, "R").await;

        // The create applied the declaration's own tag, the stack-level one, and the three
        // records CloudFormation keeps about a resource it manages — which reach this service
        // because the provisioning call arrives on its in-process path and not from a client.
        let created = held_tags(&router, &arn).await;
        for (key, value) in [
            ("tier", "prod"),
            ("sim2real", stack.as_str()),
            ("aws:cloudformation:logical-id", "R"),
            ("aws:cloudformation:stack-name", stack.as_str()),
        ] {
            assert!(
                created
                    .iter()
                    .any(|(held_key, held_value)| held_key == key && held_value == value),
                "case {case:?}: expected the tag {key}={value} on {arn}, got {created:?}"
            );
        }

        let (update_status, update_body) = call(
            &router,
            "UpdateStack",
            &[
                member("StackName", &stack),
                member("TemplateBody", &template(&second)),
                stack_tag[0].clone(),
                stack_tag[1].clone(),
            ],
        )
        .await;
        assert_eq!(
            update_status, 200,
            "case {case:?}: expected HTTP 200 from UpdateStack, got {update_status} with \
             {update_body}"
        );
        let updated = settled_stack_status(case, &router, REGION, &stack).await;
        assert_eq!(
            updated,
            "UPDATE_COMPLETE",
            "case {case:?}: expected the update to complete, got {updated} with failure reasons \
             {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );

        // The resource now carries exactly the second declaration's tags beside the stack's own
        // and CloudFormation's three: a key the deployment no longer states is OFF it.
        let held = held_tags(&router, &arn).await;
        let declared_keys: Vec<&str> = expected.iter().map(|(key, _)| *key).collect();
        for (key, value) in &expected {
            assert!(
                held.iter()
                    .any(|(held_key, held_value)| held_key == key && held_value == value),
                "case {case:?}: expected the tag {key}={value} on {arn}, got {held:?}"
            );
        }
        for (key, _) in &held {
            assert!(
                declared_keys.contains(&key.as_str())
                    || key == "sim2real"
                    || key.starts_with("aws:cloudformation:"),
                "case {case:?}: expected no tag beyond the declared set, the stack's own and \
                 CloudFormation's records, got {key:?} in {held:?}"
            );
        }
    }
}

/// RULE: a refusal of the owning create fails the RESOURCE and rolls the stack back, carrying
/// AWS License Manager's own sentence under the `InvalidRequest` class — never the
/// template-format refusal, and never a stack reported as created.
///
/// The rows differ along WHAT that service refuses: an entitlement unit outside the catalogue it
/// publishes, a counting dimension outside its own, and a grant naming a license it holds
/// nothing for.
#[tokio::test(flavor = "current_thread")]
async fn a_declaration_that_service_refuses_fails_the_resource_and_rolls_the_stack_back() {
    for (row_index, (case, resource_type, properties)) in [
        (
            "an entitlement unit the service does not publish",
            LICENSE,
            license_properties(
                "sim2real-bad-unit",
                json!([entitlement("seats", "Parsecs", Some(10))]),
            ),
        ),
        (
            "a counting dimension the service does not publish",
            LICENSE_CONFIGURATION,
            json!({ "Name": "seats-bad-dimension", "LicenseCountingType": "Gigabytes" }),
        ),
        (
            "a grant naming a license the service holds nothing for",
            GRANT,
            json!({
                "GrantName": "sim2real-dangling-grant",
                "HomeRegion": REGION,
                "LicenseArn": format!(
                    "arn:aws:{LICENSE_MANAGER}::000000000000:license:l-{}",
                    "0".repeat(32)
                ),
                "Principals": [GRANTEE_ACCOUNT],
                "AllowedOperations": ["CheckoutLicense"],
            }),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let router = emulator();
        let stack = format!("license-manager-refused-{row_index}");
        let template = json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": { "R": { "Type": resource_type, "Properties": properties }},
        })
        .to_string();

        submitted(&router, case, &stack, &template).await;
        let reached = settled_stack_status(case, &router, REGION, &stack).await;
        assert_eq!(
            reached,
            "ROLLBACK_COMPLETE",
            "case {case:?}: expected the stack to roll back, got {reached} with reasons {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );

        let reason =
            failed_resource_reason(case, &router, REGION, &stack, "R", "CREATE_FAILED").await;
        assert!(
            !reason.contains(UNRECOGNIZED_TYPES),
            "case {case:?}: expected a resource failure rather than a template-format refusal, \
             got {reason:?}"
        );
        let (quoted, class) = quoted_and_class(case, &reason);
        assert!(
            quoted.contains("(Service: LicenseManager, Status Code: 400, Request ID: "),
            "case {case:?}: expected that service's SDK diagnostic of the refused call, got \
             {quoted:?}"
        );
        assert_eq!(
            class, INVALID_REQUEST,
            "case {case:?}: expected the refused-request class, got {class:?}"
        );
    }
}

/// RULE: a grant declared beside the license it shares is created in AWS License Manager on
/// that license — the `LicenseArn` a declaration resolves through `Ref` is the one the create
/// answered — and the grant the stack publishes is the one that service's own `GetGrant`
/// reports, with the version it holds the record at published beside it.
///
/// The rows differ along how many operations the grant allows, which is what the modelled
/// `AllowedOperations` list generalises over.
#[tokio::test(flavor = "current_thread")]
async fn a_declared_grant_is_created_on_the_license_the_same_stack_declares() {
    for (row_index, (case, allowed)) in [
        ("a grant allowing one operation", json!(["CheckoutLicense"])),
        (
            "a grant allowing three operations",
            json!(["CheckoutLicense", "CheckInLicense", "ListPurchasedLicenses"]),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let router = emulator();
        let stack = format!("license-manager-grant-{row_index}");
        let template = json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": {
                "Product": {
                    "Type": LICENSE,
                    "Properties": license_properties(
                        &format!("sim2real-granted-{row_index}"),
                        json!([entitlement("seats", "Count", Some(10))]),
                    ),
                },
                "Share": {
                    "Type": GRANT,
                    "Properties": {
                        "GrantName": format!("sim2real-grant-{row_index}"),
                        "HomeRegion": REGION,
                        "LicenseArn": { "Ref": "Product" },
                        "Principals": [GRANTEE_ACCOUNT],
                        "AllowedOperations": allowed,
                    },
                },
            },
            "Outputs": {
                "GrantArn": { "Value": { "Fn::GetAtt": ["Share", "GrantArn"] } },
                "Version": { "Value": { "Fn::GetAtt": ["Share", "Version"] } },
            },
        })
        .to_string();

        submitted(&router, case, &stack, &template).await;
        let reached = settled_stack_status(case, &router, REGION, &stack).await;
        assert_eq!(
            reached,
            "CREATE_COMPLETE",
            "case {case:?}: expected the create to complete, got {reached} with failure reasons \
             {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );
        let described = settled_stack(case, &router, REGION, &stack).await;

        let grant_arn = output_value(&described, "GrantArn").unwrap_or_default();
        let (status, read) = read_back(&router, GRANT, &grant_arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected AWS License Manager to hold {grant_arn}, got {status} with \
             {read}"
        );
        let reported = record(GRANT, &read);

        // The grant is on the license THIS stack created, which is what `Ref` resolved to.
        let license_arn = physical_resource_id(&router, case, &stack, "Product").await;
        assert_eq!(
            reported.get("LicenseArn").and_then(Value::as_str),
            Some(license_arn.as_str()),
            "case {case:?}: expected the grant to be on the license the stack created, got {read}"
        );
        // ...and it allows exactly the operations the declaration asked for.
        assert_eq!(
            reported.get("GrantedOperations"),
            Some(&allowed),
            "case {case:?}: expected the declared operations on the grant, got {read}"
        );
        // The version published is the one that service holds the record at.
        let published_version = output_value(&described, "Version").unwrap_or_default();
        assert_eq!(
            Some(published_version.as_str()),
            reported.get("Version").and_then(Value::as_str),
            "case {case:?}: expected the published version to be the one that service reports, \
             got {published_version:?} against {read}"
        );
        assert!(
            !published_version.is_empty(),
            "case {case:?}: expected a version from that service, got none"
        );

        // Deleting the stack takes both resources away, the grant by the version that service
        // holds it at.
        let (delete_status, delete_body) =
            call(&router, "DeleteStack", &[member("StackName", &stack)]).await;
        assert_eq!(
            delete_status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {delete_status} with \
             {delete_body}"
        );
        let deleted = settled_stack(case, &router, REGION, &stack).await;
        let settled = xml_text(&deleted, "StackStatus").unwrap_or_default();
        assert!(
            settled.is_empty() || settled == "DELETE_COMPLETE",
            "case {case:?}: expected the delete to complete, got {settled:?} with reasons {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );
        for (kind, identifier) in [(GRANT, &grant_arn), (LICENSE, &license_arn)] {
            assert_deleted(case, &router, kind, identifier).await;
        }
    }
}
