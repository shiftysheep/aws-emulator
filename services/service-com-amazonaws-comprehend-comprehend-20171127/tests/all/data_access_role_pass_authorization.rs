// SPDX-License-Identifier: CC0-1.0

//! Who may hand Comprehend a data-access role, and what a create must name as the training
//! data it points at — both end to end over the wire.
//!
//! ## Handing over a role
//!
//! A request carrying `DataAccessRoleArn` asks Comprehend to ACT AS that role while it
//! reads the caller's input documents and writes its output back, which is the IAM action
//! `iam:PassRole` performed on the ROLE and not anything Comprehend publishes — "to pass a
//! role to a service, a user must have permission to pass the role to the service". So a
//! caller whose identity-based policies allow the call but say nothing about `iam:PassRole`
//! for the role its request names is refused with the AWS-common `AccessDeniedException`
//! carrying IAM's own sentence, and NOTHING is started or created: no job is minted and no
//! classifier takes the name.
//!
//! The decision is the real one: the principals below are IAM's OWN records, written
//! through IAM's own operations over the same engine (`CreateUser` + `PutUserPolicy` +
//! `CreateAccessKey`), and the evaluation is `service_common::iam_authorization`, shared
//! with every other service that authorizes.
//!
//! The tables span what the rule generalises over rather than the one reported call: every
//! implemented operation that takes a required `DataAccessRoleArn`, and what the caller's
//! policies say about `iam:PassRole` (nothing at all, every resource, exactly that role,
//! this account's roles by a wildcard, another role, a grant conditioned on the service the
//! role goes to, that condition naming another service, and an explicit deny beside a
//! wildcard allow).
//!
//! ## The training data a create points at
//!
//! `CreateDocumentClassifier` is accepted only when its `InputDataConfig` carries the member
//! the model documents as required for the data format AND the document type that
//! configuration asks for: the labelled CSV at `S3Uri` for `COMPREHEND_CSV`, the manifests
//! for `AUGMENTED_MANIFEST`, and — for a NATIVE DOCUMENT model, the one whose `DocumentType`
//! asks for semi-structured documents — the `Documents` location holding the documents that
//! CSV labels. A create leaving one out points the training at nothing, so it is refused
//! with `InvalidRequestException` and no classifier is created.

use serde_json::{json, Value};

use crate::comprehend_client::{error_code, error_message, Comprehend, REGION};

/// The IAM action handing a role to a service performs, taken from the gate that asks about
/// it so a rename there fails here rather than silently testing another action.
const PASS_ROLE: &str =
    service_com_amazonaws_comprehend_comprehend_20171127::service::pass_role::PASS_ROLE_ACTION;

/// The service principal Comprehend takes a data-access role on as, from that same gate.
const SERVICE_PRINCIPAL: &str =
    service_com_amazonaws_comprehend_comprehend_20171127::service::pass_role::SERVICE_PRINCIPAL;

/// The condition key AWS publishes for that action: the service a role is being handed to.
const PASSED_TO_SERVICE: &str = "iam:PassedToService";

/// The wire error code AWS answers a caller IAM does not permit with, and the status this
/// service's frontend renders every client refusal at.
const ACCESS_DENIED_CODE: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 400;

/// The `DocumentType` value that asks for a native document model, from the enum
/// `DocumentClassifierInputDataConfig$DocumentType` targets.
const NATIVE_DOCUMENT_TYPE: &str = "SEMI_STRUCTURED_DOCUMENT";

/// The reason code Comprehend states an invalid INPUT DATA CONFIGURATION under, taken from
/// the one place the service states it so a rename there fails here.
const INVALID_INPUT_DATA_CONFIG: &str =
    service_com_amazonaws_comprehend_comprehend_20171127::state::INVALID_INPUT_DATA_CONFIG;

/// A principal a call is signed as: the access key id it presents, and the ARN a refusal
/// must blame it by.
struct Principal {
    access_key_id: String,
    arn: String,
}

/// The ARN of the role `name` of this emulator's account — the resource `iam:PassRole` is
/// performed on, and the value the requests below carry.
fn role_arn(name: &str) -> String {
    format!(
        "arn:aws:iam::{}:role/{name}",
        ::engine::emulator_account_id()
    )
}

/// One policy document allowing `actions` on `resources`.
fn allow(actions: Value, resources: Value) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": actions, "Resource": resources }],
    })
    .to_string()
}

