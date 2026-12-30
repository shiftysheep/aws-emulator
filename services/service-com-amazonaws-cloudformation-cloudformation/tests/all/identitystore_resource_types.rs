// SPDX-License-Identifier: CC0-1.0

//! `AWS::IdentityStore::Group` and `AWS::IdentityStore::GroupMembership` are resource types a
//! template may DECLARE, and the catalogue entries behind the declaration say what a resource of
//! either type REPORTS.
//!
//! The rule under test: **a resource type CloudFormation publishes in its resource
//! specification is admitted by every operation that submits a template, and the `Template
//! format error: Unrecognized resource types: [<types>]` refusal under code `ValidationError`
//! is reserved for a type that does not exist at all** — with the catalogue behind that
//! admission saying what the type returns: for these two the identity is the `ResourceId` the
//! identity store MINTS, so it is service-assigned, the type's primary identifier is that
//! identifier together with the store it lives in, and the identifier alone is what `Fn::GetAtt`
//! reads — never the `<stack>-<logical-id>-<suffix>` name CloudFormation generates for a
//! resource whose declaration names none. This is the half of the rule this crate owns on its
//! own.
//!
//! What the stack then DOES with the declaration — the calls to the identity store's own
//! `CreateGroup` and `CreateGroupMembership`, the identifiers it draws, the group's display name
//! taken anew by an update, and both resources' removal with the stack — needs that service
//! mounted beside this one, so it lives in the router's own cross-service suite
//! (`core/router/tests/all/cfn_identitystore_group_estate.rs`).
//!
//! The rows differ along what the rule generalises over: which of the two types the body
//! declares, whether the group's optional `Description` is stated, which readers the outputs
//! publish the identifier through (`Ref`, the type's own `Fn::GetAtt` attribute, `Fn::Sub`), the
//! template spelling (JSON and YAML), how many resources one body declares, and whether the
//! declaration stands beside a resource of another type.

use service_com_amazonaws_cloudformation_cloudformation::state::primary_identifier;
use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    identity_is_service_assigned, published_attribute_names, replacement_properties,
};

use crate::harness::{call, create_stack, member, router, xml_text};

/// The fixed form of the refusal a type CloudFormation does not know is answered with: its
/// text, then the comma-joined unknown type names, then `]`.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The two type names a template spells, as the resource specification publishes them.
const GROUP: &str = "AWS::IdentityStore::Group";
const MEMBERSHIP: &str = "AWS::IdentityStore::GroupMembership";

/// The one `Fn::GetAtt` attribute each type publishes, which carries the identifier the store
/// minted — the first half of the pair that type's `Ref` returns.
const GROUP_ID: &str = "GroupId";
const MEMBERSHIP_ID: &str = "MembershipId";

/// A well-formed identity store id, which is what a declaration names its store by
/// (`IdentityStoreId`: `^(arn:aws[a-z-]*:identitystore::\d{12}:identitystore/)?(d-[0-9a-f]{10}|…`).
const STORE: &str = "d-9067f3a1c2";

/// A well-formed user id, which is what a membership's `MemberId` carries
/// (`ResourceId`, an 8-4-4-4-12 hexadecimal value).
const USER: &str = "a1b2c3d4-5678-90ab-cdef-aaaaaaaa1111";

