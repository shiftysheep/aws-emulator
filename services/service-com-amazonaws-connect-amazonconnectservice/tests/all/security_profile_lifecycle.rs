// SPDX-License-Identifier: CC0-1.0

//! `CreateSecurityProfile` and the read behind it, driven over HTTP through the same
//! `MultiServiceRouter` the emulator serves with.
//!
//! RULE under test: a create of a security profile mints an identifier inside the addressed
//! instance, stores the whole profile the request describes under the instance's own ARN plus
//! the security-profile segment, and `DescribeSecurityProfile` reports that stored profile
//! back — so every member the create carried reads back as it was sent, the profile is
//! reported as customer managed, and an instance the account does not hold, a name the
//! instance already holds, and a hierarchy restriction on a resource the model does not
//! document are refused instead of stored.
//!
//! Each rule is asserted over a TABLE of inputs rather than over one recorded call. The rows
//! differ along what the rule generalises over:
//!
//! * whether the profile carries a description, permissions, applications, flow modules, AI
//!   agents or a granular access control configuration, and how many of each;
//! * which sub-structures of that granular access control configuration the create names, and
//!   which the service fills in itself;
//! * how it restricts access — by tags, by the resources those tags narrow, by hierarchy
//!   group, or not at all — at the published collection bounds;
//! * whether it carries tags;
//! * the published length bounds of `SecurityProfileName` and `Description`, and the
//!   character set the name's published expression admits;
//! * each way a request can address an instance or a resource the store does not hold, and a
//!   name the instance already holds.

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state::{
    HIERARCHY_RESTRICTED_RESOURCE_NAMES, SECURITY_PROFILE_SEGMENT,
    SECURITY_PROFILE_TYPE_CUSTOMER_MANAGED,
};

use super::harness::{
    connect_managed, looks_like_a_uuid, Answer, Connect, ABSENT_ID, RESOURCE_NOT_FOUND,
};

/// The modelled `@length` bounds of `com.amazonaws.connect#CreateSecurityProfileName`
/// (`smithy_query(query="operation",operation="CreateSecurityProfile")` -> `SecurityProfileName`
/// length min 1 max 127).
const SECURITY_PROFILE_NAME_MAX_LENGTH: usize = 127;

/// The modelled `@length` maximum of `com.amazonaws.connect#SecurityProfileDescription`
/// (`smithy_query(query="operation",operation="CreateSecurityProfile")` -> `Description` length
/// min 0 max 250).
const SECURITY_PROFILE_DESCRIPTION_MAX_LENGTH: usize = 250;

/// The modelled `@length` maximum of `com.amazonaws.connect#AllowedAccessControlTags`
/// (`smithy_query(query="shape",shape="AllowedAccessControlTags")` -> length min 0 max 4).
const ALLOWED_ACCESS_CONTROL_TAGS_MAXIMUM: usize = 4;

/// The modelled `@length` maximum of `com.amazonaws.connect#TagRestrictedResourceList`
/// (`smithy_query(query="shape",shape="TagRestrictedResourceList")` -> length min 0 max 10).
const TAG_RESTRICTED_RESOURCES_MAXIMUM: usize = 10;

/// An AI agent of another service, by the ARN an association carries: `EntityArn` targets a
/// string of `@length` min 1 (`smithy_query(query="shape",shape="EntityArn")`) and the model
/// constrains it no further, so the suite uses an ARN of the service that owns an AI agent.
const AI_AGENT_ARN: &str =
    "arn:aws:wisdom:us-east-1:000000000000:ai-agent/11111111-2222-3333-4444-555555555555/EXAMPLE";

/// The security-profile calls this suite drives, on the shared fixture.
impl Connect {
    /// `CreateSecurityProfile`: `PUT /security-profiles/{InstanceId}`.
    async fn create_security_profile(&self, instance_id: &str, body: Value) -> Answer {
        self.send_answer(
            "PUT",
            &format!("/security-profiles/{instance_id}"),
            Some(body),
        )
        .await
    }

    /// `DescribeSecurityProfile`: `GET /security-profiles/{InstanceId}/{SecurityProfileId}`.
    async fn describe_security_profile(
        &self,
        instance_id: &str,
        security_profile_id: &str,
    ) -> Answer {
        self.send_answer(
            "GET",
            &format!("/security-profiles/{instance_id}/{security_profile_id}"),
            None,
        )
        .await
    }

    /// `DeleteSecurityProfile`: `DELETE /security-profiles/{InstanceId}/{SecurityProfileId}`.
    async fn delete_security_profile(
        &self,
        instance_id: &str,
        security_profile_id: &str,
    ) -> Answer {
        self.send_answer(
            "DELETE",
            &format!("/security-profiles/{instance_id}/{security_profile_id}"),
            None,
        )
        .await
    }
}

