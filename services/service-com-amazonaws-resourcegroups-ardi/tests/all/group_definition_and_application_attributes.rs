// SPDX-License-Identifier: CC0-1.0

//! The input a group's definition and its application-group attributes are held to, end
//! to end.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the served emulator
//! uses (the harness is the lifecycle suite's `Emulator`), so these exercise the whole
//! restJson1 path: routing, boundary validation, the handler, and serialization.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one row:
//!
//! * a group holds the resources a resource query resolves or the ones the service a
//!   configuration associates it with governs, so a `CreateGroup` that supplies neither is
//!   refused naming the members that define a membership, and creates nothing — a
//!   configuration carrying only the group's own parameters associates it with no service
//!   and defines nothing either;
//! * `Criticality`, `Owner` and `DisplayName` describe the APPLICATION group alone, so an
//!   operation taking one refuses it for a group that is not one and leaves that group as
//!   it stands, while an application group stores every one of them — up to the inclusive
//!   maximum its modelled length admits;
//! * a `ListGroups` filter value the attribute it names cannot hold is refused rather than
//!   ignored: a criticality outside the modelled rank range, and a resource type this
//!   service resolves no resource of;
//! * a configuration associates the group with a service, so a `PutGroupConfiguration`
//!   whose document drops one of those items is refused naming the items it has to carry,
//!   and the stored configuration is unchanged.

use serde_json::{json, Value};

use service_com_amazonaws_resourcegroups_ardi::state::{
    APPLICATION_GROUP_CONFIGURATION_TYPE, GENERIC_CONFIGURATION_TYPE, MAX_CRITICALITY,
    MIN_CRITICALITY, UNSUPPORTED_PARAMETER_MESSAGE,
};

use super::resource_group_lifecycle::{error_code, queried_group, Emulator};

/// The message a create that defines no membership is refused with: the fixed text and
/// the two members that define one, in the wire's lowerCamel spelling.
const MISSING_PARAMETERS: &str = "One or more parameters are missing: resourceQuery, configuration";

/// A service configuration type that associates a group with a service and serves static
/// membership, used wherever a row only needs a group a configuration defines.
const HOST_MANAGEMENT: &str = "AWS::EC2::HostManagement";

/// The other static-membership service configuration type, used where a row needs a
/// SECOND service to tell one association from another.
const CAPACITY_RESERVATION_POOL: &str = "AWS::EC2::CapacityReservationPool";

/// A `ResourceQuery` over every supported resource type, the smallest membership
/// definition a create can carry.
fn tag_query() -> Value {
    json!({
        "Type": "TAG_FILTERS_1_0",
        "Query": "{\"ResourceTypeFilters\":[\"AWS::AllSupported\"],\"TagFilters\":[]}"
    })
}

/// The `Message` a response carries, or `"<none>"` when it carries none.
fn message(body: &Value) -> &str {
    body.get("Message").and_then(Value::as_str).unwrap_or("<none>")
}

/// Whether the group `name` is stored in `us-east-1`.
async fn exists(emulator: &Emulator, name: &str) -> bool {
    let (status, _) = emulator.call("/get-group", &json!({ "Group": name })).await;
    status == 200
}

/// The creates that define no membership. The rows differ along WHAT the request carries
/// beside its name: nothing, the other describable members, an empty configuration list,
/// and a configuration carrying the group's own parameters alone — with and without
/// parameters on that item.
fn undefined_creates() -> Vec<(&'static str, Value)> {
    vec![
        ("the required Name alone", json!({ "Name": "undefined-0" })),
        (
            "a name and a description",
            json!({ "Name": "undefined-1", "Description": "defines nothing" }),
        ),
        (
            "a name and tags",
            json!({ "Name": "undefined-2", "Tags": { "Stage": "Test" } }),
        ),
        (
            "an empty configuration list",
            json!({ "Name": "undefined-3", "Configuration": [] }),
        ),
        (
            "the group's own parameters alone",
            json!({
                "Name": "undefined-4",
                "Configuration": [{ "Type": GENERIC_CONFIGURATION_TYPE }]
            }),
        ),
        (
            "the group's own parameters, carrying parameters",
            json!({
                "Name": "undefined-5",
                "Configuration": [{
                    "Type": GENERIC_CONFIGURATION_TYPE,
                    "Parameters": [{ "Name": "deletion-protection", "Values": ["UNLESS_EMPTY"] }]
                }]
            }),
        ),
    ]
}

