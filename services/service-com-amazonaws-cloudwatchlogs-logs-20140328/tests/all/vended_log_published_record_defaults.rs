// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHAT a vended-log delivery is given when its create states no
//! configuration: the record-field vocabulary and the S3 object partition the published
//! configuration-template catalogue carries for the logs being delivered.
//!
//! The rules under test:
//!
//! * A delivery created without `recordFields` carries the fields the SENDING SERVICE publishes
//!   for the records it vends through the log-delivery pipeline — "the default record fields that
//!   will be delivered when a list of record fields is not provided" — so the names a delivery
//!   reports are the ones a consumer of a delivered record reads it by and the ones a caller
//!   restates in `recordFields` or `UpdateDeliveryConfiguration`. For a sender that ALSO writes
//!   log files of its own into a bucket, the vended record's vocabulary is not that file's column
//!   vocabulary: the two are different names for the same request, and only the published one
//!   names a field a delivery carries.
//! * A published default S3 suffix path partitions delivered objects by the Region the delivery
//!   is made in and the time the object covers, plus a variable naming the sender's OWN kind of
//!   resource where it publishes one. The GENERIC resource variable (`resource_id`) is published
//!   among `allowedSuffixPathFields` — "the list of variable fields that can be used in the
//!   suffix path" — for a caller to partition by, which is not the same as the default the sender
//!   publishes: no default names it.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a value a
//! handler does not actually compute from the store cannot pass.
//!
//! The tables span what the rules generalise over rather than one request: the record vocabulary
//! is read back from a delivery to a destination that writes objects and from one that stores
//! records, through the create and through the read; the suffix-path rule is asserted over SEVEN
//! senders of seven services that all offer the generic resource variable, and then over the
//! WHOLE published catalogue, walked page by page.

use serde_json::{json, Value};

use crate::harness::{Logs, REGION};

/// The operations under test, plus the ones a round trip goes through.
const CREATE: &str = "CreateDelivery";
const GET: &str = "GetDelivery";
const TEMPLATES: &str = "DescribeConfigurationTemplates";
const PUT_SOURCE: &str = "PutDeliverySource";
const PUT_DESTINATION: &str = "PutDeliveryDestination";

/// The `DeliveryDestinationType` of a destination that writes OBJECTS and of one that stores
/// each delivered record, as the model's enum spells them
/// (`smithy_query(query="shape",shape="DeliveryDestinationType")`).
const OBJECT_DESTINATION_TYPE: &str = "S3";
const LOG_GROUP_DESTINATION_TYPE: &str = "CWL";
/// The `DeliveryDestinationType` of a destination that FORWARDS each delivered record, as the
/// model's enum spells it.
const STREAM_DESTINATION_TYPE: &str = "FH";

/// The suffix path a sender that partitions its delivered objects by TIME ALONE publishes as its
/// default: the Region the delivery is made in, then the hour the object covers. Written out here
/// rather than imported, so a catalogue row that bakes another variable into its default fails
/// instead of agreeing with itself.
const TIME_PARTITION_SUFFIX_PATH: &str = "{region}/{yyyy}/{MM}/{dd}/{HH}/";

/// The variable that names the sending resource GENERICALLY, which a sender publishes for a
/// caller to partition by and no published default uses.
const GENERIC_RESOURCE_VARIABLE: &str = "resource_id";

/// The record an Amazon S3 bucket's server access logs are vended as, field by field in the
/// published order: the schema the line is written to and the bucket it belongs to, then the
/// request itself — who made it, what it asked for, how it was answered, what it moved, how long
/// it took, and the connection it arrived over — and last the Region the bucket that was read
/// lives in.
///
/// This is the vocabulary the catalogue publishes for this log type (recorded AWS behaviour: the
/// model enumerates no template's contents), which is what a delivery of these logs carries when
/// its create names no field list.
const VENDED_SERVER_ACCESS_RECORD: [&str; 29] = [
    "schema_version_id",
    "bucket_arn",
    "bucket_name",
    "request_time",
    "bucket_owner_id",
    "remote_ip",
    "requester",
    "request_id",
    "operation",
    "key_name",
    "request_uri",
    "http_status",
    "error_code",
    "bytes_sent_size",
    "object_size",
    "total_duration",
    "turn_around_duration",
    "referer",
    "user_agent",
    "version_id",
    "host_id",
    "signature_version",
    "cipher_suite",
    "authentication_type",
    "host_header",
    "tls_version",
    "access_point_arn",
    "acl_required",
    "source_region",
];

