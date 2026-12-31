// SPDX-License-Identifier: CC0-1.0

//! `ListUsers` over the user accounts an instance holds, driven over HTTP through the same
//! `MultiServiceRouter` the emulator serves with.
//!
//! RULE under test: a listing of an instance's users reports one `UserSummary` per user that
//! instance really holds — projected off the SAME stored record `DescribeUser` reports, so the
//! two can never disagree — in ascending identifier order, cut into the page the request asked
//! for with a token for what remains, with the instance resolved before anything is reported.
//!
//! Each rule is asserted over a TABLE rather than over one recorded call. The rows differ along
//! what the rule generalises over:
//!
//! * how many users an instance holds, from none through one to several, with every instance in
//!   ONE store so a listing cannot report another instance's users;
//! * which optional members the account carries — its identity, its phone settings, its directory
//!   identifier, its tags, its channel configurations — and the published minimum length of
//!   `Username`;
//! * the page the listing cuts, walked a page at a time to the end at four page sizes and at the
//!   published maximum, with a cursor this service never issued;
//! * the instance label: one this account holds, one of the minted form naming nothing, and one
//!   of no form this service mints.

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state::INVALID_NEXT_TOKEN_MESSAGE;

use super::harness::{connect_managed, query, Answer, Connect, ABSENT_ID, RESOURCE_NOT_FOUND};

/// A password of the form the model's `Password` documents — at least one lowercase letter, one
/// uppercase letter and one digit, 8 to 64 characters
/// (`smithy_query(query="operation",operation="CreateUser")` -> `Password` pattern).
const PASSWORD: &str = "Passw0rdExample";

/// The modelled `@range` maximum of `com.amazonaws.connect#MaxResult1000`, the shape this
/// operation's page size targets (`smithy_query(query="operation",operation="ListUsers")` ->
/// `MaxResults` range min 1 max 1000).
const MAX_RESULTS_MAXIMUM: i32 = 1000;

/// Every member the modelled `UserSummary` declares, as the wire spells them
/// (`smithy_query(query="shape",shape="UserSummary")` -> Id, Arn, Username, LastModifiedTime,
/// LastModifiedRegion): what a summary carries, and what it carries nothing beside.
const USER_SUMMARY_MEMBERS: [&str; 5] = [
    "Id",
    "Arn",
    "Username",
    "LastModifiedTime",
    "LastModifiedRegion",
];

/// The instance and the resources a `CreateUser` request references, each minted through the
/// surface that owns it rather than written into the store by this suite.
struct Fixture {
    instance_id: String,
    routing_profile_id: String,
    security_profile_id: String,
}

/// `ListUsers`: `GET /users-summary/{InstanceId}`, with the page members where the model binds
/// them (`maxResults`, `nextToken`).
async fn list_users(
    connect: &Connect,
    instance_id: &str,
    max_results: Option<i32>,
    token: Option<&str>,
) -> Answer {
    let suffix = query(max_results, token, "", &[]);
    connect
        .send_answer("GET", &format!("/users-summary/{instance_id}{suffix}"), None)
        .await
}

/// `DescribeUser`: `GET /users/{InstanceId}/{UserId}` — the read a summary must agree with.
async fn describe_user(connect: &Connect, instance_id: &str, user_id: &str) -> Answer {
    connect
        .send_answer("GET", &format!("/users/{instance_id}/{user_id}"), None)
        .await
}

/// The `Message` of a refusal, or the whole body when it carries none.
fn message_of(answer: &Answer) -> String {
    answer.body["message"]
        .as_str()
        .or_else(|| answer.body["Message"].as_str())
        .map_or_else(|| answer.body.to_string(), str::to_string)
}