/// The sentence the security-profile plane states for a delete of a profile entities are still
/// associated with, written out here rather than read off the implementation so the suite pins
/// the text itself.
fn security_profile_in_use(
    security_profile_id: &str,
    instance_id: &str,
    entity_arns: &[String],
) -> String {
    format!(
        "Security Profile '{security_profile_id}' in instance '{instance_id}' is in use and \
         cannot be deleted. Associated entity IDs: [{}]",
        entity_arns.join(", ")
    )
}

/// The sentence the security-profile plane states for a `SecurityProfileId` the addressed
/// instance does not hold, written out here rather than read off the implementation so the
/// suite pins the text itself.
fn security_profile_not_found(security_profile_id: &str, instance_id: &str) -> String {
    format!("Security Profile '{security_profile_id}' was not found in instance '{instance_id}'.")
}

/// The `Message` of a refusal, or the whole body when it carries none.
fn message_of(answer: &Answer) -> String {
    answer.body["message"]
        .as_str()
        .or_else(|| answer.body["Message"].as_str())
        .map_or_else(|| answer.body.to_string(), str::to_string)
}

/// A map of `count` distinct access-control tag entries, for the rows that restrict access by
/// tag.
fn access_control_tags(count: usize) -> Value {
    Value::Object(
        (0..count)
            .map(|index| (format!("resourceTag/key{index}"), json!(format!("value{index}"))))
            .collect(),
    )
}

/// What a read must report for `GranularAccessControlConfiguration` on a profile created with
/// `sent`: the configuration the create named, with every sub-structure it left out filled in
/// by the service's own default — a profile is always under a data-classification
/// configuration, which allows no classification until one is named, while the data-table
/// sub-structure has no default at all.
fn applied_granular_access_control(sent: Option<Value>) -> Value {
    let mut configuration = sent.unwrap_or_else(|| json!({}));
    let classifications = configuration
        .as_object_mut()
        .expect("a granular access control configuration object")
        .entry("DataClassificationAccessControlConfiguration")
        .or_insert_with(|| json!({}));
    classifications
        .as_object_mut()
        .expect("a data-classification configuration object")
        .entry("AllowedDataClassifications")
        .or_insert_with(|| json!([]));
    configuration
}

/// One row of the round-trip table: the optional members a profile is created with, each as
/// the member name the model spells and the value the row sends.
struct Row {
    case: &'static str,
    description: Option<String>,
    extras: Vec<(&'static str, Value)>,
    /// The name this row's profile is created under, so a row can stand a published length
    /// bound or the character set of the name's expression up.
    name: String,
}

impl Row {
    fn new(case: &'static str, name: &str) -> Self {
        Self {
            case,
            description: None,
            extras: Vec::new(),
            name: name.to_string(),
        }
    }

    fn described(mut self, description: String) -> Self {
        self.description = Some(description);
        self
    }

    fn with(mut self, member: &'static str, value: Value) -> Self {
        self.extras.push((member, value));
        self
    }

    /// The `CreateSecurityProfile` body this row sends.
    fn body(&self) -> Value {
        let mut body = json!({ "SecurityProfileName": self.name });
        let object = body.as_object_mut().expect("a request body object");
        if let Some(description) = self.description.clone() {
            object.insert("Description".to_string(), json!(description));
        }
        for (member, value) in &self.extras {
            object.insert((*member).to_string(), value.clone());
        }
        body
    }

