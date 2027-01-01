// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for HOW A QUEUE'S KMS KEY REFUSES A DATA KEY, driven over the wire
//! (`POST /` with `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness in
//! [`super::support`], with KMS mounted beside Amazon SQS on one engine so every key is one
//! KMS itself created.
//!
//! The rule under test: **Amazon SQS does not word a KMS refusal itself — it RELAYS the
//! sentence its own KMS call failed with, followed by the metadata block an AWS error carries
//! (`(Service: AWSKMS; Status Code: 400; Error Code: <code>; Request ID: <id>; Proxy: null)`).
//! A send to a queue whose `KmsMasterKeyId` names a key no data key can be generated under is
//! therefore refused `KmsInvalidKeyUsage` (`KMS.InvalidKeyUsageException` on the AWS Query
//! surface) reading the sentence KMS answers THAT key with: a key whose `KeyUsage` is not
//! `ENCRYPT_DECRYPT` is named with its usage and the operation it is not valid for, and a key
//! whose usage is right but whose material is asymmetric reads "You cannot generate a data key
//! with an asymmetric CMK".** A caller matching KMS's own sentence — or a
//! runbook quoting it — does not recognise a sentence the emulator wrote for itself.
//!
//! The rows span what the rule generalises over: the KIND of key that cannot seal a data key
//! (an asymmetric key whose usage is sign-verify, in both of the asymmetric families KMS
//! offers, and an asymmetric key whose usage IS encrypt-decrypt, which fails on the material
//! rather than on the usage), and the OPERATION the refusal surfaces on (the single send and
//! the batch). The control is a symmetric encryption key, under which the same send is served.
//!
//! The rows span what the rule generalises over: the KIND of key that cannot seal a data key
//! (an asymmetric key whose usage is sign-verify, in both of the asymmetric families KMS
//! offers, and an asymmetric key whose usage IS encrypt-decrypt, which fails on the material
//! rather than on the usage), and the OPERATION the refusal surfaces on (the single send and
//! the batch). The control is a symmetric encryption key, under which the same send is served.
//!
//! The other half of the rule is that the refusal belongs to the GENERATING call alone: a
//! receive opens the data key the MESSAGE carries — a sealed copy names the key it was sealed
//! under — so a message sealed under a usable key stays receivable after the queue is moved
//! onto one no data key can be generated under.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::support::{
    call, call_with_headers, emulator_with_kms, error_code, header_of, kms_ok, message_of, ok,
};

/// The class Amazon SQS relays a KMS key-usage refusal as, and its status: the shape this
/// operation's model declares for it, which is what the JSON surface names in `__type` (the
/// `awsQueryError` code `KMS.InvalidKeyUsageException` is what the AWS Query surface states for
/// the same shape).
const RELAYED_AS: (u16, &str) = (400, "KmsInvalidKeyUsage");

/// The sentence KMS refuses a data key under a key whose MATERIAL is asymmetric with, spelled
/// out here rather than imported so this suite pins the WORDING and not merely that the service
/// is self-consistent.
const CANNOT_GENERATE: &str = "You cannot generate a data key with an asymmetric CMK";

/// The sentence KMS refuses a call on a key whose `KeyUsage` does not permit it with: it names
/// the key, the usage it carries and the operation that usage is not valid for. The operation
/// is the one Amazon SQS makes on the queue's key for a send.
fn wrong_usage(key_arn: &str, usage: &str) -> String {
    format!("{key_arn} key usage is {usage} which is not valid for GenerateDataKey.")
}

/// What the metadata block an AWS error carries states about the refusal, with the per-request
/// id it ends on left out: a `Request ID` is the one part of it that differs per call.
const METADATA_HEAD: &str =
    " (Service: AWSKMS; Status Code: 400; Error Code: InvalidKeyUsageException; Request ID: ";

/// How that block ends.
const METADATA_TAIL: &str = "; Proxy: null)";

/// One row: a key KMS creates, and whether a send under it is served.
struct Row {
    /// What the row is about, for the assertion messages.
    case: &'static str,
    /// The `KeyUsage` the key is created with.
    usage: &'static str,
    /// The `KeySpec` it is created with.
    spec: &'static str,
    /// Whether a send to a queue on that key is served.
    served: bool,
}
/// Every row of the table.
const ROWS: &[Row] = &[
    Row {
        case: "a symmetric encryption key, which seals a data key",
        usage: "ENCRYPT_DECRYPT",
        spec: "SYMMETRIC_DEFAULT",
        served: true,
    },
    Row {
        case: "an RSA key that signs rather than encrypts",
        usage: "SIGN_VERIFY",
        spec: "RSA_2048",
        served: false,
    },
    Row {
        case: "an elliptic-curve key that signs rather than encrypts",
        usage: "SIGN_VERIFY",
        spec: "ECC_NIST_P256",
        served: false,
    },
    Row {
        case: "an asymmetric key whose usage IS encrypt-decrypt",
        usage: "ENCRYPT_DECRYPT",
        spec: "RSA_4096",
        served: false,
    },
];

