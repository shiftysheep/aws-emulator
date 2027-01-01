// SPDX-License-Identifier: CC0-1.0

//! An update that restates a CREATE-ONLY property of an `AWS::AgentRegistry::Registry` or an
//! `AWS::AgentRegistry::RegistryRecord` is carried out as a REPLACEMENT: the stack settles
//! `UPDATE_COMPLETE` with a new physical resource, and the one it superseded is gone.
//!
//! The rule under test: **the create a replacement makes is a DIFFERENT request from the create
//! of the resource it supersedes, so it carries an idempotency token of its own** — a token
//! CloudFormation derives from what the create asks for, not from the logical resource alone, so
//! the owning service neither replays the first create's answer nor refuses the second as the
//! same token presented with other parameters. The two create-only properties of these types
//! ([`crate::agent_registry_provisioning`] deploys them) are the rows: a registry's
//! `EncryptionConfiguration`, which `UpdateRegistry` carries no member for, and a record's
//! `RegistryId`, which every call on a record binds as the registry's own label.
//!
//! Beside it, for the registry, the order the replacement runs in: a registry's NAME is unique
//! within the account, and a declaration that states the name keeps it across the replacement, so
//! the registry the stack has is taken down BEFORE the one that replaces it is created.
//!
//! Nothing here waits a fixed time: every wait polls a condition the clock makes true until it
//! holds or a generous deadline passes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::agent_registry_provisioning::{
    assert_create_completed, create_and_settle, descriptors_for, emulator, get_record,
    get_registry, listed_records, listed_registries, record_id_of, registry_id_of, RECORD_TYPE,
    REGISTRY_TYPE,
};
use crate::harness::{
    call_in, member, reported_failures, settled_stack, stack_event_reasons, xml_text, REGION,
};
use crate::stack_lifecycle::output_value;

/// Two well-formed customer-managed KMS key ARNs, of the form `EncryptionConfiguration$kmsKeyArn`
/// declares (`^arn:aws(|-cn|-us-gov):kms:[a-zA-Z0-9-]*:[0-9]{12}:key/[a-zA-Z0-9-]{36}$`,
/// `smithy_query(query="shape",shape="EncryptionConfiguration")` — so the key id is 36 characters,
/// a uuid), built from the account this emulator mints rather than from a literal.
fn kms_key_arn(key_id: &str) -> String {
    format!(
        "arn:aws:kms:{REGION}:{}:key/{key_id}",
        engine::emulator_account_id()
    )
}

/// `UpdateStack` with a whole new template body, answered as the call's `(status, body)`.
async fn update_stack(
    router: &MultiServiceRouter,
    stack: &str,
    template: &str,
) -> (u16, String) {
    call_in(
        router,
        REGION,
        "UpdateStack",
        &[
            member("StackName", stack),
            member("TemplateBody", template),
        ],
    )
    .await
}

/// Submit an update and wait for the stack to settle, answering the settled `DescribeStacks`
/// body.
async fn update_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    template: &str,
) -> String {
    let (status, body) = update_stack(router, stack, template).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from UpdateStack, got {status} with {body}"
    );
    settled_stack(case, router, REGION, stack).await
}

/// Assert the stack settled on `expected`, naming the resource failures the deployment recorded
/// when it did not.
async fn assert_settled(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    body: &str,
    expected: &str,
) {
    let status = xml_text(body, "StackStatus").unwrap_or_default();
    if status == expected {
        return;
    }
    let failures = reported_failures(router, REGION, stack).await;
    panic!("case {case:?}: expected the stack to settle {expected}, got {status:?}: {failures:?}");
}

/// One row of the REGISTRY table: the `EncryptionConfiguration` the first deploy states and the
/// one the update restates, which is the property `UpdateRegistry` carries no member for.
struct RegistryRow {
    case: &'static str,
    stack: &'static str,
    /// The `Name` both deploys state, which the replacement keeps.
    registry_name: &'static str,
    /// The key the create states, where it states one at all.
    created_with: Option<&'static str>,
    /// The key the update states.
    updated_to: &'static str,
}

