// SPDX-License-Identifier: CC0-1.0

//! WHAT A DIRECTORY SERVICE READ PUTS ON THE WIRE: the envelope its reporting operations
//! answer with, driven end to end over HTTP.
//!
//! Four rules about the answered DOCUMENT rather than about any one operation's values, so
//! each is asserted over a TABLE spanning the operations and members it holds for. Every
//! case goes through the same front door a client uses — `POST /` with
//! `X-Amz-Target: DirectoryService_20150416.<Operation>` — and reads the RAW body, never the
//! state struct:
//!
//! 1. a modelled list member a resource holds no entry for is reported as the EMPTY list
//!    rather than dropped, since none of these list shapes is `@length(min: 1)`
//!    (`smithy_query(query="shape",shape="DnsIpv6Addrs")`) and the member belongs to the
//!    resource's projection;
//! 2. every instant this service reports is an epoch-seconds timestamp — no timestamp
//!    member of the model carries `@timestampFormat`
//!    (`smithy_query(query="shape",shape="Certificate")`) — resolved no finer than a
//!    millisecond;
//! 3. the event-topic answers state the id of the call they answer in their own body, and
//!    the other reads of this service do not;
//! 4. a `…StateReason` / `…StatusReason` member describes the state change that was MADE,
//!    so a resource that reached a state carries the sentence for reaching it.
//!
//! Timing: every case that waits waits for the CONDITION through the shared poll loop
//! (`crate::harness::poll_until_reported`), never for a span of time.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_directoryservice_directoryservice_20150416::ops::types::{
    DescribeEventTopicsInput, RegisterEventTopicInput, DESCRIBE_EVENT_TOPICS_INPUT_SCHEMA,
    REGISTER_EVENT_TOPIC_INPUT_SCHEMA,
};

use crate::certificates::certificate_pem;
use crate::directory_lifecycle::PASSWORD;
use crate::harness::{
    call, call_raw, ok, poll_until_in_service, poll_until_reported, service, string, POLL_DEADLINE,
};
use crate::microsoft_ad::create_microsoft_ad;
use crate::request_id_header::{cbor_body, cbor_call_raw};

/// The header AWS reports a response's own request id in.
const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// The member the event-topic answers state that id in.
const REQUEST_ID_MEMBER: &str = "RequestId";

/// The `CertificateState` a registration reaches once the transition its register owes
/// falls due (`smithy_query(query="shape",shape="CertificateState")`).
const STATE_REGISTERED: &str = "Registered";

/// A `CreateMicrosoftAD` body for `name` placed across `subnets`, so a row differs from the
/// next in nothing but the subnets its controllers are placed in.
fn microsoft_ad_across(name: &str, subnets: &[&str]) -> Value {
    json!({
        "Name": name,
        "Password": PASSWORD,
        "VpcSettings": { "VpcId": "vpc-0a1b2c3d", "SubnetIds": subnets }
    })
}

/// A Managed Microsoft AD directory placed across `subnets` and polled until it reports
/// itself in service.
async fn directory_across(
    router: &MultiServiceRouter,
    name: &str,
    subnets: &[&str],
    case: &str,
) -> String {
    let id = create_microsoft_ad(router, microsoft_ad_across(name, subnets), case).await;
    poll_until_in_service(router, &id, case).await;
    id
}

/// The two subnets a row that does not vary the placement uses.
const SUBNETS: [&str; 2] = ["subnet-0a1b2c3d", "subnet-1a2b3c4d"];

/// The member at `path` of `document`, where each step names a member and a step that
/// parses as a number indexes a list (`["DirectoryDescriptions", "0", "LaunchTime"]`);
/// `Value::Null` where any step is absent.
fn at<'a>(document: &'a Value, path: &[&str]) -> &'a Value {
    let mut reached = document;
    for step in path {
        reached = match step.parse::<usize>() {
            Ok(index) => &reached[index],
            Err(_) => &reached[*step],
        };
    }
    reached
}

