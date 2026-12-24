// SPDX-License-Identifier: CC0-1.0

//! The secret ARN a transfer location's read reports, against the constraint the model
//! states for it, driven end to end over HTTP.
//!
//! RULE: a credential DataSync holds for a location — whichever member of that kind of
//! location's create carries it — is kept in a Secrets Manager secret, and the read of
//! that location reports where it is through exactly one of the three secret members
//! (`ManagedSecretConfig`, `CmkSecretConfig`, `CustomSecretConfig`), whose `SecretArn`
//! satisfies the constraint the model states for the `SecretArn` shape and is the handle
//! the location persisted: the same on every read, and no other location's. A location
//! that holds no credential of DataSync's reports none of the three.
//!
//! The constraint is READ FROM the model snapshot this crate is generated from rather
//! than restated here, so the assertion is the service's own contract for that member and
//! not a copy of it.
//!
//! The rows span what the rule generalises over: every kind of location that holds a
//! credential (Azure Blob Storage's shared access signature, an object storage system's
//! secret key, an SMB file server's password and its Kerberos key table, an HDFS
//! cluster's key table), each of the three ways that credential can be kept (a secret
//! DataSync manages under the Amazon Web Services-managed key, one it manages under the
//! caller's own KMS key, and one the caller manages), and — for each kind — a location
//! whose request carries no credential at all.
//!
//! Every case goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: FmrsService.<Operation>` and an `awsJson1_1` body, dispatched by the
//! multi-service router. Nothing reaches into the state struct, so a response that is not
//! computed from persisted state cannot pass.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request in this suite signs for.
const SIGNED_REGION: &str = "us-west-2";

/// The published model snapshot this crate is generated from, embedded at compile time so
/// the constraint asserted below is the modelled one.
const SNAPSHOT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-datasync-fmrsservice.json"
));

/// The shape every secret member of every location read targets.
const SECRET_ARN_SHAPE: &str = "com.amazonaws.datasync#SecretArn";

/// A shared access signature token, shaped like the one `AzureBlobSasConfiguration$Token`
/// documents.
const SAS_TOKEN: &str =
    "sp=r&st=2026-01-01T00:00:00Z&se=2026-01-02T00:00:00Z&sv=2021-06-08&sr=c&sig=ZXhhbXBsZQ%3D%3D";

/// A base64 Kerberos key table, as `KerberosKeytabFile` carries one on the wire.
const KERBEROS_KEYTAB: &str = "a2V5dGFiCg==";

/// A base64 `krb5.conf`, which a Kerberos create names beside the key table.
const KERBEROS_KRB5_CONF: &str = "W2xpYmRlZmF1bHRzXQo=";

/// A customer-managed KMS key, as the modelled `KmsKeyArn` member spells one.
const KMS_KEY_ARN: &str =
    "arn:aws:kms:us-west-2:000000000000:key/1234abcd-12ab-34cd-56ef-1234567890ab";

/// A secret the CALLER manages, named by a request that keeps its credential there.
const CUSTOMER_SECRET_ARN: &str =
    "arn:aws:secretsmanager:us-west-2:000000000000:secret:transfer-credentials-AbCdEf";

/// The role that caller's secret is read through, as `CustomSecretConfig` names one.
const SECRET_ACCESS_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/datasync-secret-reader";

/// A router with just this service mounted on a fresh engine.
fn service() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router
        .register_service(service_com_amazonaws_datasync_fmrsservice::EmulatedService::new(engine));
    router
}

/// One `awsJson1_1` call, returning the HTTP status and the parsed response body.
async fn call(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("FmrsService.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDDATASYNCTEST/20260101/{SIGNED_REGION}\
                 /datasync/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    (status, parsed)
}

/// A call that must succeed, returning its body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: Value, case: &str) -> Value {
    let (status, parsed) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200, got {status} with {parsed}"
    );
    parsed
}