/// The column names of the server access log FILES Amazon S3 writes into a bucket itself, as the
/// published table layout for those files names them — the vocabulary that is NOT a vended
/// record's. Only the columns whose spelling differs from the vended field beside them are listed:
/// `requester`, `operation` and `request_uri` are spelled the same in both and say nothing about
/// which vocabulary a delivery carries.
const ACCESS_LOG_FILE_COLUMNS: [&str; 23] = [
    "bucketowner",
    "bucket",
    "requestdatetime",
    "remoteip",
    "requestid",
    "key",
    "httpstatus",
    "errorcode",
    "bytessent",
    "objectsize",
    "totaltime",
    "turnaroundtime",
    "referrer",
    "useragent",
    "versionid",
    "hostid",
    "sigv",
    "ciphersuite",
    "authtype",
    "endpoint",
    "tlsversion",
    "accesspointarn",
    "aclrequired",
];

/// One sender: the ARN of the resource whose logs a delivery source represents, a log type that
/// resource's service sends, and the (service, resource type) its templates are keyed by.
///
/// Each ARN is of the form its own service documents, and each log type is one that service
/// sends (`smithy_query(query="doc",shape="PutDeliverySourceRequest",member="logType")` and the
/// published template catalogue).
#[derive(Debug)]
struct Sender {
    label: &'static str,
    source: &'static str,
    resource_arn: String,
    log_type: &'static str,
    service: &'static str,
    resource_type: &'static str,
}

/// Seven senders of seven different services, every one of which offers the generic resource
/// variable among the suffix-path fields a caller may use — so each of them is a row of the rule
/// that the variable being OFFERED does not put it in the published default.
fn senders_offering_the_generic_variable() -> Vec<Sender> {
    vec![
        Sender {
            label: "an S3 bucket's server access logs",
            source: "s3-server-access-logs",
            resource_arn: "arn:aws:s3:::vended-logs-source".to_string(),
            log_type: "S3_SERVER_ACCESS_LOGS",
            service: "s3",
            resource_type: "bucket",
        },
        Sender {
            label: "a VPC route server peer's event logs",
            source: "route-server-peer-events",
            resource_arn: format!("arn:aws:ec2:{REGION}:123456789012:route-server-peer/rsp-abc123"),
            log_type: "EVENT_LOGS",
            service: "ec2",
            resource_type: "route-server-peer",
        },
        Sender {
            label: "a log group's Insights query logs",
            source: "insights-query-logs",
            resource_arn: format!("arn:aws:logs:{REGION}:123456789012:log-group:*"),
            log_type: "INSIGHTS_QUERY_LOGS",
            service: "logs",
            resource_type: "log-group",
        },
        Sender {
            label: "a Bedrock knowledge base's application logs",
            source: "knowledge-base-logs",
            resource_arn: format!("arn:aws:bedrock:{REGION}:123456789012:knowledge-base/KB1234EX"),
            log_type: "APPLICATION_LOGS",
            service: "bedrock",
            resource_type: "knowledge-base",
        },
        Sender {
            label: "a Mail Manager application's logs",
            source: "mailmanager-logs",
            resource_arn: format!("arn:aws:ses:{REGION}:123456789012:mailmanager/mm-abc123"),
            log_type: "APPLICATION_LOGS",
            service: "ses",
            resource_type: "mailmanager",
        },
        Sender {
            label: "a MediaTailor playback configuration's ad-decision logs",
            source: "mediatailor-ads-logs",
            resource_arn: format!(
                "arn:aws:mediatailor:{REGION}:123456789012:playbackConfiguration/vended"
            ),
            log_type: "AD_DECISION_SERVER_LOGS",
            service: "mediatailor",
            resource_type: "playbackConfiguration",
        },
        Sender {
            label: "an agent space's application logs",
            source: "agent-space-logs",
            resource_arn: format!("arn:aws:aidevops:{REGION}:123456789012:agent-space/as-abc123"),
            log_type: "APPLICATION_LOGS",
            service: "aidevops",
            resource_type: "agent-space",
        },
    ]
}