/// One row of the empty-list table: the read to make and the member it must report empty.
struct EmptyListCase {
    case: &'static str,
    operation: &'static str,
    body: Value,
    /// The member, from the answer's root — a listing's row is reached through its index.
    path: Vec<&'static str>,
}

/// RULE: a modelled list member of a resource this service reports is answered with the
/// entries it holds, and with an EMPTY list where it holds none — the member is part of the
/// projection, so its absence would say the resource has no such collection at all.
///
/// The rows differ along what the rule generalises over: the operation, the member, the
/// resource (a directory, its Regions, its placement, a conditional forwarder) and WHICH
/// address family the request named, so a forwarder is asserted from both sides.
#[tokio::test]
async fn a_list_member_with_no_entries_is_reported_as_an_empty_list() {
    let router = service();
    let case = "empty lists";
    let directory_id = directory_across(&router, "lists.example.com", &SUBNETS, case).await;

    // Two forwarders, each naming an address of ONE family: the other family's member is
    // the one that holds nothing.
    for (domain, member, addrs) in [
        ("v4.example.com", "DnsIpAddrs", json!(["10.0.0.1"])),
        ("v6.example.com", "DnsIpv6Addrs", json!(["2001:db8::1"])),
    ] {
        ok(
            &router,
            "CreateConditionalForwarder",
            json!({
                "DirectoryId": &directory_id,
                "RemoteDomainName": domain,
                member: addrs,
            }),
            case,
        )
        .await;
    }

    let rows = vec![
        EmptyListCase {
            case: "the IPv6 DNS addresses of an IPv4 directory",
            operation: "DescribeDirectories",
            body: json!({ "DirectoryIds": [&directory_id] }),
            path: vec!["DirectoryDescriptions", "0", "DnsIpv6Addrs"],
        },
        EmptyListCase {
            case: "the additional Regions of a single-Region directory",
            operation: "DescribeDirectories",
            body: json!({ "DirectoryIds": [&directory_id] }),
            path: vec![
                "DirectoryDescriptions",
                "0",
                "RegionsInfo",
                "AdditionalRegions",
            ],
        },
        EmptyListCase {
            case: "the Availability Zones of a placement no subnet resolved",
            operation: "DescribeDirectories",
            body: json!({ "DirectoryIds": [&directory_id] }),
            path: vec![
                "DirectoryDescriptions",
                "0",
                "VpcSettings",
                "AvailabilityZones",
            ],
        },
        EmptyListCase {
            case: "the IPv6 servers of a forwarder created with IPv4 ones",
            operation: "DescribeConditionalForwarders",
            body: json!({
                "DirectoryId": &directory_id,
                "RemoteDomainNames": ["v4.example.com"],
            }),
            path: vec!["ConditionalForwarders", "0", "DnsIpv6Addrs"],
        },
        EmptyListCase {
            case: "the IPv4 servers of a forwarder created with IPv6 ones",
            operation: "DescribeConditionalForwarders",
            body: json!({
                "DirectoryId": &directory_id,
                "RemoteDomainNames": ["v6.example.com"],
            }),
            path: vec!["ConditionalForwarders", "0", "DnsIpAddrs"],
        },
    ];

    for row in &rows {
        let answer = ok(&router, row.operation, row.body.clone(), row.case).await;
        assert_eq!(
            at(&answer, &row.path),
            &json!([]),
            "case {:?}: expected {} reported as the empty list it holds, got {answer}",
            row.case,
            row.path.join("."),
        );
    }
}

/// How many digits the fraction of the number `value` is rendered with — 0 for a member
/// that is no number at all, which the caller asserts against separately.
fn fractional_digits(value: &Value) -> usize {
    let rendered = value.to_string();
    rendered
        .split_once('.')
        .map_or(0, |(_, fraction)| fraction.len())
}