/// One row: a template body declaring one or both types, and the stack name it is submitted
/// under.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // A group with only its required properties, with both readers of its identity
        // published side by side.
        Row {
            case: "a group with no description, Ref beside Fn::GetAtt GroupId",
            stack_name: "identitystore-group-admitted",
            template: format!(
                r#"{{"AWSTemplateFormatVersion": "2010-09-09",
                     "Resources": {{"Group": {{"Type": "{GROUP}",
                       "Properties": {{"IdentityStoreId": "{STORE}",
                         "DisplayName": "platform-engineers"}}}}}},
                     "Outputs": {{"GroupRef": {{"Value": {{"Ref": "Group"}}}},
                       "GroupId": {{"Value": {{"Fn::GetAtt": ["Group", "{GROUP_ID}"]}}}}}}}}"#
            ),
        },
        // The same type with its optional `Description` stated, read back through `Fn::Sub`.
        Row {
            case: "a group with a description, read through Fn::Sub",
            stack_name: "identitystore-group-described",
            template: format!(
                r#"{{"Resources": {{"Group": {{"Type": "{GROUP}",
                       "Properties": {{"IdentityStoreId": "{STORE}",
                         "DisplayName": "security-reviewers",
                         "Description": "reviews every production change"}}}}}},
                     "Outputs": {{"GroupSubstituted": {{"Value": {{"Fn::Sub": "${{Group}}"}}}}}}}}"#
            ),
        },
        // A MEMBERSHIP on its own, naming a group and a member by id.
        Row {
            case: "a membership alone",
            stack_name: "identitystore-membership-admitted",
            template: format!(
                r#"{{"Resources": {{"Membership": {{"Type": "{MEMBERSHIP}",
                       "Properties": {{"IdentityStoreId": "{STORE}",
                         "GroupId": "b2c3d4e5-6789-01ab-cdef-bbbbbbbb2222",
                         "MemberId": {{"UserId": "{USER}"}}}}}}}},
                     "Outputs": {{"MembershipId": {{"Value":
                       {{"Fn::GetAtt": ["Membership", "{MEMBERSHIP_ID}"]}}}}}}}}"#
            ),
        },
        // Both types in one body, the membership reading the group through `Ref`.
        Row {
            case: "a group and a membership that reads its minted id",
            stack_name: "identitystore-group-and-membership",
            template: format!(
                r#"{{"Resources": {{
                     "Group": {{"Type": "{GROUP}",
                       "Properties": {{"IdentityStoreId": "{STORE}",
                         "DisplayName": "release-managers"}}}},
                     "Membership": {{"Type": "{MEMBERSHIP}",
                       "Properties": {{"IdentityStoreId": "{STORE}",
                         "GroupId": {{"Fn::GetAtt": ["Group", "{GROUP_ID}"]}},
                         "MemberId": {{"UserId": "{USER}"}}}}}}}}}}"#
            ),
        },
        // The YAML spelling with a short-form intrinsic.
        Row {
            case: "the YAML spelling",
            stack_name: "identitystore-group-yaml",
            template: format!(
                "\
Resources:
  Directory:
    Type: {GROUP}
    Properties:
      IdentityStoreId: {STORE}
      DisplayName: data-stewards
Outputs:
  GroupId:
    Value: !GetAtt Directory.{GROUP_ID}
"
            ),
        },
        // Two groups in one body, beside a resource of another type: the catalogue admits
        // every type a body declares or none of them.
        Row {
            case: "two groups beside a resource of another type",
            stack_name: "identitystore-group-mixed",
            template: format!(
                r#"{{"Resources": {{
                     "First": {{"Type": "{GROUP}",
                       "Properties": {{"IdentityStoreId": "{STORE}",
                         "DisplayName": "first-group"}}}},
                     "Second": {{"Type": "{GROUP}",
                       "Properties": {{"IdentityStoreId": "{STORE}",
                         "DisplayName": "second-group"}}}},
                     "Topic": {{"Type": "AWS::SNS::Topic",
                       "Properties": {{"TopicName": "identitystore-group-topic"}}}}}}}}"#
            ),
        },
    ]
}

/// Assert one answer admitted the body rather than refusing its resource types.
fn assert_admitted(case: &str, status: u16, body: &str) {
    let message = xml_text(body, "Message").unwrap_or_default();
    assert!(
        !message.starts_with(UNRECOGNIZED_PREFIX),
        "case {case:?}: expected a type Amazon Web Services publishes to be recognised, got \
         {message:?}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 for a body declaring a published type, got {status} \
         with body {body}"
    );
}

/// Every operation that submits a template for deployment admits a body declaring either type,
/// and so does the operation whose whole answer is a verdict on the body.
#[tokio::test]
async fn every_operation_that_takes_a_template_admits_the_identity_store_types() {
    for row in rows() {
        let router = router();
        let (status, body) = create_stack(&router, row.stack_name, &row.template, &[]).await;
        assert_admitted(row.case, status, &body);
        let stack_id = xml_text(&body, "StackId").unwrap_or_default();
        assert!(
            stack_id.contains(":stack/"),
            "case {:?}: expected CreateStack to answer a stack id, got {body}",
            row.case
        );

        let (status, body) = call(
            &router,
            "ValidateTemplate",
            &[member("TemplateBody", &row.template)],
        )
        .await;
        assert_admitted(row.case, status, &body);

        let (status, body) = call(
            &router,
            "CreateChangeSet",
            &[
                member("StackName", &format!("{}-change-set", row.stack_name)),
                member("ChangeSetName", "a-change-set"),
                member("ChangeSetType", "CREATE"),
                member("TemplateBody", &row.template),
            ],
        )
        .await;
        assert_admitted(row.case, status, &body);
    }
}