/// A required string member of a response body.
fn string(body: &Value, member: &str, case: &str) -> String {
    body[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string {member}, got {body}"))
        .to_string()
}

/// The ARN of one agent this account has activated, for the creates that require one
/// (`CreateLocationSmb$AgentArns` and `CreateLocationHdfs$AgentArns` are both
/// `required`, `len 1..8`).
async fn given_agent(router: &MultiServiceRouter) -> String {
    let case = "activating the suite's agent";
    let activated = ok(
        router,
        "CreateAgent",
        json!({ "ActivationKey": "AAAAA-11111-BBBBB-22222-CCCCC" }),
        case,
    )
    .await;
    string(&activated, "AgentArn", case)
}

/// The constraint the model states for the shape every secret member targets: the
/// `@pattern` its value must match and the `@length` bounds it must sit inside.
struct ModelledSecretArn {
    pattern: ::regex::Regex,
    min: usize,
    max: usize,
}

impl ModelledSecretArn {
    /// Read the constraint out of the model snapshot.
    fn from_snapshot() -> Self {
        let model: Value = serde_json::from_str(SNAPSHOT).expect("the model document is JSON");
        let traits = &model["shapes"][SECRET_ARN_SHAPE]["traits"];
        let pattern = traits["smithy.api#pattern"]
            .as_str()
            .unwrap_or_else(|| panic!("the model states a pattern for {SECRET_ARN_SHAPE}"));
        let length = &traits["smithy.api#length"];
        Self {
            pattern: ::regex::Regex::new(pattern)
                .unwrap_or_else(|error| panic!("the modelled pattern compiles: {error}")),
            min: usize::try_from(length["min"].as_u64().unwrap_or(0)).unwrap_or(0),
            max: usize::try_from(length["max"].as_u64().unwrap_or(u64::MAX)).unwrap_or(usize::MAX),
        }
    }

    /// Assert `arn` is a value this member may carry.
    fn assert_satisfied_by(&self, arn: &str, case: &str) {
        assert!(
            self.pattern.is_match(arn),
            "case {case:?}: expected a SecretArn matching the modelled pattern {:?}, got {arn:?}",
            self.pattern.as_str()
        );
        assert!(
            (self.min..=self.max).contains(&arn.chars().count()),
            "case {case:?}: expected a SecretArn of {}..{} characters, got {} in {arn:?}",
            self.min,
            self.max,
            arn.chars().count()
        );
    }
}

/// One location this suite creates: how it is created and read, and which secret member —
/// if any — the read must report its credential under.
struct Row {
    case: &'static str,
    create: &'static str,
    describe: &'static str,
    /// The create's members, beside the agents the kind requires.
    request: Value,
    /// Whether the create names agents, which SMB and HDFS require and the other two
    /// kinds admit.
    needs_agent: bool,
    /// The one secret member the read reports, or `None` for a location that holds no
    /// credential of DataSync's at all.
    member: Option<&'static str>,
    /// Whether the reported ARN is one this emulator minted for the location, rather than
    /// the caller's own secret echoed back: only a minted one is the location's own
    /// handle, so only those are checked for being unique per location.
    minted: bool,
}

/// The rows: every kind of location that holds a credential, in each of the three ways it
/// can be kept, beside the same kind carrying no credential at all.
fn rows() -> Vec<Row> {
    let cmk = json!({ "KmsKeyArn": KMS_KEY_ARN });
    let custom = json!({
        "SecretArn": CUSTOMER_SECRET_ARN,
        "SecretAccessRoleArn": SECRET_ACCESS_ROLE_ARN,
    });
    vec![
        Row {
            case: "an Azure Blob shared access signature DataSync manages",
            create: "CreateLocationAzureBlob",
            describe: "DescribeLocationAzureBlob",
            request: json!({
                "ContainerUrl": "https://conformance.blob.core.windows.net/managed",
                "AuthenticationType": "SAS",
                "SasConfiguration": { "Token": SAS_TOKEN },
            }),
            needs_agent: false,
            member: Some("ManagedSecretConfig"),
            minted: true,
        },
        Row {
            case: "an Azure Blob signature under the caller's own key",
            create: "CreateLocationAzureBlob",
            describe: "DescribeLocationAzureBlob",
            request: json!({
                "ContainerUrl": "https://conformance.blob.core.windows.net/customer-key",
                "AuthenticationType": "SAS",
                "SasConfiguration": { "Token": SAS_TOKEN },
                "CmkSecretConfig": cmk,
            }),
            needs_agent: false,
            member: Some("CmkSecretConfig"),
            minted: true,
        },
        Row {
            case: "an Azure Blob signature in a secret the caller manages",
            create: "CreateLocationAzureBlob",
            describe: "DescribeLocationAzureBlob",
            request: json!({
                "ContainerUrl": "https://conformance.blob.core.windows.net/customer-secret",
                "AuthenticationType": "SAS",
                "CustomSecretConfig": custom,
            }),
            needs_agent: false,
            member: Some("CustomSecretConfig"),
            minted: false,
        },
        Row {
            case: "an Azure Blob container reached anonymously, which needs no credential",
            create: "CreateLocationAzureBlob",
            describe: "DescribeLocationAzureBlob",
            request: json!({
                "ContainerUrl": "https://conformance.blob.core.windows.net/anonymous",
                "AuthenticationType": "NONE",
            }),
            needs_agent: false,
            member: None,
            minted: false,
        },
        Row {
            case: "an object storage secret key DataSync manages",
            create: "CreateLocationObjectStorage",
            describe: "DescribeLocationObjectStorage",
            request: json!({
                "ServerHostname": "store.example.com",
                "BucketName": "managed-secret",
                "AccessKey": "datasync-user",
                "SecretKey": "s3cr3t",
            }),
            needs_agent: true,
            member: Some("ManagedSecretConfig"),
            minted: true,
        },
        Row {
            case: "an object storage secret key under the caller's own key",
            create: "CreateLocationObjectStorage",
            describe: "DescribeLocationObjectStorage",
            request: json!({
                "ServerHostname": "store.example.com",
                "BucketName": "customer-key",
                "AccessKey": "datasync-user",
                "SecretKey": "s3cr3t",
                "CmkSecretConfig": cmk,
            }),
            needs_agent: true,
            member: Some("CmkSecretConfig"),
            minted: true,
        },
        Row {
            case: "an object storage secret key in a secret the caller manages",
            create: "CreateLocationObjectStorage",
            describe: "DescribeLocationObjectStorage",
            request: json!({
                "ServerHostname": "store.example.com",
                "BucketName": "customer-secret",
                "CustomSecretConfig": custom,
            }),
            needs_agent: true,
            member: Some("CustomSecretConfig"),
            minted: false,
        },
        Row {
            case: "an object storage bucket named with no credential at all",
            create: "CreateLocationObjectStorage",
            describe: "DescribeLocationObjectStorage",
            request: json!({
                "ServerHostname": "store.example.com",
                "BucketName": "no-credential",
            }),
            needs_agent: true,
            member: None,
            minted: false,
        },
        Row {
            case: "an SMB password DataSync manages",
            create: "CreateLocationSmb",
            describe: "DescribeLocationSmb",
            request: json!({
                "Subdirectory": "/ntlm",
                "ServerHostname": "fileserver.example.com",
                "User": "transfer",
                "Password": "sh4re",
            }),
            needs_agent: true,
            member: Some("ManagedSecretConfig"),
            minted: true,
        },
        Row {
            case: "an SMB Kerberos key table DataSync manages",
            create: "CreateLocationSmb",
            describe: "DescribeLocationSmb",
            request: json!({
                "Subdirectory": "/kerberos",
                "ServerHostname": "kdc.example.com",
                "AuthenticationType": "KERBEROS",
                "KerberosPrincipal": "HOST/transfer@EXAMPLE.ORG",
                "KerberosKeytab": KERBEROS_KEYTAB,
                "KerberosKrb5Conf": KERBEROS_KRB5_CONF,
            }),
            needs_agent: true,
            member: Some("ManagedSecretConfig"),
            minted: true,
        },
        Row {
            case: "an SMB password in a secret the caller manages",
            create: "CreateLocationSmb",
            describe: "DescribeLocationSmb",
            request: json!({
                "Subdirectory": "/customer-secret",
                "ServerHostname": "fileserver.example.com",
                "User": "transfer",
                "CustomSecretConfig": custom,
            }),
            needs_agent: true,
            member: Some("CustomSecretConfig"),
            minted: false,
        },
        Row {
            case: "an SMB share whose request carries no credential",
            create: "CreateLocationSmb",
            describe: "DescribeLocationSmb",
            request: json!({
                "Subdirectory": "/no-credential",
                "ServerHostname": "fileserver.example.com",
                "User": "transfer",
            }),
            needs_agent: true,
            member: None,
            minted: false,
        },
        Row {
            case: "an HDFS Kerberos key table DataSync manages",
            create: "CreateLocationHdfs",
            describe: "DescribeLocationHdfs",
            request: json!({
                "NameNodes": [{ "Hostname": "namenode.example.com", "Port": 8020 }],
                "AuthenticationType": "KERBEROS",
                "KerberosPrincipal": "hdfs/namenode@EXAMPLE.ORG",
                "KerberosKeytab": KERBEROS_KEYTAB,
                "KerberosKrb5Conf": KERBEROS_KRB5_CONF,
            }),
            needs_agent: true,
            member: Some("ManagedSecretConfig"),
            minted: true,
        },
        Row {
            case: "an HDFS key table under the caller's own key",
            create: "CreateLocationHdfs",
            describe: "DescribeLocationHdfs",
            request: json!({
                "NameNodes": [{ "Hostname": "namenode.example.com", "Port": 8020 }],
                "AuthenticationType": "KERBEROS",
                "KerberosPrincipal": "hdfs/namenode@EXAMPLE.ORG",
                "KerberosKeytab": KERBEROS_KEYTAB,
                "KerberosKrb5Conf": KERBEROS_KRB5_CONF,
                "CmkSecretConfig": cmk,
            }),
            needs_agent: true,
            member: Some("CmkSecretConfig"),
            minted: true,
        },
        Row {
            case: "an HDFS cluster identified by its operating-system user, with no credential",
            create: "CreateLocationHdfs",
            describe: "DescribeLocationHdfs",
            request: json!({
                "NameNodes": [{ "Hostname": "namenode.example.com", "Port": 8020 }],
                "AuthenticationType": "SIMPLE",
                "SimpleUser": "hadoop",
            }),
            needs_agent: true,
            member: None,
            minted: false,
        },
    ]
}

/// RULE: the read of a location that holds a credential reports where that credential is
/// through exactly one of the three secret members, whose `SecretArn` satisfies the
/// constraint the model states for it and is the location's own persisted handle — the
/// same on every read, and no other location's — while a location holding no credential
/// of DataSync's reports none of the three.
#[tokio::test]
async fn every_reported_secret_arn_satisfies_the_modelled_constraint() {
    let modelled = ModelledSecretArn::from_snapshot();
    let router = service();
    let agent = given_agent(&router).await;
    // Every secret ARN this emulator minted: one secret belongs to one location, so no
    // two locations may report the same minted handle.
    let mut minted: Vec<String> = Vec::new();

    for row in rows() {
        let case = row.case;
        let mut request = row.request.clone();
        if row.needs_agent {
            request["AgentArns"] = json!([agent.clone()]);
        }
        let created = ok(&router, row.create, request, case).await;
        let location_arn = string(&created, "LocationArn", case);

        let read = json!({ "LocationArn": &location_arn });
        let described = ok(&router, row.describe, read.clone(), case).await;

        // Exactly one of the three members describes where the credential is, so the
        // other two are absent — and a location holding none of DataSync's credentials
        // reports all three absent.
        for member in ["ManagedSecretConfig", "CmkSecretConfig", "CustomSecretConfig"] {
            let reported = !described[member].is_null();
            let expected = row.member == Some(member);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {member} {}, got {described}",
                if expected { "reported" } else { "absent" }
            );
        }

        let Some(member) = row.member else {
            continue;
        };
        let secret_arn = string(&described[member], "SecretArn", case);
        modelled.assert_satisfied_by(&secret_arn, case);

        // The handle is the location's own: a second read of the same location reports
        // it unchanged, and nothing else reports it.
        let read_again = ok(&router, row.describe, read, case).await;
        assert_eq!(
            string(&read_again[member], "SecretArn", case),
            secret_arn,
            "case {case:?}: expected the same SecretArn on every read, got {read_again}"
        );
        if row.minted {
            assert!(
                !minted.contains(&secret_arn),
                "case {case:?}: every location holds a secret of its own, got {secret_arn:?} \
                 again"
            );
            minted.push(secret_arn.clone());
        }

        // And the credential itself never comes back — it is in the secret, and what the
        // read reports is where that secret is.
        let body = described.to_string();
        for credential in [SAS_TOKEN, KERBEROS_KEYTAB, "s3cr3t", "sh4re"] {
            assert!(
                !body.contains(credential),
                "case {case:?}: the credential must not be reported at all, got {described}"
            );
        }
    }

    assert!(
        minted.len() >= 2,
        "the suite must exercise more than one minted secret, got {minted:?}"
    );
}