/// RULE: every instant Directory Service reports is an epoch-seconds timestamp resolved no
/// finer than a millisecond — the model declares no `@timestampFormat`, so the
/// `awsJson1_1` default form is the wire form, and the service resolves its fraction in
/// milliseconds.
///
/// The rows differ along the operation and the member, so the rule is asserted about the
/// one renderer every instant of this service goes through rather than about one handler's
/// value: a directory's own two instants, a route's, an association's, a certificate's two
/// and an LDAPS setting's.
#[tokio::test]
async fn every_reported_instant_is_an_epoch_seconds_timestamp_resolved_in_milliseconds() {
    let router = service();
    let case = "reported instants";
    let directory_id = directory_across(&router, "instants.example.com", &SUBNETS, case).await;

    ok(
        &router,
        "AddIpRoutes",
        json!({
            "DirectoryId": &directory_id,
            "IpRoutes": [{ "CidrIp": "198.51.100.0/24", "Description": "office" }],
        }),
        case,
    )
    .await;
    ok(
        &router,
        "RegisterEventTopic",
        json!({ "DirectoryId": &directory_id, "TopicName": "ds-status" }),
        case,
    )
    .await;
    let (pem, _) = certificate_pem(Some("ldaps.example.com"), (2035, 1, 1));
    let certificate_id = string(
        &ok(
            &router,
            "RegisterCertificate",
            json!({ "DirectoryId": &directory_id, "CertificateData": pem }),
            case,
        )
        .await,
        "CertificateId",
        case,
    );
    registered_certificate(&router, &directory_id, &certificate_id, case).await;
    ok(
        &router,
        "EnableLDAPS",
        json!({ "DirectoryId": &directory_id, "Type": "Client" }),
        case,
    )
    .await;

    // (case, operation, request, the member path the instant is reported at)
    let rows: Vec<(&str, &str, Value, Vec<&str>)> = vec![
        (
            "a directory's launch instant",
            "DescribeDirectories",
            json!({ "DirectoryIds": [&directory_id] }),
            vec!["DirectoryDescriptions", "0", "LaunchTime"],
        ),
        (
            "a directory's stage instant",
            "DescribeDirectories",
            json!({ "DirectoryIds": [&directory_id] }),
            vec!["DirectoryDescriptions", "0", "StageLastUpdatedDateTime"],
        ),
        (
            "a routed block's added instant",
            "ListIpRoutes",
            json!({ "DirectoryId": &directory_id }),
            vec!["IpRoutesInfo", "0", "AddedDateTime"],
        ),
        (
            "an association's created instant",
            "DescribeEventTopics",
            json!({ "DirectoryId": &directory_id }),
            vec!["EventTopics", "0", "CreatedDateTime"],
        ),
        (
            "a certificate's registered instant",
            "DescribeCertificate",
            json!({ "DirectoryId": &directory_id, "CertificateId": &certificate_id }),
            vec!["Certificate", "RegisteredDateTime"],
        ),
        (
            "a certificate's expiry instant",
            "DescribeCertificate",
            json!({ "DirectoryId": &directory_id, "CertificateId": &certificate_id }),
            vec!["Certificate", "ExpiryDateTime"],
        ),
        (
            "an LDAPS setting's last-updated instant",
            "DescribeLDAPSSettings",
            json!({ "DirectoryId": &directory_id }),
            vec!["LDAPSSettingsInfo", "0", "LastUpdatedDateTime"],
        ),
    ];

    for (row, operation, body, path) in rows {
        let answer = ok(&router, operation, body, row).await;
        let reached = at(&answer, &path);
        let seconds = reached.as_f64().unwrap_or_else(|| {
            panic!("case {row:?}: expected an epoch-seconds timestamp at {path:?}, got {answer}")
        });
        assert!(
            seconds > 0.0,
            "case {row:?}: expected an instant after the epoch, got {seconds}"
        );
        let digits = fractional_digits(reached);
        assert!(
            digits <= 3,
            "case {row:?}: expected an instant resolved in milliseconds (at most three \
             fractional digits), got {reached} with {digits} of them"
        );
    }
}