/// The delivery source of a sender, created.
async fn provision_source(logs: &Logs, sender: &Sender) {
    logs.ok(
        PUT_SOURCE,
        &json!({
            "name": sender.source,
            "resourceArn": sender.resource_arn,
            "logType": sender.log_type,
        }),
    )
    .await;
}

/// A delivery destination of `destination_type`, created under `name`, answering its ARN. The
/// resource a CloudWatch Logs destination represents is a LOG GROUP of this account, so it is
/// created first.
async fn provision_destination(logs: &Logs, name: &str, destination_type: &str) -> String {
    let resource = if destination_type == LOG_GROUP_DESTINATION_TYPE {
        let group = format!("/vended/destination/{name}");
        logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
            .await;
        let (_arn, group_arn) = logs.group_arns(&group).await;
        group_arn
    } else if destination_type == STREAM_DESTINATION_TYPE {
        format!("arn:aws:firehose:{REGION}:123456789012:deliverystream/vended-{name}")
    } else {
        format!("arn:aws:s3:::vended-logs-{name}")
    };
    let answer = logs
        .ok(
            PUT_DESTINATION,
            &json!({
                "name": name,
                "deliveryDestinationConfiguration": {"destinationResourceArn": resource},
            }),
        )
        .await;
    assert_eq!(
        answer["deliveryDestination"]["deliveryDestinationType"].as_str(),
        Some(destination_type),
        "case {name:?}: the destination resource implies {destination_type}, got {answer}"
    );
    answer["deliveryDestination"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name:?}: a put answers the destination's ARN, got {answer}"))
        .to_string()
}

/// The `delivery` a response carries.
fn delivery(case: &str, operation: &str, answer: &Value) -> Value {
    answer
        .get("delivery")
        .filter(|delivery| !delivery.is_null())
        .cloned()
        .unwrap_or_else(|| panic!("case {case}: {operation} must carry a delivery, got {answer}"))
}

/// A delivery pairing one source with one destination, stating NO configuration at all.
async fn create_unconfigured(logs: &Logs, case: &str, source: &str, destination_arn: &str) -> Value {
    let body = json!({
        "deliverySourceName": source,
        "deliveryDestinationArn": destination_arn,
    });
    delivery(case, CREATE, &logs.ok(CREATE, &body).await)
}

/// The `recordFields` a delivery reports.
fn record_fields(case: &str, reported: &Value) -> Vec<String> {
    reported
        .get("recordFields")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case}: a delivery reports its record fields, got {reported}"))
        .iter()
        .map(|field| {
            field
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: a record field is a string, got {field}"))
                .to_string()
        })
        .collect()
}

/// The `s3DeliveryConfiguration.suffixPath` a delivery reports.
fn suffix_path(case: &str, reported: &Value) -> String {
    reported
        .get("s3DeliveryConfiguration")
        .and_then(|layout| layout.get("suffixPath"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case}: a delivery reports its suffix path, got {reported}"))
        .to_string()
}

/// The `{variable}` names a suffix path interpolates, in the order it names them.
fn suffix_path_variables(suffix_path: &str) -> Vec<String> {
    let mut variables = Vec::new();
    let mut rest = suffix_path;
    while let Some((_, after) ) = rest.split_once('{') {
        match after.split_once('}') {
            Some((variable, tail)) => {
                variables.push(variable.to_string());
                rest = tail;
            }
            None => break,
        }
    }
    variables
}

/// The strings a template member carries.
fn strings(case: &str, template: &Value, member: &str) -> Vec<String> {
    template
        .get(member)
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case}: a template carries {member}, got {template}"))
        .iter()
        .map(|value| {
            value
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: {member} holds strings, got {value}"))
                .to_string()
        })
        .collect()
}

/// The ONE template the catalogue publishes for a sender's logs delivered to
/// `destination_type`.
async fn template(logs: &Logs, sender: &Sender, destination_type: &str) -> Value {
    let filter = json!({
        "service": sender.service,
        "logTypes": [sender.log_type],
        "resourceTypes": [sender.resource_type],
        "deliveryDestinationTypes": [destination_type],
    });
    let answer = logs.ok(TEMPLATES, &filter).await;
    let published = answer["configurationTemplates"]
        .as_array()
        .unwrap_or_else(|| panic!("case {:?}: a templates page, got {answer}", sender.label))
        .clone();
    assert_eq!(
        published.len(),
        1,
        "case {:?}: the catalogue publishes one template per service, log type, resource type \
         and destination type, got {published:?}",
        sender.label
    );
    published[0].clone()
}

