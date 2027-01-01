// SPDX-License-Identifier: CC0-1.0

//! WHICH IAM action a bulk put is authorized under, and what the table's own policy says
//! about it.
//!
//! The rule pinned here:
//!
//! > a bulk put is authorized under the action name the service publishes for the WORK —
//! > `dynamodb:BulkPutItems` — and not under the name of the API call that starts it. That one
//! > name is what the decision reads and what the refusal states, in both of its clauses, so a
//! > policy written from the refusal is the policy that grants the call: a caller holding a
//! > grant of that action is served, a caller holding a grant of the API's own name is refused
//! > as a caller holding nothing is, and the TABLE's own resource-based policy is read for the
//! > same action — an `Allow` naming the caller grants the call on its own ("the resource-based
//! > policy and the identity-based policy are evaluated together, and access is granted if
//! > either allows it") and an explicit `Deny` refuses it whatever any grant says, with the
//! > reason clause that says WHICH document refused.
//!
//! The rows span what the rule generalises over: WHERE the statement about the action lives
//! (nowhere, the caller's identity policy, the table's own policy, both), WHICH name it states
//! (the action's own, the API's) and WHAT it says (an allow, an explicit deny).
//!
//! Driven over the wire through one `MultiServiceRouter` serving DynamoDB beside IAM, STS and
//! Amazon S3 on ONE shared engine — the role lives in IAM's store, its session credential is
//! minted by STS and the staged source is S3's own resource, exactly as `core/router`
//! assembles them. The role, its document and its session are made by this crate's ONE
//! least-privilege harness (`tests/all/least_privilege_roles.rs`), which is also where the
//! refusal sentence is worded; only the router is this suite's own, because the rule needs S3
//! mounted beside the three that harness mounts. Every wait is a bounded poll for the
//! CONDITION it waits on.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_dynamodb_dynamodb_20120810::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{create_bucket, error_code, message, put_object, POLL_INTERVAL};
use crate::least_privilege_roles::{
    assumed_session, ddb_as, ddb_ok_as, no_grant, policy, refusal, session_principal, table_arn,
    ACCOUNT, AMBIENT_KEY,
};

/// The policy-language version the table documents here state.
const POLICY_VERSION: &str = "2012-10-17";

/// The IAM action AWS authorizes a bulk put under: the name of the WORK.
const BULK_PUT_ACTION: &str = "dynamodb:BulkPutItems";

/// The name of the API CALL that starts it, which is not an action any policy recognises.
const API_NAME_ACTION: &str = "dynamodb:StartBulkPutItems";

/// The bucket every row stages its source in and reports into.
const BUCKET: &str = "bulk-put-action-source";

/// How long a poll for a transition the clock owes may take before the suite calls it a
/// defect: generously more than the spans themselves, so a loaded host is not one.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// What each row expects of its caller's call.
enum Expected {
    /// The call is served and its run completes.
    Served,
    /// The call is refused `AccessDeniedException`, with this reason clause.
    Refused(Reason),
}

/// The reason clause a refused row's refusal rests on.
#[derive(Clone, Copy)]
enum Reason {
    /// Nothing grants the call: IAM's implicit deny over the action that was not granted.
    NoGrant,
    /// The TABLE's own document denies it.
    ResourceDeny,
}

impl Reason {
    /// The clause itself, worded by the harness every refusal of this crate is worded by.
    fn clause(self) -> String {
        match self {
            Self::NoGrant => no_grant(BULK_PUT_ACTION),
            Self::ResourceDeny => "with an explicit deny in a resource-based policy".to_string(),
        }
    }
}