/// Poll `DescribeCertificate` until the registration reports the state the register owes,
/// and answer the `Certificate` it reports then.
async fn registered_certificate(
    router: &MultiServiceRouter,
    directory_id: &str,
    certificate_id: &str,
    case: &str,
) -> Value {
    poll_until_reported(
        case,
        &format!("{certificate_id} to report itself {STATE_REGISTERED}"),
        POLL_DEADLINE,
        || async {
            ok(
                router,
                "DescribeCertificate",
                json!({ "DirectoryId": directory_id, "CertificateId": certificate_id }),
                case,
            )
            .await["Certificate"]
                .clone()
        },
        |reported: &Value| reported["State"] == json!(STATE_REGISTERED),
    )
    .await
}

/// RULE: Directory Service answers its event-topic operations with the id of the call in a
/// top-level `RequestId` member of the body — including the two whose output the model
/// declares no member for — and answers its other reads with their modelled members alone.
///
/// The rows differ along the operation, whether the model declares an output member at all
/// and what the answer carries beside the id: a registration, a listing that holds an
/// association, a deregistration and a listing that holds none. The control rows are reads
/// of the same directory whose bodies state no such member.
#[tokio::test]
async fn the_event_topic_answers_state_the_request_id_of_the_call() {
    let router = service();
    let case = "stated request id";
    let directory_id = directory_across(&router, "topics.example.com", &SUBNETS, case).await;

    // (case, operation, request)
    let stating: Vec<(&str, &str, Value)> = vec![
        (
            "a registration, whose output the model declares empty",
            "RegisterEventTopic",
            json!({ "DirectoryId": &directory_id, "TopicName": "ds-status" }),
        ),
        (
            "a listing that holds the association",
            "DescribeEventTopics",
            json!({ "DirectoryId": &directory_id }),
        ),
        (
            "a deregistration, whose output the model declares empty",
            "DeregisterEventTopic",
            json!({ "DirectoryId": &directory_id, "TopicName": "ds-status" }),
        ),
        (
            "a listing that holds no association",
            "DescribeEventTopics",
            json!({ "DirectoryId": &directory_id }),
        ),
    ];

    let mut stated: Vec<String> = Vec::new();
    for (row, operation, body) in stating {
        let response = call_raw(&router, operation, body).await;
        let status = response.status().as_u16();
        let header = response
            .headers()
            .get(REQUEST_ID_HEADER)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let payload = response.into_body();
        let answer: Value = serde_json::from_slice(&payload).unwrap_or_else(|_| {
            panic!(
                "case {row:?}: expected a JSON document, got {:?}",
                String::from_utf8_lossy(&payload)
            )
        });
        assert_eq!(
            status, 200,
            "case {row:?}: expected {operation} to answer 200, got {status} with {answer}"
        );
        let id = answer[REQUEST_ID_MEMBER]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {row:?}: expected the body to state a {REQUEST_ID_MEMBER}, got {answer}")
            })
            .to_string();
        assert!(
            !id.is_empty(),
            "case {row:?}: expected a stated request id, got {answer}"
        );
        // The header a client's response metadata reads carries the SAME id the document
        // states, so correlating on either names one call.
        assert_eq!(
            header.as_deref(),
            Some(id.as_str()),
            "case {row:?}: expected {REQUEST_ID_HEADER} to report the id the body states \
             ({id}), got {header:?}"
        );
        assert!(
            !stated.contains(&id),
            "case {row:?}: expected a fresh request id, got the already stated {id}"
        );
        stated.push(id);
    }

    // And the member is the event-topic family's: the other reads of this service answer
    // with their modelled members and nothing else.
    let controls: Vec<(&str, &str, Value)> = vec![
        (
            "a directory listing",
            "DescribeDirectories",
            json!({ "DirectoryIds": [&directory_id] }),
        ),
        (
            "a route listing",
            "ListIpRoutes",
            json!({ "DirectoryId": &directory_id }),
        ),
        (
            "a controller listing",
            "DescribeDomainControllers",
            json!({ "DirectoryId": &directory_id }),
        ),
    ];
    for (row, operation, body) in controls {
        let answer = ok(&router, operation, body, row).await;
        assert!(
            answer[REQUEST_ID_MEMBER].is_null(),
            "case {row:?}: expected {operation} to state no {REQUEST_ID_MEMBER} in its body, \
             got {answer}"
        );
    }
}