/// The template one registry row deploys: its `Name`, a `Description` neither deploy changes and
/// the `EncryptionConfiguration` the row states, with the type's own return values as outputs.
fn registry_template(name: &str, key: Option<&str>) -> String {
    let mut properties = json!({
        "Name": name,
        "Description": "the catalog this stack manages"
    });
    if let Some(key) = key {
        properties["EncryptionConfiguration"] = json!({ "KmsKeyArn": kms_key_arn(key) });
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": { "Catalog": { "Type": REGISTRY_TYPE, "Properties": properties } },
        "Outputs": {
            "RegistryRef": { "Value": { "Ref": "Catalog" } },
            "RegistryId": { "Value": { "Fn::GetAtt": ["Catalog", "RegistryId"] } }
        }
    })
    .to_string()
}

#[tokio::test]
async fn adding_or_changing_a_registrys_encryption_configuration_replaces_the_registry() {
    let rows = vec![
        // The property ACQUIRED by a registry deployed without one: there is no API by which an
        // existing registry can take a key, so the update is a replacement.
        RegistryRow {
            case: "a deployed registry acquiring a customer-managed key",
            stack: "agent-registry-encryption-added",
            registry_name: "catalog-encrypted",
            created_with: None,
            updated_to: "11111111-2222-3333-4444-555555555555",
        },
        // ...and the same property RESTATED with another key, which is the same create-only
        // change from a different starting point.
        RegistryRow {
            case: "a deployed registry re-pointed at another key",
            stack: "agent-registry-encryption-changed",
            registry_name: "catalog-rekeyed",
            created_with: Some("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"),
            updated_to: "99999999-8888-7777-6666-555555555555",
        },
    ];

    for row in rows {
        let case = row.case;
        let router = emulator();
        let created = create_and_settle(
            &router,
            case,
            row.stack,
            &registry_template(row.registry_name, row.created_with),
        )
        .await;
        assert_create_completed(&router, case, row.stack, &created).await;
        let first_id = output_value(&created, "RegistryId")
            .unwrap_or_else(|| panic!("case {case:?}: no RegistryId output in {created}"));
        let first_arn = output_value(&created, "RegistryRef")
            .unwrap_or_else(|| panic!("case {case:?}: no Ref output in {created}"));

        let updated = update_and_settle(
            &router,
            case,
            row.stack,
            &registry_template(row.registry_name, Some(row.updated_to)),
        )
        .await;
        assert_settled(&router, case, row.stack, &updated, "UPDATE_COMPLETE").await;

        // The logical resource now stands for ANOTHER registry: the replacement's own
        // identifier, which that service minted.
        let second_id = output_value(&updated, "RegistryId")
            .unwrap_or_else(|| panic!("case {case:?}: no RegistryId output in {updated}"));
        assert_ne!(
            second_id, first_id,
            "case {case:?}: expected the replacement's own RegistryId, got {second_id}"
        );
        let second_arn = output_value(&updated, "RegistryRef")
            .unwrap_or_else(|| panic!("case {case:?}: no Ref output in {updated}"));

        // ...which reads back with the name the declaration kept and the key it asked for.
        let (status, registry) = get_registry(&router, &second_arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the control plane to hold the replacement, got {status} \
             with {registry}"
        );
        assert_eq!(
            registry["name"].as_str(),
            Some(row.registry_name),
            "case {case:?}: expected the replacement under the declared name, got {registry}"
        );
        assert_eq!(
            registry["encryptionConfiguration"]["kmsKeyArn"].as_str(),
            Some(kms_key_arn(row.updated_to).as_str()),
            "case {case:?}: expected the declared key in force, got {registry}"
        );

        // ...and the registry it superseded is gone, so exactly one registry answers under that
        // name.
        let (status, refused) = get_registry(&router, &first_arn).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the superseded registry to be gone, got {status} with \
             {refused}"
        );
        assert_eq!(
            refused["message"].as_str(),
            Some(format!("Registry with ARN {first_id} not found.").as_str()),
            "case {case:?}: expected that service's own not-found wording, got {refused}"
        );
        let held = listed_registries(&router, case).await;
        assert_eq!(
            held,
            vec![second_arn.clone()],
            "case {case:?}: expected exactly the replacement to answer under that name, got \
             {held:?}"
        );
    }
}

