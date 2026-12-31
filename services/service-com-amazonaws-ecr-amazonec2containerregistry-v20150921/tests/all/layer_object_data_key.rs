// SPDX-License-Identifier: CC0-1.0

//! The data key each object pushed into a KMS-encrypted repository is wrapped under, and the
//! record of the call that drew it.
//!
//! RULE: a repository whose `encryptionConfiguration` names a KMS encryption type has its
//! contents encrypted under the key that configuration reports, as envelope encryption — so
//! the registry asks THAT key for a data key for each distinct object it stores for the
//! repository, under the repository's own ARN as the encryption context (`aws:ecr:arn`,
//! the entry the grant on such a key is constrained by), and the account's event history
//! records the call as one `kms.amazonaws.com` call this service made FOR the caller
//! (`userIdentity.invokedBy` naming Amazon ECR), carrying no key material. An object the
//! repository already holds is no new object and draws none, and a repository encrypted with
//! an Amazon S3-managed key is under no KMS key of the account's and draws nothing at all.
//!
//! The rows span what the rule generalises over rather than the one push that motivated it:
//! how many distinct objects a repository stores, how the configuration names its key (by
//! ARN, by key id, and naming none at all, which is the account's managed key for this
//! service), both KMS encryption types against the S3-managed control, a repeated push of the
//! same object, and layers of different sizes. Each row that names a key of its own names a
//! DIFFERENT key, so the records on one key are the records of one repository's objects and
//! of no other's.
//!
//! KMS is mounted beside this service over ONE engine, as `core/router/src/lib.rs` mounts
//! them: the data key is drawn from the key service's own key record, so a row's key is a key
//! that service really holds rather than an ARN this suite wrote. No row writes a key id, a
//! key ARN or an event id: every one of those is generated per run and is read back from what
//! a service answered.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ecr_amazonec2containerregistry_v20150921 as ecr;

/// The Region every call below is signed for: a registry is one account's in one Region, and
/// ECR requires the key to be in the repository's own Region, so it is where the key lives and
/// where every record is filed.
const REGION: &str = "eu-west-1";

/// The access key id every call below is signed with — the credential whose identity the
/// record of a call this service made for that caller must name.
const CALLER_ACCESS_KEY_ID: &str = "AKIDLAYERDATAKEY";

/// The `X-Amz-Target` prefix Amazon ECR routes on.
const ECR_TARGET_PREFIX: &str = "AmazonEC2ContainerRegistry_V20150921";

/// The `X-Amz-Target` prefix KMS routes on (its service shape is `TrentService`).
const KMS_TARGET_PREFIX: &str = "TrentService";

/// The `eventSource` a record of a KMS call carries, whoever made the call. Spelled out here
/// rather than imported, so a service that words it differently fails this suite.
const KMS_EVENT_SOURCE: &str = "kms.amazonaws.com";

/// The service that made the call, as the record's `userIdentity.invokedBy` names it.
const ECR_EVENT_SOURCE: &str = "ecr.amazonaws.com";

/// The KMS operation that draws and wraps a data key.
const GENERATE_DATA_KEY: &str = "GenerateDataKey";

/// The encryption-context key the encrypted repository's ARN is named under, which is what
/// confines a data key — and the record of the call that drew it — to one repository.
const REPOSITORY_ENCRYPTION_CONTEXT_KEY: &str = "aws:ecr:arn";

/// The encryption-context key the OBJECT a data key was drawn for is named under: the object
/// being encrypted at rest, which is what tells one object's data key from another's on the
/// same key. Spelled out here rather than imported, so a service that names the object
/// differently fails this suite.
const OBJECT_ENCRYPTION_CONTEXT_KEY: &str = "aws:s3:arn";

/// How the object of the registry `registry_id` addressed by `digest` is named in `region`:
/// the object of the layer bucket Amazon ECR keeps a registry's layers in
/// (`arn:aws:s3:::prod-<region>-starport-layer-bucket/*`, the bucket AWS names in the Amazon
/// S3 gateway-endpoint policy it publishes for pulling from Amazon ECR), beneath the registry
/// that owns it. Composed here rather than imported, for the same reason.
fn object_arn(region: &str, registry_id: &str, digest: &str) -> String {
    format!("arn:aws:s3:::prod-{region}-starport-layer-bucket/{registry_id}/{digest}")
}