/// A delivery of an S3 bucket's server access logs carries the record the sender VENDS, not the
/// column vocabulary of the log files that service writes itself — through the create, through
/// the read, and whichever kind of destination the delivery is pointed at — and the catalogue
/// publishes that same list as the default for these logs.
#[tokio::test]
async fn an_s3_bucket_delivery_carries_the_vended_server_access_record() {
    let logs = Logs::new();
    let senders = senders_offering_the_generic_variable();
    let sender = &senders[0];
    provision_source(&logs, sender).await;

    let published: Vec<String> = VENDED_SERVER_ACCESS_RECORD
        .iter()
        .map(|field| (*field).to_string())
        .collect();

    for destination_type in [OBJECT_DESTINATION_TYPE, LOG_GROUP_DESTINATION_TYPE] {
        let case = format!("{} to a {destination_type} destination", sender.label);
        let destination_arn =
            provision_destination(&logs, &format!("access-logs-{destination_type}"), destination_type)
                .await;
        let created = create_unconfigured(&logs, &case, sender.source, &destination_arn).await;

        let reported = record_fields(&case, &created);
        assert_eq!(
            reported, published,
            "case {case}: expected the vended record {published:?}, got {reported:?}"
        );
        for column in ACCESS_LOG_FILE_COLUMNS {
            assert!(
                !reported.iter().any(|field| field == column),
                "case {case}: {column:?} is a log-FILE column, not a field a vended record \
                 carries, got {reported:?}"
            );
        }

        // The same list is what the catalogue publishes for these logs: a delivery's default is
        // the template's, so the two can never disagree.
        let template = template(&logs, sender, destination_type).await;
        let template_default = template
            .get("defaultDeliveryConfigValues")
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            strings(&case, &template_default, "recordFields"),
            published,
            "case {case}: the catalogue publishes the vended record as the default, got \
             {template_default}"
        );

        // The round trip: the reader reports the delivery the create reported.
        let id = created["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: a created delivery carries an id, got {created}"))
            .to_string();
        let read = delivery(&case, GET, &logs.ok(GET, &json!({"id": id})).await);
        assert_eq!(
            read, created,
            "case {case}: {GET} must report the delivery the create reported, got {read}"
        );
    }
}

/// A delivery of a sender that OFFERS the generic resource variable still defaults to the
/// sender's published partition — the Region and the time the object covers — so the variable a
/// caller may write into a suffix path is not one the default writes for it.
#[tokio::test]
async fn a_sender_offering_the_generic_variable_defaults_to_the_time_partition() {
    let logs = Logs::new();

    for sender in senders_offering_the_generic_variable() {
        let case = sender.label;
        provision_source(&logs, &sender).await;
        let destination_arn =
            provision_destination(&logs, sender.source, OBJECT_DESTINATION_TYPE).await;
        let created = create_unconfigured(&logs, case, sender.source, &destination_arn).await;

        // The sender does offer the variable: the row is about a default that does not use one
        // the template allows, so a row whose template never offered it would prove nothing.
        let template = template(&logs, &sender, OBJECT_DESTINATION_TYPE).await;
        let offered = strings(case, &template, "allowedSuffixPathFields");
        assert!(
            offered.iter().any(|field| field == GENERIC_RESOURCE_VARIABLE),
            "case {case}: this row's template offers {GENERIC_RESOURCE_VARIABLE:?}, got {offered:?}"
        );

        let reported = suffix_path(case, &created);
        assert_eq!(
            reported, TIME_PARTITION_SUFFIX_PATH,
            "case {case}: expected the published partition {TIME_PARTITION_SUFFIX_PATH:?}, got \
             {reported:?}"
        );

        // And the reader reports the same partition the create did.
        let id = created["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: a created delivery carries an id, got {created}"))
            .to_string();
        let read = delivery(case, GET, &logs.ok(GET, &json!({"id": id})).await);
        assert_eq!(
            suffix_path(case, &read),
            reported,
            "case {case}: {GET} must report the partition the create reported, got {read}"
        );
    }
}