    /// What the read must report for `member`, or `None` when the row sent it not at all.
    fn sent(&self, member: &str) -> Option<Value> {
        self.extras
            .iter()
            .find(|(name, _)| *name == member)
            .map(|(_, value)| value.clone())
    }
}

#[tokio::test]
async fn every_created_security_profile_reads_back_as_it_was_created() {
    let connect = Connect::new();
    let (instance_id, instance_arn) = connect
        .create_instance(connect_managed("security-profile-round-trip"))
        .await;

    let rows: Vec<Row> = vec![
        Row::new("the name alone", "FloorAgent"),
        Row::new("a description and one permission", "Supervisor")
            .described("Front-line supervisors".to_string())
            .with("Permissions", json!(["Users.View"])),
        Row::new("several permissions", "RecordingsAnalyst")
            .described("Listens to recordings".to_string())
            .with(
                "Permissions",
                json!([
                    "Users.View",
                    "RoutingProfiles.View",
                    "ContactSearch.View",
                    "Recordings.Access",
                ]),
            ),
        Row::new("access restricted by tag, at the published maximum", "TaggedAccess")
            .with(
                "AllowedAccessControlTags",
                access_control_tags(ALLOWED_ACCESS_CONTROL_TAGS_MAXIMUM),
            )
            .with(
                "TagRestrictedResources",
                json!(["User", "SecurityProfile", "RoutingProfile"]),
            ),
        Row::new("every tag-restricted resource slot the model admits", "ManyRestricted").with(
            "TagRestrictedResources",
            Value::Array(
                (0..TAG_RESTRICTED_RESOURCES_MAXIMUM)
                    .map(|index| json!(format!("Resource{index}")))
                    .collect(),
            ),
        ),
        Row::new("access restricted by hierarchy group", "HierarchyRestricted")
            .with(
                "HierarchyRestrictedResources",
                json!(HIERARCHY_RESTRICTED_RESOURCE_NAMES),
            )
            .with("AllowedAccessControlHierarchyGroupId", json!(ABSENT_ID)),
        Row::new("applications, flow modules and AI agents", "Integrator")
            .with(
                "Applications",
                json!([
                    {
                        "Namespace": "example-app",
                        "ApplicationPermissions": ["AccessMetrics"],
                    },
                    { "Namespace": "second-app" },
                ]),
            )
            .with(
                "AllowedFlowModules",
                json!([{ "Type": "MCP", "FlowModuleId": ABSENT_ID }]),
            )
            .with("AllowedAIAgents", json!([{ "Type": "THIRD_PARTY" }])),
        Row::new("a granular access control configuration", "DataTableReader").with(
            "GranularAccessControlConfiguration",
            json!({
                "DataTableAccessControlConfiguration": {
                    "PrimaryAttributeAccessControlConfiguration": {
                        "PrimaryAttributeValues": [
                            { "AttributeName": "region", "Values": ["east", "west"] },
                        ],
                    },
                },
            }),
        ),
        // The data-classification sub-structure the wire carries: the on-disk model declares no
        // shape for it, so what a request names is what a read reports back, whichever
        // classifications it names and however many.
        Row::new("granular access control naming data classifications", "Classified").with(
            "GranularAccessControlConfiguration",
            json!({
                "DataClassificationAccessControlConfiguration": {
                    "AllowedDataClassifications": ["PUBLIC", "INTERNAL", "CONFIDENTIAL"],
                },
            }),
        ),
        Row::new("granular access control naming one data classification", "Restricted").with(
            "GranularAccessControlConfiguration",
            json!({
                "DataClassificationAccessControlConfiguration": {
                    "AllowedDataClassifications": ["PUBLIC"],
                },
            }),
        ),
        Row::new("granular access control with an empty classification structure", "Defaulted")
            .with(
                "GranularAccessControlConfiguration",
                json!({ "DataClassificationAccessControlConfiguration": {} }),
            ),
        Row::new("granular access control naming both sub-structures", "BothKinds").with(
            "GranularAccessControlConfiguration",
            json!({
                "DataTableAccessControlConfiguration": {
                    "PrimaryAttributeAccessControlConfiguration": {
                        "PrimaryAttributeValues": [
                            { "AttributeName": "tier", "Values": ["gold"] },
                        ],
                    },
                },
                "DataClassificationAccessControlConfiguration": {
                    "AllowedDataClassifications": ["INTERNAL"],
                },
            }),
        ),
        Row::new("tags, with no restriction at all", "Tagged")
            .with("Tags", json!({ "team": "support", "tier": "gold" })),
        // The published bounds of the two free-text members, and the character set the name's
        // published expression admits (`^[ a-zA-Z0-9_@-]+$`).
        Row::new("a name of one character, the published minimum", "A"),
        Row::new(
            "every character class the name's expression admits",
            "Agent _@-09",
        ),
        Row::new("a name at the published maximum", &"n".repeat(SECURITY_PROFILE_NAME_MAX_LENGTH))
            .described("d".repeat(SECURITY_PROFILE_DESCRIPTION_MAX_LENGTH)),
        Row::new("a description of no characters, the published minimum", "Empty")
            .described(String::new()),
    ];

    let mut minted: Vec<String> = Vec::new();
    for row in &rows {
        let case = row.case;
        let created = connect
            .create_security_profile(&instance_id, row.body())
            .await;
        assert_eq!(
            created.status,
            200,
            "case {case:?}: expected HTTP 200, got {} {}",
            created.status,
            message_of(&created)
        );
        let id = created.body["SecurityProfileId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a SecurityProfileId, got {}",
                    created.body
                )
            })
            .to_string();
        let arn = created.body["SecurityProfileArn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a SecurityProfileArn, got {}",
                    created.body
                )
            })
            .to_string();
        assert!(
            looks_like_a_uuid(&id),
            "case {case:?}: expected an identifier of the minted form, got {id:?}"
        );
        assert_eq!(
            arn,
            format!("{instance_arn}/{SECURITY_PROFILE_SEGMENT}/{id}"),
            "case {case:?}: expected the instance's ARN plus the security-profile segment, \
             got {arn:?}"
        );
        assert!(
            !minted.contains(&id),
            "case {case:?}: expected a fresh identifier, got {id:?} again"
        );
        minted.push(id.clone());

        // The round trip: what the create persisted is what the read reports, and reading it
        // twice reports the same thing.
        for pass in ["first read", "second read"] {
            let read = connect.describe_security_profile(&instance_id, &id).await;
            assert_eq!(
                read.status,
                200,
                "case {case:?} ({pass}): expected HTTP 200, got {} {}",
                read.status,
                message_of(&read)
            );
            let profile = &read.body["SecurityProfile"];
            for (member, expected) in [
                ("Id", json!(id)),
                ("Arn", json!(arn)),
                ("OrganizationResourceId", json!(instance_id)),
                ("SecurityProfileName", json!(row.name)),
                // A profile a caller minted is customer managed.
                ("Type", json!(SECURITY_PROFILE_TYPE_CUSTOMER_MANAGED)),
                ("LastModifiedRegion", json!("us-east-1")),
                // The restriction members carry a modelled length minimum of 0, so a profile
                // created without any reports them empty rather than omitting them.
                (
                    "AllowedAccessControlTags",
                    row.sent("AllowedAccessControlTags").unwrap_or(json!({})),
                ),
                (
                    "TagRestrictedResources",
                    row.sent("TagRestrictedResources").unwrap_or(json!([])),
                ),
                (
                    "HierarchyRestrictedResources",
                    row.sent("HierarchyRestrictedResources").unwrap_or(json!([])),
                ),
            ] {
                assert_eq!(
                    profile[member], expected,
                    "case {case:?} ({pass}): expected {member} {expected}, got {profile}"
                );
            }
            // A description the create carried reads back as it was sent, and a profile
            // created without one reports no `Description` member at all.
            assert_eq!(
                profile.get("Description").cloned(),
                row.description.clone().map(Value::from),
                "case {case:?} ({pass}): expected the description as sent, got {profile}"
            );
            // Tags are reported as sent, and a profile carrying none reports no `Tags` member
            // at all rather than an empty map — the form the modelled `TagMap` (1..50) takes.
            assert_eq!(
                profile.get("Tags").cloned(),
                row.sent("Tags"),
                "case {case:?} ({pass}): expected the tags as sent, got {profile}"
            );
            // The member the read carries only when the profile named one.
            let hierarchy_group = "AllowedAccessControlHierarchyGroupId";
            assert_eq!(
                profile.get(hierarchy_group).cloned(),
                row.sent(hierarchy_group),
                "case {case:?} ({pass}): expected {hierarchy_group} as sent, got {profile}"
            );
            // The granular access control configuration is reported on EVERY profile: what the
            // create named, with the sub-structures it left out filled in by the service's own
            // defaults — so a caller reading a profile to inspect or round-trip it can tell
            // "no classification allowed" from "nothing configured".
            assert_eq!(
                profile.get("GranularAccessControlConfiguration").cloned(),
                Some(applied_granular_access_control(
                    row.sent("GranularAccessControlConfiguration")
                )),
                "case {case:?} ({pass}): expected the applied granular access control, \
                 got {profile}"
            );
            // The instant the read reports is of the form the API expresses: epoch seconds
            // carrying at most the millisecond. The instant ITSELF is whenever the create
            // ran; only its form is asserted here.
            let last_modified = &profile["LastModifiedTime"];
            let rendered = last_modified.to_string();
            let fractional_digits = rendered
                .split_once('.')
                .map_or(0, |(_, digits)| digits.len());
            assert!(
                last_modified.is_number() && fractional_digits <= 3,
                "case {case:?} ({pass}): expected an epoch-seconds timestamp of at most \
                 millisecond precision, got {rendered}"
            );
        }
    }
}

