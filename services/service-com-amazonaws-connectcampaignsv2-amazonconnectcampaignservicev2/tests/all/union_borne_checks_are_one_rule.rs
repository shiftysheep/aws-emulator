// SPDX-License-Identifier: CC0-1.0

//! WHICH layer refuses a constrained leaf that arrives behind a union member, driven end to
//! end through every operation of this service that makes such a check.
//!
//! The service states that rule in ONE place — the union section of its `state` module — and
//! every handler that calls one of the union-borne checks names which side of it its own check
//! is on rather than restating the rule. What the rule says is observable from the wire,
//! because the boundary walk weighs the WHOLE input and states every violation it found in one
//! sentence, while a handler's check runs only once the boundary has admitted the request:
//!
//! * where the union member is a STRUCTURE, the walk descends into it and judges it against
//!   that structure's own generated schema, so a leaf of it is stated in the SAME refusal as a
//!   violation of another member of the request — and the handler's own check over it is a
//!   BACKSTOP;
//! * where the union member is a bare STRING, where the union member's own `@length` is what
//!   bounds a list, and for a map KEY wherever one arrives, no walk weighed the leaf, so it is
//!   stated only once every member the walk does reach is admissible — the handler's check is
//!   the FIRST and only line of defence.
//!
//! Each row below sends the same union-borne offender twice: alone, and beside a violation of
//! another member of the same request (the campaign name, the campaign id, the client token or
//! the instance id — each a constrained member the walk reaches). What the second answer NAMES
//! is what tells the two classes apart.

use serde_json::{json, Value};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::ops::types::{
    COMMUNICATION_LIMIT_TIME_UNIT_VALUES, DAY_OF_WEEK_VALUES,
};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::state::MAX_COMMUNICATION_LIMITS;

use super::common::{call, error_code, error_message, onboard_instance, router, Harness};

/// The region every row signs for: one region holds every record the fixture writes, and
/// nothing in the rule under test is region-dependent.
const REGION: &str = "us-east-1";

/// A well-formed ARN one character SHORT of what `Arn` admits (`@length` 20..500, from
/// `smithy_query(query="shape", shape="Arn")`), so the clause it draws is the length minimum
/// and nothing else.
const TOO_SHORT_ARN: &str = "arn:a:a:aa-aa-1:a:x";

/// An ARN `Arn` admits, used wherever a row needs the same member to be admissible.
const GOOD_ARN: &str = "arn:aws:profile:us-east-1:000000000000:domains/d-1";

/// A value `LambdaArn` refuses on its `@pattern` (`smithy_query(query="shape",
/// shape="LambdaArn")`) and one it admits.
const BAD_LAMBDA_ARN: &str = "not-a-lambda-arn";
const GOOD_LAMBDA_ARN: &str = "arn:aws:lambda:us-east-1:000000000000:function:probe";

/// A key `AttributeName` refuses (`@pattern ^[a-zA-Z0-9\-_]+$`) and one it admits.
const BAD_ATTRIBUTE_KEY: &str = "bad key!";
const GOOD_ATTRIBUTE_KEY: &str = "CustomerId";

/// A key outside the model's `EventType` catalog, and one inside it (source:
/// `EVENT_TYPE_VALUES` in this crate's `ops::types`).
const BAD_EVENT_TYPE: &str = "NOT_AN_EVENT_TYPE";
const GOOD_EVENT_TYPE: &str = "Campaign-Telephony";

/// A `clientToken` outside `ClientToken`'s `@pattern` and one inside it.
const BAD_CLIENT_TOKEN: &str = "bad token!";
const GOOD_CLIENT_TOKEN: &str = "probe-token";

/// A campaign id outside `CampaignId`'s `@pattern` (`^[-:/a-zA-Z0-9]+$`).
const BAD_CAMPAIGN_ID: &str = "bad!id";