/// RULE: the same answers state that id on the OTHER protocol this service's model declares:
/// a call is answered in the protocol it arrived in, so an `rpcv2Cbor` client reads the
/// member out of the CBOR map exactly as an `awsJson1_1` one reads it out of the JSON object.
///
/// The rows differ along the operation and what the answer carries beside the id: a
/// registration, whose output the model declares empty, and the listing that then reports the
/// association — so the member is asserted both where it is the document's only member and
/// where it joins the modelled ones.
#[tokio::test]
async fn the_event_topic_answers_state_the_request_id_on_the_cbor_route_too() {
    let router = service();
    let case = "stated request id over rpcv2Cbor";
    let directory_id = directory_across(&router, "cbor.example.com", &SUBNETS, case).await;

    let registered = cbor_answer(
        &router,
        "RegisterEventTopic",
        cbor_body(
            REGISTER_EVENT_TOPIC_INPUT_SCHEMA,
            &RegisterEventTopicInput {
                directory_id: directory_id.clone(),
                topic_name: "ds-status".to_string(),
            },
        ),
        case,
    )
    .await;
    assert!(
        cbor_member(&registered, REQUEST_ID_MEMBER).is_some(),
        "case {case:?}: expected the CBOR answer of a registration to state the call's \
         {REQUEST_ID_MEMBER}, got {registered:?}"
    );

    let listed = cbor_answer(
        &router,
        "DescribeEventTopics",
        cbor_body(
            DESCRIBE_EVENT_TOPICS_INPUT_SCHEMA,
            &DescribeEventTopicsInput {
                directory_id: Some(directory_id.clone()),
                topic_names: None,
            },
        ),
        case,
    )
    .await;
    let stated = cbor_member(&listed, REQUEST_ID_MEMBER).and_then(|value| {
        value
            .as_text()
            .map(str::to_string)
    });
    assert!(
        stated.is_some_and(|id| !id.is_empty()),
        "case {case:?}: expected the CBOR listing to state the call's {REQUEST_ID_MEMBER}, got \
         {listed:?}"
    );
    // The members the renderer wrote are still there, unchanged: the association the
    // registration above made is reported beside the id.
    let topics = cbor_member(&listed, "EventTopics").and_then(ciborium::value::Value::as_array);
    assert_eq!(
        topics.map(Vec::len),
        Some(1),
        "case {case:?}: expected the one association to be reported beside the stated id, got \
         {listed:?}"
    );
}

/// One call on the `rpcv2Cbor` route that must succeed, read back as the CBOR document it
/// answered with — the whole map, so a member the renderer wrote and one this service states
/// are read the same way.
async fn cbor_answer(
    router: &MultiServiceRouter,
    operation: &str,
    body: bytes::Bytes,
    case: &str,
) -> ciborium::value::Value {
    let response = cbor_call_raw(router, operation, body).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200 over rpc-v2-cbor, got {status} with \
         {payload:?}"
    );
    ciborium::de::from_reader(payload.as_ref()).unwrap_or_else(|error| {
        panic!("case {case:?}: expected {operation}'s answer to be a CBOR document, got {error}")
    })
}

/// The member `name` of a CBOR map, or `None` where the document carries none.
fn cbor_member<'a>(
    document: &'a ciborium::value::Value,
    name: &str,
) -> Option<&'a ciborium::value::Value> {
    document
        .as_map()?
        .iter()
        .find(|(member, _)| member.as_text() == Some(name))
        .map(|(_, value)| value)
}

