// SPDX-License-Identifier: CC0-1.0

//! The KMS grant an ATTACHED, customer-key-encrypted EBS volume holds on its key — end to end
//! over the wire both services actually speak.
//!
//! Every case drives the real HTTP path: an `ec2Query` form POST through the router's
//! `dispatch` for Amazon EC2 and an `awsJson1_1` POST for AWS KMS, with the two mounted on ONE
//! shared engine exactly as the assembled router mounts them. Nothing reaches into either
//! service's state struct: every key is minted through KMS's own API, every grant is read back
//! through `kms:ListGrants`, and every record is read out of the shared log the recorder writes
//! into (`service_common::management_events::ManagementEventLog`, the store CloudTrail's
//! `LookupEvents` serves from) as the very document that lookup reports.
//!
//! THE RULE: the instance an encrypted volume is attached to reads that volume's data, which
//! means decrypting the volume's data key — a use of a key the account administers — so for as
//! long as such an attachment exists KMS holds a grant permitting it: `Decrypt` and nothing
//! else, for the infrastructure session of THAT instance, constrained to THAT volume through
//! the `aws:ebs:id` encryption context the volume's data key is drawn under, retirable by
//! Amazon EC2 in the Region the call was made at — and the account's event history carries the
//! `CreateGrant` that took it, as a call this service made on the caller's behalf. The end of
//! the attachment gives the grant back, because an authorization outlives nothing it was taken
//! for.
//!
//! The rows span what the rule generalises over rather than one recorded request: WHICH FORM
//! the volume names its key by (a key id, a key ARN, an alias of it), HOW MANY volumes one key
//! and one instance hold at once, whether the volume is encrypted under a key of the account at
//! all — and, for the end of the attachment, WHICH WAY it ends (a detach, and the termination
//! of the instance holding it).

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use service_com_amazonaws_kms_trentservice as kms;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, indexed};
use super::launch_volume_encryption_key::{key, kms_ok};
use super::volume_lifecycle::{
    REGION, p, past_the_transition, until_the_volume_is_available, zone_name,
};

/// The AMI every launch here names: an id of the right FORM that this account holds no image
/// for, which is served and gets the EBS root volume every instance has.
const AMI: &str = "ami-00000000000000001";

/// The `eventSource` of the service these grant calls are calls OF, and the two KMS operations
/// they are — spelled out here rather than imported from either service crate, so a wrong
/// constant in the implementation cannot make this suite pass.
const KMS_EVENT_SOURCE: &str = "kms.amazonaws.com";
const CREATE_GRANT_OPERATION: &str = "CreateGrant";
const RETIRE_GRANT_OPERATION: &str = "RetireGrant";

/// The service that made them, as `userIdentity.invokedBy` names it, likewise spelled out here.
const INVOKED_BY: &str = "ec2.amazonaws.com";

/// The encryption-context entry the VOLUME is named under — the same entry the volume's data
/// key is drawn under, which is what confines one of these grants to one volume.
const VOLUME_CONTEXT_KEY: &str = "aws:ebs:id";

/// What one of these grants permits, and nothing more.
const GRANT_OPERATIONS: [&str; 1] = ["Decrypt"];

/// An alias of the form KMS publishes, for the row that names the key by one.
const ALIAS: &str = "alias/attached-volume-keys";

/// One request's form parameters, as the ec2Query harness takes them.
type Params = Vec<(String, String)>;

/// Amazon EC2 and AWS KMS over ONE shared engine, with the engine handed back so a case can
/// read the account's event history the way a lookup over it does.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(ec2::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(kms::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// The infrastructure session of `instance_id`, as a grant for that instance names its grantee:
/// an assumed-role session ARN of the account this emulator serves, under the Amazon Web
/// Services reserved role name.
fn instance_session(instance_id: &str) -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/aws:ec2-infrastructure/{instance_id}",
        engine::emulator_account_id()
    )
}

/// The principal such a grant nominates to retire it: Amazon EC2 in the Region the grant
/// belongs to.
fn ec2_principal() -> String {
    format!("ec2.{REGION}.amazonaws.com")
}