/// An instance holding one routing profile and one security profile: the references every
/// `CreateUser` of this suite names.
async fn user_fixture(connect: &Connect, alias: &str) -> Fixture {
    let (instance_id, _) = connect.create_instance(connect_managed(alias)).await;
    let (outbound_queue_id, _) = connect.born_queue(&instance_id).await;
    let routing_profile = connect
        .send_answer(
            "PUT",
            &format!("/routing-profiles/{instance_id}"),
            Some(json!({
                "Name": "Agents",
                "Description": "The profile a listed user takes contacts under",
                "DefaultOutboundQueueId": outbound_queue_id,
                "MediaConcurrencies": [{ "Channel": "VOICE", "Concurrency": 1 }],
            })),
        )
        .await;
    assert_eq!(
        routing_profile.status,
        200,
        "CreateRoutingProfile: got {} {}",
        routing_profile.status,
        message_of(&routing_profile)
    );
    let security_profile = connect
        .send_answer(
            "PUT",
            &format!("/security-profiles/{instance_id}"),
            Some(json!({ "SecurityProfileName": "FloorAgent" })),
        )
        .await;
    assert_eq!(
        security_profile.status,
        200,
        "CreateSecurityProfile: got {} {}",
        security_profile.status,
        message_of(&security_profile)
    );
    let member = |answer: &Answer, key: &str| {
        answer.body[key]
            .as_str()
            .unwrap_or_else(|| panic!("a {key}, got {}", answer.body))
            .to_string()
    };
    Fixture {
        instance_id,
        routing_profile_id: member(&routing_profile, "RoutingProfileId"),
        security_profile_id: member(&security_profile, "SecurityProfileId"),
    }
}

/// `CreateUser` of `username` carrying `extras`, handing back the identifier it minted.
async fn born_user(
    connect: &Connect,
    fixture: &Fixture,
    username: &str,
    extras: &[(&str, Value)],
) -> String {
    let mut body = json!({
        "Username": username,
        "Password": PASSWORD,
        "RoutingProfileId": fixture.routing_profile_id,
        "SecurityProfileIds": [fixture.security_profile_id],
    });
    let object = body.as_object_mut().expect("a request body object");
    for (member, value) in extras {
        object.insert((*member).to_string(), value.clone());
    }
    let created = connect
        .send_answer(
            "PUT",
            &format!("/users/{}", fixture.instance_id),
            Some(body.clone()),
        )
        .await;
    assert_eq!(
        created.status,
        200,
        "CreateUser {body}: got {} {}",
        created.status,
        message_of(&created)
    );
    created.body["UserId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUser answers a UserId, got {}", created.body))
        .to_string()
}

/// The identifiers a listing reported, in the order it reported them.
fn listed_ids(answer: &Answer) -> Vec<String> {
    answer.body["UserSummaryList"]
        .as_array()
        .unwrap_or_else(|| panic!("a UserSummaryList, got {}", answer.body))
        .iter()
        .map(|entry| {
            entry["Id"]
                .as_str()
                .unwrap_or_else(|| panic!("an Id on every summary, got {entry}"))
                .to_string()
        })
        .collect()
}

/// A listing that has to be served.
async fn listed(connect: &Connect, case: &str, instance_id: &str) -> Answer {
    let answer = list_users(connect, instance_id, None, None).await;
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: expected HTTP 200, got {} {}",
        answer.status,
        message_of(&answer)
    );
    answer
}

/// RULE: the listing reports one summary per user the addressed instance holds — and nothing any
/// other instance of the same store holds — in ascending identifier order, carrying no token when
/// it reported everything.
///
/// The rows walk how many users an instance holds, from none through one to several, with every
/// instance standing in ONE store: a listing that reported the store's users rather than the
/// addressed instance's fails here.
#[tokio::test]
async fn the_listing_reports_every_user_the_addressed_instance_holds() {
    let connect = Connect::new();
    let mut instances: Vec<(usize, Fixture, Vec<String>)> = Vec::new();
    for count in [0_usize, 1, 2, 5] {
        let fixture = user_fixture(&connect, &format!("userlist-{count}")).await;
        let mut ids = Vec::new();
        for index in 0..count {
            ids.push(born_user(&connect, &fixture, &format!("agent{index}"), &[]).await);
        }
        ids.sort();
        instances.push((count, fixture, ids));
    }

    for (count, fixture, held) in &instances {
        let case = format!("an instance holding {count} user(s)");
        let answer = listed(&connect, &case, &fixture.instance_id).await;
        let actual = listed_ids(&answer);
        assert_eq!(
            &actual, held,
            "case {case:?}: expected {held:?} in ascending identifier order, got {actual:?}"
        );
        assert!(
            answer.body["NextToken"].as_str().is_none(),
            "case {case:?}: a listing that reported everything carries no NextToken, got {}",
            answer.body
        );
    }
}