/// A `connectInstanceId` outside `InstanceId`'s `@pattern` (`^[-_.a-zA-Z0-9]+$`).
const BAD_INSTANCE_ID: &str = "bad!instance";

/// A `dailyHours` key outside the model's `DayOfWeek` catalog; the key inside it every
/// admissible request carries is read from the catalog itself (source: `DAY_OF_WEEK_VALUES` in
/// this crate's `ops::types`).
const BAD_DAY_OF_WEEK: &str = "NOT_A_DAY_OF_WEEK";

/// The instant every outbound request below expires at — far enough ahead that no row is about
/// expiry.
const FAR_FUTURE: &str = "2099-01-01T00:00:00Z";

/// Which side of the one rule a union-borne check stands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    /// The leaf sits inside a STRUCTURE behind the union member, so the boundary walk descends
    /// to it and the handler's check backstops that walk.
    Structure,
    /// The union member IS the string carrying the constraint, so no walk weighed it.
    BareString,
    /// A map's KEY, which no walk validates wherever it arrives.
    MapKey,
    /// The union member's own `@length` is what bounds the LIST behind it, and a union's
    /// generated member schemas carry no constraint traits, so no walk weighed that length
    /// either — the elements behind it arrive checked, the length does not.
    UnionMemberLength,
}

impl Class {
    /// Every class the union section of `src/state.rs` names, so a class the service's one
    /// statement of the rule gains cannot go uncensused by the table below.
    const EVERY: [Class; 4] = [
        Class::Structure,
        Class::BareString,
        Class::MapKey,
        Class::UnionMemberLength,
    ];

    /// Whether the centralized walk reaches this leaf, and so states it beside a violation of
    /// another member of the same request.
    fn reached_by_the_walk(self) -> bool {
        matches!(self, Class::Structure)
    }
}

/// Every operation of this service that makes a union-borne check, which the table below has to
/// cover for its census to be one (source: the call sites, in `src/ops`, of the union-borne
/// checks `crate::state` holds — `source_violation`,
/// `channel_subtype_parameters_violation`, `integration_config_violation`,
/// `integration_identifier_violation`, `communication_limits_violation` and
/// `communication_time_violation`).
const EVERY_OPERATION_THAT_CHECKS_ONE: &[&str] = &[
    "CreateCampaign",
    "UpdateCampaignSource",
    "PutOutboundRequestBatch",
    "PutConnectInstanceIntegration",
    "DeleteConnectInstanceIntegration",
    "UpdateCampaignCommunicationLimits",
    "PutInstanceCommunicationLimits",
    "UpdateCampaignCommunicationTime",
];

/// One request to drive.
struct Request {
    method: &'static str,
    path: String,
    body: Value,
}

/// One union-borne leaf of one operation, with the three requests that place it.
struct Row {
    operation: &'static str,
    class: Class,
    /// The union-borne offender on its own, every other member admissible.
    alone: Request,
    /// The same offender beside a violation of another member, one the walk reaches.
    beside: Request,
    /// The same request with the union-borne leaf admissible too.
    admissible: Request,
    /// The member path a refusal names the union-borne leaf by.
    leaf: String,
    /// The member path the other violation is named by.
    other: &'static str,
}

/// Drive one row's request.
async fn drive(router: &Harness, request: &Request) -> (u16, Value) {
    call(
        router,
        REGION,
        request.method,
        &request.path,
        &request.body,
    )
    .await
}

/// `body` with `member` set to `value`, for a request whose union-borne leaf sits in a member
/// the body builders above do not carry.
fn with_member(mut body: Value, member: &str, value: Value) -> Value {
    body[member] = value;
    body
}

/// The member path a refusal names the offending `dailyHours` key of `member`'s telephony
/// window by: the window's own path, then the entry, spelled the way the boundary walk's path
/// builder spells a map entry.
fn daily_hours_leaf(member: &str) -> String {
    format!("{member}.telephony.openHours.dailyHours.{BAD_DAY_OF_WEEK}.member")
}

