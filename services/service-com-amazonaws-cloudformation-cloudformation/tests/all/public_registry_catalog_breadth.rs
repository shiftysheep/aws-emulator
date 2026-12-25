// SPDX-License-Identifier: CC0-1.0

//! The BREADTH of the public resource-type registry: which type names it holds a record for.
//!
//! The rule every case here holds the service to: **the public extension registry of every
//! account and Region holds a record for every resource type Amazon Web Services publishes —
//! populated independently of the caller's account, and whether or not a template of this
//! emulator may declare one — so a registry read of a published type answers its record, and
//! the modelled `TypeNotFoundException` stays reserved for a name no record stands behind.**
//! A client that reads a type's schema before deploying (a linter, a CDK synthesis, Cloud
//! Control API, the console's registry view) concludes from that 404 that the type does not
//! exist, so a published type the registry does not hold makes schema-driven validation
//! impossible for it.
//!
//! The rows differ along what the rule generalises over: the publisher's namespace (Amazon Web
//! Services' own `AWS::<Service>::…` and the `Alexa::ASK` namespace of another publisher), the
//! service that owns the type, whether this emulator provisions a resource of it (so whether a
//! template may DECLARE it, which is a different catalogue), whether a resource provider stands
//! behind the type at all, and whether the type is one the reported defect cited.
//!
//! What a record CARRIES — the schema document's own members — is
//! `public_resource_type_records.rs`; this suite is about which names have one.

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::published_resource_types::{
    PUBLISHED_RESOURCE_TYPES, PUBLISHED_RESOURCE_TYPES_OF_ANOTHER_PUBLISHER,
};
use service_com_amazonaws_cloudformation_cloudformation::state::registry::holds_aws_published_resource_type;

use super::harness::{call, member, refusal, router, xml_text};

/// The registry's modelled 404 and the provisioning class of a type no provider stands behind,
/// spelled out here rather than read from the crate.
const NOT_FOUND_CODE: &str = "TypeNotFoundException";
const NON_PROVISIONABLE: &str = "NON_PROVISIONABLE";

async fn describe_type(router: &MultiServiceRouter, type_name: &str) -> (u16, String) {
    call(
        router,
        "DescribeType",
        &[member("Type", "RESOURCE"), member("TypeName", type_name)],
    )
    .await
}

/// One row: a published resource type and why it is a row.
struct Row {
    case: &'static str,
    type_name: &'static str,
}

/// Source for every entry: the "AWS resource and property types reference", with the spelling
/// corroborated by the owning service's own model in this workspace. Two rows name types the
/// reported defect did not cite — a bill estimate and a workload estimate of the pricing
/// calculator — so the rule is the catalogue's and not one recording's.
const ROWS: &[Row] = &[
    Row {
        case: "another publisher's namespace, whose single published type is a skill",
        type_name: "Alexa::ASK::Skill",
    },
    Row {
        case: "a type of a service whose namespace the catalogue carried nothing under",
        type_name: "AWS::AccountAccess::Application",
    },
    Row {
        case: "a second type of that same namespace",
        type_name: "AWS::AccountAccess::Entitlement",
    },
    Row {
        case: "a type beside ones a template may declare under the same namespace",
        type_name: "AWS::APS::Scraper",
    },
    Row {
        case: "a type of a namespace this emulator provisions four of",
        type_name: "AWS::AppStream::User",
    },
    Row {
        case: "an association type, whose name is two resources joined",
        type_name: "AWS::AppStream::ApplicationEntitlementAssociation",
    },
    Row {
        case: "a type whose namespace is spelled in capitals",
        type_name: "AWS::B2BI::Transformer",
    },
    Row {
        case: "a type the reported defect did not cite",
        type_name: "AWS::BCMPricingCalculator::BillEstimate",
    },
    Row {
        case: "a second type the reported defect did not cite",
        type_name: "AWS::BCMPricingCalculator::WorkloadEstimate",
    },
    Row {
        case: "a job type of a model-facing control plane",
        type_name: "AWS::Bedrock::ModelInvocationJob",
    },
    Row {
        case: "a type whose name ends in a version-like segment",
        type_name: "AWS::ApiGateway::DomainNameV2",
    },
    Row {
        case: "a type a stack provisions nothing of, in a namespace it provisions one of",
        type_name: "AWS::BackupGateway::VirtualMachine",
    },
    // Rows from the far end of the reference, so the rule is not read as one stretch of the
    // catalogue: the registry holds a record for a published type wherever it sits.
    Row {
        case: "a contact-centre type under a namespace the template catalogue carries none of",
        type_name: "AWS::Connect::EvaluationForm",
    },
    Row {
        case: "a schedule a published asset is reloaded on",
        type_name: "AWS::QuickSight::RefreshSchedule",
    },
    Row {
        case: "a settings type of a secure-browser portal",
        type_name: "AWS::WorkSpacesWeb::UserSettings",
    },
    Row {
        case: "a type whose namespace is a two-character abbreviation",
        type_name: "AWS::M2::Environment",
    },
];