/// One row of the summary table: the account a row creates, as the user name it carries and the
/// optional members it sends beside the required ones — each as the member name the model spells
/// and the value the row sends.
struct Row {
    case: &'static str,
    username: &'static str,
    extras: Vec<(&'static str, Value)>,
}

impl Row {
    fn new(case: &'static str, username: &'static str) -> Self {
        Self {
            case,
            username,
            extras: Vec::new(),
        }
    }

    fn with(mut self, member: &'static str, value: Value) -> Self {
        self.extras.push((member, value));
        self
    }
}

/// RULE: every summary is the instance's own stored record of that user, cut down to the five
/// members the summary shape declares — so the listing and the read behind it report the same
/// identifier, ARN, user name and last-modified pair, whichever optional members the account
/// carries.
#[tokio::test]
async fn every_summary_is_the_record_the_read_behind_it_reports() {
    let connect = Connect::new();
    let fixture = user_fixture(&connect, "usersummary").await;

    // The rows differ along which optional members the stored account carries and how long its
    // user name is — none of which the summary reports, so each row proves the summary's five
    // members are read off the record rather than off the request.
    let rows: Vec<Row> = vec![
        Row::new("the required members alone", "agent"),
        // A user name of one character: the published minimum of `AgentUsername` (1..100).
        Row::new("a user name of one character", "a"),
        Row::new("an identity and desk-phone settings", "desk.agent")
            .with(
                "IdentityInfo",
                json!({ "FirstName": "Ada", "LastName": "Lovelace",
                        "Email": "ada@example.com" }),
            )
            .with(
                "PhoneConfig",
                json!({ "PhoneType": "DESK_PHONE", "AutoAccept": true,
                        "AfterContactWorkTimeLimit": 60, "DeskPhoneNumber": "+15550100" }),
            ),
        Row::new("a directory identifier and tags", "directory.agent")
            .with("DirectoryUserId", json!("directory-user-7"))
            .with("Tags", json!({ "team": "support" })),
        Row::new("one entry in a channel-configuration list", "configured.agent").with(
            "AutoAcceptConfigs",
            json!([{ "Channel": "VOICE", "AutoAccept": true }]),
        ),
    ];

    let mut created: Vec<(&str, String)> = Vec::new();
    for row in &rows {
        created.push((
            row.case,
            born_user(&connect, &fixture, row.username, &row.extras).await,
        ));
    }

    let answer = listed(&connect, "every account", &fixture.instance_id).await;
    let summaries = answer.body["UserSummaryList"]
        .as_array()
        .unwrap_or_else(|| panic!("a UserSummaryList, got {}", answer.body))
        .clone();
    assert_eq!(
        summaries.len(),
        rows.len(),
        "expected one summary per user the instance holds, got {}",
        answer.body
    );

    for (case, user_id) in &created {
        let summary = summaries
            .iter()
            .find(|entry| entry["Id"].as_str() == Some(user_id.as_str()))
            .unwrap_or_else(|| panic!("case {case:?}: a summary for {user_id}, got {}", answer.body));
        let read = describe_user(&connect, &fixture.instance_id, user_id).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: DescribeUser got {} {}",
            read.status,
            message_of(&read)
        );
        let record = &read.body["User"];
        for member in USER_SUMMARY_MEMBERS {
            assert_eq!(
                summary[member], record[member],
                "case {case:?}: expected {member} {}, got {}",
                record[member], summary[member]
            );
        }
        let mut reported: Vec<String> = summary
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: a summary object, got {summary}"))
            .keys()
            .cloned()
            .collect();
        reported.sort();
        let mut declared: Vec<String> = USER_SUMMARY_MEMBERS
            .iter()
            .map(|member| (*member).to_string())
            .collect();
        declared.sort();
        assert_eq!(
            reported, declared,
            "case {case:?}: a summary carries the members the shape declares and nothing beside, \
             got {summary}"
        );
    }
}