/// The creates that DO define a membership, which is the other side of the same rule: a
/// resource query of either modelled type, a service configuration, and a service
/// configuration beside the group's own parameters.
fn defined_creates() -> Vec<(&'static str, Value)> {
    vec![
        (
            "a tag-filter resource query",
            json!({ "Name": "defined-0", "ResourceQuery": tag_query() }),
        ),
        (
            "a CloudFormation-stack resource query",
            json!({
                "Name": "defined-1",
                "ResourceQuery": {
                    "Type": "CLOUDFORMATION_STACK_1_0",
                    "Query": "{\"StackIdentifier\":\"demo-stack\"}"
                }
            }),
        ),
        (
            "a service configuration",
            json!({ "Name": "defined-2", "Configuration": [{ "Type": HOST_MANAGEMENT }] }),
        ),
        (
            "a service configuration beside the group's own parameters",
            json!({
                "Name": "defined-3",
                "Configuration": [
                    { "Type": GENERIC_CONFIGURATION_TYPE },
                    { "Type": CAPACITY_RESERVATION_POOL }
                ]
            }),
        ),
        (
            "the configuration that declares an application group",
            json!({
                "Name": "defined-4",
                "Configuration": [{ "Type": APPLICATION_GROUP_CONFIGURATION_TYPE }]
            }),
        ),
    ]
}

/// A create that supplies neither a resource query nor a service configuration is refused
/// with the missing-parameters sentence and creates nothing; one that supplies either is
/// served.
#[tokio::test]
async fn a_create_that_defines_no_membership_is_refused_and_creates_nothing() {
    let emulator = Emulator::new();
    for (case, request) in undefined_creates() {
        let name = request["Name"].as_str().expect("the row names the group");
        let (status, body) = emulator.call("/groups", &request).await;
        assert_eq!(
            (status, error_code(&body)),
            (400, "BadRequestException"),
            "case {case:?}: expected 400 BadRequestException, got {status} {body}",
        );
        assert_eq!(
            message(&body),
            MISSING_PARAMETERS,
            "case {case:?}: expected the missing-parameters sentence, got {body}",
        );
        assert!(
            !exists(&emulator, name).await,
            "case {case:?}: a refused create must store nothing, but {name} reads back",
        );
    }

    for (case, request) in defined_creates() {
        let name = request["Name"]
            .as_str()
            .expect("the row names the group")
            .to_string();
        let (status, body) = emulator.call("/groups", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to be served, got {status} {body}",
        );
        assert!(
            exists(&emulator, &name).await,
            "case {case:?}: expected {name} to read back after the create, got {body}",
        );
    }
}

/// One row of the application-attribute table: the members a request carries beside the
/// group identifier.
fn application_attributes() -> Vec<(&'static str, Value)> {
    vec![
        ("the criticality alone", json!({ "Criticality": 5 })),
        ("the owner alone", json!({ "Owner": "sre@example.com" })),
        ("the display name alone", json!({ "DisplayName": "Probe" })),
        (
            "every one of them at once",
            json!({
                "Criticality": MIN_CRITICALITY,
                "Owner": "owner@example.com",
                "DisplayName": "Every Attribute"
            }),
        ),
        (
            "the criticality at the least critical rank",
            json!({ "Criticality": MAX_CRITICALITY }),
        ),
    ]
}

/// The group forms that are NOT application groups: a queried group and a group each
/// other service configuration associates.
fn non_application_groups() -> Vec<(&'static str, Value)> {
    vec![
        ("a tag-queried group", tag_query()),
        ("a host-management group", json!([{ "Type": HOST_MANAGEMENT }])),
        (
            "a capacity-reservation-pool group",
            json!([{ "Type": CAPACITY_RESERVATION_POOL }]),
        ),
        (
            "a group configured as a CloudFormation stack",
            json!([{ "Type": "AWS::CloudFormation::Stack" }]),
        ),
    ]
}

/// A `CreateGroup` request for `name` of the form `definition` describes: a `ResourceQuery`
/// when the row carries the query structure, else the `Configuration` list it carries.
fn create_of(name: &str, definition: &Value) -> Value {
    let mut request = json!({ "Name": name });
    if definition.is_array() {
        request["Configuration"] = definition.clone();
    } else {
        request["ResourceQuery"] = definition.clone();
    }
    request
}