/// A grant of [`PASS_ROLE`] on `resource`, held under `condition` where the row states one.
fn allow_pass_role(resource: Value, condition: Option<Value>) -> String {
    let mut statement = json!({
        "Effect": "Allow",
        "Action": PASS_ROLE,
        "Resource": resource,
    });
    if let Some(condition) = condition {
        statement["Condition"] = condition;
    }
    json!({ "Version": "2012-10-17", "Statement": [statement] }).to_string()
}

/// A `StringEquals` clause over [`PASSED_TO_SERVICE`].
fn passed_to(service_principal: &str) -> Value {
    json!({ "StringEquals": { PASSED_TO_SERVICE: service_principal } })
}

/// Percent-encode one `application/x-www-form-urlencoded` component, leaving only RFC
/// 3986's unreserved characters literal — so a policy document's braces and quotes survive
/// the round trip to IAM.
fn form_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// The text between `<name>` and `</name>` in an awsQuery response.
fn xml_element(document: &str, name: &str) -> Option<String> {
    let opened = document.split_once(&format!("<{name}>"))?.1;
    Some(opened.split_once(&format!("</{name}>"))?.0.to_string())
}

/// One awsQuery setup call to IAM, signed with the account's own credential.
///
/// IAM is mounted beside Comprehend on the same engine, so the records these calls write
/// are the records the Comprehend handlers' decision reads.
async fn iam(comprehend: &Comprehend, action: &str, params: &[(&str, String)]) -> String {
    let mut body = format!("Action={action}&Version=2010-05-08");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = ::http::Request::builder()
        .method("POST")
        .uri("https://iam.amazonaws.com/")
        .header("host", "iam.amazonaws.com")
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={}/20260101/{REGION}/iam/aws4_request, \
                 SignedHeaders=host, Signature=00",
                Comprehend::DEFAULT_ACCESS_KEY_ID
            ),
        )
        .body(::bytes::Bytes::from(body))
        .expect("a well-formed awsQuery request");
    let (status, text) = comprehend.dispatch(request).await;
    assert_eq!(
        status, 200,
        "case {action:?}: the IAM setup call must succeed, got {status} with {text}"
    );
    text
}

/// Create an IAM user carrying `policies` as its inline policies, mint a long-term access
/// key for it, and answer that credential — the principal a signed call speaks for.
async fn user(comprehend: &Comprehend, user_name: &str, policies: &[String]) -> Principal {
    let created = iam(comprehend, "CreateUser", &[("UserName", user_name.to_string())]).await;
    let arn = xml_element(&created, "Arn")
        .unwrap_or_else(|| panic!("CreateUser answers the user's Arn, got {created}"));
    for (index, policy) in policies.iter().enumerate() {
        iam(
            comprehend,
            "PutUserPolicy",
            &[
                ("UserName", user_name.to_string()),
                ("PolicyName", format!("inline-{index}")),
                ("PolicyDocument", policy.clone()),
            ],
        )
        .await;
    }
    let minted = iam(
        comprehend,
        "CreateAccessKey",
        &[("UserName", user_name.to_string())],
    )
    .await;
    Principal {
        access_key_id: xml_element(&minted, "AccessKeyId")
            .unwrap_or_else(|| panic!("CreateAccessKey answers an AccessKeyId, got {minted}")),
        arn,
    }
}

/// Every Comprehend action on every resource: what each caller below holds for the CALL
/// itself, so the only thing a refused row lacks is the permission to hand the role over.
fn comprehend_operator() -> String {
    allow(json!("comprehend:*"), json!("*"))
}

/// The refusal a caller IAM does not permit must read: the AWS-common code at this
/// service's client-refusal status, carrying IAM's own sentence about the principal that
/// signed, the action and the role the request named.
fn assert_pass_role_refusal(case: &str, status: u16, body: &Value, caller: &str, role: &str) {
    assert_eq!(
        status, ACCESS_DENIED_STATUS,
        "case {case:?}: expected {ACCESS_DENIED_STATUS} {ACCESS_DENIED_CODE}, got {status} \
         with {body}"
    );
    assert_eq!(
        error_code(body),
        ACCESS_DENIED_CODE,
        "case {case:?}: expected the error code {ACCESS_DENIED_CODE}, got {body}"
    );
    let message = error_message(body);
    for expected in [caller, PASS_ROLE, role] {
        assert!(
            message.contains(expected),
            "case {case:?}: the refusal must name {expected:?}, got {message:?}"
        );
    }
}