/// The data key spec a symmetric encryption KMS key wraps for a 256-bit data key
/// (`GenerateDataKeyRequest$KeySpec`'s own value set is `AES_128 | AES_256`).
const DATA_KEY_SPEC: &str = "AES_256";

/// The resource type a record of a call on a KMS key names it by.
const KMS_KEY_RESOURCE_TYPE: &str = "AWS::KMS::Key";

/// Amazon ECR and KMS over ONE shared engine, plus that engine, so a row reads the registry's
/// own stored record of what it pushed.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signing is not the subject here, so requests are unauthenticated; the credential scope
    // is still carried, because it is what routes the request, names the Region it was served
    // in and names the identity its record carries.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(ecr::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// One awsJson1_1 call to `signing_name`, signed for [`REGION`] with [`CALLER_ACCESS_KEY_ID`]:
/// its status and its body.
async fn call(
    router: &MultiServiceRouter,
    signing_name: &str,
    target_prefix: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential={CALLER_ACCESS_KEY_ID}/20260101/{REGION}/{signing_name}/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        )
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, body)
}

/// One Amazon ECR call that must be served.
async fn ecr_ok(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, answered) = call(router, "ecr", ECR_TARGET_PREFIX, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Amazon ECR {operation} must be served, got {status} with {answered}"
    );
    answered
}

/// One KMS call that must be served.
async fn kms_ok(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, answered) = call(router, "kms", KMS_TARGET_PREFIX, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: KMS {operation} must be served, got {status} with {answered}"
    );
    answered
}

/// A member of `value` as a string, or `"<unset>"` when it is absent — so an assertion reports
/// the missing member rather than panicking on it.
fn member(value: &Value, name: &str) -> String {
    value
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or("<unset>")
        .to_string()
}

/// `len` layer bytes that depend on `seed`: a deterministic spread over the whole byte range,
/// so a layer carries `0x00` and `0xff` like real compressed content and two layers of one row
/// do not carry the same bytes.
fn layer_bytes(seed: usize, len: usize) -> Vec<u8> {
    (0..len)
        .map(|index| u8::try_from((index * 31 + seed * 97 + 13) % 256).unwrap_or_default())
        .collect()
}

/// The content digest of `bytes`, computed here independently of the crate's own helper: the
/// `sha256:<hex>` form a registry addresses content by.
fn content_digest(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("sha256:{}", hex::encode(Sha256::digest(bytes)))
}

/// Push `bytes` into `repository` as one layer, the way a push client does — open the upload,
/// stream its one part, close it — and answer the digest the registry addresses it by together
/// with whether the completion REGISTERED a new object (a layer the repository already holds is
/// refused `LayerAlreadyExistsException`, which is the push of no new object).
async fn push_layer(
    router: &MultiServiceRouter,
    case: &str,
    repository: &str,
    bytes: &[u8],
) -> (String, bool) {
    let opened = ecr_ok(
        router,
        case,
        "InitiateLayerUpload",
        &json!({"repositoryName": repository}),
    )
    .await;
    let upload_id = member(&opened, "uploadId");
    let last = i64::try_from(bytes.len()).expect("a test layer fits in an i64") - 1;
    ecr_ok(
        router,
        case,
        "UploadLayerPart",
        &json!({
            "repositoryName": repository,
            "uploadId": upload_id,
            "partFirstByte": 0,
            "partLastByte": last,
            "layerPartBlob": aws_smithy_types::base64::encode(bytes),
        }),
    )
    .await;
    let digest = content_digest(bytes);
    let (status, answered) = call(
        router,
        "ecr",
        ECR_TARGET_PREFIX,
        "CompleteLayerUpload",
        &json!({
            "repositoryName": repository,
            "uploadId": upload_id,
            "layerDigests": [digest.clone()],
        }),
    )
    .await;
    if status == 200 {
        return (digest, true);
    }
    assert_eq!(
        answered["__type"].as_str().unwrap_or_default(),
        "LayerAlreadyExistsException",
        "case {case:?}: a completion is either served or refused as a layer already held, got \
         {status} with {answered}"
    );
    (digest, false)
}