/// The operations the refusal is driven through: both calls that generate a data key for the
/// messages they deliver.
const OPERATIONS: &[&str] = &["SendMessage", "SendMessageBatch"];

/// The request `operation` takes for the queue at `url`.
fn send_request(operation: &str, url: &str) -> Value {
    match operation {
        "SendMessageBatch" => json!({
            "QueueUrl": url,
            "Entries": [{"Id": "only", "MessageBody": "sealed under the queue's key"}],
        }),
        _ => json!({"QueueUrl": url, "MessageBody": "sealed under the queue's key"}),
    }
}

/// A send to a queue whose key cannot generate a data key is refused with KMS's own sentence,
/// whichever asymmetric key the queue is on and whichever send carries the message.
#[tokio::test]
async fn a_key_that_cannot_seal_a_data_key_refuses_the_send_in_kms_own_words() {
    let (router, _engine) = emulator_with_kms();

    for (index, row) in ROWS.iter().enumerate() {
        let key = create_key(&router, row.usage, row.spec).await;
        for operation in OPERATIONS.iter().copied() {
            let name = format!("key-usage-{index}-{operation}");
            let url = create_queue_on(&router, &name, &key).await;
            let (status, answer) = send(&router, operation, &url).await;
            if row.served {
                assert_eq!(
                    status, 200,
                    "case {} through {operation}: expected the send to be served, got {status} \
                     with {answer}",
                    row.case
                );
                continue;
            }
            assert_eq!(
                (status, error_code(&answer).as_str()),
                RELAYED_AS,
                "case {} through {operation}: expected the relayed KMS refusal, got {status} \
                 with {answer}",
                row.case
            );
            let message = message_of(&answer);
            // WHICH sentence: the usage is judged before the material, as KMS's own
            // `GenerateDataKey` judges them.
            let sentence = match row.usage == "ENCRYPT_DECRYPT" {
                true => CANNOT_GENERATE.to_string(),
                false => wrong_usage(&key, row.usage),
            };
            let head = format!("{sentence}{METADATA_HEAD}");
            assert!(
                message.starts_with(&head) && message.ends_with(METADATA_TAIL),
                "case {} through {operation}: expected {head:?} … {METADATA_TAIL:?}, got \
                 {message:?}",
                row.case
            );
            // The MATERIAL sentence states the rule and names no key: the caller named the key
            // in its own request. The USAGE sentence names it, because which key carries that
            // usage is what the caller has to go and look at.
            assert_eq!(
                message.contains(&key),
                row.usage != "ENCRYPT_DECRYPT",
                "case {} through {operation}: the relayed sentence names the key only where \
                 KMS's own does, got {message:?}",
                row.case
            );
        }
    }
}

/// The refusal is the KEY's, not the queue's: a queue moved from a usable key onto one that
/// cannot seal a data key starts refusing, and moving it back lets the same send through.
#[tokio::test]
async fn the_refusal_follows_the_key_the_queue_is_on() {
    let (router, _engine) = emulator_with_kms();
    let usable = create_key(&router, "ENCRYPT_DECRYPT", "SYMMETRIC_DEFAULT").await;
    let signing = create_key(&router, "SIGN_VERIFY", "RSA_2048").await;
    let url = create_queue_on(&router, "key-usage-rekeyed", &usable).await;

    let (status, answer) = send(&router, "SendMessage", &url).await;
    assert_eq!(
        status, 200,
        "case the usable key: expected the send to be served, got {status} with {answer}"
    );

    rekey(&router, &url, &signing).await;
    let (status, answer) = send(&router, "SendMessage", &url).await;
    assert_eq!(
        (status, error_code(&answer).as_str()),
        RELAYED_AS,
        "case after the rekey: expected the relayed KMS refusal, got {status} with {answer}"
    );
    assert!(
        message_of(&answer).starts_with(&wrong_usage(&signing, "SIGN_VERIFY")),
        "case after the rekey: expected KMS's own sentence for that key's usage, got {}",
        message_of(&answer)
    );

    rekey(&router, &url, &usable).await;
    let (status, answer) = send(&router, "SendMessage", &url).await;
    assert_eq!(
        status, 200,
        "case back on the usable key: expected the send to be served, got {status} with {answer}"
    );
}