/// RULE: the page the listing answers with carries at most the results the request asked for and a
/// token for what remains; the last page carries none, and a token this service never issued is
/// refused rather than read as the start of the scan.
#[tokio::test]
async fn the_listing_pages_over_the_users() {
    let connect = Connect::new();
    let fixture = user_fixture(&connect, "userpages").await;
    let mut held: Vec<String> = Vec::new();
    for index in 0..4 {
        held.push(born_user(&connect, &fixture, &format!("paged{index}"), &[]).await);
    }
    held.sort();

    for page_size in [1_i32, 2, 3, 100, MAX_RESULTS_MAXIMUM] {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0usize;
        loop {
            let answer = list_users(
                &connect,
                &fixture.instance_id,
                Some(page_size),
                token.as_deref(),
            )
            .await;
            assert_eq!(
                answer.status,
                200,
                "case page size {page_size}: expected HTTP 200, got {} {}",
                answer.status,
                message_of(&answer)
            );
            let page = listed_ids(&answer);
            assert!(
                i32::try_from(page.len()).expect("a small page") <= page_size,
                "case page size {page_size}: a page carries at most {page_size} results, got {}",
                page.len()
            );
            walked.extend(page);
            pages += 1;
            assert!(
                pages <= held.len() + 1,
                "case page size {page_size}: the walk must end, got {pages} pages"
            );
            match answer.body["NextToken"].as_str() {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
        }
        assert_eq!(
            walked, held,
            "case page size {page_size}: expected every user once in identifier order, \
             got {walked:?}"
        );
    }

    // A cursor this service never issued names no position in the scan, in the one sentence every
    // paginated operation of this service states for one.
    let refused = list_users(&connect, &fixture.instance_id, None, Some("not-a-cursor")).await;
    assert_eq!(
        refused.status,
        400,
        "an unissued cursor is refused, got {} {}",
        refused.status,
        message_of(&refused)
    );
    assert_eq!(
        refused.error_code, "InvalidParameterException",
        "an unissued cursor is the modelled InvalidParameterException, got {}",
        refused.error_code
    );
    let actual = message_of(&refused);
    assert_eq!(
        actual, INVALID_NEXT_TOKEN_MESSAGE,
        "an unissued cursor states this service's one sentence for a page token, got {actual:?}"
    );
}

/// RULE: the instance a listing names is resolved before anything is reported — a label the
/// service could never have minted is the bad parameter it is (HTTP 400, naming the member), and
/// one of the minted form that names nothing is this service's one not-found sentence (HTTP 404),
/// never an empty page.
#[tokio::test]
async fn the_instance_a_listing_names_is_resolved_first() {
    let connect = Connect::new();
    let fixture = user_fixture(&connect, "userscope").await;
    let user_id = born_user(&connect, &fixture, "addressed", &[]).await;

    let cases: [(&str, String, u16, &str, &str); 4] = [
        (
            "the instance this account holds",
            fixture.instance_id.clone(),
            200,
            "",
            "",
        ),
        (
            "an instance of the minted form that names nothing",
            ABSENT_ID.to_string(),
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND,
        ),
        (
            "an instance label of no form this service mints",
            "not-an-instance".to_string(),
            400,
            "InvalidParameterException",
            "Invalid parameter: InstanceId",
        ),
        (
            "an instance label one group short of the minted form",
            "11111111-2222-3333-4444".to_string(),
            400,
            "InvalidParameterException",
            "Invalid parameter: InstanceId",
        ),
    ];

    for (case, label, status, error_code, message) in cases {
        let answer = list_users(&connect, &label, None, None).await;
        assert_eq!(
            answer.status,
            status,
            "case {case:?}: expected HTTP {status}, got {} {}",
            answer.status,
            message_of(&answer)
        );
        if status == 200 {
            assert_eq!(
                listed_ids(&answer),
                vec![user_id.clone()],
                "case {case:?}: expected the instance's own user, got {}",
                answer.body
            );
            continue;
        }
        assert_eq!(
            answer.error_code, error_code,
            "case {case:?}: expected the modelled {error_code}, got {}",
            answer.error_code
        );
        let actual = message_of(&answer);
        assert_eq!(
            actual, message,
            "case {case:?}: expected message {message:?}, got {actual:?}"
        );
    }
}