#[tokio::test]
async fn a_name_the_instance_already_holds_is_refused_and_changes_nothing() {
    let connect = Connect::new();
    let (instance_id, _arn) = connect
        .create_instance(connect_managed("security-profile-duplicates"))
        .await;
    let (other_instance, _other_arn) = connect
        .create_instance(connect_managed("security-profile-duplicates-other"))
        .await;

    // A security profile's name is unique within ITS instance, so the same name in another
    // instance is a profile of its own. The rows differ along which instance the second create
    // addresses and how the name differs from the one already taken.
    for (case, name) in [
        ("a plain name", "FloorAgent"),
        ("a name carrying the expression's punctuation", "Team_Lead@-1"),
    ] {
        let first = connect
            .create_security_profile(&instance_id, json!({ "SecurityProfileName": name }))
            .await;
        assert_eq!(
            first.status,
            200,
            "case {case:?}: expected the first create to be served, got {} {}",
            first.status,
            message_of(&first)
        );
        let id = first.body["SecurityProfileId"]
            .as_str()
            .expect("a SecurityProfileId")
            .to_string();

        let again = connect
            .create_security_profile(&instance_id, json!({ "SecurityProfileName": name }))
            .await;
        assert_eq!(
            again.status,
            409,
            "case {case:?}: expected HTTP 409, got {} {}",
            again.status,
            message_of(&again)
        );
        assert_eq!(
            again.error_code, "DuplicateResourceException",
            "case {case:?}: expected a DuplicateResourceException, got {:?}",
            again.error_code
        );
        assert_eq!(
            message_of(&again),
            format!("A security profile with the name {name} already exists"),
            "case {case:?}: expected the duplicate sentence naming the name, got {}",
            again.body
        );

        // The refused create stored nothing: the profile the first create minted is still the
        // one the read reports under that name.
        let read = connect.describe_security_profile(&instance_id, &id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the first profile is still readable, got {} {}",
            read.status, read.body
        );
        assert_eq!(
            read.body["SecurityProfile"]["SecurityProfileName"],
            json!(name),
            "case {case:?}: expected the stored profile to keep its name, got {}",
            read.body
        );

        // The same name in ANOTHER instance is a profile of its own.
        let elsewhere = connect
            .create_security_profile(&other_instance, json!({ "SecurityProfileName": name }))
            .await;
        assert_eq!(
            elsewhere.status,
            200,
            "case {case:?}: a name is unique within its own instance, got {} {}",
            elsewhere.status,
            message_of(&elsewhere)
        );
    }
}