/// A `CommunicationLimits` union whose `communicationLimitsList` holds `count` entries, each
/// inside `CommunicationLimit`'s own modelled bounds (`maxCountPerRecipient` at least 1,
/// `frequency` in 1..30, `unit` from the `CommunicationLimitTimeUnit` catalog), so the only
/// thing a row carrying one turns on is the union member's own `@length`.
fn limits_of(count: usize) -> Value {
    let entries: Vec<Value> = (0..count)
        .map(|index| {
            json!({
                "maxCountPerRecipient": index as i64 + 1,
                "frequency": 1,
                "unit": COMMUNICATION_LIMIT_TIME_UNIT_VALUES[0],
            })
        })
        .collect();
    json!({"allChannelSubtypes": {"communicationLimitsList": entries}})
}

/// A `communicationTimeConfig` whose telephony window opens `day`, beside the
/// `localTimeZoneConfig` the model makes required — so the only union-borne leaf a row carrying
/// one turns on is the `dailyHours` KEY.
fn time_config(day: &str) -> Value {
    json!({
        "localTimeZoneConfig": {"defaultTimeZone": "UTC"},
        "telephony": {"openHours": {"dailyHours": {
            day: [{"startTime": "T09:00", "endTime": "T17:00"}],
        }}},
    })
}

/// A `CreateCampaign` body for `instance` under `name`, sourced from `source`.
fn create_body(instance: &str, name: &str, source: Value) -> Value {
    json!({
        "name": name,
        "connectInstanceId": instance,
        // `outboundMode` and `defaultOutboundConfig` are both required by the model.
        "channelSubtypeConfig": {"telephony": {
            "outboundMode": {"agentless": {}},
            "defaultOutboundConfig": {"connectContactFlowId": "flow-0001"},
        }},
        "source": source,
    })
}

/// One outbound request of a batch: an SMS channel carrying `template_arn` when given and
/// `keys` as its template-parameter map, under the client token `token`.
fn outbound_request(token: &str, template_arn: Option<&str>, keys: &[&str]) -> Value {
    let mut parameters = json!({
        "destinationPhoneNumber": "+15555550101",
        "templateParameters": keys
            .iter()
            .map(|key| ((*key).to_string(), json!("v")))
            .collect::<serde_json::Map<String, Value>>(),
    });
    if let Some(arn) = template_arn {
        parameters["templateArn"] = json!(arn);
    }
    json!({
        "clientToken": token,
        "expirationTime": FAR_FUTURE,
        "channelSubtypeParameters": {"sms": parameters},
    })
}