/// One `available` volume in the zone a launch that names none places its instance in, created
/// with `extra` beside the members every row carries.
async fn volume(router: &MultiServiceRouter, case: &str, extra: Params) -> String {
    let mut params = vec![
        p("AvailabilityZone", zone_name(0)),
        p("VolumeType", "gp3"),
        p("Size", "4"),
    ];
    params.extend(extra);
    let (status, body) = call(router, REGION, "CreateVolume", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateVolume must answer 200, got {status} with {body}"
    );
    let volume_id = element(&body, "volumeId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateVolume reports a volumeId, got {body}"));
    until_the_volume_is_available(router, case, &volume_id).await;
    volume_id
}

/// One `running` instance in that same zone.
async fn instance(router: &MultiServiceRouter, case: &str) -> String {
    let (status, body) = call(
        router,
        REGION,
        "RunInstances",
        &[
            p("ImageId", AMI),
            p("MinCount", "1"),
            p("MaxCount", "1"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: RunInstances must answer 200, got {status} with {body}"
    );
    let instance_id = element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances reports an instanceId, got {body}"));
    past_the_transition().await;
    instance_id
}

/// Attach `volume_id` to `instance_id` at `device`, which must be served.
async fn attach(
    router: &MultiServiceRouter,
    case: &str,
    volume_id: &str,
    instance_id: &str,
    device: &str,
) {
    let (status, body) = call(
        router,
        REGION,
        "AttachVolume",
        &[
            p("VolumeId", volume_id),
            p("InstanceId", instance_id),
            p("Device", device),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: AttachVolume must answer 200, got {status} with {body}"
    );
}

/// Every grant the key `key_arn` carries, as `kms:ListGrants` reports them.
async fn grants(router: &MultiServiceRouter, case: &str, key_arn: &str) -> Vec<Value> {
    let listed = kms_ok(router, case, "ListGrants", json!({ "KeyId": key_arn })).await;
    listed["Grants"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: ListGrants reports its grants, got {listed}"))
}

/// Those of them constrained to the volume `volume_id`.
fn scoped_to(held: &[Value], volume_id: &str) -> Vec<Value> {
    held.iter()
        .filter(|grant| {
            grant["Constraints"]["EncryptionContextSubset"][VOLUME_CONTEXT_KEY]
                == json!(volume_id)
        })
        .cloned()
        .collect()
}

/// Every record of a KMS call named `event_name` in the account's event history, in the order
/// they were written, as the documents `LookupEvents` reports.
fn records(engine: &Arc<engine::InMemoryEngine>, event_name: &str) -> Vec<Value> {
    let log = engine.state::<service_common::management_events::ManagementEventLog>();
    let held = log.lock();
    held.iter()
        .map(service_common::management_events::ManagementEvent::to_cloudtrail_event_json)
        .filter(|event| {
            event["eventSource"] == json!(KMS_EVENT_SOURCE) && event["eventName"] == json!(event_name)
        })
        .collect()
}

/// The attachment point at `ordinal` among a run of distinct ones, all inside the EBS
/// device-naming space and none of them the root device's or an instance store's
/// ("Device names on Linux instances", which reserves `/dev/sda1` and `/dev/sd[b-e]`).
fn nth_device(ordinal: usize) -> String {
    const DATA_VOLUME_LETTERS: &[u8] = b"fghijklmnopqrstuvwxyz";
    assert!(
        ordinal < DATA_VOLUME_LETTERS.len(),
        "there is no {ordinal}th data-volume attachment point to attach at"
    );
    format!("/dev/sd{}", DATA_VOLUME_LETTERS[ordinal] as char)
}

/// One row of the grant table: the case, what the create adds to a plain volume, and whether
/// the attachment of that volume is one a grant is held for.
type GrantRow = (&'static str, Params, bool);

/// The grant an attachment of an encrypted volume holds, over every way a volume names its key
/// and every way it names none: `Decrypt` only, scoped to that one volume, for that one
/// instance, retirable by Amazon EC2 — with the `CreateGrant` that took it in the account's
/// event history.
#[tokio::test]
async fn an_attached_encrypted_volume_holds_a_decrypt_grant_scoped_to_itself() {
    let (router, engine) = emulator();
    let case = "the key every row of this table names";
    let key_id = key(&router, case).await;
    let described = kms_ok(&router, case, "DescribeKey", json!({ "KeyId": key_id.clone() })).await;
    let key_arn = described["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: DescribeKey names the key's ARN, got {described}"))
        .to_string();
    kms_ok(
        &router,
        case,
        "CreateAlias",
        json!({ "AliasName": ALIAS, "TargetKeyId": key_id.clone() }),
    )
    .await;

    let rows: Vec<GrantRow> = vec![
        (
            "a volume naming the key by its key id",
            vec![p("Encrypted", "true"), p("KmsKeyId", key_id.clone())],
            true,
        ),
        (
            "a second volume naming the same key by its ARN",
            vec![p("Encrypted", "true"), p("KmsKeyId", key_arn.clone())],
            true,
        ),
        (
            "a third volume naming that key by an alias of it",
            vec![p("Encrypted", "true"), p("KmsKeyId", ALIAS)],
            true,
        ),
        (
            "an encrypted volume naming no key of its own",
            vec![p("Encrypted", "true")],
            false,
        ),
        ("a volume that is not encrypted", vec![], false),
    ];

    // ONE instance holds every volume of the table, each at its own attachment point, so the
    // rows also show that one key's grants are told apart by the volume each is scoped to.
    let instance_id = instance(&router, case).await;
    let session = instance_session(&instance_id);
    let mut granted = 0usize;
    for (ordinal, (case, extra, expects_a_grant)) in rows.into_iter().enumerate() {
        let before = records(&engine, CREATE_GRANT_OPERATION).len();
        let volume_id = volume(&router, case, extra).await;
        attach(
            &router,
            case,
            &volume_id,
            &instance_id,
            &nth_device(ordinal),
        )
        .await;

        let held = grants(&router, case, &key_arn).await;
        let mine = scoped_to(&held, &volume_id);
        let took = &records(&engine, CREATE_GRANT_OPERATION)[before..];
        if !expects_a_grant {
            assert!(
                mine.is_empty(),
                "case {case:?}: {volume_id} holds no grant on {key_arn}, got {mine:?}"
            );
            assert!(
                took.is_empty(),
                "case {case:?}: no grant was taken for {volume_id}, got {took:?}"
            );
            continue;
        }
        granted += 1;
        assert_eq!(
            mine.len(),
            1,
            "case {case:?}: exactly one grant is scoped to {volume_id}, got {mine:?}"
        );
        let grant = &mine[0];
        assert_eq!(
            grant["Operations"],
            json!(GRANT_OPERATIONS),
            "case {case:?}: the grant permits {GRANT_OPERATIONS:?} only, got {grant}"
        );
        assert_eq!(
            grant["GranteePrincipal"],
            json!(session),
            "case {case:?}: expected the grantee {session:?}, got {grant}"
        );
        assert_eq!(
            grant["RetiringPrincipal"],
            json!(ec2_principal()),
            "case {case:?}: expected Amazon EC2 as the retiring principal, got {grant}"
        );
        assert_eq!(
            grant["KeyId"],
            json!(key_arn),
            "case {case:?}: the grant is on the key's own ARN, got {grant}"
        );
        // However the volume named the key, one attachment took one grant: the key carries one
        // per granted row and no more, so no form and no repeat grows what the key holds.
        assert_eq!(
            held.len(),
            granted,
            "case {case:?}: the key carries {granted} grants, got {held:?}"
        );

        // And the account's event history carries the call that took it, as one this service
        // made for the caller.
        assert_eq!(
            took.len(),
            1,
            "case {case:?}: exactly one CreateGrant was recorded for {volume_id}, got {took:?}"
        );
        let record = &took[0];
        let parameters = &record["requestParameters"];
        assert_eq!(
            parameters["keyId"],
            json!(key_arn),
            "case {case:?}: the record names the key by its ARN, got {record}"
        );
        assert_eq!(
            parameters["granteePrincipal"],
            json!(session),
            "case {case:?}: the record names the instance's session, got {record}"
        );
        assert_eq!(
            parameters["retiringPrincipal"],
            json!(ec2_principal()),
            "case {case:?}: the record names Amazon EC2 as retiring principal, got {record}"
        );
        assert_eq!(
            parameters["operations"],
            json!(GRANT_OPERATIONS),
            "case {case:?}: the record states the permitted operations, got {record}"
        );
        assert_eq!(
            parameters["constraints"]["encryptionContextSubset"][VOLUME_CONTEXT_KEY],
            json!(volume_id),
            "case {case:?}: the record states the volume constraint, got {record}"
        );
        assert_eq!(
            record["userIdentity"]["invokedBy"],
            json!(INVOKED_BY),
            "case {case:?}: the record names this service as the caller's agent, got {record}"
        );
        assert_eq!(
            record["errorCode"],
            Value::Null,
            "case {case:?}: the recorded call was served, got {record}"
        );
        assert_eq!(
            record["readOnly"],
            json!(false),
            "case {case:?}: taking a grant changes the key's authorizations, got {record}"
        );
        let resources = record["resources"].as_array().cloned().unwrap_or_default();
        assert!(
            resources.iter().any(|resource| resource["ARN"] == json!(key_arn)),
            "case {case:?}: the record names the key it was made on, got {record}"
        );
        assert_eq!(
            record["responseElements"]["grantId"],
            grant["GrantId"],
            "case {case:?}: the record answers the grant id the key now holds, got {record}"
        );
    }
}

/// One row of the release table: the case and the call that ends the attachment.
type ReleaseRow = (&'static str, &'static str);

/// The end of the attachment gives the grant back, whichever way the attachment ends — the
/// caller detaching the volume, and the instance holding it being terminated — and the
/// `RetireGrant` is recorded as a call this service made for the caller.
#[tokio::test]
async fn the_end_of_the_attachment_gives_the_grant_back() {
    let (router, engine) = emulator();
    let case = "the key both rows name";
    let key_id = key(&router, case).await;
    let described = kms_ok(&router, case, "DescribeKey", json!({ "KeyId": key_id.clone() })).await;
    let key_arn = described["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: DescribeKey names the key's ARN, got {described}"))
        .to_string();

    let rows: Vec<ReleaseRow> = vec![
        ("the volume is detached", "DetachVolume"),
        ("the instance is terminated", "TerminateInstances"),
    ];

    for (case, ending) in rows {
        let volume_id = volume(
            &router,
            case,
            vec![p("Encrypted", "true"), p("KmsKeyId", key_id.clone())],
        )
        .await;
        let instance_id = instance(&router, case).await;
        attach(&router, case, &volume_id, &instance_id, &nth_device(0)).await;

        let held = scoped_to(&grants(&router, case, &key_arn).await, &volume_id);
        assert_eq!(
            held.len(),
            1,
            "case {case:?}: the attachment of {volume_id} holds one grant, got {held:?}"
        );
        let grant_id = held[0]["GrantId"].clone();

        let before = records(&engine, RETIRE_GRANT_OPERATION).len();
        let params: Params = match ending {
            "DetachVolume" => vec![p("VolumeId", &volume_id)],
            _ => indexed("InstanceId", &[instance_id.as_str()]),
        };
        let (status, body) = call(&router, REGION, ending, &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {ending} must answer 200, got {status} with {body}"
        );

        let left = scoped_to(&grants(&router, case, &key_arn).await, &volume_id);
        assert!(
            left.is_empty(),
            "case {case:?}: {volume_id} holds no grant once the attachment ends, got {left:?}"
        );
        let gave_back = &records(&engine, RETIRE_GRANT_OPERATION)[before..];
        assert_eq!(
            gave_back.len(),
            1,
            "case {case:?}: exactly one RetireGrant was recorded, got {gave_back:?}"
        );
        let record = &gave_back[0];
        assert_eq!(
            record["requestParameters"]["grantId"],
            grant_id,
            "case {case:?}: the record names the grant that was given back, got {record}"
        );
        assert_eq!(
            record["requestParameters"]["keyId"],
            json!(key_arn),
            "case {case:?}: the record names the key it was on, got {record}"
        );
        assert_eq!(
            record["userIdentity"]["invokedBy"],
            json!(INVOKED_BY),
            "case {case:?}: the record names this service as the caller's agent, got {record}"
        );
        assert_eq!(
            record["errorCode"],
            Value::Null,
            "case {case:?}: the recorded call was served, got {record}"
        );
    }
}