/// Every row is a record of this registry: HTTP 200 with the public record of the type the
/// request named, described by the document that defines it.
#[tokio::test]
async fn every_published_resource_type_has_a_record_in_the_registry() {
    let router = router();

    for Row { case, type_name } in ROWS {
        let (status, body) = describe_type(&router, type_name).await;
        assert_eq!(
            status, 200,
            "case {case:?} ({type_name:?}): expected HTTP 200, got {status} with {body:?}"
        );
        for (tag, expected) in [
            ("TypeName", *type_name),
            ("Type", "RESOURCE"),
            ("Visibility", "PUBLIC"),
        ] {
            let read = xml_text(&body, tag);
            assert_eq!(
                read.as_deref(),
                Some(expected),
                "case {case:?} ({type_name:?}): expected <{tag}> {expected:?}, got {read:?}"
            );
        }
        // "A registry record whose schema is absent cannot be told apart from a type that is
        // not registered at all": the record is described by a document naming its own type.
        let schema = xml_text(&body, "Schema").unwrap_or_else(|| {
            panic!("case {case:?} ({type_name:?}): expected a <Schema>, got {body:?}")
        });
        let document: Value = serde_json::from_str(&schema).unwrap_or_else(|error| {
            panic!("case {case:?} ({type_name:?}): expected JSON, got {schema:?} ({error})")
        });
        let named = document.get("typeName").and_then(Value::as_str);
        assert_eq!(
            named,
            Some(*type_name),
            "case {case:?} ({type_name:?}): expected the schema to name its own type, got \
             {named:?}"
        );
    }
}

/// The whole catalogue, not only the rows above: the registry holds a record for every entry of
/// it, so adding a published type to the catalogue is all it takes for a read of that type to
/// be served.
#[test]
fn the_registry_holds_a_record_for_every_catalogued_type() {
    let catalogued = PUBLISHED_RESOURCE_TYPES
        .iter()
        .chain(PUBLISHED_RESOURCE_TYPES_OF_ANOTHER_PUBLISHER);
    for type_name in catalogued {
        assert!(
            holds_aws_published_resource_type(type_name),
            "case {type_name:?}: expected the public registry to hold a record for a published \
             type, it holds none"
        );
    }
}

/// A name no publisher's catalogue carries is still refused with the modelled 404, so the
/// records above are a catalogue rather than an answer for any name of the right shape.
///
/// The rows differ along where the name misses: a resource segment nothing publishes under a
/// namespace that does publish types, a namespace of the AWS publisher that publishes none, a
/// resource segment the other publisher does not publish, and a near miss of a catalogued name.
#[tokio::test]
async fn a_name_no_publisher_carries_is_refused() {
    let router = router();

    for (case, type_name) in [
        ("a resource segment the namespace does not publish", "AWS::B2BI::NotACapability"),
        ("a namespace that publishes nothing", "AWS::NotAService::NotAType"),
        ("another publisher's namespace, a type it does not publish", "Alexa::ASK::NotASkill"),
        ("a near miss of a catalogued name", "AWS::AppStream::Users"),
    ] {
        let (status, body) = describe_type(&router, type_name).await;
        assert_eq!(
            status, 404,
            "case {case:?} ({type_name:?}): expected HTTP 404, got {status} with {body:?}"
        );
        assert_eq!(
            refusal(&body),
            (
                NOT_FOUND_CODE.to_string(),
                format!("The type '{type_name}' cannot be found."),
            ),
            "case {case:?} ({type_name:?}): expected the registry's own 404 naming the type, \
             got {body:?}"
        );
    }
}