/// One request per implemented operation that REQUIRES a `DataAccessRoleArn`, each handing
/// over `role`: the body, and the output member a served call answers with — `None` where a
/// served call would need a TRAINED model to exist, so the row asserts the refusal alone.
/// That the refusal is still answered there is the point: the hand-over is decided before
/// anything the request names is resolved.
fn hand_over_requests(role: &str, suffix: &str) -> Vec<(&'static str, Value, Option<&'static str>)> {
    let input = json!({ "S3Uri": "s3://comprehend-bucket/in/", "InputFormat": "ONE_DOC_PER_LINE" });
    let output = json!({ "S3Uri": "s3://comprehend-bucket/out/" });
    let job = |extra: Value| -> Value {
        let mut body = json!({
            "InputDataConfig": input,
            "OutputDataConfig": output,
            "DataAccessRoleArn": role,
        });
        for (member, value) in extra.as_object().expect("an object of members") {
            body[member] = value.clone();
        }
        body
    };
    vec![
        (
            "StartPiiEntitiesDetectionJob",
            job(json!({ "LanguageCode": "en", "Mode": "ONLY_OFFSETS" })),
            Some("JobId"),
        ),
        (
            "StartSentimentDetectionJob",
            job(json!({ "LanguageCode": "en" })),
            Some("JobId"),
        ),
        (
            "StartTargetedSentimentDetectionJob",
            job(json!({ "LanguageCode": "en" })),
            Some("JobId"),
        ),
        (
            "StartKeyPhrasesDetectionJob",
            job(json!({ "LanguageCode": "en" })),
            Some("JobId"),
        ),
        (
            "StartEntitiesDetectionJob",
            job(json!({ "LanguageCode": "en" })),
            Some("JobId"),
        ),
        (
            "StartDominantLanguageDetectionJob",
            job(json!({})),
            Some("JobId"),
        ),
        (
            // A classification job runs a model the account has to HOLD and have trained,
            // so only its refusal is asserted here.
            "StartDocumentClassificationJob",
            job(json!({ "DocumentClassifierArn": format!(
                "arn:aws:comprehend:{REGION}:{}:document-classifier/{suffix}-model",
                ::engine::emulator_account_id()
            ) })),
            None,
        ),
        (
            "CreateDocumentClassifier",
            json!({
                "DocumentClassifierName": format!("{suffix}-classifier"),
                "DataAccessRoleArn": role,
                "LanguageCode": "en",
                "InputDataConfig": { "S3Uri": "s3://comprehend-bucket/training/" },
            }),
            Some("DocumentClassifierArn"),
        ),
        (
            "CreateFlywheel",
            json!({
                "FlywheelName": format!("{suffix}-flywheel"),
                "DataAccessRoleArn": role,
                "DataLakeS3Uri": "s3://comprehend-bucket/lake/",
                "ModelType": "DOCUMENT_CLASSIFIER",
                "TaskConfig": {
                    "LanguageCode": "en",
                    "DocumentClassificationConfig": { "Mode": "MULTI_CLASS" },
                },
            }),
            Some("FlywheelArn"),
        ),
    ]
}

/// RULE: every request that hands Comprehend a data-access role is allowed only where the
/// caller's identity-based policies allow `iam:PassRole` on that role — whichever operation
/// hands it over — and a refused request starts and creates nothing.
#[tokio::test]
async fn handing_over_a_data_access_role_needs_pass_role() {
    let (comprehend, _engine) = Comprehend::mounting_iam();
    let handed = role_arn("ComprehendDataAccess");

    // Two principals differing in ONE statement: both may call every Comprehend action, and
    // only one may lend the role out.
    let withheld = user(
        &comprehend,
        "comprehend-no-pass",
        &[comprehend_operator()],
    )
    .await;
    let granted = user(
        &comprehend,
        "comprehend-pass",
        &[
            comprehend_operator(),
            allow_pass_role(json!(handed), None),
        ],
    )
    .await;

    for (operation, body, _served_member) in hand_over_requests(&handed, "withheld") {
        let case = format!("{operation} by a caller holding no iam:PassRole");
        let (status, response) = comprehend
            .call_as(&withheld.access_key_id, operation, &body)
            .await;
        assert_pass_role_refusal(&case, status, &response, &withheld.arn, &handed);
    }

    // The IDENTICAL calls, by a caller allowed to hand exactly that role over, are served —
    // so the refusals above rest on the one statement the two principals differ in rather
    // than on anything else about the requests.
    for (operation, body, served_member) in hand_over_requests(&handed, "granted") {
        let Some(served_member) = served_member else {
            continue;
        };
        let case = format!("{operation} by a caller allowed iam:PassRole on that role");
        let (status, response) = comprehend
            .call_as(&granted.access_key_id, operation, &body)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} with {response}"
        );
        assert!(
            response.get(served_member).and_then(Value::as_str).is_some(),
            "case {case:?}: expected a {served_member}, got {response}"
        );
    }

    // Nothing the refused calls asked for exists: every record the account holds was
    // created by the GRANTED caller, read back with the account's own credential so what a
    // refused caller did or did not create is observed independently of its permissions.
    for (listing, collection, member) in [
        (
            "ListPiiEntitiesDetectionJobs",
            "PiiEntitiesDetectionJobPropertiesList",
            "JobId",
        ),
        (
            "ListSentimentDetectionJobs",
            "SentimentDetectionJobPropertiesList",
            "JobId",
        ),
        (
            "ListDocumentClassifiers",
            "DocumentClassifierPropertiesList",
            "DocumentClassifierArn",
        ),
        ("ListFlywheels", "FlywheelSummaryList", "FlywheelArn"),
    ] {
        let listed = comprehend.ok(listing, &json!({})).await;
        let items = listed[collection].as_array().cloned().unwrap_or_default();
        assert_eq!(
            items.len(),
            1,
            "case {listing:?}: exactly the one record the granted caller created must \
             exist, got {items:?}"
        );
        assert!(
            items[0].get(member).is_some(),
            "case {listing:?}: the record must carry a {member}, got {items:?}"
        );
    }
}