/// Every operation that takes an application-group attribute refuses it for a group that
/// is not an application group, with the one fixed sentence, and changes nothing.
#[tokio::test]
async fn application_attributes_are_refused_for_a_group_that_is_not_one() {
    for (form, definition) in non_application_groups() {
        for (attributes_case, attributes) in application_attributes() {
            let case = format!("{form} with {attributes_case}");
            let emulator = Emulator::new();
            let name = "attribute-probe";

            // The create that would store them is refused, and stores nothing.
            let mut create = create_of(name, &definition);
            for (member, value) in attributes.as_object().expect("the row is an object") {
                create[member] = value.clone();
            }
            let (status, body) = emulator.call("/groups", &create).await;
            assert_eq!(
                (status, error_code(&body)),
                (400, "BadRequestException"),
                "case {case:?}: expected CreateGroup to answer 400 BadRequestException, \
                 got {status} {body}",
            );
            assert_eq!(
                message(&body),
                UNSUPPORTED_PARAMETER_MESSAGE,
                "case {case:?}: expected the unsupported-parameter sentence from \
                 CreateGroup, got {body}",
            );
            assert!(
                !exists(&emulator, name).await,
                "case {case:?}: a refused create must store nothing, but {name} reads back",
            );

            // And so is the update that would replace them on a stored group of that
            // form, which is left exactly as it was.
            emulator.ok("/groups", &create_of(name, &definition)).await;
            let before = emulator.ok("/get-group", &json!({ "Group": name })).await;
            let mut update = attributes.clone();
            update["Group"] = json!(name);
            let (status, body) = emulator.call("/update-group", &update).await;
            assert_eq!(
                (status, error_code(&body)),
                (400, "BadRequestException"),
                "case {case:?}: expected UpdateGroup to answer 400 BadRequestException, \
                 got {status} {body}",
            );
            assert_eq!(
                message(&body),
                UNSUPPORTED_PARAMETER_MESSAGE,
                "case {case:?}: expected the unsupported-parameter sentence from \
                 UpdateGroup, got {body}",
            );
            let after = emulator.ok("/get-group", &json!({ "Group": name })).await;
            assert_eq!(
                after["Group"], before["Group"],
                "case {case:?}: a refused update must leave the group as it stands, \
                 expected {}, got {}",
                before["Group"], after["Group"],
            );

            // A description is no application attribute, so the same group takes one.
            let (status, body) = emulator
                .call(
                    "/update-group",
                    &json!({ "Group": name, "Description": "still updatable" }),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the group to still take a description, \
                 got {status} {body}",
            );
        }
    }
}

/// An application group stores every application attribute, through the create and
/// through the update, and reads them back.
#[tokio::test]
async fn an_application_group_stores_every_application_attribute() {
    for (attributes_case, attributes) in application_attributes() {
        let emulator = Emulator::new();
        let name = "application-attributes";
        let mut create = json!({
            "Name": name,
            "Configuration": [{ "Type": APPLICATION_GROUP_CONFIGURATION_TYPE }]
        });
        for (member, value) in attributes.as_object().expect("the row is an object") {
            create[member] = value.clone();
        }
        let created = emulator.ok("/groups", &create).await;
        for (member, value) in attributes.as_object().expect("the row is an object") {
            assert_eq!(
                created["Group"].get(member),
                Some(value),
                "case {attributes_case:?}: expected the create to store Group.{member} \
                 {value}, got {}",
                created["Group"],
            );
        }

        // The update replaces them on the same group, and the read reports what it wrote.
        let mut update = attributes.clone();
        update["Group"] = json!(name);
        let updated = emulator.ok("/update-group", &update).await;
        let read = emulator.ok("/get-group", &json!({ "Group": name })).await;
        assert_eq!(
            read["Group"], updated["Group"],
            "case {attributes_case:?}: expected the stored group to be the updated one, \
             got {}",
            read["Group"],
        );
    }
}

/// The length the modelled `Owner` and `DisplayName` admit
/// (`smithy_query(query="shape",shape="Owner,DisplayName")`, length 0..300), which is
/// INCLUSIVE: a value of exactly this length is stored and one character more is refused.
const MAX_OWNER_LENGTH: usize = 300;

