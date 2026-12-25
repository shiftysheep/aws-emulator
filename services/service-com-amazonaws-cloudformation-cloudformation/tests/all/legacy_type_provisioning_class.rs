// SPDX-License-Identifier: CC0-1.0

//! The provisioning class the registry reports for a LEGACY resource type — one CloudFormation
//! provisions with its own code inside the stack that declares it.
//!
//! The rule every case here holds the service to: **`DescribeType` derives a resource type's
//! `ProvisioningType` from the handler block its resource provider publishes and from nothing
//! else — `NON_PROVISIONABLE` for a type that "doesn't include all the following handlers, and
//! therefore can't actually be provisioned" (create, read, delete), `IMMUTABLE` for one that
//! declares those three without an `update` handler, `FULLY_MUTABLE` for one that declares the
//! update handler too — so a legacy type, which publishes no handler package at all, is reported
//! `NON_PROVISIONABLE` and with no source repository, while the provider-backed type beside it
//! in the same service is reported in the class its own handlers put it in.**
//!
//! Why it matters: tooling reads the registry to learn which types it may drive through a
//! resource provider's handlers (the AWS CLI and the AWS CDK both consult it before issuing the
//! call, and Cloud Control API acts on a resource only through those handlers). A legacy type
//! reported `FULLY_MUTABLE` looks manageable through that API, so a client issues
//! `CreateResource`/`ListResources` against it instead of declaring it in a stack.
//!
//! The rows differ along what the rule generalises over: the class itself (all three values),
//! the service that owns the type, WHY no provider stands behind a type (a subresource policy
//! over a list of resources, a legacy credential, a type CloudFormation serves itself), and —
//! for each legacy policy type — the single-resource replacement a provider DOES stand behind.
//! `AWS::SNS::TopicPolicy`, `AWS::IAM::AccessKey` and the two private-certificate rows are types
//! the reported defect did not cite.

use smithy_server_runtime::MultiServiceRouter;

use super::harness::{call, member, router, xml_text};

/// The three values `ProvisioningType` carries
/// (`smithy_query(query="shape",shape="ProvisioningType")`), spelled here rather than read from
/// the crate.
const NON_PROVISIONABLE: &str = "NON_PROVISIONABLE";
const IMMUTABLE: &str = "IMMUTABLE";
const FULLY_MUTABLE: &str = "FULLY_MUTABLE";

/// One row: a published resource type, the class its handler block puts it in, and why.
struct Row {
    case: &'static str,
    type_name: &'static str,
    class: &'static str,
}

/// Source for every entry: the `handlers` block of the type's published resource provider
/// definition schema, as the CloudFormation registry publishes it — the catalogue
/// `service_common::cfn_provisioning` records — read against the class `ProvisioningType` itself
/// defines.
const ROWS: &[Row] = &[
    Row {
        case: "a subresource policy over a LIST of queues, which no provider stands behind",
        type_name: "AWS::SQS::QueuePolicy",
        class: NON_PROVISIONABLE,
    },
    Row {
        case: "the same shape in another service, over a list of topics",
        type_name: "AWS::SNS::TopicPolicy",
        class: NON_PROVISIONABLE,
    },
    Row {
        case: "a legacy credential CloudFormation creates through the owning service",
        type_name: "AWS::IAM::AccessKey",
        class: NON_PROVISIONABLE,
    },
    Row {
        case: "a type CloudFormation serves itself inside the stack",
        type_name: "AWS::CloudFormation::WaitConditionHandle",
        class: NON_PROVISIONABLE,
    },
    Row {
        case: "the single-queue policy a provider does stand behind",
        type_name: "AWS::SQS::QueueInlinePolicy",
        class: FULLY_MUTABLE,
    },
    Row {
        case: "the single-topic policy a provider does stand behind",
        type_name: "AWS::SNS::TopicInlinePolicy",
        class: FULLY_MUTABLE,
    },
    Row {
        case: "the provisionable neighbour of the queue policy",
        type_name: "AWS::SQS::Queue",
        class: FULLY_MUTABLE,
    },
    Row {
        case: "a type whose provider answers every event",
        type_name: "AWS::ACMPCA::CertificateAuthority",
        class: FULLY_MUTABLE,
    },
    Row {
        case: "a type created, read and removed but never changed in place",
        type_name: "AWS::ACMPCA::Certificate",
        class: IMMUTABLE,
    },
];

async fn describe_type(router: &MultiServiceRouter, type_name: &str) -> (u16, String) {
    call(
        router,
        "DescribeType",
        &[member("Type", "RESOURCE"), member("TypeName", type_name)],
    )
    .await
}

#[tokio::test]
async fn the_registry_reports_the_class_the_types_handler_block_puts_it_in() {
    let router = router();
    for Row {
        case,
        type_name,
        class,
    } in ROWS
    {
        let (status, body) = describe_type(&router, type_name).await;
        assert_eq!(
            status, 200,
            "case {case:?} ({type_name:?}): expected HTTP 200, got {status} with {body:?}"
        );
        let reported = xml_text(&body, "ProvisioningType");
        assert_eq!(
            reported.as_deref(),
            Some(*class),
            "case {case:?} ({type_name:?}): expected <ProvisioningType> {class:?}, got \
             {reported:?}"
        );
        // The same decision decides the record's `SourceUrl`: a type with no handler package has
        // no repository holding one, while a type a provider stands behind names the repository
        // that provider is published in.
        let source = xml_text(&body, "SourceUrl");
        assert_eq!(
            source.is_some(),
            *class != NON_PROVISIONABLE,
            "case {case:?} ({type_name:?}): expected a <SourceUrl> exactly for a type a provider \
             stands behind, got {source:?}"
        );
    }
}