/// RULE: the decision is about `iam:PassRole` on the ROLE the request named, under the
/// service Comprehend takes it on as — so a grant of the operation itself authorizes none of
/// it, a grant on another role or scoped to another service authorizes none of it, and an
/// explicit deny refuses whatever else is allowed.
///
/// One row per thing the rule generalises over in the POLICIES: every row drives the same
/// submission of the same job handing over the same role, so the only difference between a
/// served row and a refused one is the decision.
#[tokio::test]
async fn what_the_callers_policies_say_decides_the_hand_over() {
    let (comprehend, _engine) = Comprehend::mounting_iam();
    let handed = role_arn("ComprehendDataAccess");
    let another = role_arn("SomeOtherRole");
    let every_role_of_this_account = format!(
        "arn:aws:iam::{}:role/*",
        ::engine::emulator_account_id()
    );

    // (case, what the caller holds beside `comprehend:*`, whether the hand-over is allowed)
    let rows: Vec<(&str, Vec<String>, bool)> = vec![
        ("no iam:PassRole at all", Vec::new(), false),
        (
            "iam:PassRole on every resource",
            vec![allow_pass_role(json!("*"), None)],
            true,
        ),
        (
            "iam:PassRole on exactly the role it hands over",
            vec![allow_pass_role(json!(handed), None)],
            true,
        ),
        (
            "iam:PassRole on this account's roles by a wildcard",
            vec![allow_pass_role(json!(every_role_of_this_account), None)],
            true,
        ),
        (
            "iam:PassRole on another role only",
            vec![allow_pass_role(json!(another), None)],
            false,
        ),
        (
            "iam:PassRole on that role, scoped to this service",
            vec![allow_pass_role(
                json!(handed),
                Some(passed_to(SERVICE_PRINCIPAL)),
            )],
            true,
        ),
        (
            "iam:PassRole on that role, scoped to another service",
            vec![allow_pass_role(
                json!(handed),
                Some(passed_to("sagemaker.amazonaws.com")),
            )],
            false,
        ),
        (
            "iam:PassRole everywhere, denied on that role",
            vec![
                allow_pass_role(json!("*"), None),
                json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Deny",
                        "Action": PASS_ROLE,
                        "Resource": handed,
                    }],
                })
                .to_string(),
            ],
            false,
        ),
    ];

    for (index, (case, extra, allowed)) in rows.iter().enumerate() {
        let mut policies = vec![comprehend_operator()];
        policies.extend(extra.iter().cloned());
        let caller = user(&comprehend, &format!("comprehend-passer-{index}"), &policies).await;
        let body = json!({
            "JobName": format!("pass-role-case-{index}"),
            "LanguageCode": "en",
            "Mode": "ONLY_OFFSETS",
            "InputDataConfig": { "S3Uri": "s3://comprehend-bucket/in/" },
            "OutputDataConfig": { "S3Uri": "s3://comprehend-bucket/out/" },
            "DataAccessRoleArn": handed,
        });
        let (status, response) = comprehend
            .call_as(
                &caller.access_key_id,
                "StartPiiEntitiesDetectionJob",
                &body,
            )
            .await;
        if *allowed {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the submission to be served, got {status} with \
                 {response}"
            );
            assert!(
                response.get("JobId").and_then(Value::as_str).is_some(),
                "case {case:?}: expected a JobId, got {response}"
            );
        } else {
            assert_pass_role_refusal(case, status, &response, &caller.arn, &handed);
        }
    }
}

