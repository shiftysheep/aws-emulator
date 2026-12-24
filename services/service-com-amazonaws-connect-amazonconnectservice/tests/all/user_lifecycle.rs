// SPDX-License-Identifier: CC0-1.0

//! `CreateUser` and the read behind it, driven over HTTP through the same
//! `MultiServiceRouter` the emulator serves with.
//!
//! RULE under test: a create of a user mints an identifier inside the addressed instance,
//! stores the whole account the request describes under the instance's own ARN plus the agent
//! segment, and `DescribeUser` reports that stored account back — so every member the create
//! carried reads back as it was sent. A create is served only when every resource the request
//! references is one the SAME instance holds, when the `Username` is free within that
//! instance, and when the identity members it carries are the ones that instance's
//! identity-management type admits; anything else is refused instead of stored, and the user
//! count a routing profile publishes is counted off the users the instance really holds.
//!
//! Each rule is asserted over a TABLE of inputs rather than over one recorded call. The rows
//! differ along what the rule generalises over:
//!
//! * which optional members the account carries — its identity, its phone settings, its
//!   directory identifier, its tags — and how many entries each channel-configuration list
//!   holds;
//! * how many security profiles it is granted, up to the published maximum, and the published
//!   minimum length of `Username`;
//! * each identity-management type an instance can be created with, against each identity
//!   member a request can carry;
//! * each way a request can name a resource the store does not hold, and a user name the
//!   instance already holds.

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state::{
    IDENTITY_MANAGEMENT_CONNECT_MANAGED, IDENTITY_MANAGEMENT_SAML, LIMIT_EXCEEDED_MESSAGE,
    SPECIFIED_NAME_ALREADY_EXISTS_MESSAGE, USERS_PER_INSTANCE_QUOTA, USER_SEGMENT,
};

use super::harness::{looks_like_a_uuid, Answer, Connect, ABSENT_ID, RESOURCE_NOT_FOUND};

/// The modelled `@length` maximum of `com.amazonaws.connect#SecurityProfileIds`, the list a
/// user's granted profiles travel in
/// (`smithy_query(query="shape",shape="SecurityProfileIds")` -> length min 1 max 10).
const SECURITY_PROFILE_IDS_MAXIMUM: usize = 10;

/// The `DirectoryType` of an instance whose users an external directory holds, from
/// `com.amazonaws.connect#DirectoryType`
/// (`smithy_query(query="shape",shape="DirectoryType")` -> CONNECT_MANAGED,
/// EXISTING_DIRECTORY, SAML). The other two values the service itself names, so this suite
/// reads them off the crate.
const IDENTITY_MANAGEMENT_EXISTING_DIRECTORY: &str = "EXISTING_DIRECTORY";

/// A password of the form the model's `Password` documents — at least one lowercase letter,
/// one uppercase letter and one digit, 8 to 64 characters
/// (`smithy_query(query="operation",operation="CreateUser")` -> `Password` pattern).
const PASSWORD: &str = "Passw0rdExample";

/// The instance, routing profile and security profiles a user is created against: the
/// resources a `CreateUser` request references, each minted through the surface that owns it
/// rather than written into the store by this suite.
struct Fixture {
    instance_id: String,
    instance_arn: String,
    routing_profile_id: String,
    security_profile_ids: Vec<String>,
}

/// The user calls this suite drives, on the shared fixture.
impl Connect {
    /// `CreateUser`: `PUT /users/{InstanceId}`.
    async fn create_user(&self, instance_id: &str, body: Value) -> Answer {
        self.send_answer("PUT", &format!("/users/{instance_id}"), Some(body))
            .await
    }

    /// `DescribeUser`: `GET /users/{InstanceId}/{UserId}`.
    async fn describe_user(&self, instance_id: &str, user_id: &str) -> Answer {
        self.send_answer("GET", &format!("/users/{instance_id}/{user_id}"), None)
            .await
    }

    /// `DescribeRoutingProfile`: `GET /routing-profiles/{InstanceId}/{RoutingProfileId}` —
    /// the read that publishes how many users take their contacts under a profile.
    async fn routing_profile_read(&self, instance_id: &str, routing_profile_id: &str) -> Answer {
        self.send_answer(
            "GET",
            &format!("/routing-profiles/{instance_id}/{routing_profile_id}"),
            None,
        )
        .await
    }