/// The refusal the admission above is the counterpart of: a type in the same namespace that
/// CloudFormation publishes NO resource type for is still answered with the unrecognized-types
/// refusal, naming every type the body declared that does not exist and creating nothing.
#[tokio::test]
async fn a_type_the_namespace_does_not_publish_is_still_refused() {
    // (the declared types, the names the refusal must list, in declaration order)
    let cases: &[(&[&str], &str)] = &[
        (&["AWS::IdentityStore::Groups"], "AWS::IdentityStore::Groups"),
        (
            &["AWS::IdentityStore::Membership"],
            "AWS::IdentityStore::Membership",
        ),
        (
            &[GROUP, "AWS::IdentityStore::NotAThing"],
            "AWS::IdentityStore::NotAThing",
        ),
    ];
    for (declared, expected) in cases {
        let router = router();
        let resources = declared
            .iter()
            .enumerate()
            .map(|(index, resource_type)| format!(r#""R{index}": {{"Type": "{resource_type}"}}"#))
            .collect::<Vec<String>>()
            .join(", ");
        let template = format!(r#"{{"Resources": {{{resources}}}}}"#);
        let (status, body) =
            create_stack(&router, "identitystore-unrecognized", &template, &[]).await;
        assert_eq!(
            status, 400,
            "case {declared:?}: expected HTTP 400 for an unpublished type, got {status} with \
             body {body}"
        );
        let message = xml_text(&body, "Message").unwrap_or_default();
        assert_eq!(
            message,
            format!("{UNRECOGNIZED_PREFIX}{expected}]"),
            "case {declared:?}: expected the unrecognized-types refusal naming {expected:?}, \
             got {message:?}"
        );
        let code = xml_text(&body, "Code").unwrap_or_default();
        assert_eq!(
            code, "ValidationError",
            "case {declared:?}: expected the refusal under ValidationError, got {code:?}"
        );
    }
}

/// The catalogue entries the rule rests on, for BOTH types: each is published and recognised,
/// its identity is the one the identity store assigns, the one return value it publishes is the
/// identifier that store minted, the primary identifier a client names an existing resource by
/// is that identifier together with the store it lives in, and the properties a resource of it
/// cannot take anew are the ones no call of that API states for a resource that exists.
#[test]
fn the_catalogue_publishes_the_identity_store_types_and_what_they_return() {
    // (the type, its one published attribute, the properties that replace a resource of it)
    let rows: &[(&str, &str, &[&str])] = &[
        // A group keeps the store it lives in; `UpdateGroup` takes its display name and its
        // description, so neither of those replaces it.
        (GROUP, GROUP_ID, &["IdentityStoreId"]),
        // A membership IS the binding its three properties name, and that API publishes no
        // call that re-points one.
        (
            MEMBERSHIP,
            MEMBERSHIP_ID,
            &["GroupId", "IdentityStoreId", "MemberId"],
        ),
    ];
    for (resource_type, attribute, replacing) in rows {
        assert!(
            AWS_RESOURCE_TYPES.contains(resource_type),
            "case {resource_type:?}: expected the type in the published catalogue, it is absent"
        );
        assert!(
            is_published(resource_type) && is_recognized(resource_type),
            "case {resource_type:?}: expected a type a template may declare, it is not"
        );
        assert!(
            identity_is_service_assigned(resource_type),
            "case {resource_type:?}: expected the identity to be the one the identity store \
             assigns, it is not"
        );
        assert_eq!(
            published_attribute_names(resource_type),
            &[*attribute],
            "case {resource_type:?}: expected {attribute:?} to be the one published return \
             value, got {:?}",
            published_attribute_names(resource_type)
        );
        // Every call of that API on one of these resources takes the store beside the
        // resource's own id, so the id names no resource on its own: the primary identifier is
        // the pair, in the order the identity is joined in.
        assert_eq!(
            primary_identifier::properties(resource_type),
            vec![attribute.to_string(), "IdentityStoreId".to_string()],
            "case {resource_type:?}: expected the minted identifier and the store to be the \
             primary identifier, got {:?}",
            primary_identifier::properties(resource_type)
        );
        assert_eq!(
            replacement_properties(resource_type),
            *replacing,
            "case {resource_type:?}: expected {replacing:?} to be the create-only properties, \
             got {:?}",
            replacement_properties(resource_type)
        );
    }
    // The catalogue is a list of names, not a shape test: a name it does not carry stays
    // unrecognised however close it is to one it does.
    for misspelled in [
        "AWS::IdentityStore::Groups",
        "AWS::IdentityStore::GroupMemberships",
        "AWS::IdentityStore::User",
        "AWS::Identitystore::Group",
    ] {
        assert!(
            !is_recognized(misspelled),
            "case {misspelled:?}: expected the name to stay unrecognised, it is recognised"
        );
    }
}