/// `Owner` and `DisplayName` are served at the inclusive maximum of their modelled length
/// and refused one character past it, with nothing stored for the refusal.
#[tokio::test]
async fn an_application_attribute_at_its_published_length_is_stored() {
    for member in ["Owner", "DisplayName"] {
        for (case, length, served) in [
            ("the empty value the minimum admits", 0usize, true),
            ("one character", 1, true),
            ("the inclusive maximum", MAX_OWNER_LENGTH, true),
            ("one character past the maximum", MAX_OWNER_LENGTH + 1, false),
        ] {
            let emulator = Emulator::new();
            let name = "length-probe";
            let value = "o".repeat(length);
            let mut create = json!({
                "Name": name,
                "Configuration": [{ "Type": APPLICATION_GROUP_CONFIGURATION_TYPE }]
            });
            create[member] = json!(value);
            let (status, body) = emulator.call("/groups", &create).await;
            if !served {
                assert_eq!(
                    (status, error_code(&body)),
                    (400, "BadRequestException"),
                    "case {member} {case:?} ({length} characters): expected 400 \
                     BadRequestException, got {status} {body}",
                );
                assert!(
                    !exists(&emulator, name).await,
                    "case {member} {case:?}: a refused create must store nothing, but \
                     {name} reads back",
                );
                continue;
            }
            assert_eq!(
                status, 200,
                "case {member} {case:?} ({length} characters): expected the create to be \
                 served, got {status} {body}",
            );
            assert_eq!(
                body["Group"][member].as_str(),
                Some(value.as_str()),
                "case {member} {case:?}: expected the create to report the value it \
                 stored, got {}",
                body["Group"],
            );
            let read = emulator.ok("/get-group", &json!({ "Group": name })).await;
            assert_eq!(
                read["Group"][member].as_str(),
                Some(value.as_str()),
                "case {member} {case:?}: expected the stored value to read back, got {}",
                read["Group"],
            );
        }
    }
}

/// The `ListGroups` filter values each attribute cannot hold, as (the filter name, the
/// value, the fixed text the refusal opens with) — a criticality outside the modelled
/// rank range in each of the forms a caller writes one, and a resource type this service
/// resolves no resource of.
fn refused_filter_values() -> Vec<(&'static str, &'static str, &'static str)> {
    let criticality = "Criticality value is not valid: ";
    let resource_type = "The resource types specified as filters in the request are not valid: ";
    vec![
        ("criticality", "eleven", criticality),
        ("criticality", "11", criticality),
        ("criticality", "0", criticality),
        ("criticality", "-1", criticality),
        ("criticality", "1.5", criticality),
        ("criticality", " 5", criticality),
        // A CONFIGURATION type is not a resource type, and neither is a name no
        // resource of the account can have.
        ("resource-type", "AWS::Not::AType", resource_type),
        ("resource-type", HOST_MANAGEMENT, resource_type),
        ("resource-type", "aws::s3::bucket", resource_type),
    ]
}