#[tokio::test]
async fn a_request_naming_a_resource_the_store_does_not_hold_is_refused() {
    let connect = Connect::new();
    let (instance_id, _arn) = connect
        .create_instance(connect_managed("security-profile-misses"))
        .await;
    let created = connect
        .create_security_profile(&instance_id, json!({ "SecurityProfileName": "FloorAgent" }))
        .await;
    assert_eq!(
        created.status,
        200,
        "the fixture's create must be served, got {} {}",
        created.status,
        message_of(&created)
    );
    let profile_id = created.body["SecurityProfileId"]
        .as_str()
        .expect("a SecurityProfileId")
        .to_string();

    // The rows differ along WHICH resource the request names that the store does not hold,
    // and whether it is the create or the read that names it. A well-formed identifier naming
    // nothing is the service's fixed not-found sentence; a label of a form the service does not
    // mint at all is the parameter refusal naming the member.
    let unknown_instance = ABSENT_ID.to_string();
    let rows: Vec<(&str, Answer, u16, &str, String)> = vec![
        (
            "a create addressing an instance the account does not hold",
            connect
                .create_security_profile(&unknown_instance, json!({ "SecurityProfileName": "A" }))
                .await,
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND.to_string(),
        ),
        (
            "a create addressing an instance label of a form this service never mints",
            connect
                .create_security_profile("not-an-identifier", json!({ "SecurityProfileName": "A" }))
                .await,
            400,
            "InvalidParameterException",
            "Invalid parameter: InstanceId".to_string(),
        ),
        (
            "a read addressing an instance the account does not hold",
            connect
                .describe_security_profile(&unknown_instance, &profile_id)
                .await,
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND.to_string(),
        ),
        (
            "a read of a profile identifier the instance holds nothing for",
            connect
                .describe_security_profile(&instance_id, ABSENT_ID)
                .await,
            404,
            "ResourceNotFoundException",
            security_profile_not_found(ABSENT_ID, &instance_id),
        ),
        (
            "a read addressing a profile label of a form this service never mints",
            connect
                .describe_security_profile(&instance_id, "not-an-identifier")
                .await,
            400,
            "InvalidParameterException",
            "Invalid parameter: SecurityProfileId".to_string(),
        ),
        (
            "a read whose profile belongs to no instance at all",
            connect
                .describe_security_profile("not-an-identifier", &profile_id)
                .await,
            400,
            "InvalidParameterException",
            "Invalid parameter: InstanceId".to_string(),
        ),
    ];

    for (case, answer, status, error_code, message) in rows {
        assert_eq!(
            answer.status,
            status,
            "case {case:?}: expected HTTP {status}, got {} {}",
            answer.status,
            message_of(&answer)
        );
        assert_eq!(
            answer.error_code, error_code,
            "case {case:?}: expected error code {error_code}, got {:?}",
            answer.error_code
        );
        assert_eq!(
            message_of(&answer),
            message,
            "case {case:?}: expected the refusal sentence {message:?}, got {}",
            answer.body
        );
    }
}