/// Every union-borne check this service makes, at every operation that makes it, one row per
/// leaf CLASS of each: the `Source` and `ChannelSubtypeParameters` call sites the rule is
/// stated for, the `IntegrationConfig` / `IntegrationIdentifier` ones beside them, the
/// `CommunicationLimits` union member's own `@length` at each of its three call sites, and the
/// `dailyHours` KEY behind the `OpenHours` union at both of its.
///
/// What each of those checks then WORDS, and what a refused request leaves stored, is its own
/// suite's subject — `communication_limits_refusal_wording` for the list length and
/// `campaign_communication_time_update` for the day key — while which LAYER weighed the leaf,
/// the one property every row below measures, is this suite's.
fn rows(instance: &str, campaign: &str) -> Vec<Row> {
    let campaigns = "/v2/campaigns".to_string();
    let source_path = |id: &str| format!("/v2/campaigns/{id}/source");
    let batch_path = |id: &str| format!("/v2/campaigns/{id}/outbound-requests");
    let limits_path = |id: &str| format!("/v2/campaigns/{id}/communication-limits");
    let time_path = |id: &str| format!("/v2/campaigns/{id}/communication-time");
    let integrations = format!("/v2/connect-instance/{instance}/integrations");
    let bad_integrations = format!("/v2/connect-instance/{BAD_INSTANCE_ID}/integrations");
    let instance_limits = format!("/v2/connect-instance/{instance}/communication-limits");
    let bad_instance_limits =
        format!("/v2/connect-instance/{BAD_INSTANCE_ID}/communication-limits");
    let event_trigger = |arn: &str| json!({"eventTrigger": {"customerProfilesDomainArn": arn}});
    let segment = |arn: &str| json!({"customerProfilesSegmentArn": arn});
    let profiles = |key: &str| {
        json!({"customerProfiles": {
            "domainArn": GOOD_ARN,
            "objectTypeNames": {key: "type-name"},
        }})
    };
    let lambda = |arn: &str| json!({"lambda": {"functionArn": arn}});

    vec![
        Row {
            operation: "CreateCampaign",
            class: Class::Structure,
            alone: Request {
                method: "PUT",
                path: campaigns.clone(),
                body: create_body(instance, "structure-arm", event_trigger(TOO_SHORT_ARN)),
            },
            beside: Request {
                method: "PUT",
                path: campaigns.clone(),
                // The empty name is outside `CampaignName`'s `@length` 1..127.
                body: create_body(instance, "", event_trigger(TOO_SHORT_ARN)),
            },
            admissible: Request {
                method: "PUT",
                path: campaigns.clone(),
                body: create_body(instance, "structure-arm-admitted", event_trigger(GOOD_ARN)),
            },
            leaf: "source.eventTrigger.customerProfilesDomainArn".to_string(),
            other: "name",
        },
        Row {
            operation: "CreateCampaign",
            class: Class::BareString,
            alone: Request {
                method: "PUT",
                path: campaigns.clone(),
                body: create_body(instance, "bare-string-arm", segment(TOO_SHORT_ARN)),
            },
            beside: Request {
                method: "PUT",
                path: campaigns.clone(),
                body: create_body(instance, "", segment(TOO_SHORT_ARN)),
            },
            admissible: Request {
                method: "PUT",
                path: campaigns.clone(),
                body: create_body(instance, "bare-string-arm-admitted", segment(GOOD_ARN)),
            },
            leaf: "source.customerProfilesSegmentArn".to_string(),
            other: "name",
        },
        Row {
            operation: "UpdateCampaignSource",
            class: Class::Structure,
            alone: Request {
                method: "POST",
                path: source_path(campaign),
                body: json!({"source": event_trigger(TOO_SHORT_ARN)}),
            },
            beside: Request {
                method: "POST",
                // The id is outside `CampaignId`'s `@pattern`.
                path: source_path(BAD_CAMPAIGN_ID),
                body: json!({"source": event_trigger(TOO_SHORT_ARN)}),
            },
            admissible: Request {
                method: "POST",
                path: source_path(campaign),
                body: json!({"source": event_trigger(GOOD_ARN)}),
            },
            leaf: "source.eventTrigger.customerProfilesDomainArn".to_string(),
            other: "id",
        },
        Row {
            operation: "UpdateCampaignSource",
            class: Class::BareString,
            alone: Request {
                method: "POST",
                path: source_path(campaign),
                body: json!({"source": segment(TOO_SHORT_ARN)}),
            },
            beside: Request {
                method: "POST",
                path: source_path(BAD_CAMPAIGN_ID),
                body: json!({"source": segment(TOO_SHORT_ARN)}),
            },
            admissible: Request {
                method: "POST",
                path: source_path(campaign),
                body: json!({"source": segment(GOOD_ARN)}),
            },
            leaf: "source.customerProfilesSegmentArn".to_string(),
            other: "id",
        },
        Row {
            operation: "PutOutboundRequestBatch",
            class: Class::Structure,
            alone: Request {
                method: "PUT",
                path: batch_path(campaign),
                body: json!({"outboundRequests": [outbound_request(
                    GOOD_CLIENT_TOKEN,
                    Some(TOO_SHORT_ARN),
                    &[GOOD_ATTRIBUTE_KEY],
                )]}),
            },
            beside: Request {
                method: "PUT",
                path: batch_path(campaign),
                // The token is outside `ClientToken`'s `@pattern`.
                body: json!({"outboundRequests": [outbound_request(
                    BAD_CLIENT_TOKEN,
                    Some(TOO_SHORT_ARN),
                    &[GOOD_ATTRIBUTE_KEY],
                )]}),
            },
            admissible: Request {
                method: "PUT",
                path: batch_path(campaign),
                body: json!({"outboundRequests": [outbound_request(
                    GOOD_CLIENT_TOKEN,
                    Some(GOOD_ARN),
                    &[GOOD_ATTRIBUTE_KEY],
                )]}),
            },
            leaf: "outboundRequests.1.member.channelSubtypeParameters.sms.templateArn".to_string(),
            other: "outboundRequests.1.member.clientToken",
        },
        Row {
            operation: "PutOutboundRequestBatch",
            class: Class::MapKey,
            alone: Request {
                method: "PUT",
                path: batch_path(campaign),
                body: json!({"outboundRequests": [outbound_request(
                    GOOD_CLIENT_TOKEN,
                    Some(GOOD_ARN),
                    &[BAD_ATTRIBUTE_KEY],
                )]}),
            },
            beside: Request {
                method: "PUT",
                path: batch_path(campaign),
                body: json!({"outboundRequests": [outbound_request(
                    BAD_CLIENT_TOKEN,
                    Some(GOOD_ARN),
                    &[BAD_ATTRIBUTE_KEY],
                )]}),
            },
            admissible: Request {
                method: "PUT",
                path: batch_path(campaign),
                body: json!({"outboundRequests": [outbound_request(
                    GOOD_CLIENT_TOKEN,
                    Some(GOOD_ARN),
                    &[GOOD_ATTRIBUTE_KEY],
                )]}),
            },
            // A map key is named the way the walk's own path builder spells a map entry.
            leaf: format!(
                "outboundRequests.1.member.channelSubtypeParameters.sms.templateParameters.\
                 {BAD_ATTRIBUTE_KEY}.member"
            ),
            other: "outboundRequests.1.member.clientToken",
        },
        Row {
            operation: "PutConnectInstanceIntegration",
            class: Class::Structure,
            alone: Request {
                method: "PUT",
                path: integrations.clone(),
                body: json!({"integrationConfig": lambda(BAD_LAMBDA_ARN)}),
            },
            beside: Request {
                method: "PUT",
                // The instance id is outside `InstanceId`'s `@pattern`.
                path: bad_integrations.clone(),
                body: json!({"integrationConfig": lambda(BAD_LAMBDA_ARN)}),
            },
            admissible: Request {
                method: "PUT",
                path: integrations.clone(),
                body: json!({"integrationConfig": lambda(GOOD_LAMBDA_ARN)}),
            },
            leaf: "integrationConfig.lambda.functionArn".to_string(),
            other: "connectInstanceId",
        },
        Row {
            operation: "PutConnectInstanceIntegration",
            class: Class::MapKey,
            alone: Request {
                method: "PUT",
                path: integrations.clone(),
                body: json!({"integrationConfig": profiles(BAD_EVENT_TYPE)}),
            },
            beside: Request {
                method: "PUT",
                path: bad_integrations.clone(),
                body: json!({"integrationConfig": profiles(BAD_EVENT_TYPE)}),
            },
            admissible: Request {
                method: "PUT",
                path: integrations.clone(),
                body: json!({"integrationConfig": profiles(GOOD_EVENT_TYPE)}),
            },
            leaf: format!(
                "integrationConfig.customerProfiles.objectTypeNames.{BAD_EVENT_TYPE}.member"
            ),
            other: "connectInstanceId",
        },
        Row {
            operation: "DeleteConnectInstanceIntegration",
            class: Class::Structure,
            alone: Request {
                method: "POST",
                path: format!("{integrations}/delete"),
                body: json!({"integrationIdentifier": lambda(BAD_LAMBDA_ARN)}),
            },
            beside: Request {
                method: "POST",
                path: format!("{bad_integrations}/delete"),
                body: json!({"integrationIdentifier": lambda(BAD_LAMBDA_ARN)}),
            },
            admissible: Request {
                method: "POST",
                path: format!("{integrations}/delete"),
                body: json!({"integrationIdentifier": lambda(GOOD_LAMBDA_ARN)}),
            },
            leaf: "integrationIdentifier.lambda.functionArn".to_string(),
            other: "connectInstanceId",
        },
        Row {
            operation: "CreateCampaign",
            class: Class::UnionMemberLength,
            alone: Request {
                method: "PUT",
                path: campaigns.clone(),
                body: with_member(
                    create_body(instance, "limits-length-arm", segment(GOOD_ARN)),
                    "communicationLimitsOverride",
                    limits_of(MAX_COMMUNICATION_LIMITS + 1),
                ),
            },
            beside: Request {
                method: "PUT",
                path: campaigns.clone(),
                body: with_member(
                    create_body(instance, "", segment(GOOD_ARN)),
                    "communicationLimitsOverride",
                    limits_of(MAX_COMMUNICATION_LIMITS + 1),
                ),
            },
            admissible: Request {
                method: "PUT",
                path: campaigns.clone(),
                body: with_member(
                    create_body(instance, "limits-length-arm-admitted", segment(GOOD_ARN)),
                    "communicationLimitsOverride",
                    limits_of(MAX_COMMUNICATION_LIMITS),
                ),
            },
            leaf: "communicationLimitsOverride.allChannelSubtypes.communicationLimitsList"
                .to_string(),
            other: "name",
        },
        Row {
            operation: "UpdateCampaignCommunicationLimits",
            class: Class::UnionMemberLength,
            alone: Request {
                method: "POST",
                path: limits_path(campaign),
                body: json!({
                    "communicationLimitsOverride": limits_of(MAX_COMMUNICATION_LIMITS + 1),
                }),
            },
            beside: Request {
                method: "POST",
                path: limits_path(BAD_CAMPAIGN_ID),
                body: json!({
                    "communicationLimitsOverride": limits_of(MAX_COMMUNICATION_LIMITS + 1),
                }),
            },
            admissible: Request {
                method: "POST",
                path: limits_path(campaign),
                body: json!({
                    "communicationLimitsOverride": limits_of(MAX_COMMUNICATION_LIMITS),
                }),
            },
            leaf: "communicationLimitsOverride.allChannelSubtypes.communicationLimitsList"
                .to_string(),
            other: "id",
        },
        Row {
            operation: "PutInstanceCommunicationLimits",
            class: Class::UnionMemberLength,
            alone: Request {
                method: "PUT",
                path: instance_limits.clone(),
                body: json!({
                    "communicationLimitsConfig": limits_of(MAX_COMMUNICATION_LIMITS + 1),
                }),
            },
            beside: Request {
                method: "PUT",
                path: bad_instance_limits.clone(),
                body: json!({
                    "communicationLimitsConfig": limits_of(MAX_COMMUNICATION_LIMITS + 1),
                }),
            },
            admissible: Request {
                method: "PUT",
                path: instance_limits.clone(),
                body: json!({
                    "communicationLimitsConfig": limits_of(MAX_COMMUNICATION_LIMITS),
                }),
            },
            // The same requirement, reported at this operation's own request member.
            leaf: "communicationLimitsConfig.allChannelSubtypes.communicationLimitsList"
                .to_string(),
            other: "connectInstanceId",
        },
        Row {
            operation: "CreateCampaign",
            class: Class::MapKey,
            alone: Request {
                method: "PUT",
                path: campaigns.clone(),
                body: with_member(
                    create_body(instance, "daily-hours-key", segment(GOOD_ARN)),
                    "communicationTimeConfig",
                    time_config(BAD_DAY_OF_WEEK),
                ),
            },
            beside: Request {
                method: "PUT",
                path: campaigns.clone(),
                body: with_member(
                    create_body(instance, "", segment(GOOD_ARN)),
                    "communicationTimeConfig",
                    time_config(BAD_DAY_OF_WEEK),
                ),
            },
            admissible: Request {
                method: "PUT",
                path: campaigns.clone(),
                body: with_member(
                    create_body(instance, "daily-hours-key-admitted", segment(GOOD_ARN)),
                    "communicationTimeConfig",
                    time_config(DAY_OF_WEEK_VALUES[0]),
                ),
            },
            leaf: daily_hours_leaf("communicationTimeConfig"),
            other: "name",
        },
        Row {
            operation: "UpdateCampaignCommunicationTime",
            class: Class::MapKey,
            alone: Request {
                method: "POST",
                path: time_path(campaign),
                body: json!({"communicationTimeConfig": time_config(BAD_DAY_OF_WEEK)}),
            },
            beside: Request {
                method: "POST",
                path: time_path(BAD_CAMPAIGN_ID),
                body: json!({"communicationTimeConfig": time_config(BAD_DAY_OF_WEEK)}),
            },
            admissible: Request {
                method: "POST",
                path: time_path(campaign),
                body: json!({"communicationTimeConfig": time_config(DAY_OF_WEEK_VALUES[0])}),
            },
            leaf: daily_hours_leaf("communicationTimeConfig"),
            other: "id",
        },
    ]
}