/// RULE: a classifier create is accepted only when its `InputDataConfig` carries the member
/// the model documents as required for the data format and the document type it asks for,
/// and a create that leaves one out creates NOTHING.
#[tokio::test]
async fn a_create_must_name_the_training_data_its_own_configuration_requires() {
    let comprehend = Comprehend::new();
    let csv = "s3://comprehend-bucket/labels.csv";
    let documents = json!({ "S3Uri": "s3://comprehend-bucket/natives/" });
    let manifests = json!([{ "S3Uri": "s3://comprehend-bucket/manifest.jsonl", "AttributeNames": ["label"] }]);

    // (case, the configuration, the member a refusal must name — `None` where the create is
    // accepted). The rows span the data formats, the document types, and which member is
    // left out.
    let rows: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "a native document model naming the CSV and the documents",
            json!({ "DocumentType": NATIVE_DOCUMENT_TYPE, "S3Uri": csv, "Documents": documents }),
            None,
        ),
        (
            "a native document model naming no documents",
            json!({ "DocumentType": NATIVE_DOCUMENT_TYPE, "S3Uri": csv }),
            Some("Documents"),
        ),
        (
            "a native document model naming no labelled CSV",
            json!({ "DocumentType": NATIVE_DOCUMENT_TYPE, "Documents": documents }),
            Some("S3Uri"),
        ),
        (
            "a plain-text model naming the CSV",
            json!({ "DocumentType": "PLAIN_TEXT_DOCUMENT", "S3Uri": csv }),
            None,
        ),
        (
            "a plain-text model naming no CSV",
            json!({ "DocumentType": "PLAIN_TEXT_DOCUMENT" }),
            Some("S3Uri"),
        ),
        (
            "no document type, naming the CSV",
            json!({ "S3Uri": csv }),
            None,
        ),
        (
            "no document type and no CSV",
            json!({}),
            Some("S3Uri"),
        ),
        (
            "an augmented manifest naming its manifests",
            json!({ "DataFormat": "AUGMENTED_MANIFEST", "AugmentedManifests": manifests }),
            None,
        ),
        (
            "an augmented manifest naming no manifests",
            json!({ "DataFormat": "AUGMENTED_MANIFEST" }),
            Some("AugmentedManifests"),
        ),
    ];

    let mut accepted: Vec<String> = Vec::new();
    for (index, (case, input_data_config, missing)) in rows.iter().enumerate() {
        let name = format!("input-config-{index}");
        let body = json!({
            "DocumentClassifierName": name,
            "DataAccessRoleArn": role_arn("ComprehendDataAccess"),
            "LanguageCode": "en",
            "InputDataConfig": input_data_config,
        });
        let (status, response) = comprehend.call("CreateDocumentClassifier", &body).await;
        match missing {
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected 200, got {status} with {response}"
                );
                accepted.push(name);
            }
            Some(member) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected 400, got {status} with {response}"
                );
                assert_eq!(
                    error_code(&response),
                    "InvalidRequestException",
                    "case {case:?}: expected InvalidRequestException, got {response}"
                );
                // The refusal carries the reason code Comprehend states this class of
                // invalid request under, and names the member the configuration left out.
                let message = error_message(&response);
                for expected in [INVALID_INPUT_DATA_CONFIG, member] {
                    assert!(
                        message.contains(expected),
                        "case {case:?}: the refusal must name {expected:?}, got {message:?}"
                    );
                }
            }
        }
    }

    // A refused create takes no name: exactly the accepted rows are the classifiers the
    // account holds.
    let listed = comprehend.ok("ListDocumentClassifiers", &json!({})).await;
    let mut held: Vec<String> = listed["DocumentClassifierPropertiesList"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|properties| properties["DocumentClassifierArn"].as_str())
        .filter_map(|arn| arn.rsplit('/').next().map(str::to_string))
        .collect();
    held.sort();
    accepted.sort();
    assert_eq!(
        held, accepted,
        "exactly the accepted creates may have taken a name, got {held:?} for {accepted:?}"
    );
}