/// One row: what the caller's identity policy says about the bulk-put action, what the
/// table's own policy says about it, and what the call must then be answered.
struct Row {
    case: &'static str,
    /// The DynamoDB action the caller's identity policy grants, where it grants one.
    identity_grants: Option<&'static str>,
    /// The effect the table's own policy states about [`BULK_PUT_ACTION`] for that role,
    /// where it states one.
    table_policy: Option<&'static str>,
    expected: Expected,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a caller nothing grants the action to",
            identity_grants: None,
            table_policy: None,
            expected: Expected::Refused(Reason::NoGrant),
        },
        Row {
            case: "a caller granted the name of the API call instead of the action",
            identity_grants: Some(API_NAME_ACTION),
            table_policy: None,
            expected: Expected::Refused(Reason::NoGrant),
        },
        Row {
            case: "a caller granted the bulk-put action",
            identity_grants: Some(BULK_PUT_ACTION),
            table_policy: None,
            expected: Expected::Served,
        },
        Row {
            case: "a caller the table's own policy grants the action",
            identity_grants: None,
            table_policy: Some("Allow"),
            expected: Expected::Served,
        },
        Row {
            case: "a caller granted the action and denied it by the table's policy",
            identity_grants: Some(BULK_PUT_ACTION),
            table_policy: Some("Deny"),
            expected: Expected::Refused(Reason::ResourceDeny),
        },
    ]
}

#[tokio::test]
async fn a_bulk_put_is_authorized_under_the_bulk_put_items_action() {
    let router = emulator();
    create_bucket(&router, BUCKET).await;

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let table = format!("BulkPutAction{index}");
        let role = format!("ddb-bulk-put-{index}");
        let prefix = format!("row-{index}/");
        create_active_table(&router, case, &table).await;
        put_object(
            &router,
            BUCKET,
            &format!("{prefix}source.json"),
            format!(
                "{}\n",
                json!({"Item": {"pk": {"S": format!("row-{index}")}}})
            )
            .into_bytes(),
        )
        .await;
        let table_arn = table_arn(&table);
        let role_arn = format!("arn:aws:iam::{ACCOUNT}:role/{role}");
        let access_key_id = assumed_session(
            &router,
            case,
            &role,
            Some(&identity_document(row.identity_grants)),
        )
        .await;
        if let Some(effect) = row.table_policy {
            attach_table_policy(&router, case, &table_arn, &role_arn, effect).await;
            policy_in_force(&router, case, &table_arn).await;
        }

        let (status, answered) = ddb_as(
            &router,
            &access_key_id,
            "StartBulkPutItems",
            start_body(&table, &prefix),
        )
        .await;
        match row.expected {
            Expected::Refused(reason) => {
                assert_eq!(
                    (status, error_code(&answered).as_str()),
                    (400, "AccessDeniedException"),
                    "case {case:?}: expected the call to be refused, got {status} with {answered}"
                );
                assert_eq!(
                    message(&answered),
                    refusal(
                        &session_principal(&role),
                        BULK_PUT_ACTION,
                        &table_arn,
                        &reason.clause()
                    ),
                    "case {case:?}: the refusal must name the bulk-put action in both clauses, \
                     got {answered}"
                );
                // ...and the refusal started nothing: no operation is listed for the table.
                let listed = ddb_ok_as(
                    &router,
                    AMBIENT_KEY,
                    "ListBulkOperations",
                    json!({"TableName": &table}),
                )
                .await;
                assert_eq!(
                    listed["BulkOperationSummaries"]
                        .as_array()
                        .map(Vec::len)
                        .unwrap_or_default(),
                    0,
                    "case {case:?}: a refused call starts no operation, got {listed}"
                );
            }
            Expected::Served => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the call to be served, got {status} with {answered}"
                );
                let arn = answered["BulkOperationDescription"]["BulkOperationArn"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: a served call answers an ARN, got {answered}")
                    })
                    .to_string();
                let read = settled(&router, case, &arn).await;
                assert_eq!(
                    (
                        read["BulkOperationStatus"].clone(),
                        read["ProcessedItemCount"].clone(),
                    ),
                    (json!("COMPLETED"), json!(1)),
                    "case {case:?}: the authorized load must read and write its record, got \
                     {read}"
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------

/// The emulator the rows drive: DynamoDB, IAM, STS and Amazon S3 over ONE engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Unsigned requests: the `Authorization` header below still names the Region and the
    // access key id, which is what each service reads the caller's identity from.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    router
}