/// Every record of the account's management-event log, as the document CloudTrail reports in
/// an event's `CloudTrailEvent` — the very documents `LookupEvents` serves.
fn recorded_events(engine: &Arc<engine::InMemoryEngine>) -> Vec<Value> {
    let log = service_common::on_behalf_of_calls::management_event_log(&**engine)
        .expect("the shared engine carries the account's event history");
    let held = log.lock();
    held.iter()
        .map(service_common::management_events::ManagementEvent::to_cloudtrail_event_json)
        .collect()
}

/// The `GenerateDataKey` records on the key `key_arn` — the lookup a key owner makes: by the
/// operation, and by the key the record names in its `Resources`.
fn data_key_records(engine: &Arc<engine::InMemoryEngine>, key_arn: &str) -> Vec<Value> {
    recorded_events(engine)
        .into_iter()
        .filter(|event| {
            event["eventSource"] == json!(KMS_EVENT_SOURCE)
                && event["eventName"] == json!(GENERATE_DATA_KEY)
                && event["resources"].as_array().is_some_and(|resources| {
                    resources
                        .iter()
                        .any(|resource| resource["ARN"] == json!(key_arn))
                })
        })
        .collect()
}

/// The repository ARN each record of `records` was made for, read off the encryption context
/// the call carried.
fn repositories_named(records: &[Value]) -> Vec<String> {
    context_values(records, REPOSITORY_ENCRYPTION_CONTEXT_KEY)
}

/// The objects `records` name, in the order the records were written.
fn objects_named(records: &[Value]) -> Vec<String> {
    context_values(records, OBJECT_ENCRYPTION_CONTEXT_KEY)
}

/// The value each record of `records` carried under the encryption-context entry `entry`.
fn context_values(records: &[Value], entry: &str) -> Vec<String> {
    records
        .iter()
        .map(|record| {
            record["requestParameters"]["encryptionContext"][entry]
                .as_str()
                .unwrap_or("<unset>")
                .to_string()
        })
        .collect()
}

/// The data key the registry KEPT for the object `digest` of `repository`, as its own store
/// holds it: the key it was drawn from, the repository and the object it was drawn for, and
/// how many bytes the sealed copy carries. `None` when the repository kept none for that
/// object.
fn kept_data_key(
    engine: &Arc<engine::InMemoryEngine>,
    repository: &str,
    digest: &str,
) -> Option<(String, String, String, usize)> {
    let state = ecr::state::service_state(&**engine).expect("the ecr store is reachable");
    let held = state.lock();
    let repo = held
        .repository(REGION, repository)
        .expect("the repository the row created is held by this registry");
    repo.object_data_keys.get(digest).map(|key| {
        (
            key.key_arn.clone(),
            key.repository_arn.clone(),
            key.object_id.clone(),
            key.sealed_len(),
        )
    })
}

/// How a row's `encryptionConfiguration` names the key the repository's contents are encrypted
/// under.
enum NamedKey {
    /// By the key's own ARN.
    ByArn,
    /// By the key id alone — "the alias, key ID, or full ARN of the KMS key can be specified".
    ByKeyId,
    /// Not at all: "if no key is specified, the default Amazon Web Services managed KMS key for
    /// Amazon ECR will be used", so the repository reports THAT key and its objects are drawn
    /// from it.
    TheAccountsManagedKey,
    /// The repository is encrypted with an Amazon S3-managed key, which is no KMS key of the
    /// account's.
    NoKmsKey,
}

/// One row: a repository, how its encryption names a key, and the layers pushed into it.
struct Pushed {
    /// What this row is, for the assertion messages.
    case: &'static str,
    /// The repository the row creates.
    repository: &'static str,
    /// Its `encryptionConfiguration.encryptionType`.
    encryption_type: &'static str,
    /// How the configuration names the key.
    names_the_key: NamedKey,
    /// The layers the row pushes, as `(seed, byte count)` — a repeated pair is the same object
    /// pushed twice.
    layers: &'static [(usize, usize)],
    /// How many DISTINCT objects those pushes store. Each one draws a data key where the
    /// repository is encrypted under a KMS key, and none where it is not.
    distinct_objects: usize,
}