/// The template the RECORD rows deploy: two registries and one record, whose `RegistryId` names
/// the registry `holder` states.
fn record_template(holder: &Value) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "Origin": { "Type": REGISTRY_TYPE, "Properties": { "Name": "origin-catalog" } },
            "Spare": { "Type": REGISTRY_TYPE, "Properties": { "Name": "spare-catalog" } },
            "Item": {
                "Type": RECORD_TYPE,
                "Properties": {
                    "RegistryId": holder,
                    "Name": "moving-record",
                    "RecordType": "CUSTOM",
                    "Descriptors": descriptors_for("CUSTOM")
                }
            }
        },
        "Outputs": {
            "OriginId": { "Value": { "Fn::GetAtt": ["Origin", "RegistryId"] } },
            "SpareId": { "Value": { "Fn::GetAtt": ["Spare", "RegistryId"] } },
            "RecordArn": { "Value": { "Fn::GetAtt": ["Item", "RecordArn"] } }
        }
    })
    .to_string()
}

#[tokio::test]
async fn moving_a_record_to_another_registry_replaces_the_record() {
    let case = "a record re-pointed at the other registry of its stack";
    let stack = "agent-registry-record-moved";
    let router = emulator();
    let origin = json!({ "Fn::GetAtt": ["Origin", "RegistryId"] });
    let spare = json!({ "Fn::GetAtt": ["Spare", "RegistryId"] });

    let created = create_and_settle(&router, case, stack, &record_template(&origin)).await;
    assert_create_completed(&router, case, stack, &created).await;
    let origin_id = output_value(&created, "OriginId")
        .unwrap_or_else(|| panic!("case {case:?}: no OriginId output in {created}"));
    let spare_id = output_value(&created, "SpareId")
        .unwrap_or_else(|| panic!("case {case:?}: no SpareId output in {created}"));
    let first_record = output_value(&created, "RecordArn")
        .unwrap_or_else(|| panic!("case {case:?}: no RecordArn output in {created}"));

    // A registry a record cannot be created in is the NEGATIVE control: the move is refused by
    // that service and the stack rolls back, naming the registry the declaration asked for.
    let absent = "zzzzzzzzzzzz";
    let rolled_back = update_and_settle(
        &router,
        case,
        stack,
        &record_template(&json!(absent)),
    )
    .await;
    assert_settled(
        &router,
        case,
        stack,
        &rolled_back,
        "UPDATE_ROLLBACK_COMPLETE",
    )
    .await;
    let reasons = stack_event_reasons(&router, REGION, stack).await;
    assert!(
        reasons
            .iter()
            .any(|reason| reason.contains(absent) && reason.contains("HandlerErrorCode: NotFound")),
        "case {case:?}: expected that service's own not-found refusal for the missing registry, \
         got {reasons:?}"
    );
    // ...and the record the stack had is still the one in force.
    assert_eq!(
        listed_records(&router, case, &origin_id).await,
        vec![first_record.clone()],
        "case {case:?}: expected the rolled-back update to leave the original record in force"
    );

    // ...and the move to a registry that DOES exist is performed, which is the positive control
    // the refusal above is only meaningful beside.
    let moved = update_and_settle(&router, case, stack, &record_template(&spare)).await;
    assert_settled(&router, case, stack, &moved, "UPDATE_COMPLETE").await;
    let second_record = output_value(&moved, "RecordArn")
        .unwrap_or_else(|| panic!("case {case:?}: no RecordArn output in {moved}"));
    assert_ne!(
        record_id_of(&second_record),
        record_id_of(&first_record),
        "case {case:?}: expected the replacement's own RecordId, got {second_record}"
    );
    assert_eq!(
        registry_id_of(&second_record),
        spare_id,
        "case {case:?}: expected the replacement under the registry the declaration names, got \
         {second_record}"
    );

    // The target registry reports exactly the new record, the original registry none...
    assert_eq!(
        listed_records(&router, case, &spare_id).await,
        vec![second_record.clone()],
        "case {case:?}: expected the target registry to report the replacement alone"
    );
    assert!(
        listed_records(&router, case, &origin_id).await.is_empty(),
        "case {case:?}: expected the original registry to report no record"
    );

    // ...and the record it superseded is gone from the registry it was created in.
    let (status, refused) = get_record(&router, &first_record).await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected the superseded record to be gone, got {status} with {refused}"
    );
    assert_eq!(
        refused["message"].as_str(),
        Some(
            format!(
                "Registry record with ID {} not found.",
                record_id_of(&first_record)
            )
            .as_str()
        ),
        "case {case:?}: expected that service's own not-found wording, got {refused}"
    );
}