#[tokio::test]
async fn a_hierarchy_restriction_on_an_undocumented_resource_is_refused() {
    let connect = Connect::new();
    let (instance_id, _arn) = connect
        .create_instance(connect_managed("security-profile-hierarchy"))
        .await;

    // The resources a hierarchy restriction may name are the ones the model documents for the
    // member; the rows walk every documented name and several that are not among them,
    // including one that only differs in case and one hidden behind a documented one.
    let mut rows: Vec<(String, Value, bool)> = Vec::new();
    for name in HIERARCHY_RESTRICTED_RESOURCE_NAMES {
        rows.push((
            format!("the documented resource {name}"),
            json!([name]),
            true,
        ));
    }
    rows.push(("no restriction at all".to_string(), json!([]), true));
    for name in ["Queue", "user", "USER", "RoutingProfile"] {
        rows.push((
            format!("the undocumented resource {name}"),
            json!([name]),
            false,
        ));
    }
    rows.push((
        "an undocumented resource behind a documented one".to_string(),
        json!([HIERARCHY_RESTRICTED_RESOURCE_NAMES[0], "Queue"]),
        false,
    ));

    for (index, (case, resources, admitted)) in rows.iter().enumerate() {
        let answer = connect
            .create_security_profile(
                &instance_id,
                json!({
                    "SecurityProfileName": format!("Profile{index}"),
                    "HierarchyRestrictedResources": resources,
                }),
            )
            .await;
        if *admitted {
            assert_eq!(
                answer.status,
                200,
                "case {case:?}: expected HTTP 200, got {} {}",
                answer.status,
                message_of(&answer)
            );
            continue;
        }
        assert_eq!(
            answer.status,
            400,
            "case {case:?}: expected HTTP 400, got {} {}",
            answer.status,
            message_of(&answer)
        );
        assert_eq!(
            answer.error_code, "InvalidParameterException",
            "case {case:?}: expected an InvalidParameterException, got {:?}",
            answer.error_code
        );
        assert_eq!(
            message_of(&answer),
            "Invalid parameter: HierarchyRestrictedResources",
            "case {case:?}: expected the parameter refusal naming the member, got {}",
            answer.body
        );
    }
}