/// RULE: a member that "describes a state change" is worded for the change that was MADE,
/// so a resource reports the service's sentence for the state it reached — and reports none
/// while no state change has been made yet.
///
/// The rows differ along the resource and the member: a certificate's `StateReason` for the
/// registration the clock owed, and an LDAPS setting's `LDAPSStatusReason` for the
/// activation its enable made and for the deactivation its disable made.
#[tokio::test]
async fn a_completed_transition_words_the_reason_of_the_state_it_reached() {
    let router = service();
    let case = "worded transitions";
    let directory_id = directory_across(&router, "reasons.example.com", &SUBNETS, case).await;

    let (pem, _) = certificate_pem(Some("reasons.example.com"), (2036, 6, 30));
    let certificate_id = string(
        &ok(
            &router,
            "RegisterCertificate",
            json!({ "DirectoryId": &directory_id, "CertificateData": pem }),
            case,
        )
        .await,
        "CertificateId",
        case,
    );

    // While the registration is still being made there is no state change to describe: the
    // member is absent until the transition the register owes has been made.
    let (status, answered) = call(
        &router,
        "DescribeCertificate",
        json!({ "DirectoryId": &directory_id, "CertificateId": &certificate_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the certificate to be reported, got {status} with {answered}"
    );
    let reported = &answered["Certificate"];
    if reported["State"] != json!(STATE_REGISTERED) {
        assert!(
            reported["StateReason"].is_null(),
            "case {case:?}: expected no StateReason while the registration is being made, got \
             {reported}"
        );
    }

    let settled = registered_certificate(&router, &directory_id, &certificate_id, case).await;
    assert_eq!(
        settled["StateReason"],
        json!("Certificate registered successfully."),
        "case {case:?}: expected the sentence for a completed registration, got {settled}"
    );

    ok(
        &router,
        "EnableLDAPS",
        json!({ "DirectoryId": &directory_id, "Type": "Client" }),
        case,
    )
    .await;
    let settings = ok(
        &router,
        "DescribeLDAPSSettings",
        json!({ "DirectoryId": &directory_id }),
        case,
    )
    .await;
    let setting = &settings["LDAPSSettingsInfo"][0];
    assert_eq!(
        setting["LDAPSStatus"],
        json!("Enabled"),
        "case {case:?}: expected the activation to be in force, got {settings}"
    );
    assert_eq!(
        setting["LDAPSStatusReason"],
        json!("LDAPS is enabled successfully."),
        "case {case:?}: expected the sentence for a completed activation, got {settings}"
    );
    // The reason travels with the setting it explains, read back from the same record.
    let again = ok(
        &router,
        "DescribeLDAPSSettings",
        json!({ "DirectoryId": &directory_id, "Type": "Client" }),
        case,
    )
    .await;
    assert_eq!(
        at(&again, &["LDAPSSettingsInfo", "0"]),
        setting,
        "case {case:?}: expected a second read to report the same setting, got {again}"
    );

    // And the other change of the same switch words the reason for ITS state: the
    // deactivation replaces the activation's sentence with the service's own for it.
    ok(
        &router,
        "DisableLDAPS",
        json!({ "DirectoryId": &directory_id, "Type": "Client" }),
        case,
    )
    .await;
    let disabled = ok(
        &router,
        "DescribeLDAPSSettings",
        json!({ "DirectoryId": &directory_id }),
        case,
    )
    .await;
    let off = at(&disabled, &["LDAPSSettingsInfo", "0"]);
    assert_eq!(
        off["LDAPSStatus"],
        json!("Disabled"),
        "case {case:?}: expected the deactivation to be in force, got {disabled}"
    );
    assert_eq!(
        off["LDAPSStatusReason"],
        json!("LDAPS is disabled successfully"),
        "case {case:?}: expected the sentence for a completed deactivation, got {disabled}"
    );
}

/// The `SubnetId`s a controller listing reports, in the order it reports them.
async fn listed_subnets(
    router: &MultiServiceRouter,
    directory_id: &str,
    extra: Value,
    case: &str,
) -> (Vec<String>, Option<String>) {
    let mut body = json!({ "DirectoryId": directory_id });
    if let Some(members) = extra.as_object() {
        for (member, value) in members {
            body[member] = value.clone();
        }
    }
    let answer = ok(router, "DescribeDomainControllers", body, case).await;
    let subnets = answer["DomainControllers"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected DomainControllers, got {answer}"))
        .iter()
        .map(|controller| {
            controller["SubnetId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a SubnetId on a controller, got {controller}")
                })
                .to_string()
        })
        .collect();
    let token = answer["NextToken"].as_str().map(str::to_string);
    (subnets, token)
}

/// RULE: `DescribeDomainControllers` reports a directory's controllers newest-placed FIRST,
/// so the first element of the first page is the controller the directory placed last —
/// whichever subnets the create named and however many controllers a resize has added.
///
/// The rows differ along the placement the create asked for: two subnets, the same two in
/// the other order, and a three-subnet VPC (a fresh directory places controllers in the
/// first two of them). The last part of the case pages with `Limit`, where the order is
/// what decides WHICH controller a one-item page addresses.
#[tokio::test]
async fn the_controller_listing_reports_the_newest_placed_controller_first() {
    let router = service();

    // (case, the subnets the create names)
    let rows: [(&str, &[&str]); 3] = [
        ("two subnets", &["subnet-0a1b2c3d", "subnet-1a2b3c4d"]),
        ("the same two, reversed", &["subnet-1a2b3c4d", "subnet-0a1b2c3d"]),
        (
            "three subnets",
            &["subnet-aaaaaaaa", "subnet-bbbbbbbb", "subnet-cccccccc"],
        ),
    ];

    for (index, (case, subnets)) in rows.iter().enumerate() {
        // The listing is served for a directory the account holds, whatever stage its
        // build has reached, so the rows read it straight after the create.
        let directory_id = create_microsoft_ad(
            &router,
            microsoft_ad_across(&format!("order-{index}.example.com"), subnets),
            case,
        )
        .await;
        let (listed, token) = listed_subnets(&router, &directory_id, json!({}), case).await;
        // A fresh directory runs two controllers, placed in the first two subnets the
        // create named, and the listing reports them in the reverse of that order.
        let placed: Vec<String> = subnets.iter().take(2).map(|id| (*id).to_string()).collect();
        let newest_first: Vec<String> = placed.iter().rev().cloned().collect();
        assert_eq!(
            listed, newest_first,
            "case {case:?}: expected the controllers newest-placed first, got {listed:?}"
        );
        assert!(
            token.is_none(),
            "case {case:?}: expected no NextToken on a complete page, got {token:?}"
        );

        // One item per page addresses the controllers in that same order, page by page.
        let (first_page, first_token) =
            listed_subnets(&router, &directory_id, json!({ "Limit": 1 }), case).await;
        assert_eq!(
            first_page,
            newest_first[..1].to_vec(),
            "case {case:?}: expected the newest-placed controller on a one-item page, got \
             {first_page:?}"
        );
        let resumed = first_token.unwrap_or_else(|| {
            panic!("case {case:?}: expected a NextToken after a one-item page")
        });
        let (second_page, _) = listed_subnets(
            &router,
            &directory_id,
            json!({ "Limit": 1, "NextToken": resumed }),
            case,
        )
        .await;
        assert_eq!(
            second_page,
            newest_first[1..].to_vec(),
            "case {case:?}: expected the next page to carry on down the same order, got \
             {second_page:?}"
        );
    }

    // A controller a resize ADDS is the newest one, so it heads the listing from then on.
    let case = "a resize adds the newest controller";
    let directory_id = directory_across(&router, "resized.example.com", &SUBNETS, case).await;
    let (before, _) = listed_subnets(&router, &directory_id, json!({}), case).await;
    ok(
        &router,
        "UpdateNumberOfDomainControllers",
        json!({ "DirectoryId": &directory_id, "DesiredNumber": 3 }),
        case,
    )
    .await;
    let (after, _) = listed_subnets(&router, &directory_id, json!({}), case).await;
    assert_eq!(
        after.len(),
        before.len() + 1,
        "case {case:?}: expected the resize to add one controller, got {after:?}"
    );
    assert_eq!(
        after[1..].to_vec(),
        before,
        "case {case:?}: expected the controllers it was already running to follow the added \
         one, got {after:?}"
    );
}