/// A campaign on `instance`, minted through the API that owns one, so the rows that replace a
/// source or buffer a batch run against a campaign the store really holds.
async fn create_campaign(router: &Harness, instance: &str, name: &str) -> String {
    let (status, body) = call(
        router,
        REGION,
        "PUT",
        "/v2/campaigns",
        &json!({
            "name": name,
            "connectInstanceId": instance,
            "channelSubtypeConfig": {"telephony": {
                "outboundMode": {"agentless": {}},
                "defaultOutboundConfig": {"connectContactFlowId": "flow-0001"},
            }},
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "campaign {name:?}: expected the create to be served, got {status} {body}"
    );
    body["id"]
        .as_str()
        .expect("a minted campaign id")
        .to_string()
}

/// Every union-borne check stands on the side of the rule its own class gives it: a leaf behind
/// a STRUCTURE arm is stated beside another member's violation, while a bare-string arm's value,
/// a list bounded by the union member's own `@length` and a map key are not.
///
/// The table is also asserted to BE the census it claims: after the rows, every class the rule
/// names and every operation that makes such a check is one the loop drove.
#[tokio::test]
async fn each_union_borne_check_is_the_line_of_defence_the_one_rule_gives_it() {
    let router = router();
    let instance = "union-borne-instance";
    onboard_instance(&router, REGION, instance).await;
    let campaign = create_campaign(&router, instance, "union-borne-campaign").await;

    // What the loop below actually drove, so the census this table claims to be is asserted
    // rather than only intended.
    let mut driven: Vec<(&'static str, Class)> = Vec::new();

    for row in rows(instance, &campaign) {
        let case = format!("{} / {:?}", row.operation, row.class);
        driven.push((row.operation, row.class));

        // The offender on its own: refused as a bad request, naming the leaf — whichever layer
        // stated it.
        let (status, body) = drive(&router, &row.alone).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for the union-borne value on its own, got \
             {status} {body}"
        );
        assert!(
            error_code(&body).ends_with("ValidationException"),
            "case {case:?}: expected ValidationException, got {:?}",
            error_code(&body)
        );
        assert!(
            error_message(&body).contains(&format!("at '{}'", row.leaf)),
            "case {case:?}: expected the refusal to name {:?}, got {:?}",
            row.leaf,
            error_message(&body)
        );

        // The same offender beside a violation of a member the walk DOES reach. The other
        // member is always stated; the union-borne leaf is stated with it exactly when the walk
        // reached that leaf too, which is what makes the handler's check over it a backstop
        // rather than the first line of defence.
        let (status, body) = drive(&router, &row.beside).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 beside the other member's violation, got \
             {status} {body}"
        );
        assert!(
            error_message(&body).contains(&format!("at '{}'", row.other)),
            "case {case:?}: expected the refusal to name {:?}, got {:?}",
            row.other,
            error_message(&body)
        );
        assert_eq!(
            error_message(&body).contains(&format!("at '{}'", row.leaf)),
            row.class.reached_by_the_walk(),
            "case {case:?}: expected the centralized walk to reach {:?} to be {}, got {:?}",
            row.leaf,
            row.class.reached_by_the_walk(),
            error_message(&body)
        );

        // And the same request with that leaf admissible is NOT a bad request: each row above
        // refuses the VALUE rather than the request it travelled in. What such a call then
        // answers — the created or updated resource, a lifecycle refusal, a record it holds
        // nothing for — is this crate's other suites' subject.
        let (status, body) = drive(&router, &row.admissible).await;
        assert_ne!(
            status, 400,
            "case {case:?}: expected the admissible value to clear both layers, got \
             {status} {body}"
        );
    }

    // The census itself: every class of union-borne leaf the one rule names was driven, and so
    // was every operation that makes such a check — nothing the rule covers is left to no row.
    for class in Class::EVERY {
        assert!(
            driven.iter().any(|(_, driven)| *driven == class),
            "case {class:?}: expected the table to hold a row of that class, got rows for \
             {driven:?}"
        );
    }
    for operation in EVERY_OPERATION_THAT_CHECKS_ONE {
        assert!(
            driven.iter().any(|(driven, _)| driven == operation),
            "case {operation:?}: expected the table to drive that operation, got rows for \
             {driven:?}"
        );
    }
}

/// The two classes are refused with the SAME sentence apart from the member path, so which
/// layer weighed a value is not something a caller can tell: the bare-string arm's ARN is stated
/// by the handler's own check and the structure arm's by the boundary walk, and both read as the
/// one validation envelope this service words every refusal with.
#[tokio::test]
async fn the_two_layers_state_one_value_with_one_sentence() {
    let router = router();
    let instance = "one-sentence-instance";
    onboard_instance(&router, REGION, instance).await;

    let sentence = |leaf: &str| {
        format!(
            "1 validation error detected: Value '{TOO_SHORT_ARN}' at '{leaf}' failed to satisfy \
             constraint: Member must have length greater than or equal to 20"
        )
    };
    // (case, the source carrying the same too-short ARN, the member path it is named by)
    let cases: [(&str, Value, &str); 2] = [
        (
            "the bare-string arm, stated by the handler's own check",
            json!({"customerProfilesSegmentArn": TOO_SHORT_ARN}),
            "source.customerProfilesSegmentArn",
        ),
        (
            "the structure arm, stated by the boundary walk",
            json!({"eventTrigger": {"customerProfilesDomainArn": TOO_SHORT_ARN}}),
            "source.eventTrigger.customerProfilesDomainArn",
        ),
    ];
    for (case, source, leaf) in cases {
        let (status, body) = call(
            &router,
            REGION,
            "PUT",
            "/v2/campaigns",
            &create_body(instance, "one-sentence", source),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {body}"
        );
        assert_eq!(
            error_message(&body),
            sentence(leaf),
            "case {case:?}: expected the one envelope naming {leaf:?}, got {:?}",
            error_message(&body)
        );
    }
}