/// RULE: every distinct object stored into a repository encrypted under a KMS key is wrapped
/// under a data key drawn from THAT repository's key, under the repository's own ARN as the
/// encryption context, and the account's event history records that `GenerateDataKey` as a
/// call Amazon ECR made for the caller; a repository under no KMS key of the account's draws
/// none.
#[tokio::test]
async fn every_stored_object_draws_a_data_key_from_its_own_repositorys_key() {
    let rows = [
        Pushed {
            case: "KMS encryption naming the account's key, two distinct objects",
            repository: "cmk-two-objects",
            encryption_type: "KMS",
            names_the_key: NamedKey::ByArn,
            layers: &[(1, 19), (2, 4_096)],
            distinct_objects: 2,
        },
        Pushed {
            case: "KMS encryption naming the account's key by its alias, one object",
            repository: "cmk-by-alias-one-object",
            encryption_type: "KMS",
            names_the_key: NamedKey::ByArn,
            layers: &[(3, 512)],
            distinct_objects: 1,
        },
        Pushed {
            case: "KMS encryption naming the key by its key id, the same object twice",
            repository: "cmk-by-key-id",
            encryption_type: "KMS",
            names_the_key: NamedKey::ByKeyId,
            layers: &[(4, 64), (4, 64)],
            distinct_objects: 1,
        },
        Pushed {
            case: "KMS encryption naming no key, which is the account's managed key",
            repository: "managed-key-object",
            encryption_type: "KMS",
            names_the_key: NamedKey::TheAccountsManagedKey,
            layers: &[(5, 128)],
            distinct_objects: 1,
        },
        Pushed {
            case: "S3-managed encryption, which is under no KMS key of the account's",
            repository: "aes256-objects",
            encryption_type: "AES256",
            names_the_key: NamedKey::NoKmsKey,
            layers: &[(6, 77), (7, 78)],
            // Two objects are stored; neither draws a data key, because the repository is
            // under no KMS key of the account's.
            distinct_objects: 2,
        },
    ];

    let (router, engine) = emulator();
    for row in &rows {
        let case = row.case;

        // The key this row names, made through KMS's own wire, so the row names a key that
        // service really holds. A key of its own per row is what makes the records on one key
        // the records of ONE repository's objects.
        let mut configuration = json!({"encryptionType": row.encryption_type});
        match row.names_the_key {
            NamedKey::ByArn | NamedKey::ByKeyId => {
                let created = kms_ok(&router, case, "CreateKey", &json!({})).await;
                let metadata = &created["KeyMetadata"];
                configuration["kmsKey"] = match row.names_the_key {
                    NamedKey::ByKeyId => json!(member(metadata, "KeyId")),
                    _ => json!(member(metadata, "Arn")),
                };
            }
            NamedKey::TheAccountsManagedKey | NamedKey::NoKmsKey => {}
        }

        let created = ecr_ok(
            &router,
            case,
            "CreateRepository",
            &json!({
                "repositoryName": row.repository,
                "encryptionConfiguration": configuration,
            }),
        )
        .await;
        let repository_arn = member(&created["repository"], "repositoryArn");
        // WHICH key the repository's contents are encrypted under is what the repository
        // itself reports, whichever form the request named: the records below are looked up by
        // that very key.
        let reported_key = created["repository"]["encryptionConfiguration"]
            .get("kmsKey")
            .and_then(Value::as_str)
            .map(str::to_string);

        let mut registered: Vec<String> = Vec::new();
        for (seed, size) in row.layers {
            let bytes = layer_bytes(*seed, *size);
            let (digest, stored) = push_layer(&router, case, row.repository, &bytes).await;
            if stored {
                registered.push(digest);
            }
        }
        assert_eq!(
            registered.len(),
            row.distinct_objects,
            "case {case:?}: expected {} distinct objects to be stored, got {registered:?}",
            row.distinct_objects
        );

        let Some(key_arn) = reported_key else {
            assert!(
                matches!(row.names_the_key, NamedKey::NoKmsKey),
                "case {case:?}: a repository under a KMS encryption type reports the key its \
                 contents are encrypted under, got {created}"
            );
            // The control: no data key was drawn for any object of this repository, so no
            // record of the account's names it.
            let named = repositories_named(
                &recorded_events(&engine)
                    .into_iter()
                    .filter(|event| event["eventName"] == json!(GENERATE_DATA_KEY))
                    .collect::<Vec<Value>>(),
            );
            assert!(
                !named.contains(&repository_arn),
                "case {case:?}: a repository under no KMS key of the account's draws no data \
                 key, yet a record names it; the repositories named are {named:?}"
            );
            for digest in &registered {
                assert_eq!(
                    kept_data_key(&engine, row.repository, digest),
                    None,
                    "case {case:?}: no data key is kept for {digest:?}"
                );
            }
            continue;
        };

        // One data key per distinct object stored, on this repository's own key and on no
        // other.
        let records = data_key_records(&engine, &key_arn);
        assert_eq!(
            records.len(),
            row.distinct_objects,
            "case {case:?}: expected {} GenerateDataKey records on {key_arn}, got {records:?}",
            row.distinct_objects
        );
        assert_eq!(
            repositories_named(&records),
            vec![repository_arn.clone(); row.distinct_objects],
            "case {case:?}: every data key of this key was drawn for this repository and for no \
             other, got {records:?}"
        );
        // One record per object, each naming the object it was drawn for: a key owner reading
        // this key's records sees exactly the objects of this repository.
        let mut named_objects = objects_named(&records);
        named_objects.sort();
        let mut expected_objects: Vec<String> = registered
            .iter()
            .map(|digest| object_arn(REGION, ecr::state::registry_id(), digest))
            .collect();
        expected_objects.sort();
        assert_eq!(
            named_objects, expected_objects,
            "case {case:?}: the records name the objects stored, got {records:?}"
        );

        for record in &records {
            assert_eq!(
                record["userIdentity"]["invokedBy"],
                json!(ECR_EVENT_SOURCE),
                "case {case:?}: the call was made by this service for the caller, got {record}"
            );
            assert_eq!(
                record["userIdentity"]["accessKeyId"],
                json!(CALLER_ACCESS_KEY_ID),
                "case {case:?}: the record names the CALLER's own credential, got {record}"
            );
            assert_eq!(
                record["awsRegion"],
                json!(REGION),
                "case {case:?}: the record is filed in the Region of the call, got {record}"
            );
            assert_eq!(
                record["requestParameters"]["keyId"],
                json!(key_arn),
                "case {case:?}: the call names the key by its own ARN, got {record}"
            );
            assert_eq!(
                record["requestParameters"]["keySpec"],
                json!(DATA_KEY_SPEC),
                "case {case:?}: the call asks for the data key a symmetric encryption key \
                 wraps, got {record}"
            );
            assert_eq!(
                record["resources"],
                json!([{
                    "accountId": ecr::state::registry_id(),
                    "type": KMS_KEY_RESOURCE_TYPE,
                    "ARN": key_arn,
                }]),
                "case {case:?}: the record names the key it was made on, got {record}"
            );
            assert!(
                record["responseElements"].is_null(),
                "case {case:?}: a record of a cryptographic operation carries no key material, \
                 got {record}"
            );
        }

        // And the object really is wrapped: the registry kept the sealed data key for each
        // stored layer, drawn from this repository's key and for this repository.
        for digest in &registered {
            let kept = kept_data_key(&engine, row.repository, digest);
            let Some((kept_key, kept_repository, kept_object, sealed_bytes)) = kept else {
                panic!("case {case:?}: the registry kept no data key for the layer {digest:?}");
            };
            assert_eq!(
                (
                    kept_key.as_str(),
                    kept_repository.as_str(),
                    kept_object.as_str()
                ),
                (
                    key_arn.as_str(),
                    repository_arn.as_str(),
                    object_arn(REGION, ecr::state::registry_id(), digest).as_str()
                ),
                "case {case:?}: the layer {digest:?} is wrapped under this repository's own key, \
                 for this very object, got {kept_key} for {kept_repository}/{kept_object}"
            );
            assert!(
                sealed_bytes > 32,
                "case {case:?}: the sealed copy of a 256-bit data key carries more than its own \
                 32 bytes, got {sealed_bytes}"
            );
        }
    }
}

