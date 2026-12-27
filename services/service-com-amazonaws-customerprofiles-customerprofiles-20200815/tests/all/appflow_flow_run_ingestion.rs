// SPDX-License-Identifier: CC0-1.0

//! An on-demand Amazon S3 → Amazon Connect Customer Profiles flow run, driven exactly where
//! a client drives it: the integration is attached with `PutIntegration`, the run is started
//! with `StartFlow`, its outcome is read with `DescribeFlowExecutionRecords`, the records it
//! delivered are read back as profiles and profile objects, and the records it could not key
//! are read off the domain's dead-letter queue with that queue's own `ReceiveMessage`.
//!
//! The RULE under test, in two halves:
//!
//! 1. **A flow run's terminal status reports whether the TRANSFER happened, not whether every
//!    record was accepted**: a run whose destination is a Customer Profiles domain delivers
//!    the records it read to that domain, and a record the domain cannot key is counted in
//!    `ExecutionResult$errorInfo$putFailuresCount` — "the failure count for the attempted
//!    flow" — while the run still settles `Successful`. `recordsProcessed` counts every
//!    record the run read.
//! 2. **A record the ingest cannot key onto a profile is reported on the domain's dead-letter
//!    queue**: one message per such record, whose body is the record as the destination was
//!    handed it and whose attributes name the domain, the profile object type and the class
//!    of rejection. The records it CAN key are tied to profiles a later `SearchProfiles` and
//!    `ListProfileObjects` serve, and the ones it cannot leave no profile behind.
//!
//! Four services have to agree for either half to hold — Amazon S3 holds the source file,
//! Amazon AppFlow runs the flow and accounts for it, Customer Profiles ingests the records
//! and publishes the reports, Amazon SQS holds the queue and the messages — and all four are
//! mounted by THIS crate's own test target: Amazon AppFlow is this crate's own dependency
//! (the ingest calls it), and Amazon S3 and Amazon SQS are dev-dependencies beside it. So the
//! suite lives in the crate that owns the ingest rather than in the router's one
//! integration-test target, which links every service crate of the workspace and whose
//! compiled code has to stay inside the link budget the merge gate measures: a suite that
//! needs only services the owning crate's own test target already mounts costs that budget
//! nothing here. Every row, and the wire each of them drives, moved across unchanged.
//!
//! The rows differ along what the rule generalises over: WHY a record cannot be keyed (a key
//! field whose value is empty, a key field the record does not carry at all, for the key that
//! identifies the object and for the key that ties it to a profile), the file type the source
//! is read as and whether the source declares it at all (CSV, JSON, and the CSV an
//! integration's own format-less definition leaves undeclared), and how many records of one
//! file are unkeyable (none, one, more than one).

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for, and so the Region every resource it makes
/// belongs to.
const REGION: &str = "us-east-1";

/// The signing names that route a request to each service this suite drives.
const PROFILES_SIGNING_NAME: &str = "profile";
const APPFLOW_SIGNING_NAME: &str = "appflow";

/// The service principal Customer Profiles publishes to a dead-letter queue as, and the one
/// Amazon AppFlow reads a source bucket as — spelled out here rather than imported, so a
/// wrong constant in either implementation cannot make this suite pass.
const PROFILES_PRINCIPAL: &str = "profile.amazonaws.com";
const APPFLOW_PRINCIPAL: &str = "appflow.amazonaws.com";

/// The attribute names a report of a rejected object carries.
const DOMAIN_NAME_ATTRIBUTE: &str = "DomainName";
const OBJECT_TYPE_NAME_ATTRIBUTE: &str = "ObjectTypeName";
const MESSAGE_ATTRIBUTE: &str = "Message";

/// The fixed sentence a record the ingest could key onto no profile is reported with.
const KEY_DOES_NOT_EXIST: &str =
    "The UNIQUE key or PROFILE key does not exist in the profile object";

/// How long a positive expectation keeps looking before giving up, and how long between
/// looks. Generous: what is waited on is the CONDITION — a run that has reached a terminal
/// status, a message that has arrived — and never a span of the clock.
const DEADLINE: Duration = Duration::from_secs(60);
/// See [`DEADLINE`].
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// How many messages one drain reads at a time.
const RECEIVE_BATCH: u64 = 10;