    /// `CreateRoutingProfile`, handing back the identifier it minted.
    async fn routing_profile_id(&self, instance_id: &str, name: &str) -> String {
        let (outbound_queue_id, _) = self.born_queue(instance_id).await;
        let created = self
            .send_answer(
                "PUT",
                &format!("/routing-profiles/{instance_id}"),
                Some(json!({
                    "Name": name,
                    "Description": "The profile a created user takes contacts under",
                    "DefaultOutboundQueueId": outbound_queue_id,
                    "MediaConcurrencies": [{ "Channel": "VOICE", "Concurrency": 1 }],
                })),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "CreateRoutingProfile {name}: got {} {}",
            created.status, created.body
        );
        created.body["RoutingProfileId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "CreateRoutingProfile answers a RoutingProfileId, got {}",
                    created.body
                )
            })
            .to_string()
    }

    /// `CreateSecurityProfile`, handing back the identifier it minted.
    async fn security_profile_id(&self, instance_id: &str, name: &str) -> String {
        let created = self
            .send_answer(
                "PUT",
                &format!("/security-profiles/{instance_id}"),
                Some(json!({ "SecurityProfileName": name })),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "CreateSecurityProfile {name}: got {} {}",
            created.status, created.body
        );
        created.body["SecurityProfileId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "CreateSecurityProfile answers a SecurityProfileId, got {}",
                    created.body
                )
            })
            .to_string()
    }

    /// An instance of `identity_management_type` holding one routing profile and
    /// `security_profiles` security profiles — the references a `CreateUser` request names.
    async fn user_fixture(
        &self,
        alias: &str,
        identity_management_type: &str,
        security_profiles: usize,
    ) -> Fixture {
        let mut body = json!({
            "IdentityManagementType": identity_management_type,
            "InstanceAlias": alias,
            "InboundCallsEnabled": true,
            "OutboundCallsEnabled": true,
        });
        if identity_management_type == IDENTITY_MANAGEMENT_EXISTING_DIRECTORY {
            body.as_object_mut()
                .expect("a request body object")
                .insert("DirectoryId".to_string(), json!("d-0123456789"));
        }
        let (instance_id, instance_arn) = self.create_instance(body).await;
        let routing_profile_id = self.routing_profile_id(&instance_id, "Agents").await;
        let mut security_profile_ids = Vec::new();
        for index in 0..security_profiles {
            security_profile_ids
                .push(self.security_profile_id(&instance_id, &format!("Profile{index}")).await);
        }
        Fixture {
            instance_id,
            instance_arn,
            routing_profile_id,
            security_profile_ids,
        }
    }
}

/// The `Message` of a refusal, or the whole body when it carries none.
fn message_of(answer: &Answer) -> String {
    answer.body["message"]
        .as_str()
        .or_else(|| answer.body["Message"].as_str())
        .map_or_else(|| answer.body.to_string(), str::to_string)
}

/// One row of the round-trip table: the user name the row creates and the optional members it
/// carries, each as the member name the model spells and the value the row sends.
struct Row {
    case: &'static str,
    username: String,
    /// How many of the fixture's security profiles this row grants.
    security_profiles: usize,
    extras: Vec<(&'static str, Value)>,
}

impl Row {
    fn new(case: &'static str, username: &str) -> Self {
        Self {
            case,
            username: username.to_string(),
            security_profiles: 1,
            extras: Vec::new(),
        }
    }

    fn granted(mut self, security_profiles: usize) -> Self {
        self.security_profiles = security_profiles;
        self
    }

    fn with(mut self, member: &'static str, value: Value) -> Self {
        self.extras.push((member, value));
        self
    }