/// RULE (the same rule, on the other plane a push arrives on): a blob pushed through the
/// registry endpoint is the same stored object as one pushed through the API, so it is wrapped
/// under a data key drawn from the same repository's key, for that very object.
///
/// Only the WRAPPING is asserted here: this plane's requests leave no record in the account's
/// event history at all — a push arriving here is authenticated by a registry credential rather
/// than signed as an API call — so there is no caller identity for a record of the call it made
/// to name.
#[tokio::test]
async fn a_blob_pushed_through_the_registry_endpoint_is_wrapped_under_its_repositorys_key() {
    let case = "a whole blob pushed through the registry endpoint";
    let (router, engine) = emulator();

    let created = kms_ok(&router, case, "CreateKey", &json!({})).await;
    let key_arn = member(&created["KeyMetadata"], "Arn");
    let repository = "registry-plane-object";
    let made = ecr_ok(
        &router,
        case,
        "CreateRepository",
        &json!({
            "repositoryName": repository,
            "encryptionConfiguration": {"encryptionType": "KMS", "kmsKey": key_arn},
        }),
    )
    .await;
    let repository_arn = member(&made["repository"], "repositoryArn");

    // A client that sends both the digest and the bytes in the opening `POST` pushes the whole
    // blob in that one request, which is the shortest form of this plane's push.
    let bytes = layer_bytes(21, 192);
    let digest = content_digest(&bytes);
    let credential = crate::registry_v2_pull::given_credential(&router).await;
    let request = ::http::Request::builder()
        .method("POST")
        .uri(format!(
            "/v2/{repository}/blobs/uploads/?digest={digest}"
        ))
        .header("host", crate::wire::registry_host_in(REGION))
        .header("authorization", credential)
        .body(Bytes::copy_from_slice(&bytes))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    assert_eq!(
        status,
        201,
        "case {case:?}: the registry endpoint must register the pushed blob, got {status} with \
         {:?}",
        String::from_utf8_lossy(&response.into_body())
    );

    let kept = kept_data_key(&engine, repository, &digest);
    let Some((kept_key, kept_repository, kept_object, sealed_bytes)) = kept else {
        panic!("case {case:?}: the registry kept no data key for the blob {digest:?}");
    };
    assert_eq!(
        (
            kept_key.as_str(),
            kept_repository.as_str(),
            kept_object.as_str()
        ),
        (
            key_arn.as_str(),
            repository_arn.as_str(),
            object_arn(REGION, ecr::state::registry_id(), &digest).as_str()
        ),
        "case {case:?}: the blob is wrapped under this repository's own key, for this very \
         object, got {kept_key} for {kept_repository}/{kept_object}"
    );
    assert!(
        sealed_bytes > 32,
        "case {case:?}: the sealed copy of a 256-bit data key carries more than its own 32 \
         bytes, got {sealed_bytes}"
    );
}