/// The emulator these rows run against: Amazon AppFlow, Customer Profiles, Amazon S3 and
/// Amazon SQS on ONE engine — the shape `core/router/src/lib.rs` mounts them in.
struct Emulator {
    router: MultiServiceRouter,
}

fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification is the front door's concern, not this suite's: the credential
    // scope is what routes a request here.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_appflow_sandstoneconfigurationservicelambda::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_customerprofiles_customerprofiles_20200815::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        engine,
    ));
    Emulator { router }
}

/// One HTTP answer: the status, the error shape it names, and its body.
struct Answer {
    status: u16,
    body: Vec<u8>,
}

impl Answer {
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
}

impl Emulator {
    async fn send(
        &self,
        method: &str,
        uri: &str,
        signing_name: &str,
        content_type: &str,
        headers: &[(&str, &str)],
        body: Vec<u8>,
    ) -> Answer {
        let authorization = format!(
            "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
             SignedHeaders=host, Signature=0000"
        );
        let mut request = http::Request::builder()
            .method(method)
            .uri(format!(
                "https://{signing_name}.{REGION}.amazonaws.com{uri}"
            ))
            .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
            .header("authorization", authorization)
            .header("content-type", content_type);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let response = self
            .router
            .dispatch(
                request
                    .body(bytes::Bytes::from(body))
                    .expect("the test request is well formed"),
            )
            .await;
        Answer {
            status: response.status().as_u16(),
            body: response.into_body().to_vec(),
        }
    }

    /// One Customer Profiles call over its restJson1 wire.
    async fn profiles(&self, method: &str, path: &str, body: Option<Value>) -> Answer {
        let payload = match body {
            Some(value) => serde_json::to_vec(&value).expect("the body serializes"),
            None => Vec::new(),
        };
        self.send(
            method,
            path,
            PROFILES_SIGNING_NAME,
            "application/json",
            &[],
            payload,
        )
        .await
    }

    /// One Amazon AppFlow call, by the URI its `@http` trait binds it to.
    async fn appflow(&self, path: &str, body: &Value) -> Answer {
        self.send(
            "POST",
            path,
            APPFLOW_SIGNING_NAME,
            "application/json",
            &[],
            serde_json::to_vec(body).expect("the body serializes"),
        )
        .await
    }

    /// One Amazon S3 call, path-style.
    async fn s3(&self, method: &str, path: &str, body: &[u8]) -> Answer {
        self.send(
            method,
            path,
            "s3",
            "application/octet-stream",
            &[],
            body.to_vec(),
        )
        .await
    }

    /// One Amazon SQS call (`awsJson1_0`) that must be served, answered with its document.
    async fn sqs(&self, case: &str, operation: &str, body: &Value) -> Value {
        let answer = self
            .send(
                "POST",
                "/",
                "sqs",
                "application/x-amz-json-1.0",
                &[("x-amz-target", &format!("AmazonSQS.{operation}"))],
                serde_json::to_vec(body).expect("the request serializes"),
            )
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: SQS {operation} answered {} {}",
            answer.status,
            answer.text()
        );
        answer.json()
    }
}

/// A queue that grants Customer Profiles the publish its dead-letter reports are made with,
/// answered with the URL a client addresses it by and the account its ARN names.
async fn given_dead_letter_queue(emulator: &Emulator, case: &str, name: &str) -> (String, String) {
    let created = emulator
        .sqs(case, "CreateQueue", &json!({ "QueueName": name }))
        .await;
    let queue_url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateQueue({name}) reported no QueueUrl"))
        .to_string();
    let attributes = emulator
        .sqs(
            case,
            "GetQueueAttributes",
            &json!({ "QueueUrl": queue_url, "AttributeNames": ["QueueArn"] }),
        )
        .await;
    let queue_arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the queue {name} reported no QueueArn"))
        .to_string();
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": PROFILES_PRINCIPAL },
            "Action": "sqs:SendMessage",
            "Resource": queue_arn,
        }],
    })
    .to_string();
    emulator
        .sqs(
            case,
            "SetQueueAttributes",
            &json!({ "QueueUrl": queue_url, "Attributes": { "Policy": policy } }),
        )
        .await;
    let account = queue_arn.split(':').nth(4).unwrap_or_default().to_string();
    (queue_url, account)
}