/// The refusal is the GENERATING call's: a message sealed under a key that could seal it stays
/// receivable after the queue is moved onto a key no data key can be generated under, because a
/// receive opens the data key the MESSAGE carries rather than making a new one.
#[tokio::test]
async fn a_message_sealed_under_a_usable_key_stays_receivable_after_a_rekey() {
    // (case, the key the queue is moved onto)
    let rows: &[(&str, &str, &str)] = &[
        ("an RSA key that signs rather than encrypts", "SIGN_VERIFY", "RSA_2048"),
        ("an asymmetric key whose usage is encrypt-decrypt", "ENCRYPT_DECRYPT", "RSA_4096"),
        (
            "an elliptic-curve key that signs rather than encrypts",
            "SIGN_VERIFY",
            "ECC_NIST_P256",
        ),
    ];

    for (index, (case, usage, spec)) in rows.iter().enumerate() {
        let (router, _engine) = emulator_with_kms();
        let usable = create_key(&router, "ENCRYPT_DECRYPT", "SYMMETRIC_DEFAULT").await;
        let swapped_to = create_key(&router, usage, spec).await;
        let url = create_queue_on(&router, &format!("key-swap-{index}"), &usable).await;

        let (status, answer) = send(&router, "SendMessage", &url).await;
        assert_eq!(
            status, 200,
            "case {case}: expected the send under the usable key to be served, got {status} \
             with {answer}"
        );

        rekey(&router, &url, &swapped_to).await;

        // The message the old key sealed is still handed over: the data key it carries names
        // the key it was sealed under.
        let received = ok(
            &router,
            "ReceiveMessage",
            json!({"QueueUrl": &url, "MaxNumberOfMessages": 10}),
        )
        .await;
        let bodies: Vec<String> = received["Messages"]
            .as_array()
            .map(|messages| {
                messages
                    .iter()
                    .filter_map(|message| message["Body"].as_str())
                    .map(ToString::to_string)
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            bodies,
            vec!["sealed under the queue's key".to_string()],
            "case {case}: expected the message sealed under the old key, got {received}"
        );

        // And the send that WOULD need a new data key is refused all the same.
        let (status, answer) = send(&router, "SendMessage", &url).await;
        assert_eq!(
            (status, error_code(&answer).as_str()),
            RELAYED_AS,
            "case {case}: expected a send under the swapped key to be refused, got {status} \
             with {answer}"
        );
    }
}

/// The metadata block states the id of the request that was REFUSED, which is the id this
/// answer reports in its own envelope: a caller correlating the sentence with the call it made
/// reads one id, not two.
#[tokio::test]
async fn the_relayed_sentence_names_the_request_the_answer_names() {
    let (router, _engine) = emulator_with_kms();
    let signing = create_key(&router, "SIGN_VERIFY", "RSA_2048").await;

    // Two refusals, so the row shows the id is the REQUEST's and not one fixed value.
    let mut seen: Vec<String> = Vec::new();
    for index in 0..2 {
        let url = create_queue_on(&router, &format!("key-usage-id-{index}"), &signing).await;
        let (status, headers, answer) = call_with_headers(
            &router,
            "SendMessage",
            &send_request("SendMessage", &url),
        )
        .await;
        assert_eq!(
            (status, error_code(&answer).as_str()),
            RELAYED_AS,
            "case the refusal #{index}: expected the relayed KMS refusal, got {status} with \
             {answer}"
        );
        let reported = header_of(&headers, "x-amzn-requestid").unwrap_or_else(|| {
            panic!("case the refusal #{index}: the answer must name its own request")
        });
        let message = message_of(&answer);
        assert!(
            message.contains(&format!("Request ID: {reported};")),
            "case the refusal #{index}: expected the sentence to state the request id \
             {reported:?} the answer reports, got {message:?}"
        );
        assert!(
            !seen.contains(&reported),
            "case the refusal #{index}: every request is named by an id of its own, and \
             {reported:?} was already answered"
        );
        seen.push(reported);
    }
}

/// Create a key of `usage` and `spec` in KMS, and answer its ARN.
async fn create_key(router: &MultiServiceRouter, usage: &str, spec: &str) -> String {
    let created = kms_ok(
        router,
        "CreateKey",
        json!({"KeyUsage": usage, "KeySpec": spec}),
    )
    .await;
    created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case creating a {usage} {spec} key: no Arn in {created}"))
        .to_string()
}

/// Create a queue called `name` on the key `key_arn`, and answer its url.
async fn create_queue_on(router: &MultiServiceRouter, name: &str, key_arn: &str) -> String {
    let created = ok(
        router,
        "CreateQueue",
        json!({"QueueName": name, "Attributes": {"KmsMasterKeyId": key_arn}}),
    )
    .await;
    created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case creating {name}: no QueueUrl in {created}"))
        .to_string()
}

/// Move the queue at `url` onto the key `key_arn`.
async fn rekey(router: &MultiServiceRouter, url: &str, key_arn: &str) {
    let _ = ok(
        router,
        "SetQueueAttributes",
        json!({"QueueUrl": url, "Attributes": {"KmsMasterKeyId": key_arn}}),
    )
    .await;
}

/// Send one message to the queue at `url` through `operation`.
async fn send(router: &MultiServiceRouter, operation: &str, url: &str) -> (u16, Value) {
    call(router, operation, &send_request(operation, url)).await
}
