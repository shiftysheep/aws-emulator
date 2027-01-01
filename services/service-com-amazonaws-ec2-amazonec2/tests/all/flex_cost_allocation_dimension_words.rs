// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the COST DIMENSIONS a Networking Flexible Cost Allocation policy
//! document may name, driven over the wire the service speaks: `ec2Query` — an
//! `application/x-www-form-urlencoded` POST whose body carries `Action=<Operation>`, answered
//! with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rule under test: `CreateNetworkingFlexCostAllocationPolicy` accepts exactly the cost
//! dimensions the named network resource type's own document publishes, compared
//! case-sensitively, and refuses anything else with HTTP 400 `InvalidParameterValue` and the
//! sentence `Value for parameter '<Document>' is not valid. Reason: Invalid dimension for
//! <family>: '<value>'. Allowed: [<the dimensions that type publishes>]`, storing nothing.
//!
//! The rows differ along what that generalises over: which resource type (so which document
//! member, which family name and which published set), and how the offending value misses the
//! set — a word in no catalog at all, a word another resource type publishes, a correctly
//! spelled word in the wrong case, and a word carrying separator noise. Each type's own
//! published words are driven too, as the positive control that the refusal fires only outside
//! the set.

use ec2::state::ComAmazonawsEc2Amazonec2State as Ec2State;
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{error_code, error_message};
use super::wire::{Param, param};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The code EC2 refuses a value outside a published set with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// One network resource type as a row names it: the wire word, the request member its policy
/// document arrives under, the family name EC2's dimension refusal words it with, and the cost
/// dimensions that document publishes.
///
/// The published sets are each member's own documentation — "valid values are `data-transfer`
/// and `data-processing`" (`NatFlexCostAllocationPolicyDocument$Dimensions`) and "the only valid
/// value is `data-transfer`" (`InstanceFlexCostAllocationPolicyDocument$Dimensions`,
/// `PcxFlexCostAllocationPolicyDocument$Dimensions`):
///
/// ```text
/// smithy_query(query="doc",shape="NatFlexCostAllocationPolicyDocument",member="Dimensions",model_path="services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json")
/// ```
struct ResourceType {
    network_resource_type: &'static str,
    document_member: &'static str,
    family: &'static str,
    published: &'static [&'static str],
}

/// Every resource type a policy document belongs to, so the rule is read over all three rather
/// than over the one a recording happened to carry.
const RESOURCE_TYPES: [ResourceType; 3] = [
    ResourceType {
        network_resource_type: "natgw",
        document_member: "NatFcaPolicyDocument",
        family: "NAT",
        published: &["data-transfer", "data-processing"],
    },
    ResourceType {
        network_resource_type: "pcx",
        document_member: "PcxFcaPolicyDocument",
        family: "VPC Peering",
        published: &["data-transfer"],
    },
    ResourceType {
        network_resource_type: "ec2",
        document_member: "InstanceFcaPolicyDocument",
        family: "EC2",
        published: &["data-transfer"],
    },
];

/// The reporting granularity every row carries: "`vpc`" is published by all three documents, so
/// it holds the granularity fixed while the dimensions vary.
const GRANULARITY: &str = "vpc";

/// The form fields one policy document arrives as, as ec2Query flattens a nested structure.
fn document_params(member: &str, dimensions: &[&str]) -> Vec<Param> {
    let mut params = vec![param(
        &format!("{member}.ReportingGranularity.1"),
        GRANULARITY,
    )];
    for (index, dimension) in dimensions.iter().enumerate() {
        params.push(param(
            &format!("{member}.Dimensions.{}", index + 1),
            dimension,
        ));
    }
    params
}

/// One `CreateNetworkingFlexCostAllocationPolicy` call naming `dimensions` for `resource`.
async fn create(
    router: &MultiServiceRouter,
    resource: &ResourceType,
    dimensions: &[&str],
) -> (u16, String) {
    let params: Vec<Param> = [param(
        "NetworkResourceType",
        resource.network_resource_type,
    )]
    .into_iter()
    .chain(document_params(resource.document_member, dimensions))
    .collect();
    super::ec2_query::call(
        router,
        REGION,
        "CreateNetworkingFlexCostAllocationPolicy",
        &params,
    )
    .await
}

/// How many policies the store holds — what a refusal must leave untouched.
fn stored_policies(engine: &engine::InMemoryEngine) -> usize {
    engine
        .state::<Ec2State>()
        .lock()
        .flex_cost_allocation_policies
        .len()
}

/// The sentence EC2 refuses `value` for `resource` with.
fn expected_message(resource: &ResourceType, value: &str) -> String {
    format!(
        "Value for parameter '{}' is not valid. Reason: Invalid dimension for {}: '{value}'. \
         Allowed: [{}]",
        resource.document_member,
        resource.family,
        resource.published.join(", ")
    )
}

/// A cost dimension outside the set the named resource type publishes is refused with EC2's own
/// code and sentence, whichever type it was named for and however it misses the set, and nothing
/// is stored.
#[tokio::test]
async fn a_dimension_outside_the_published_set_is_refused_as_aws_words_it() {
    let (router, engine) = super::ec2_query::emulator();

    for resource in &RESOURCE_TYPES {
        // A word in no catalog at all, a word carrying separator noise, and the published words
        // in the wrong case — the comparison is case-sensitive, so a miscased word misses the
        // set as surely as an unknown one. `data-processing` is in the modelled catalog but
        // published only for a NAT gateway, so it is a row for every other type.
        let mut rejected = vec![
            "data-storage".to_string(),
            "data transfer".to_string(),
            "Data-Processing".to_string(),
        ];
        for published in resource.published {
            rejected.push(published.to_uppercase());
        }
        if !resource.published.contains(&"data-processing") {
            rejected.push("data-processing".to_string());
        }

        for value in rejected {
            let case = format!("{} names {value:?}", resource.network_resource_type);
            let (status, body) = create(&router, resource, &[value.as_str()]).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with body {body}"
            );
            let code = error_code(&body);
            assert_eq!(
                code, INVALID_PARAMETER_VALUE,
                "case {case:?}: expected the code {INVALID_PARAMETER_VALUE:?}, got {code:?} from \
                 {body}"
            );
            let message = error_message(&body);
            let expected = expected_message(resource, &value);
            assert_eq!(
                message, expected,
                "case {case:?}: expected the message {expected:?}, got {message:?}"
            );
            assert_eq!(
                stored_policies(&engine),
                0,
                "case {case:?}: a refused create must store nothing"
            );
        }
    }
}

/// The positive control of the same rule: every word a resource type's own document publishes is
/// accepted — one at a time and all of them together — so the refusal above is the set's
/// boundary rather than a blanket rejection.
#[tokio::test]
async fn every_published_dimension_of_a_resource_type_is_accepted() {
    let (router, engine) = super::ec2_query::emulator();

    let mut created = 0;
    for resource in &RESOURCE_TYPES {
        let mut accepted: Vec<Vec<&str>> =
            resource.published.iter().map(|word| vec![*word]).collect();
        if resource.published.len() > 1 {
            accepted.push(resource.published.to_vec());
        }
        for dimensions in accepted {
            let case = format!(
                "{} names {dimensions:?}",
                resource.network_resource_type
            );
            let (status, body) = create(&router, resource, &dimensions).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with body {body}"
            );
            created += 1;
            assert_eq!(
                stored_policies(&engine),
                created,
                "case {case:?}: an accepted create must store one policy"
            );
        }
    }
}