    /// The `CreateUser` body this row sends against `fixture`.
    fn body(&self, fixture: &Fixture) -> Value {
        let mut body = json!({
            "Username": self.username,
            "Password": PASSWORD,
            "RoutingProfileId": fixture.routing_profile_id,
            "SecurityProfileIds": fixture.security_profile_ids[..self.security_profiles],
        });
        let object = body.as_object_mut().expect("a request body object");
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
async fn every_created_user_reads_back_as_it_was_created() {
    let connect = Connect::new();
    let fixture = connect
        .user_fixture(
            "user-round-trip",
            IDENTITY_MANAGEMENT_CONNECT_MANAGED,
            SECURITY_PROFILE_IDS_MAXIMUM,
        )
        .await;

    let rows: Vec<Row> = vec![
        Row::new("the required members alone", "agent"),
        // A user name of one character: the published minimum of `AgentUsername` (1..100).
        Row::new("a user name of one character", "a"),
        Row::new("an identity and desk-phone settings", "desk.agent")
            .with(
                "IdentityInfo",
                json!({
                    "FirstName": "Ada",
                    "LastName": "Lovelace",
                    "Email": "ada@example.com",
                    "SecondaryEmail": "ada.alt@example.com",
                }),
            )
            .with(
                "PhoneConfig",
                json!({
                    "PhoneType": "DESK_PHONE",
                    "AutoAccept": true,
                    "AfterContactWorkTimeLimit": 60,
                    "DeskPhoneNumber": "+15550100",
                }),
            ),
        Row::new("every security profile slot the model admits", "many.profiles")
            .granted(SECURITY_PROFILE_IDS_MAXIMUM),
        Row::new("a directory identifier and tags", "directory.agent")
            .with("DirectoryUserId", json!("directory-user-7"))
            .with("Tags", json!({ "team": "support", "tier": "gold" })),
        Row::new("one entry in every channel-configuration list", "configured")
            .granted(2)
            .with(
                "AutoAcceptConfigs",
                json!([{ "Channel": "VOICE", "AutoAccept": true,
                         "AgentFirstCallbackAutoAccept": false }]),
            )
            .with(
                "AfterContactWorkConfigs",
                json!([{
                    "Channel": "CHAT",
                    "AfterContactWorkConfig": { "AfterContactWorkTimeLimit": 120 },
                }]),
            )
            .with(
                "PhoneNumberConfigs",
                json!([{ "Channel": "VOICE", "PhoneType": "SOFT_PHONE" }]),
            )
            .with(
                "PersistentConnectionConfigs",
                json!([{ "Channel": "VOICE", "PersistentConnection": true }]),
            )
            .with(
                "VoiceEnhancementConfigs",
                json!([{ "Channel": "VOICE", "VoiceEnhancementMode": "NOISE_SUPPRESSION" }]),
            ),
        Row::new("several entries in a channel-configuration list", "multi.channel")
            .with(
                "AutoAcceptConfigs",
                json!([
                    { "Channel": "VOICE", "AutoAccept": true },
                    { "Channel": "CHAT", "AutoAccept": false },
                    { "Channel": "TASK", "AutoAccept": true },
                ]),
            ),
    ];

    let mut minted: Vec<String> = Vec::new();
    for row in &rows {
        let case = row.case;
        let created = connect
            .create_user(&fixture.instance_id, row.body(&fixture))
            .await;
        assert_eq!(
            created.status,
            200,
            "case {case:?}: expected HTTP 200, got {} {}",
            created.status,
            message_of(&created)
        );
        let id = created.body["UserId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a UserId, got {}", created.body))
            .to_string();
        let arn = created.body["UserArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a UserArn, got {}", created.body))
            .to_string();
        assert!(
            looks_like_a_uuid(&id),
            "case {case:?}: expected an identifier of the minted form, got {id:?}"
        );
        assert_eq!(
            arn,
            format!("{}/{USER_SEGMENT}/{id}", fixture.instance_arn),
            "case {case:?}: expected the instance's ARN plus the agent segment, got {arn:?}"
        );
        assert!(
            !minted.contains(&id),
            "case {case:?}: expected a fresh identifier, got {id:?} again"
        );
        minted.push(id.clone());

        // The round trip: what the create persisted is what the read reports, and reading it
        // twice reports the same thing.
        for pass in ["first read", "second read"] {
            let read = connect.describe_user(&fixture.instance_id, &id).await;
            assert_eq!(
                read.status,
                200,
                "case {case:?} ({pass}): expected HTTP 200, got {} {}",
                read.status,
                message_of(&read)
            );
            let user = &read.body["User"];
            for (member, expected) in [
                ("Id", json!(id)),
                ("Arn", json!(arn)),
                ("Username", json!(row.username)),
                ("RoutingProfileId", json!(fixture.routing_profile_id)),
                (
                    "SecurityProfileIds",
                    json!(fixture.security_profile_ids[..row.security_profiles]),
                ),
                ("LastModifiedRegion", json!("us-east-1")),
            ] {
                assert_eq!(
                    user[member], expected,
                    "case {case:?} ({pass}): expected {member} {expected}, got {user}"
                );
            }
            // Every optional member reads back exactly as the row sent it, and a row that sent
            // one not at all reports no such member — never a default the create never
            // carried. The `Password` is reported by nothing: it is a secret the caller sent,
            // not state the API publishes.
            for member in [
                "IdentityInfo",
                "PhoneConfig",
                "DirectoryUserId",
                "HierarchyGroupId",
                "Tags",
                "AutoAcceptConfigs",
                "AfterContactWorkConfigs",
                "PhoneNumberConfigs",
                "PersistentConnectionConfigs",
                "VoiceEnhancementConfigs",
            ] {
                assert_eq!(
                    user.get(member).cloned(),
                    row.sent(member),
                    "case {case:?} ({pass}): expected {member} as sent, got {user}"
                );
            }
            assert!(
                user.get("Password").is_none(),
                "case {case:?} ({pass}): a user read reports no password, got {user}"
            );
            // The instant the read reports is of the form the API expresses: epoch seconds
            // carrying at most the millisecond. The instant ITSELF is whenever the create ran;
            // only its form is asserted here.
            let last_modified = &user["LastModifiedTime"];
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
async fn a_user_name_the_instance_already_holds_is_refused_and_changes_nothing() {
    let connect = Connect::new();
    let fixture = connect
        .user_fixture("user-duplicates", IDENTITY_MANAGEMENT_CONNECT_MANAGED, 1)
        .await;
    let elsewhere = connect
        .user_fixture("user-duplicates-other", IDENTITY_MANAGEMENT_CONNECT_MANAGED, 1)
        .await;

    // A user name is unique within ITS instance, so the same name in another instance is a
    // user of its own. The rows differ along how the taken name is spelled.
    for (case, username) in [
        ("a plain name", "agent"),
        ("a name in the email form the model admits", "agent@example.com"),
        ("a name carrying punctuation", "agent_one-2.three"),
    ] {
        let body = json!({
            "Username": username,
            "Password": PASSWORD,
            "RoutingProfileId": fixture.routing_profile_id,
            "SecurityProfileIds": fixture.security_profile_ids,
        });
        let first = connect.create_user(&fixture.instance_id, body.clone()).await;
        assert_eq!(
            first.status,
            200,
            "case {case:?}: expected the first create to be served, got {} {}",
            first.status,
            message_of(&first)
        );
        let id = first.body["UserId"].as_str().expect("a UserId").to_string();

        let again = connect.create_user(&fixture.instance_id, body).await;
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
            SPECIFIED_NAME_ALREADY_EXISTS_MESSAGE,
            "case {case:?}: expected the duplicate sentence, got {}",
            again.body
        );

        // The refused create stored nothing: the user the first create minted is still the one
        // the read reports under that name.
        let read = connect.describe_user(&fixture.instance_id, &id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the first user is still readable, got {} {}",
            read.status, read.body
        );
        assert_eq!(
            read.body["User"]["Username"],
            json!(username),
            "case {case:?}: expected the stored user to keep its name, got {}",
            read.body
        );

        // The same name in ANOTHER instance is a user of its own.
        let other = connect
            .create_user(
                &elsewhere.instance_id,
                json!({
                    "Username": username,
                    "Password": PASSWORD,
                    "RoutingProfileId": elsewhere.routing_profile_id,
                    "SecurityProfileIds": elsewhere.security_profile_ids,
                }),
            )
            .await;
        assert_eq!(
            other.status,
            200,
            "case {case:?}: a user name is unique within its own instance, got {} {}",
            other.status,
            message_of(&other)
        );
    }
}

#[tokio::test]
async fn a_request_naming_a_resource_the_store_does_not_hold_is_refused() {
    let connect = Connect::new();
    let fixture = connect
        .user_fixture("user-misses", IDENTITY_MANAGEMENT_CONNECT_MANAGED, 2)
        .await;
    let elsewhere = connect
        .user_fixture("user-misses-other", IDENTITY_MANAGEMENT_CONNECT_MANAGED, 1)
        .await;
    let created = connect
        .create_user(
            &fixture.instance_id,
            json!({
                "Username": "agent",
                "Password": PASSWORD,
                "RoutingProfileId": fixture.routing_profile_id,
                "SecurityProfileIds": fixture.security_profile_ids,
            }),
        )
        .await;
    assert_eq!(
        created.status,
        200,
        "the fixture's create must be served, got {} {}",
        created.status,
        message_of(&created)
    );
    let user_id = created.body["UserId"].as_str().expect("a UserId").to_string();

    /// One `CreateUser` body naming a reference the instance does not hold.
    fn body(routing_profile_id: &str, security_profile_ids: Value, extras: Vec<(&str, Value)>) -> Value {
        let mut body = json!({
            "Username": "another.agent",
            "Password": PASSWORD,
            "RoutingProfileId": routing_profile_id,
            "SecurityProfileIds": security_profile_ids,
        });
        let object = body.as_object_mut().expect("a request body object");
        for (member, value) in extras {
            object.insert(member.to_string(), value);
        }
        body
    }

    // The rows differ along WHICH resource the request names that the store does not hold, and
    // whether it is the create or the read that names it. A well-formed identifier naming
    // nothing is the service's fixed not-found sentence; a label of a form the service never
    // mints is the parameter refusal naming the member.
    let rows: Vec<(&str, Answer, u16, &str, String)> = vec![
        (
            "a create addressing an instance the account does not hold",
            connect
                .create_user(
                    ABSENT_ID,
                    body(
                        &fixture.routing_profile_id,
                        json!(fixture.security_profile_ids),
                        Vec::new(),
                    ),
                )
                .await,
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND.to_string(),
        ),
        (
            "a create addressing an instance label of a form this service never mints",
            connect
                .create_user(
                    "not-an-identifier",
                    body(
                        &fixture.routing_profile_id,
                        json!(fixture.security_profile_ids),
                        Vec::new(),
                    ),
                )
                .await,
            400,
            "InvalidParameterException",
            "Invalid parameter: InstanceId".to_string(),
        ),
        (
            "a routing profile the instance holds nothing for",
            connect
                .create_user(
                    &fixture.instance_id,
                    body(ABSENT_ID, json!(fixture.security_profile_ids), Vec::new()),
                )
                .await,
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND.to_string(),
        ),
        (
            "a routing profile of ANOTHER instance",
            connect
                .create_user(
                    &fixture.instance_id,
                    body(
                        &elsewhere.routing_profile_id,
                        json!(fixture.security_profile_ids),
                        Vec::new(),
                    ),
                )
                .await,
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND.to_string(),
        ),
        (
            "a routing profile label of a form this service never mints",
            connect
                .create_user(
                    &fixture.instance_id,
                    body(
                        "not-an-identifier",
                        json!(fixture.security_profile_ids),
                        Vec::new(),
                    ),
                )
                .await,
            400,
            "InvalidParameterException",
            "Invalid parameter: RoutingProfileId".to_string(),
        ),
        (
            "a security profile the instance holds nothing for",
            connect
                .create_user(
                    &fixture.instance_id,
                    body(&fixture.routing_profile_id, json!([ABSENT_ID]), Vec::new()),
                )
                .await,
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND.to_string(),
        ),
        (
            "an unknown security profile behind a known one",
            connect
                .create_user(
                    &fixture.instance_id,
                    body(
                        &fixture.routing_profile_id,
                        json!([fixture.security_profile_ids[0], ABSENT_ID]),
                        Vec::new(),
                    ),
                )
                .await,
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND.to_string(),
        ),
        (
            "a security profile label of a form this service never mints",
            connect
                .create_user(
                    &fixture.instance_id,
                    body(
                        &fixture.routing_profile_id,
                        json!(["not-an-identifier"]),
                        Vec::new(),
                    ),
                )
                .await,
            400,
            "InvalidParameterException",
            "Invalid parameter: SecurityProfileIds".to_string(),
        ),
        (
            // This service stores no user hierarchy groups at all, so no identifier names one
            // an instance holds and a create naming a group is refused rather than stored as a
            // reference to nothing.
            "a hierarchy group the instance holds nothing for",
            connect
                .create_user(
                    &fixture.instance_id,
                    body(
                        &fixture.routing_profile_id,
                        json!(fixture.security_profile_ids),
                        vec![("HierarchyGroupId", json!(ABSENT_ID))],
                    ),
                )
                .await,
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND.to_string(),
        ),
        (
            "a hierarchy group label of a form this service never mints",
            connect
                .create_user(
                    &fixture.instance_id,
                    body(
                        &fixture.routing_profile_id,
                        json!(fixture.security_profile_ids),
                        vec![("HierarchyGroupId", json!("not-an-identifier"))],
                    ),
                )
                .await,
            400,
            "InvalidParameterException",
            "Invalid parameter: HierarchyGroupId".to_string(),
        ),
        (
            "a read of a user identifier the instance holds nothing for",
            connect.describe_user(&fixture.instance_id, ABSENT_ID).await,
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND.to_string(),
        ),
        (
            "a read of a user of ANOTHER instance",
            connect.describe_user(&elsewhere.instance_id, &user_id).await,
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND.to_string(),
        ),
        (
            "a read addressing an instance the account does not hold",
            connect.describe_user(ABSENT_ID, &user_id).await,
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND.to_string(),
        ),
        (
            "a read addressing a user label of a form this service never mints",
            connect
                .describe_user(&fixture.instance_id, "not-an-identifier")
                .await,
            400,
            "InvalidParameterException",
            "Invalid parameter: UserId".to_string(),
        ),
        (
            "a read whose user belongs to no instance at all",
            connect
                .describe_user("not-an-identifier", &user_id)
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

    // Nothing any refused create named was stored: the instance still holds exactly the one
    // user its served create minted.
    let read = connect.describe_user(&fixture.instance_id, &user_id).await;
    assert_eq!(
        read.status, 200,
        "the served create's user is still readable, got {} {}",
        read.status, read.body
    );
}

/// One row of the identity-member table: the instance the create addresses, the identity
/// members the request carries, and what the service must answer.
struct IdentityRow<'fixture> {
    case: &'static str,
    fixture: &'fixture Fixture,
    members: Vec<(&'static str, Value)>,
    /// The refusal this row expects, or `None` when the create is served.
    refusal: Option<Refusal>,
}

/// A refusal a row expects: the HTTP status, the wire error code and the sentence.
struct Refusal {
    status: u16,
    error_code: &'static str,
    message: &'static str,
}

impl Refusal {
    const fn new(status: u16, error_code: &'static str, message: &'static str) -> Option<Self> {
        Some(Self {
            status,
            error_code,
            message,
        })
    }
}

#[tokio::test]
async fn the_identity_members_a_user_may_carry_follow_its_instance() {
    let connect = Connect::new();
    // One fixture per identity-management type an instance can be created with: the rule is
    // the instance's, so the SAME request is admitted or refused by which instance it
    // addresses.
    let connect_managed = connect
        .user_fixture(
            "user-identity-connect",
            IDENTITY_MANAGEMENT_CONNECT_MANAGED,
            1,
        )
        .await;
    let saml = connect
        .user_fixture("user-identity-saml", IDENTITY_MANAGEMENT_SAML, 1)
        .await;
    let directory = connect
        .user_fixture(
            "user-identity-directory",
            IDENTITY_MANAGEMENT_EXISTING_DIRECTORY,
            1,
        )
        .await;

    // Each row: the instance it addresses, the identity members the request carries, and
    // either the served answer or the refusal naming the member that cannot hold.
    let rows: Vec<IdentityRow<'_>> = vec![
        IdentityRow {
            case: "a Connect-managed instance, with the password it requires",
            fixture: &connect_managed,
            members: vec![("Password", json!(PASSWORD))],
            refusal: None,
        },
        IdentityRow {
            case: "a Connect-managed instance, with a directory identifier beside the password",
            fixture: &connect_managed,
            members: vec![
                ("Password", json!(PASSWORD)),
                ("DirectoryUserId", json!("directory-user-1")),
            ],
            refusal: None,
        },
        IdentityRow {
            case: "a Connect-managed instance, with an email address beside the password",
            fixture: &connect_managed,
            members: vec![
                ("Password", json!(PASSWORD)),
                ("IdentityInfo", json!({ "Email": "agent@example.com" })),
            ],
            refusal: None,
        },
        IdentityRow {
            case: "a Connect-managed instance, carrying no password at all",
            fixture: &connect_managed,
            members: Vec::new(),
            refusal: Refusal::new(
                400,
                "InvalidRequestException",
                "Missing mandatory parameter Password",
            ),
        },
        IdentityRow {
            case: "a SAML instance, carrying a password",
            fixture: &saml,
            members: vec![("Password", json!(PASSWORD))],
            refusal: Refusal::new(400, "InvalidParameterException", "Invalid parameter: Password"),
        },
        IdentityRow {
            case: "a SAML instance, carrying a directory identifier",
            fixture: &saml,
            members: vec![("DirectoryUserId", json!("directory-user-1"))],
            refusal: Refusal::new(
                400,
                "InvalidParameterException",
                "Invalid parameter: DirectoryUserId",
            ),
        },
        IdentityRow {
            case: "a SAML instance, carrying an email address",
            fixture: &saml,
            members: vec![(
                "IdentityInfo",
                json!({ "FirstName": "Ada", "Email": "ada@example.com" }),
            )],
            refusal: Refusal::new(400, "InvalidParameterException", "Invalid parameter: Email"),
        },
        IdentityRow {
            case: "a SAML instance, carrying an identity without an email address",
            fixture: &saml,
            members: vec![(
                "IdentityInfo",
                json!({ "FirstName": "Ada", "LastName": "Lovelace" }),
            )],
            refusal: None,
        },
        IdentityRow {
            case: "an existing-directory instance, carrying a password",
            fixture: &directory,
            members: vec![("Password", json!(PASSWORD))],
            refusal: Refusal::new(400, "InvalidParameterException", "Invalid parameter: Password"),
        },
        IdentityRow {
            case: "an existing-directory instance, carrying the directory identifier and an \
                   email",
            fixture: &directory,
            members: vec![
                ("DirectoryUserId", json!("directory-user-1")),
                ("IdentityInfo", json!({ "Email": "agent@example.com" })),
            ],
            refusal: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let fixture = row.fixture;
        let mut body = json!({
            "Username": format!("agent{index}"),
            "RoutingProfileId": fixture.routing_profile_id,
            "SecurityProfileIds": fixture.security_profile_ids,
        });
        let object = body.as_object_mut().expect("a request body object");
        for (member, value) in &row.members {
            object.insert((*member).to_string(), value.clone());
        }
        let answer = connect.create_user(&fixture.instance_id, body).await;

        let Some(refusal) = &row.refusal else {
            assert_eq!(
                answer.status,
                200,
                "case {case:?}: expected HTTP 200, got {} {}",
                answer.status,
                message_of(&answer)
            );
            continue;
        };
        assert_eq!(
            answer.status,
            refusal.status,
            "case {case:?}: expected HTTP {}, got {} {}",
            refusal.status,
            answer.status,
            message_of(&answer)
        );
        assert_eq!(
            answer.error_code, refusal.error_code,
            "case {case:?}: expected error code {}, got {:?}",
            refusal.error_code, answer.error_code
        );
        assert_eq!(
            message_of(&answer),
            refusal.message,
            "case {case:?}: expected the refusal sentence {:?}, got {}",
            refusal.message,
            answer.body
        );
    }
}

#[tokio::test]
async fn a_routing_profile_reports_the_users_that_take_contacts_under_it() {
    let connect = Connect::new();
    let fixture = connect
        .user_fixture("user-profile-counts", IDENTITY_MANAGEMENT_CONNECT_MANAGED, 1)
        .await;
    let other_profile = connect
        .routing_profile_id(&fixture.instance_id, "Supervisors")
        .await;

    // The count a read of a profile publishes is derived from the users the instance holds, so
    // the rows walk it from none through several, on two profiles at once.
    let mut expected_agents = 0;
    let mut expected_supervisors = 0;
    for (case, routing_profile_id, username) in [
        ("no user at all yet", None, None),
        ("one user on the first profile", Some(0), Some("agent.one")),
        ("a second user on the first profile", Some(0), Some("agent.two")),
        ("a user on the second profile", Some(1), Some("supervisor.one")),
    ] {
        if let (Some(profile), Some(username)) = (routing_profile_id, username) {
            let routing_profile = if profile == 0 {
                expected_agents += 1;
                &fixture.routing_profile_id
            } else {
                expected_supervisors += 1;
                &other_profile
            };
            let created = connect
                .create_user(
                    &fixture.instance_id,
                    json!({
                        "Username": username,
                        "Password": PASSWORD,
                        "RoutingProfileId": routing_profile,
                        "SecurityProfileIds": fixture.security_profile_ids,
                    }),
                )
                .await;
            assert_eq!(
                created.status,
                200,
                "case {case:?}: expected the create to be served, got {} {}",
                created.status,
                message_of(&created)
            );
        }

        for (profile_case, profile_id, expected) in [
            ("the first profile", &fixture.routing_profile_id, expected_agents),
            ("the second profile", &other_profile, expected_supervisors),
        ] {
            let read = connect
                .routing_profile_read(&fixture.instance_id, profile_id)
                .await;
            assert_eq!(
                read.status,
                200,
                "case {case:?} ({profile_case}): expected HTTP 200, got {} {}",
                read.status,
                message_of(&read)
            );
            assert_eq!(
                read.body["RoutingProfile"]["NumberOfAssociatedUsers"],
                json!(expected),
                "case {case:?} ({profile_case}): expected {expected} associated users, got {}",
                read.body
            );
            // The count is a READ: asking for it twice reports the same number.
            let again = connect
                .routing_profile_read(&fixture.instance_id, profile_id)
                .await;
            assert_eq!(
                again.body["RoutingProfile"]["NumberOfAssociatedUsers"],
                json!(expected),
                "case {case:?} ({profile_case}): reading twice reports the same count, got {}",
                again.body
            );
        }
    }
}

#[tokio::test]
async fn an_instance_holds_no_more_users_than_the_quota_bounds_it_to() {
    let connect = Connect::new();
    let fixture = connect
        .user_fixture("user-quota", IDENTITY_MANAGEMENT_CONNECT_MANAGED, 1)
        .await;

    // The store is bounded, so the create that would take the instance past its bound is
    // refused rather than stored. The rows walk the bound itself: every create inside it is
    // served, and the first one past it — and the one after that — is refused.
    for index in 0..USERS_PER_INSTANCE_QUOTA {
        let created = connect
            .create_user(
                &fixture.instance_id,
                json!({
                    "Username": format!("agent{index}"),
                    "Password": PASSWORD,
                    "RoutingProfileId": fixture.routing_profile_id,
                    "SecurityProfileIds": fixture.security_profile_ids,
                }),
            )
            .await;
        assert_eq!(
            created.status,
            200,
            "case {index}: a create inside the bound is served, got {} {}",
            created.status,
            message_of(&created)
        );
    }

    for case in ["the first create past the bound", "the one after it"] {
        let refused = connect
            .create_user(
                &fixture.instance_id,
                json!({
                    "Username": format!("over.{case}"),
                    "Password": PASSWORD,
                    "RoutingProfileId": fixture.routing_profile_id,
                    "SecurityProfileIds": fixture.security_profile_ids,
                }),
            )
            .await;
        assert_eq!(
            refused.status,
            429,
            "case {case:?}: expected HTTP 429, got {} {}",
            refused.status,
            message_of(&refused)
        );
        assert_eq!(
            refused.error_code, "LimitExceededException",
            "case {case:?}: expected a LimitExceededException, got {:?}",
            refused.error_code
        );
        assert_eq!(
            message_of(&refused),
            LIMIT_EXCEEDED_MESSAGE,
            "case {case:?}: expected the limit sentence this service states, got {}",
            refused.body
        );
    }
}