/// A filter value the attribute it names cannot hold is refused with the sentence for its
/// class, carrying the value the request sent; a value the attribute can hold is answered
/// with a listing.
#[tokio::test]
async fn a_listing_refuses_a_filter_value_its_attribute_cannot_hold() {
    let emulator = Emulator::new();
    emulator.ok("/groups", &queried_group("listed")).await;

    for (filter, value, fixed) in refused_filter_values() {
        let case = format!("{filter}={value:?}");
        let (status, body) = emulator
            .call(
                "/groups-list",
                &json!({ "Filters": [{ "Name": filter, "Values": [value] }] }),
            )
            .await;
        assert_eq!(
            (status, error_code(&body)),
            (400, "BadRequestException"),
            "case {case:?}: expected 400 BadRequestException, got {status} {body}",
        );
        assert_eq!(
            message(&body),
            format!("{fixed}{value}"),
            "case {case:?}: expected the refusal to name the value it refused, got {body}",
        );
    }

    // Every rank the modelled range admits is a value the attribute can hold, and so is
    // every resource type a stored query may name.
    for rank in MIN_CRITICALITY..=MAX_CRITICALITY {
        let case = format!("criticality={rank}");
        let (status, body) = emulator
            .call(
                "/groups-list",
                &json!({ "Filters": [{ "Name": "criticality", "Values": [rank.to_string()] }] }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected a 200 listing, got {status} {body}",
        );
    }
    for resource_type in ["AWS::AllSupported", "AWS::S3::Bucket", "AWS::EC2::Instance"] {
        let case = format!("resource-type={resource_type:?}");
        let (status, body) = emulator
            .call(
                "/groups-list",
                &json!({ "Filters": [{ "Name": "resource-type", "Values": [resource_type] }] }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected a 200 listing, got {status} {body}",
        );
    }
}

/// One row of the configuration-update table: the configuration the group holds, the one a
/// put carries, and the items the refusal must name — empty for a put the rule serves.
struct UpdateCase {
    label: &'static str,
    held: Value,
    supplied: Value,
    missing: Vec<&'static str>,
}

/// The configuration updates the rule is asserted over. The rows differ along what the put
/// drops: the group's only service item, one of two, both, and nothing at all — the last
/// group being the puts the rule serves.
fn configuration_updates() -> Vec<UpdateCase> {
    vec![
        UpdateCase {
            label: "a put that drops the group's only service item",
            held: json!([{ "Type": CAPACITY_RESERVATION_POOL }]),
            supplied: json!([{ "Type": GENERIC_CONFIGURATION_TYPE }]),
            missing: vec![CAPACITY_RESERVATION_POOL],
        },
        UpdateCase {
            label: "a put that replaces one service item with another",
            held: json!([{ "Type": HOST_MANAGEMENT }]),
            supplied: json!([{ "Type": CAPACITY_RESERVATION_POOL }]),
            missing: vec![HOST_MANAGEMENT],
        },
        UpdateCase {
            label: "a put that carries no configuration item at all",
            held: json!([{ "Type": HOST_MANAGEMENT }]),
            supplied: json!([]),
            missing: vec![HOST_MANAGEMENT],
        },
        UpdateCase {
            label: "a put that drops one of two service items",
            held: json!([
                { "Type": HOST_MANAGEMENT },
                { "Type": CAPACITY_RESERVATION_POOL }
            ]),
            supplied: json!([{ "Type": HOST_MANAGEMENT }]),
            missing: vec![CAPACITY_RESERVATION_POOL],
        },
        UpdateCase {
            label: "a put that drops both of the group's service items",
            held: json!([
                { "Type": HOST_MANAGEMENT },
                { "Type": CAPACITY_RESERVATION_POOL }
            ]),
            supplied: json!([{ "Type": GENERIC_CONFIGURATION_TYPE }]),
            missing: vec![HOST_MANAGEMENT, CAPACITY_RESERVATION_POOL],
        },
        UpdateCase {
            label: "a put that keeps the service item and adds the group's parameters",
            held: json!([{ "Type": HOST_MANAGEMENT }]),
            supplied: json!([
                { "Type": HOST_MANAGEMENT },
                {
                    "Type": GENERIC_CONFIGURATION_TYPE,
                    "Parameters": [{ "Name": "deletion-protection", "Values": ["DISABLED"] }]
                }
            ]),
            missing: Vec::new(),
        },
        UpdateCase {
            label: "a put that keeps the service item and drops the group's parameters",
            held: json!([
                { "Type": CAPACITY_RESERVATION_POOL },
                { "Type": GENERIC_CONFIGURATION_TYPE }
            ]),
            supplied: json!([{ "Type": CAPACITY_RESERVATION_POOL }]),
            missing: Vec::new(),
        },
        UpdateCase {
            label: "a put that adds a second service item",
            held: json!([{ "Type": HOST_MANAGEMENT }]),
            supplied: json!([
                { "Type": HOST_MANAGEMENT },
                { "Type": CAPACITY_RESERVATION_POOL }
            ]),
            missing: Vec::new(),
        },
    ]
}

/// A configuration update that would leave the group associated with a service it is
/// associated with no longer is refused, naming the items it has to carry, and the stored
/// configuration is unchanged; one that keeps them is accepted.
#[tokio::test]
async fn a_configuration_update_keeps_every_service_the_group_is_associated_with() {
    for case in configuration_updates() {
        let label = case.label;
        let emulator = Emulator::new();
        let name = "configuration-update";
        emulator
            .ok(
                "/groups",
                &json!({ "Name": name, "Configuration": case.held.clone() }),
            )
            .await;

        let (status, body) = emulator
            .call(
                "/put-group-configuration",
                &json!({ "Group": name, "Configuration": case.supplied.clone() }),
            )
            .await;
        if case.missing.is_empty() {
            assert_eq!(
                status, 202,
                "case {label:?}: expected the put to be accepted with 202, \
                 got {status} {body}",
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&body)),
            (400, "BadRequestException"),
            "case {label:?}: expected 400 BadRequestException, got {status} {body}",
        );
        assert_eq!(
            message(&body),
            format!(
                "One or more configuration are missing: {}",
                case.missing.join(", ")
            ),
            "case {label:?}: expected the refusal to name the items the document has to \
             carry, got {body}",
        );
        // The refusal wrote nothing: the configuration in effect is the one the create
        // stored, with no update in flight beside it.
        let read = emulator
            .ok("/get-group-configuration", &json!({ "Group": name }))
            .await;
        assert_eq!(
            read["GroupConfiguration"]["Configuration"], case.held,
            "case {label:?}: expected the stored configuration to be unchanged, got {read}",
        );
        assert!(
            read["GroupConfiguration"].get("ProposedConfiguration").is_none(),
            "case {label:?}: a refused put must propose nothing, got {read}",
        );
    }
}