/// RULE: a served `DeleteSecurityProfile` removes the profile from the store the read consults,
/// so every later read of that identifier is refused with the security-profile plane's own
/// not-found sentence — which names the profile asked for and the instance it was looked for in
/// — while every other profile of that instance, and a profile of the same name in another
/// instance, stays readable.
///
/// The rows differ along which profile of the instance is deleted and what it carried: the only
/// profile, one of several, one the create named a granular access control configuration for,
/// and one whose name another instance also holds.
#[tokio::test]
async fn a_deleted_security_profile_is_no_longer_readable() {
    let connect = Connect::new();
    let (instance_id, _arn) = connect
        .create_instance(connect_managed("security-profile-deletes"))
        .await;
    let (other_instance, _other_arn) = connect
        .create_instance(connect_managed("security-profile-deletes-other"))
        .await;

    let rows: Vec<(&str, Value)> = vec![
        ("a profile carrying its name alone", json!({ "SecurityProfileName": "FloorAgent" })),
        (
            "a profile carrying permissions and tags",
            json!({
                "SecurityProfileName": "Supervisor",
                "Permissions": ["Users.View"],
                "Tags": { "team": "support" },
            }),
        ),
        (
            "a profile carrying a granular access control configuration",
            json!({
                "SecurityProfileName": "DataTableReader",
                "GranularAccessControlConfiguration": {
                    "DataClassificationAccessControlConfiguration": {
                        "AllowedDataClassifications": ["PUBLIC"],
                    },
                },
            }),
        ),
    ];

    for (case, body) in rows {
        let name = body["SecurityProfileName"]
            .as_str()
            .expect("a SecurityProfileName")
            .to_string();
        // A second profile of the same instance, and one of the same name in another instance:
        // neither is what the delete addressed, so neither may be dropped with it.
        let kept = connect
            .create_security_profile(&instance_id, json!({ "SecurityProfileName": "Kept" }))
            .await;
        let kept_id = kept.body["SecurityProfileId"]
            .as_str()
            .expect("a SecurityProfileId")
            .to_string();
        let elsewhere = connect
            .create_security_profile(&other_instance, json!({ "SecurityProfileName": name }))
            .await;
        let elsewhere_id = elsewhere.body["SecurityProfileId"]
            .as_str()
            .expect("a SecurityProfileId")
            .to_string();

        let created = connect.create_security_profile(&instance_id, body).await;
        assert_eq!(
            created.status,
            200,
            "case {case:?}: expected the create to be served, got {} {}",
            created.status,
            message_of(&created)
        );
        let id = created.body["SecurityProfileId"]
            .as_str()
            .expect("a SecurityProfileId")
            .to_string();
        let read = connect.describe_security_profile(&instance_id, &id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the created profile is readable before the delete, got {} {}",
            read.status, read.body
        );

        let deleted = connect.delete_security_profile(&instance_id, &id).await;
        assert_eq!(
            deleted.status,
            200,
            "case {case:?}: expected the delete to be served, got {} {}",
            deleted.status,
            message_of(&deleted)
        );

        // The read the delete was called to make fail: the profile is gone from the store the
        // read consults, and the refusal names the profile and the instance.
        for pass in ["first read", "second read"] {
            let gone = connect.describe_security_profile(&instance_id, &id).await;
            assert_eq!(
                gone.status,
                404,
                "case {case:?} ({pass}): expected HTTP 404, got {} {}",
                gone.status,
                message_of(&gone)
            );
            assert_eq!(
                gone.error_code, "ResourceNotFoundException",
                "case {case:?} ({pass}): expected a ResourceNotFoundException, got {:?}",
                gone.error_code
            );
            assert_eq!(
                message_of(&gone),
                security_profile_not_found(&id, &instance_id),
                "case {case:?} ({pass}): expected the plane's not-found sentence, got {}",
                gone.body
            );
        }

        // Deleting it again is the same refusal: the identifier resolves to nothing.
        let again = connect.delete_security_profile(&instance_id, &id).await;
        assert_eq!(
            again.status,
            404,
            "case {case:?}: expected the second delete to be refused, got {} {}",
            again.status,
            message_of(&again)
        );
        assert_eq!(
            message_of(&again),
            security_profile_not_found(&id, &instance_id),
            "case {case:?}: expected the plane's not-found sentence, got {}",
            again.body
        );

        // The name the delete released is free again, and nothing else was dropped.
        let remade = connect
            .create_security_profile(&instance_id, json!({ "SecurityProfileName": name }))
            .await;
        assert_eq!(
            remade.status,
            200,
            "case {case:?}: expected the name to be free again, got {} {}",
            remade.status,
            message_of(&remade)
        );
        let remade_id = remade.body["SecurityProfileId"]
            .as_str()
            .expect("a SecurityProfileId")
            .to_string();
        assert_ne!(
            remade_id, id,
            "case {case:?}: expected a fresh identifier for the re-created profile"
        );
        for (kind, instance, kept_profile) in [
            ("the instance's other profile", &instance_id, &kept_id),
            ("a same-name profile elsewhere", &other_instance, &elsewhere_id),
        ] {
            let still = connect
                .describe_security_profile(instance, kept_profile)
                .await;
            assert_eq!(
                still.status, 200,
                "case {case:?}: {kind} is untouched by the delete, got {} {}",
                still.status, still.body
            );
        }
        // Clean up the profiles this row left behind, so the next row starts from the same
        // instance holding nothing of this row's.
        for (instance, profile) in [
            (&instance_id, &kept_id),
            (&instance_id, &remade_id),
            (&other_instance, &elsewhere_id),
        ] {
            let dropped = connect.delete_security_profile(instance, profile).await;
            assert_eq!(
                dropped.status,
                200,
                "case {case:?}: expected the cleanup delete to be served, got {} {}",
                dropped.status,
                message_of(&dropped)
            );
        }
    }
}