/// Over the WHOLE published catalogue: every default suffix path uses only variables the same
/// template allows, and none of them names the generic resource variable — which the catalogue
/// does go on offering, for a caller to partition by.
#[tokio::test]
async fn no_published_default_suffix_path_names_the_generic_resource_variable() {
    let logs = Logs::new();

    // The catalogue is walked page by page, at the published maximum page size
    // (`limit` is `@range(1..50)`), until the enumeration is exhausted.
    let mut templates: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut body = json!({"limit": 50});
        if let Some(token) = &token {
            body["nextToken"] = json!(token);
        }
        let answer = logs.ok(TEMPLATES, &body).await;
        templates.extend(
            answer["configurationTemplates"]
                .as_array()
                .unwrap_or_else(|| panic!("a templates page, got {answer}"))
                .iter()
                .cloned(),
        );
        match answer.get("nextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    assert!(
        !templates.is_empty(),
        "the catalogue publishes templates, got none"
    );

    let mut offering_the_variable = 0usize;
    let mut with_a_default_partition = 0usize;
    for template in &templates {
        let case = [
            template["service"].as_str().unwrap_or_default(),
            template["logType"].as_str().unwrap_or_default(),
            template["resourceType"].as_str().unwrap_or_default(),
            template["deliveryDestinationType"].as_str().unwrap_or_default(),
        ]
        .join("|");
        let Some(layout) = template
            .get("defaultDeliveryConfigValues")
            .and_then(|defaults| defaults.get("s3DeliveryConfiguration"))
        else {
            // A template for a destination that does not write objects publishes no layout at
            // all; the rule under test is about the ones that do.
            continue;
        };
        with_a_default_partition += 1;
        let offered = strings(&case, template, "allowedSuffixPathFields");
        if offered.iter().any(|field| field == GENERIC_RESOURCE_VARIABLE) {
            offering_the_variable += 1;
        }
        let path = layout
            .get("suffixPath")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case}: a published layout carries a suffixPath, got {layout}"));
        for variable in suffix_path_variables(path) {
            assert!(
                offered.contains(&variable),
                "case {case}: the default suffix path uses {variable:?}, which is not among the \
                 fields it allows {offered:?}"
            );
            assert_ne!(
                variable, GENERIC_RESOURCE_VARIABLE,
                "case {case}: {GENERIC_RESOURCE_VARIABLE:?} is offered for a caller to partition \
                 by, not a variable a published default uses, got {path:?}"
            );
        }
    }

    assert!(
        with_a_default_partition > 0,
        "the catalogue publishes object layouts, got none out of {} templates",
        templates.len()
    );
    assert!(
        offering_the_variable > 0,
        "the catalogue goes on offering {GENERIC_RESOURCE_VARIABLE:?} among the suffix path \
         fields a caller may use, got none out of {with_a_default_partition} object layouts"
    );
}

/// The record an Amazon Bedrock AgentCore resource's logs and traces are vended as, field by
/// field in the published order: the envelope that attributes the record to the resource and the
/// moment it came from, then the call that was served — the request, its trace and span, the
/// operation and its kind, when it started and ended and how long it took, the account it ran in
/// and the request and response exchanged — then the resource and attribute documents, and last
/// the OpenTelemetry log record the resource emits.
///
/// This is the vocabulary the catalogue publishes for this sender's log types (recorded AWS
/// behaviour: the model enumerates no template's contents). The record's own ingestion timestamp
/// and the bare resource id are allowed around it without being delivered by default, so they are
/// not here.
const AGENTCORE_VENDED_RECORD: [&str; 21] = [
    "resource_arn",
    "event_timestamp",
    "request_id",
    "trace_id",
    "span_id",
    "operation_name",
    "operation_type",
    "start_time",
    "end_time",
    "duration_ms",
    "account_id",
    "request",
    "response",
    "resource",
    "attributes",
    "timeUnixNano",
    "severityNumber",
    "severityText",
    "body",
    "traceId",
    "spanId",
];