/// RULE (the same rule, across repositories): two repositories encrypted under two different
/// keys each draw their objects' data keys from their OWN key, so the records on one key never
/// name the other repository — even when the two hold a layer of exactly the same bytes.
#[tokio::test]
async fn one_keys_records_name_only_its_own_repositorys_objects() {
    let case = "the same layer pushed into two repositories under two keys";
    let (router, engine) = emulator();

    let mut keys: Vec<String> = Vec::new();
    let mut repositories: Vec<String> = Vec::new();
    for name in ["scoped-first", "scoped-second"] {
        let created = kms_ok(&router, case, "CreateKey", &json!({})).await;
        let key_arn = member(&created["KeyMetadata"], "Arn");
        let repository = ecr_ok(
            &router,
            case,
            "CreateRepository",
            &json!({
                "repositoryName": name,
                "encryptionConfiguration": {"encryptionType": "KMS", "kmsKey": key_arn},
            }),
        )
        .await;
        keys.push(key_arn);
        repositories.push(member(&repository["repository"], "repositoryArn"));
    }

    // The SAME bytes in both repositories: a layer is content-addressed per repository, so
    // each repository stores an object of its own for it and each draws from its own key.
    let shared = layer_bytes(11, 256);
    for name in ["scoped-first", "scoped-second"] {
        push_layer(&router, case, name, &shared).await;
    }
    // One of them stores a second object, so the counts the two keys carry differ.
    push_layer(&router, case, "scoped-first", &layer_bytes(12, 300)).await;

    for (index, key_arn) in keys.iter().enumerate() {
        let expected = if index == 0 { 2 } else { 1 };
        let records = data_key_records(&engine, key_arn);
        assert_eq!(
            records.len(),
            expected,
            "case {case:?}: expected {expected} GenerateDataKey records on {key_arn}, got \
             {records:?}"
        );
        assert_eq!(
            repositories_named(&records),
            vec![repositories[index].clone(); expected],
            "case {case:?}: a key's records name only its own repository's objects, got \
             {records:?}"
        );
    }
}