/// RULE: a delete that cannot be served changes nothing — an instance the account does not hold
/// states the service's fixed not-found sentence, a profile the instance holds nothing for the
/// plane's own, a label of a form the service never mints the parameter refusal naming the
/// member, and a profile an entity is still associated with is refused as in use, naming the
/// profile, its instance and the ARNs of the entities that hold it, and stays readable
/// afterwards.
///
/// The rows differ along which part of the request cannot be served and, for the in-use rows,
/// along the KIND of entity the model's `EntityType` declares — a user the instance grants the
/// profile to and an AI agent the profile is associated with.
#[tokio::test]
async fn a_delete_that_cannot_be_served_changes_nothing() {
    let connect = Connect::new();
    let (instance_id, instance_arn) = connect
        .create_instance(connect_managed("security-profile-delete-refusals"))
        .await;

    // A profile a user of this instance holds: the reference that makes it a profile in use.
    let granted = connect
        .create_security_profile(&instance_id, json!({ "SecurityProfileName": "Granted" }))
        .await;
    let granted_id = granted.body["SecurityProfileId"]
        .as_str()
        .expect("a SecurityProfileId")
        .to_string();
    // And a profile an AI agent is associated with: the other entity kind of the same rule.
    let agent_profile = connect
        .create_security_profile(&instance_id, json!({ "SecurityProfileName": "AgentToAgent" }))
        .await;
    assert_eq!(
        agent_profile.status,
        200,
        "the fixture's AI-agent profile must be created, got {} {}",
        agent_profile.status,
        message_of(&agent_profile)
    );
    let ai_agent_profile_id = agent_profile.body["SecurityProfileId"]
        .as_str()
        .expect("a SecurityProfileId")
        .to_string();
    let associated = connect
        .send_answer(
            "POST",
            &format!("/associate-security-profiles/{instance_id}"),
            Some(json!({
                "EntityType": "AI_AGENT",
                "EntityArn": AI_AGENT_ARN,
                "SecurityProfiles": [{ "Id": ai_agent_profile_id }],
            })),
        )
        .await;
    assert_eq!(
        associated.status,
        200,
        "the fixture's AI-agent association must be served, got {} {}",
        associated.status,
        message_of(&associated)
    );
    let (outbound_queue_id, _) = connect.born_queue(&instance_id).await;
    let routing_profile = connect
        .send_answer(
            "PUT",
            &format!("/routing-profiles/{instance_id}"),
            Some(json!({
                "Name": "Agents",
                "Description": "The profile the created user takes contacts under",
                "DefaultOutboundQueueId": outbound_queue_id,
                "MediaConcurrencies": [{ "Channel": "VOICE", "Concurrency": 1 }],
            })),
        )
        .await;
    let routing_profile_id = routing_profile.body["RoutingProfileId"]
        .as_str()
        .expect("a RoutingProfileId")
        .to_string();
    let user = connect
        .send_answer(
            "PUT",
            &format!("/users/{instance_id}"),
            Some(json!({
                "Username": "pat.agent",
                "Password": "Passw0rdExample",
                "RoutingProfileId": routing_profile_id,
                "SecurityProfileIds": [granted_id],
            })),
        )
        .await;
    assert_eq!(
        user.status,
        200,
        "the fixture's user must be created, got {} {}",
        user.status,
        message_of(&user)
    );
    let user_arn = user.body["UserArn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUser answers a UserArn, got {}", user.body))
        .to_string();

    // The rows differ along WHICH part of the request cannot be served: the instance, the
    // profile, the form of either label, and a profile something still references.
    let rows: Vec<(&str, Answer, u16, &str, String)> = vec![
        (
            "an instance the account does not hold",
            connect.delete_security_profile(ABSENT_ID, &granted_id).await,
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND.to_string(),
        ),
        (
            "a profile identifier the instance holds nothing for",
            connect
                .delete_security_profile(&instance_id, ABSENT_ID)
                .await,
            404,
            "ResourceNotFoundException",
            security_profile_not_found(ABSENT_ID, &instance_id),
        ),
        (
            "an instance label of a form this service never mints",
            connect
                .delete_security_profile("not-an-identifier", &granted_id)
                .await,
            400,
            "InvalidParameterException",
            "Invalid parameter: InstanceId".to_string(),
        ),
        (
            "a profile label of a form this service never mints",
            connect
                .delete_security_profile(&instance_id, "not-an-identifier")
                .await,
            400,
            "InvalidParameterException",
            "Invalid parameter: SecurityProfileId".to_string(),
        ),
        (
            "a profile a user of the instance still holds",
            connect
                .delete_security_profile(&instance_id, &granted_id)
                .await,
            409,
            "ResourceInUseException",
            security_profile_in_use(&granted_id, &instance_id, std::slice::from_ref(&user_arn)),
        ),
        (
            "a profile an AI agent is associated with",
            connect
                .delete_security_profile(&instance_id, &ai_agent_profile_id)
                .await,
            409,
            "ResourceInUseException",
            security_profile_in_use(&ai_agent_profile_id, &instance_id, &[AI_AGENT_ARN.to_string()]),
        ),
    ];

    for (case, answer, status, error_code, message) in rows {
        assert_eq!(
            answer.status,
            status,
            "case {case:?}: expected HTTP {status}, got {} {}",
            answer.status,
            message_of(&answer)
        );
        assert_eq!(
            answer.error_code, error_code,
            "case {case:?}: expected error code {error_code}, got {:?}",
            answer.error_code
        );
        assert_eq!(
            message_of(&answer),
            message,
            "case {case:?}: expected the refusal sentence {message:?}, got {}",
            answer.body
        );
    }

    // Nothing a refused delete named was dropped: both profiles the in-use rows named are still
    // readable afterwards, and disassociating the entity is what makes the delete serveable —
    // the user's own delete releases the profile it held.
    for (kind, profile) in [
        ("the profile a user holds", &granted_id),
        ("the profile an AI agent is associated with", &ai_agent_profile_id),
    ] {
        let still = connect.describe_security_profile(&instance_id, profile).await;
        assert_eq!(
            still.status, 200,
            "{kind} is still readable after the refused delete, got {} {}",
            still.status, still.body
        );
        assert_eq!(
            still.body["SecurityProfile"]["Arn"],
            json!(format!("{instance_arn}/{SECURITY_PROFILE_SEGMENT}/{profile}")),
            "{kind}: the read names the profile the refusal was about, got {}",
            still.body
        );
    }
}