/// The record a log group's Insights query-execution logs are vended as, field by field in the
/// published order: the envelope, then the execution itself — when it was created, what kind of
/// log it is, which query ran and who ran it, how it ended, what it scanned, matched and skipped,
/// how long it took and over which window, the log groups it read, the query text and the error
/// it reported, and the client, source and language it came from.
///
/// Published for this log type by the sending service (recorded AWS behaviour), like every other
/// vended record's vocabulary.
const INSIGHTS_QUERY_VENDED_RECORD: [&str; 23] = [
    "resource_arn",
    "event_timestamp",
    "create_time",
    "log_type",
    "query_id",
    "account_id",
    "principal_arn",
    "status",
    "bytes_scanned",
    "records_scanned",
    "records_matched",
    "estimated_bytes_skipped",
    "estimated_records_skipped",
    "query_duration_ms",
    "start_time",
    "end_time",
    "log_group_names",
    "log_group_count",
    "query_text",
    "error_message",
    "client_info",
    "query_source",
    "query_language",
];

/// The record a VPC route server peer's event logs are vended as: the envelope, then the event —
/// its kind, its status and the line it reported.
const ROUTE_SERVER_EVENT_VENDED_RECORD: [&str; 5] = [
    "resource_arn",
    "event_timestamp",
    "type",
    "status",
    "message",
];

/// The member names this service's OWN query reads name a query execution by — `QueryInfo`,
/// `QueryStatistics` and `GetQueryResults` members — which name the execution for a caller
/// READING a query rather than naming a field a vended record carries. No published record
/// vocabulary is derived from them.
const QUERY_READER_MEMBERS: [&str; 12] = [
    "queryId",
    "queryString",
    "queryLanguage",
    "logGroups",
    "logGroupName",
    "status",
    "startTime",
    "endTime",
    "recordsScanned",
    "recordsMatched",
    "bytesScanned",
    "executionDurationMillis",
];

/// One row of the published-default table: a sender, the kind of destination its delivery is
/// pointed at, and the record list the catalogue publishes as that delivery's default.
struct PublishedDefault {
    sender: Sender,
    destination: &'static str,
    destination_type: &'static str,
    record_fields: &'static [&'static str],
}

/// Four rows of one rule, differing in sending service, log type, kind of sending resource, kind
/// of destination, and the length and vocabulary of the published record: a resource whose logs
/// are vended as traces to a log group, the same sender's application logs of another kind of
/// resource written as objects, a log group's query-execution logs written as objects, and a short
/// event record forwarded to a stream.
fn published_defaults() -> Vec<PublishedDefault> {
    vec![
        PublishedDefault {
            sender: Sender {
                label: "an AgentCore runtime's traces to a log group",
                source: "agentcore-runtime-traces",
                resource_arn: format!(
                    "arn:aws:bedrock-agentcore:{REGION}:123456789012:runtime/abcd1234"
                ),
                log_type: "TRACES",
                service: "bedrock-agentcore",
                resource_type: "runtime",
            },
            destination: "agentcore-traces-group",
            destination_type: LOG_GROUP_DESTINATION_TYPE,
            record_fields: &AGENTCORE_VENDED_RECORD,
        },
        PublishedDefault {
            sender: Sender {
                label: "an AgentCore gateway's application logs to a bucket",
                source: "agentcore-gateway-logs",
                resource_arn: format!(
                    "arn:aws:bedrock-agentcore:{REGION}:123456789012:gateway/gw-abc123"
                ),
                log_type: "APPLICATION_LOGS",
                service: "bedrock-agentcore",
                resource_type: "gateway",
            },
            destination: "agentcore-logs-bucket",
            destination_type: OBJECT_DESTINATION_TYPE,
            record_fields: &AGENTCORE_VENDED_RECORD,
        },
        PublishedDefault {
            sender: Sender {
                label: "a log group's Insights query logs to a bucket",
                source: "insights-query-defaults",
                resource_arn: format!("arn:aws:logs:{REGION}:123456789012:log-group:*"),
                log_type: "INSIGHTS_QUERY_LOGS",
                service: "logs",
                resource_type: "log-group",
            },
            destination: "insights-query-bucket",
            destination_type: OBJECT_DESTINATION_TYPE,
            record_fields: &INSIGHTS_QUERY_VENDED_RECORD,
        },
        PublishedDefault {
            sender: Sender {
                label: "a VPC route server peer's event logs to a stream",
                source: "route-server-peer-defaults",
                resource_arn: format!(
                    "arn:aws:ec2:{REGION}:123456789012:route-server-peer/rsp-abc123"
                ),
                log_type: "EVENT_LOGS",
                service: "ec2",
                resource_type: "route-server-peer",
            },
            destination: "route-server-stream",
            destination_type: STREAM_DESTINATION_TYPE,
            record_fields: &ROUTE_SERVER_EVENT_VENDED_RECORD,
        },
    ]
}