/// A bucket Amazon AppFlow may read a source location out of: the grant its own
/// documentation tells a caller to place on the bucket it reads.
async fn given_source_bucket(emulator: &Emulator, case: &str, bucket: &str) {
    let created = emulator.s3("PUT", &format!("/{bucket}"), b"").await;
    assert_eq!(
        created.status,
        200,
        "case {case:?}: expected CreateBucket({bucket}) 200, got {} {}",
        created.status,
        created.text()
    );
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": APPFLOW_PRINCIPAL },
            "Action": ["s3:ListBucket", "s3:GetObject"],
            "Resource": [
                format!("arn:aws:s3:::{bucket}"),
                format!("arn:aws:s3:::{bucket}/*"),
            ],
        }],
    });
    let granted = emulator
        .s3(
            "PUT",
            &format!("/{bucket}?policy"),
            policy.to_string().as_bytes(),
        )
        .await;
    assert_eq!(
        granted.status,
        204,
        "case {case:?}: expected PutBucketPolicy({bucket}) 204, got {} {}",
        granted.status,
        granted.text()
    );
}

/// The `Fields` of the profile object type every row ingests through: the owner the object
/// ties to a profile by, the ticket that identifies the object, and a summary that keys
/// nothing.
fn ticket_fields() -> Value {
    json!({
        "owner": {
            "ContentType": "STRING",
            "Source": "_source.owner",
            "Target": "_profile.AccountNumber",
        },
        "ticket": { "ContentType": "STRING", "Source": "_source.ticket" },
        "summary": { "ContentType": "STRING", "Source": "_source.summary" },
    })
}

/// The `Keys` of that type: the `UNIQUE` key identifying the object and the `PROFILE` key
/// that ties it to a profile — the two roles a record has to carry a value for.
fn ticket_keys() -> Value {
    json!({
        "_account": [{ "StandardIdentifiers": ["PROFILE"], "FieldNames": ["owner"] }],
        "ticketKey": [{ "StandardIdentifiers": ["UNIQUE"], "FieldNames": ["ticket"] }],
    })
}

/// The tasks the integration's flow definition carries: the projection naming the fields the
/// run transfers, and one mapping per field that renames nothing.
fn ticket_tasks() -> Value {
    let fields = ["owner", "ticket", "summary"];
    let mut tasks = vec![json!({
        "TaskType": "Filter",
        "SourceFields": fields,
        "ConnectorOperator": { "S3": "PROJECTION" },
    })];
    for field in fields {
        tasks.push(json!({
            "TaskType": "Map",
            "SourceFields": [field],
            "DestinationField": field,
            "ConnectorOperator": { "S3": "NO_OP" },
        }));
    }
    Value::Array(tasks)
}

/// One message a drain served: its body and its message attributes, as `(name, value)` pairs
/// in ascending name order.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Drained {
    body: String,
    attributes: Vec<(String, String)>,
}