/// A published type no resource provider stands behind is reported in the provisioning class
/// that says so, and with no source repository: there is no handler package published for it,
/// so there is none to report and nothing to clone.
///
/// The rows differ along why no provider stands behind the type: a legacy type CloudFormation
/// provisions with its own code inside the stack (an IAM access key, which a stack still
/// deploys), and the types CloudFormation serves itself (a custom resource and a wait
/// condition). A type a provider DOES stand behind is the contrast row.
#[tokio::test]
async fn a_type_with_no_resource_provider_is_non_provisionable_and_has_no_source() {
    let router = router();

    for (case, type_name) in [
        ("a legacy type provisioned by CloudFormation itself", "AWS::IAM::AccessKey"),
        ("the generic custom resource", "AWS::CloudFormation::CustomResource"),
        ("a stack's own synchronisation", "AWS::CloudFormation::WaitCondition"),
    ] {
        let (status, body) = describe_type(&router, type_name).await;
        assert_eq!(
            status, 200,
            "case {case:?} ({type_name:?}): expected HTTP 200, got {status} with {body:?}"
        );
        let class = xml_text(&body, "ProvisioningType");
        assert_eq!(
            class.as_deref(),
            Some(NON_PROVISIONABLE),
            "case {case:?} ({type_name:?}): expected <ProvisioningType> {NON_PROVISIONABLE:?}, \
             got {class:?}"
        );
        let source = xml_text(&body, "SourceUrl");
        assert_eq!(
            source, None,
            "case {case:?} ({type_name:?}): expected no <SourceUrl> for a type with no handler \
             package, got {source:?}"
        );
        let schema = xml_text(&body, "Schema").unwrap_or_else(|| {
            panic!("case {case:?} ({type_name:?}): expected a <Schema>, got {body:?}")
        });
        let document: Value = serde_json::from_str(&schema).unwrap_or_else(|error| {
            panic!("case {case:?} ({type_name:?}): expected JSON, got {schema:?} ({error})")
        });
        for absent in ["sourceUrl", "handlers"] {
            assert!(
                document.get(absent).is_none(),
                "case {case:?} ({type_name:?}): expected no {absent:?} in the schema of a type \
                 with no handler package, got {document:?}"
            );
        }
    }

    // The contrast: a type whose provider answers every event is reported in the mutable class
    // and with the repository its handler package is published in.
    let (status, body) = describe_type(&router, "AWS::Logs::LogGroup").await;
    assert_eq!(
        status, 200,
        "case \"a type a provider stands behind\": expected HTTP 200, got {status} with {body:?}"
    );
    let class = xml_text(&body, "ProvisioningType");
    assert_eq!(
        class.as_deref(),
        Some("FULLY_MUTABLE"),
        "case \"a type a provider stands behind\": expected the mutable class, got {class:?}"
    );
    let source = xml_text(&body, "SourceUrl");
    assert!(
        source.is_some(),
        "case \"a type a provider stands behind\": expected a <SourceUrl>, got {source:?}"
    );
}

/// The one property an IAM access key cannot be created without is declared by the document the
/// registry describes it with, and defined in the same document: a client reads off the registry
/// that a key is minted for a named user.
#[tokio::test]
async fn the_legacy_access_key_schema_declares_the_user_it_is_minted_for() {
    let router = router();
    let (status, body) = describe_type(&router, "AWS::IAM::AccessKey").await;
    assert_eq!(status, 200, "expected HTTP 200, got {status} with {body:?}");
    let schema = xml_text(&body, "Schema")
        .unwrap_or_else(|| panic!("expected a <Schema>, got {body:?}"));
    let document: Value = serde_json::from_str(&schema)
        .unwrap_or_else(|error| panic!("expected JSON, got {schema:?} ({error})"));
    let required: Vec<&str> = document
        .get("required")
        .and_then(Value::as_array)
        .map(|properties| {
            properties
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<&str>>()
        })
        .unwrap_or_default();
    assert_eq!(
        required,
        vec!["UserName"],
        "expected the required properties [\"UserName\"], got {required:?} in {document:?}"
    );
    let defined = document
        .pointer("/properties/UserName")
        .and_then(|property| property.get("type"))
        .and_then(Value::as_str);
    assert_eq!(
        defined,
        Some("string"),
        "expected UserName to be defined in the document that requires it, got {defined:?} in \
         {document:?}"
    );
}