/// One `StartBulkPutItems` body reading the source staged under `prefix` into `table`.
fn start_body(table: &str, prefix: &str) -> Value {
    json!({
        "TableName": table,
        "InputS3Configuration": {
            "S3Bucket": BUCKET,
            "S3KeyPrefix": prefix,
            "InputFormat": "DYNAMODB_JSON",
        },
        "OutputS3Configuration": {
            "S3Bucket": BUCKET,
            "S3KeyPrefix": "outcomes/",
            "OutputType": ["ERROR"],
        },
    })
}

/// The identity document a row's role carries: the Amazon S3 access every load needs to read
/// its source and report its outcomes — made with the CALLER's own permissions — and the
/// DynamoDB action the row grants, where it grants one. Built through the harness's own
/// document helper, so it is worded the way every identity document of this crate's suites is.
fn identity_document(grants: Option<&str>) -> String {
    let mut statements = vec![json!({
        "Effect": "Allow",
        "Action": ["s3:ListBucket", "s3:GetObject", "s3:PutObject"],
        "Resource": [
            format!("arn:aws:s3:::{BUCKET}"),
            format!("arn:aws:s3:::{BUCKET}/*"),
        ],
    })];
    if let Some(action) = grants {
        statements.push(json!({
            "Effect": "Allow",
            "Action": action,
            "Resource": "*",
        }));
    }
    policy(Value::Array(statements))
}

/// Attach a document to the TABLE stating `effect` about the bulk-put action for `role_arn`,
/// through this service's own `PutResourcePolicy`.
async fn attach_table_policy(
    router: &MultiServiceRouter,
    case: &str,
    table_arn: &str,
    role_arn: &str,
    effect: &str,
) {
    let document = json!({
        "Version": POLICY_VERSION,
        "Statement": [{
            "Effect": effect,
            "Principal": {"AWS": role_arn},
            "Action": BULK_PUT_ACTION,
            "Resource": table_arn,
        }],
    })
    .to_string();
    let answered = ddb_ok_as(
        router,
        AMBIENT_KEY,
        "PutResourcePolicy",
        json!({"ResourceArn": table_arn, "Policy": document}),
    )
    .await;
    assert!(
        answered["RevisionId"].is_string(),
        "case {case:?}: the attach must report the revision the table now carries, got {answered}"
    );
}

/// Poll `GetResourcePolicy` until the attached document is the one in force: the reader is
/// eventually consistent ("If you issue a GetResourcePolicy request immediately after a
/// PutResourcePolicy request, DynamoDB might return a PolicyNotFoundException"), so the wait
/// is for the CONDITION and is bounded.
async fn policy_in_force(router: &MultiServiceRouter, case: &str, table_arn: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, answered) = ddb_as(
            router,
            AMBIENT_KEY,
            "GetResourcePolicy",
            json!({"ResourceArn": table_arn}),
        )
        .await;
        if status == 200 {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the attached policy never came into force, last {status} with \
             {answered}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create one on-demand table and wait for the transition the clock owes it.
async fn create_active_table(router: &MultiServiceRouter, case: &str, name: &str) {
    ddb_ok_as(
        router,
        AMBIENT_KEY,
        "CreateTable",
        json!({
            "TableName": name,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
        }),
    )
    .await;
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = ddb_ok_as(
            router,
            AMBIENT_KEY,
            "DescribeTable",
            json!({"TableName": name}),
        )
        .await;
        if described["Table"]["TableStatus"] == json!("ACTIVE") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {name} never became ACTIVE, last {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The description once the operation has reached a terminal status, polled for as the
/// condition it is.
async fn settled(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = ddb_ok_as(
            router,
            AMBIENT_KEY,
            "DescribeBulkOperation",
            json!({"BulkOperationArn": arn}),
        )
        .await["BulkOperationDescription"]
            .clone();
        let status = read["BulkOperationStatus"].as_str().unwrap_or_default();
        if status != "IN_PROGRESS" && status != "CANCELLING" {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the operation to settle, last {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