/// A delivery created without `recordFields` carries the record its SENDER publishes for these
/// logs — element for element and in the published order — which is the list the governing
/// template reports as `defaultDeliveryConfigValues.recordFields`, and the one both readers of
/// the delivery report.
#[tokio::test]
async fn a_delivery_created_without_record_fields_carries_the_published_record() {
    let logs = Logs::new();

    for row in published_defaults() {
        let case = row.sender.label;
        let published: Vec<String> = row
            .record_fields
            .iter()
            .map(|field| (*field).to_string())
            .collect();

        provision_source(&logs, &row.sender).await;
        let destination_arn =
            provision_destination(&logs, row.destination, row.destination_type).await;
        let created = create_unconfigured(&logs, case, row.sender.source, &destination_arn).await;

        let reported = record_fields(case, &created);
        assert_eq!(
            reported, published,
            "case {case}: expected the published record {published:?}, got {reported:?}"
        );

        // The same list is what the governing template publishes as the default, so the delivery's
        // defaults and the catalogue can never disagree.
        let governing = template(&logs, &row.sender, row.destination_type).await;
        let template_default = governing
            .get("defaultDeliveryConfigValues")
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            strings(case, &template_default, "recordFields"),
            published,
            "case {case}: the catalogue publishes this record as the default, got \
             {template_default}"
        );

        // Every one of them is a field the same template allows a caller to restate: a default a
        // caller cannot restate is no default.
        let allowed: Vec<String> = governing
            .get("allowedFields")
            .and_then(Value::as_array)
            .unwrap_or_else(|| {
                panic!("case {case}: a template carries allowedFields, got {governing}")
            })
            .iter()
            .map(|field| field["name"].as_str().unwrap_or_default().to_string())
            .collect();
        for field in &published {
            assert!(
                allowed.contains(field),
                "case {case}: the default field {field:?} is one the template allows, got \
                 {allowed:?}"
            );
        }

        // The round trip: the read reports the delivery the create reported.
        let id = created["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: a created delivery carries an id, got {created}"))
            .to_string();
        let read = delivery(case, GET, &logs.ok(GET, &json!({"id": id})).await);
        assert_eq!(
            record_fields(case, &read),
            published,
            "case {case}: {GET} must report the list the create reported, got {read}"
        );
        assert_eq!(
            read, created,
            "case {case}: {GET} must report the delivery the create reported, got {read}"
        );
    }
}

/// The record a log group's query-execution logs are vended as is the SENDER's published
/// vocabulary, not the member names this service's own query reads use: a consumer that keys the
/// delivered layout off `recordFields` reads the published names.
#[tokio::test]
async fn the_vended_query_record_is_not_the_query_reader_vocabulary() {
    let logs = Logs::new();
    let rows = published_defaults();
    let row = rows
        .into_iter()
        .find(|row| row.sender.service == "logs")
        .expect("the table carries the query-log sender");
    let case = row.sender.label;

    provision_source(&logs, &row.sender).await;
    let destination_arn = provision_destination(&logs, row.destination, row.destination_type).await;
    let created = create_unconfigured(&logs, case, row.sender.source, &destination_arn).await;
    let reported = record_fields(case, &created);

    for member in QUERY_READER_MEMBERS {
        // `status` is a name BOTH vocabularies use, so it says nothing about which one the
        // delivery carries; every other reader member names no field of the vended record.
        if member == "status" {
            continue;
        }
        assert!(
            !reported.iter().any(|field| field == member),
            "case {case}: {member:?} is a member of this service's own query reads, not a field \
             a vended record carries, got {reported:?}"
        );
    }
    // The published record is what it carries instead.
    let published: Vec<String> = INSIGHTS_QUERY_VENDED_RECORD
        .iter()
        .map(|field| (*field).to_string())
        .collect();
    assert_eq!(
        reported, published,
        "case {case}: expected the published record {published:?}, got {reported:?}"
    );
}