/// One drain of the queue: the messages it served this time, deleted as they are read so a
/// later drain reports only what arrived after.
async fn drained_once(emulator: &Emulator, case: &str, queue_url: &str) -> Vec<Drained> {
    let received = emulator
        .sqs(
            case,
            "ReceiveMessage",
            &json!({
                "QueueUrl": queue_url,
                "MaxNumberOfMessages": RECEIVE_BATCH,
                "WaitTimeSeconds": 0,
                "MessageAttributeNames": ["All"],
            }),
        )
        .await;
    let messages = received["Messages"].as_array().cloned().unwrap_or_default();
    let mut drained = Vec::new();
    for message in &messages {
        if let Some(handle) = message["ReceiptHandle"].as_str() {
            emulator
                .sqs(
                    case,
                    "DeleteMessage",
                    &json!({ "QueueUrl": queue_url, "ReceiptHandle": handle }),
                )
                .await;
        }
        let mut attributes: Vec<(String, String)> = message["MessageAttributes"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(name, value)| {
                (
                    name.clone(),
                    value["StringValue"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect();
        attributes.sort();
        drained.push(Drained {
            body: message["Body"].as_str().unwrap_or_default().to_string(),
            attributes,
        });
    }
    drained
}

/// Everything the queue holds, read once at least `expected` messages have arrived or the
/// deadline passes.
async fn drained(emulator: &Emulator, case: &str, queue_url: &str, expected: usize) -> Vec<Drained> {
    let giving_up_at = Instant::now() + DEADLINE;
    let mut held: Vec<Drained> = Vec::new();
    loop {
        held.extend(drained_once(emulator, case, queue_url).await);
        if held.len() >= expected || Instant::now() >= giving_up_at {
            return held;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The record for `execution_id`, read once the run has reached a terminal status or the
/// deadline passes — the condition a client polls for, never a span of the clock.
async fn settled_run(emulator: &Emulator, case: &str, flow_name: &str, execution_id: &str) -> Value {
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let answer = emulator
            .appflow(
                "/describe-flow-execution-records",
                &json!({ "flowName": flow_name }),
            )
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: expected DescribeFlowExecutionRecords 200, got {} {}",
            answer.status,
            answer.text()
        );
        let record = answer.json()["flowExecutions"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|record| record["executionId"].as_str() == Some(execution_id))
            .cloned()
            .unwrap_or(Value::Null);
        let status = record["executionStatus"].as_str().unwrap_or_default().to_string();
        if status != "InProgress" && status != "CancelStarted" && !status.is_empty() {
            return record;
        }
        if Instant::now() >= giving_up_at {
            return record;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The profiles the domain serves under the `_account` key value `owner`.
async fn profiles_of_owner(emulator: &Emulator, case: &str, domain: &str, owner: &str) -> Vec<Value> {
    let answer = emulator
        .profiles(
            "POST",
            &format!("/domains/{domain}/profiles/search"),
            Some(json!({ "KeyName": "_account", "Values": [owner] })),
        )
        .await;
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: expected SearchProfiles 200 for {owner:?}, got {} {}",
        answer.status,
        answer.text()
    );
    answer.json()["Items"].as_array().cloned().unwrap_or_default()
}

/// One row of the table: the source file a run transfers, and what the run and the domain
/// must come to.
struct RunRow {
    case: &'static str,
    /// The key the source file is staged under — its suffix is only a name; the file type the
    /// run reads it as is the one the flow declares.
    key: &'static str,
    /// The `s3InputFileType` the integration's source declares, or `None` for the service's
    /// own default.
    file_type: Option<&'static str>,
    body: &'static str,
    /// How many records the run read.
    records: i64,
    /// The owner of every record the ingest could key, which a profile must afterwards be
    /// served under.
    keyed_owners: &'static [&'static str],
    /// The owner of every record it could not, which no profile may be served under.
    unkeyed_owners: &'static [&'static str],
    /// The body of every dead-letter report the run must leave, in the order the records were
    /// read.
    dead_lettered: &'static [&'static str],
}

fn rows() -> Vec<RunRow> {
    vec![
        RunRow {
            case: "a CSV row whose UNIQUE key cell is empty",
            key: "tickets/batch.csv",
            file_type: Some("CSV"),
            body: "owner,ticket,summary\nowner-a,T-1,kettle leaks\nowner-b,,lid cracked\n",
            records: 2,
            keyed_owners: &["owner-a"],
            unkeyed_owners: &["owner-b"],
            dead_lettered: &[r#"{"owner":"owner-b","ticket":"","summary":"lid cracked"}"#],
        },
        RunRow {
            case: "a JSON record carrying no UNIQUE key field at all",
            key: "tickets/batch.json",
            file_type: Some("JSON"),
            body: "{\"owner\":\"owner-a\",\"ticket\":\"T-1\",\"summary\":\"kettle leaks\"}\n\
                   {\"owner\":\"owner-b\",\"summary\":\"lid cracked\"}\n",
            records: 2,
            keyed_owners: &["owner-a"],
            unkeyed_owners: &["owner-b"],
            dead_lettered: &[r#"{"owner":"owner-b","summary":"lid cracked"}"#],
        },
        RunRow {
            case: "a JSON record carrying no PROFILE key field at all",
            key: "tickets/batch.json",
            file_type: None,
            body: "{\"owner\":\"owner-a\",\"ticket\":\"T-1\",\"summary\":\"kettle leaks\"}\n\
                   {\"ticket\":\"T-2\",\"summary\":\"nobody owns this\"}\n",
            records: 2,
            keyed_owners: &["owner-a"],
            unkeyed_owners: &[],
            dead_lettered: &[r#"{"ticket":"T-2","summary":"nobody owns this"}"#],
        },
        RunRow {
            case: "a CSV file whose every record is unkeyable",
            key: "tickets/batch.csv",
            file_type: Some("CSV"),
            body: "owner,ticket,summary\nowner-b,,lid cracked\n,T-3,no owner\n",
            records: 2,
            keyed_owners: &[],
            unkeyed_owners: &["owner-b"],
            dead_lettered: &[
                r#"{"owner":"owner-b","ticket":"","summary":"lid cracked"}"#,
                r#"{"owner":"","ticket":"T-3","summary":"no owner"}"#,
            ],
        },
        RunRow {
            // The integration's own `FlowDefinition` carries no input-format member at all,
            // so its flow declares none: such a file is read as the type it IS rather than
            // giving up on the type the service defaults to.
            case: "a CSV file at a source that declares no input file type",
            key: "tickets/batch.csv",
            file_type: None,
            body: "owner,ticket,summary\nowner-a,T-1,kettle leaks\nowner-b,,lid cracked\n",
            records: 2,
            keyed_owners: &["owner-a"],
            unkeyed_owners: &["owner-b"],
            dead_lettered: &[r#"{"owner":"owner-b","ticket":"","summary":"lid cracked"}"#],
        },
        RunRow {
            case: "a CSV file whose every record carries both keys",
            key: "tickets/batch.csv",
            file_type: Some("CSV"),
            body: "owner,ticket,summary\nowner-a,T-1,kettle leaks\nowner-c,T-4,handle loose\n",
            records: 2,
            keyed_owners: &["owner-a", "owner-c"],
            unkeyed_owners: &[],
            dead_lettered: &[],
        },
    ]
}

/// RULE: a run of a flow that delivers to a Customer Profiles domain settles `Successful`
/// when the transfer happened, counting the records the domain would not key as put failures
/// and reporting each of them on the domain's dead-letter queue.
#[tokio::test]
async fn a_flow_run_dead_letters_the_records_its_destination_cannot_key() {
    for row in rows() {
        let case = row.case;
        let emulator = emulator();
        let domain = "tickets-domain";
        let object_type = "SupportTicket";
        let bucket = "ticket-source";
        let flow_name = "tickets-flow";

        let (queue_url, account) = given_dead_letter_queue(&emulator, case, "ingest-errors").await;
        given_source_bucket(&emulator, case, bucket).await;

        let created = emulator
            .profiles(
                "POST",
                &format!("/domains/{domain}"),
                Some(json!({
                    "DefaultExpirationDays": 2,
                    "DeadLetterQueueUrl": queue_url,
                })),
            )
            .await;
        assert_eq!(
            created.status,
            200,
            "case {case:?}: expected CreateDomain 200, got {} {}",
            created.status,
            created.text()
        );
        // The create's own publish, out of the way before any ingest is judged.
        drained(&emulator, case, &queue_url, 1).await;

        let typed = emulator
            .profiles(
                "PUT",
                &format!("/domains/{domain}/object-types/{object_type}"),
                Some(json!({
                    "Description": "a support ticket",
                    "AllowProfileCreation": true,
                    "Fields": ticket_fields(),
                    "Keys": ticket_keys(),
                })),
            )
            .await;
        assert_eq!(
            typed.status,
            200,
            "case {case:?}: expected PutProfileObjectType 200, got {} {}",
            typed.status,
            typed.text()
        );

        let staged = emulator
            .s3(
                "PUT",
                &format!("/{bucket}/{}", row.key),
                row.body.as_bytes(),
            )
            .await;
        assert_eq!(
            staged.status,
            200,
            "case {case:?}: expected PutObject 200, got {} {}",
            staged.status,
            staged.text()
        );

        // The integration, which is what has AppFlow create the flow that reads that file.
        let mut source = json!({ "BucketName": bucket, "BucketPrefix": "tickets" });
        if let Some(file_type) = row.file_type {
            source["s3InputFormatConfig"] = json!({ "s3InputFileType": file_type });
        }
        let attached = emulator
            .profiles(
                "PUT",
                &format!("/domains/{domain}/integrations"),
                Some(json!({
                    "ObjectTypeName": object_type,
                    "FlowDefinition": {
                        "FlowName": flow_name,
                        "KmsArn": format!("arn:aws:kms:{REGION}:{account}:key/tickets"),
                        "TriggerConfig": { "TriggerType": "OnDemand" },
                        "SourceFlowConfig": {
                            "ConnectorType": "S3",
                            "SourceConnectorProperties": { "S3": source },
                        },
                        "Tasks": ticket_tasks(),
                    },
                })),
            )
            .await;
        assert_eq!(
            attached.status,
            200,
            "case {case:?}: expected PutIntegration 200, got {} {}",
            attached.status,
            attached.text()
        );
        let uri = attached.json()["Uri"].as_str().unwrap_or_default().to_string();
        assert!(
            uri.ends_with(&format!("flow/{flow_name}")),
            "case {case:?}: expected the integration to be addressed by the flow's ARN, got \
             {uri:?}"
        );

        let started = emulator
            .appflow("/start-flow", &json!({ "flowName": flow_name }))
            .await;
        assert_eq!(
            started.status,
            200,
            "case {case:?}: expected StartFlow 200, got {} {}",
            started.status,
            started.text()
        );
        let execution_id = started.json()["executionId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            !execution_id.is_empty(),
            "case {case:?}: expected StartFlow to report an executionId, got {}",
            started.text()
        );

        // The run's own accounting: Successful, every record counted, and the records the
        // domain would not key counted as the put failures they are.
        let record = settled_run(&emulator, case, flow_name, &execution_id).await;
        let status = record["executionStatus"].as_str().unwrap_or_default();
        assert_eq!(
            status, "Successful",
            "case {case:?}: expected the run to end Successful, got {status:?} in {record:?}"
        );
        let processed = record["executionResult"]["recordsProcessed"].as_i64();
        assert_eq!(
            processed,
            Some(row.records),
            "case {case:?}: expected {} records processed, got {processed:?}",
            row.records
        );
        let put_failures = record["executionResult"]["errorInfo"]["putFailuresCount"]
            .as_i64()
            .unwrap_or(0);
        assert_eq!(
            put_failures,
            row.dead_lettered.len() as i64,
            "case {case:?}: expected {} put failures, got {put_failures} in {record:?}",
            row.dead_lettered.len()
        );

        // The reports the domain published for the records it could not key.
        let mut reported = drained(&emulator, case, &queue_url, row.dead_lettered.len()).await;
        reported.sort_by(|left, right| left.body.cmp(&right.body));
        let mut expected: Vec<Drained> = row
            .dead_lettered
            .iter()
            .map(|body| Drained {
                body: (*body).to_string(),
                attributes: vec![
                    (DOMAIN_NAME_ATTRIBUTE.to_string(), domain.to_string()),
                    (MESSAGE_ATTRIBUTE.to_string(), KEY_DOES_NOT_EXIST.to_string()),
                    (
                        OBJECT_TYPE_NAME_ATTRIBUTE.to_string(),
                        object_type.to_string(),
                    ),
                ],
            })
            .collect();
        expected.sort_by(|left, right| left.body.cmp(&right.body));
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the dead-letter queue to hold {expected:?}, got {reported:?}"
        );

        // The records it COULD key are tied to profiles a client reads back, and the ones it
        // could not left none behind.
        for owner in row.keyed_owners {
            let found = profiles_of_owner(&emulator, case, domain, owner).await;
            assert_eq!(
                found.len(),
                1,
                "case {case:?}: expected one profile for {owner:?}, got {found:?}"
            );
            let profile_id = found[0]["ProfileId"].as_str().unwrap_or_default().to_string();
            let objects = emulator
                .profiles(
                    "POST",
                    &format!("/domains/{domain}/profiles/objects"),
                    Some(json!({ "ObjectTypeName": object_type, "ProfileId": profile_id })),
                )
                .await;
            assert_eq!(
                objects.status,
                200,
                "case {case:?}: expected ListProfileObjects 200 for {owner:?}, got {} {}",
                objects.status,
                objects.text()
            );
            let held = objects.json()["Items"].as_array().cloned().unwrap_or_default();
            assert_eq!(
                held.len(),
                1,
                "case {case:?}: expected {owner:?} to hold the one object the run delivered, \
                 got {held:?}"
            );
            let object = held[0]["Object"].as_str().unwrap_or_default().to_string();
            assert!(
                object.contains(&format!("\"owner\":\"{owner}\"")),
                "case {case:?}: expected the object of {owner:?} to be the record the run \
                 delivered, got {object:?}"
            );
        }
        for owner in row.unkeyed_owners {
            let found = profiles_of_owner(&emulator, case, domain, owner).await;
            assert!(
                found.is_empty(),
                "case {case:?}: expected no profile for the unkeyable record's owner \
                 {owner:?}, got {found:?}"
            );
        }
    }
}
