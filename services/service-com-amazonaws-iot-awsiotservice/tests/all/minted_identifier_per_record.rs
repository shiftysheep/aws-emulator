// SPDX-License-Identifier: CC0-1.0

//! THE IDENTIFIERS THIS CONTROL PLANE MINTS, read across every family that mints one.
//!
//! RULE, stated for the plane rather than for one operation: an identifier this control
//! plane mints for a record is DRAWN when the record comes into existence — not derived from
//! the request that created it and never a value shared with another record — and is then
//! read out of that record by every operation that reports it, so the id a create reports
//! and the id a later read of the SAME record reports are one stored value, while two
//! records never carry one id.
//!
//! The members this is read over are the plane's minted ids: `CreateThing$thingId` ("The
//! thing ID"), `CreateThingType$thingTypeId`, `CreateThingGroup$thingGroupId`,
//! `CreateBillingGroup$billingGroupId` and `CreateMitigationAction$actionId` ("A unique
//! identifier for the new mitigation action"), each reported again by the matching
//! `Describe` operation
//! (`smithy_query(query="operation",operation="CreateThing,DescribeThing,CreateThingType,DescribeThingType,CreateThingGroup,DescribeThingGroup,CreateBillingGroup,DescribeBillingGroup,CreateMitigationAction,DescribeMitigationAction")`).
//! `ThingId`, `ThingTypeId` and `MitigationActionId` are plain strings, while
//! `ThingGroupId` and `BillingGroupId` carry `@length(1, 128)` and
//! `@pattern ^[a-zA-Z0-9\-]+$`
//! (`smithy_query(query="shape",shape="ThingId,ThingTypeId,BillingGroupId,ThingGroupId,MitigationActionId")`),
//! so UNIQUENESS and STABILITY are what the members promise and what is asserted here; the
//! value itself is drawn per record and per run.
//!
//! The FORM each family's id is minted in is read here too, because the plane mints two of
//! them: the thing registry publishes a resource's id as a canonical lowercase hyphenated
//! UUID, and the Device Defender plane publishes what it mints — an audit `taskId`, a
//! mitigation action's `actionId` — as a hyphen-free lowercase hexadecimal token.
//!
//! The table spans what the rule generalises over: which family is written, which operation
//! reports the id, which member carries it, the form it is minted in, whether the id's shape
//! states constraints, how many records the account holds, and how often one record is read. The mitigation-action
//! family's own write path — a repeat create, an update and a delete under its name — is
//! read in `mitigation_action_identity_minting.rs`; this suite reads the SAME rule over the
//! other families that mint an identifier.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `iot` signing name — so what is asserted is what an AWS SDK client
//! would see.

use std::collections::BTreeMap;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request in this suite is signed for. No assertion depends on it: a
/// minted id is not region-scoped.
const REGION: &str = "us-east-1";

/// The role a mitigation action is applied with: one well-formed IAM role ARN, because the
/// write path only reads its form and no assertion here reads it back.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/device-defender-mitigation";

/// How many records of each family the table creates: enough that the ids are read over a
/// populated account rather than over one record, and well inside every family's ceiling.
const RECORDS_PER_FAMILY: usize = 4;

/// How many times each record is read back, so a read minting a second value would show.
const READS_PER_RECORD: usize = 3;

/// The FORM an identifier is minted in: the two this control plane mints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IdentifierForm {
    /// The thing registry's: a canonical lowercase hyphenated UUID, 8-4-4-4-12.
    CanonicalUuid,
    /// The Device Defender plane's: a hyphen-free lowercase hexadecimal token of exactly
    /// this many characters.
    LowercaseHex(usize),
}

/// One family of this control plane whose create mints an identifier.
struct Family {
    /// What a failing assertion names the family by.
    label: &'static str,
    /// The create: method and the path its records live under, which the record's name is
    /// appended to.
    create: (&'static str, &'static str),
    /// The read: method, over the same path.
    read: (&'static str, &'static str),
    /// The body the create carries.
    body: fn() -> Value,
    /// The response member carrying the minted id.
    id_member: &'static str,
    /// The form that member's id is minted in.
    form: IdentifierForm,
    /// The `@length` bounds the id's shape declares, where it declares any: `ThingGroupId`
    /// and `BillingGroupId` are `@length(1, 128)` with `@pattern ^[a-zA-Z0-9\-]+$`, while
    /// `ThingId`, `ThingTypeId` and `MitigationActionId` state none
    /// (`smithy_query(query="shape",shape="ThingId,ThingTypeId,BillingGroupId,ThingGroupId,MitigationActionId")`).
    modeled_length: Option<(usize, usize)>,
}

/// The table: one row per family of this plane that mints an identifier.
fn families() -> Vec<Family> {
    vec![
        Family {
            label: "a thing",
            create: ("POST", "/things/"),
            read: ("GET", "/things/"),
            body: || json!({}),
            id_member: "thingId",
            form: IdentifierForm::CanonicalUuid,
            modeled_length: None,
        },
        Family {
            label: "a thing type",
            create: ("POST", "/thing-types/"),
            read: ("GET", "/thing-types/"),
            body: || json!({}),
            id_member: "thingTypeId",
            form: IdentifierForm::CanonicalUuid,
            modeled_length: None,
        },
        Family {
            label: "a thing group",
            create: ("POST", "/thing-groups/"),
            read: ("GET", "/thing-groups/"),
            body: || json!({}),
            id_member: "thingGroupId",
            form: IdentifierForm::CanonicalUuid,
            modeled_length: Some((1, 128)),
        },
        Family {
            label: "a billing group",
            create: ("POST", "/billing-groups/"),
            read: ("GET", "/billing-groups/"),
            body: || json!({}),
            id_member: "billingGroupId",
            form: IdentifierForm::CanonicalUuid,
            modeled_length: Some((1, 128)),
        },
        Family {
            label: "a mitigation action",
            create: ("POST", "/mitigationactions/actions/"),
            read: ("GET", "/mitigationactions/actions/"),
            body: || {
                json!({
                    "roleArn": ROLE_ARN,
                    "actionParams": {
                        "updateDeviceCertificateParams": { "action": "DEACTIVATE" },
                    },
                })
            },
            id_member: "actionId",
            form: IdentifierForm::LowercaseHex(32),
            modeled_length: None,
        },
    ]
}

/// One emulator: the shared engine plus a router with this service mounted, reached the way
/// the production router reaches it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// One request on the real wire path, answered with its status and parsed body.
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, String) {
        let host = format!("iot.{REGION}.amazonaws.com");
        let payload = body.map_or_else(Bytes::new, |value| Bytes::from(value.to_string()));
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", host)
            .header("content-type", "application/json")
            // The credential scope names the `iot` signing name the model's `aws.auth#sigv4`
            // trait declares, which is what routes the request.
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/iot/aws4_request, \
                     SignedHeaders=host, Signature=0123456789abcdef"
                ),
            )
            .body(payload)
            .expect("the request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(&response.into_body()).to_string();
        (status, text)
    }

    /// The id a family's create reports for `name`, requiring the call to have succeeded.
    async fn created_id(&self, case: &str, family: &Family, name: &str) -> String {
        let (method, prefix) = family.create;
        let (status, raw) = self
            .call(method, &format!("{prefix}{name}"), Some((family.body)()))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the create must answer 200, got {status} with body {raw}"
        );
        reported_id(case, &raw, family.id_member)
    }

    /// The id a family's read reports for `name`, requiring the call to have succeeded.
    async fn read_id(&self, case: &str, family: &Family, name: &str) -> String {
        let (method, prefix) = family.read;
        let (status, raw) = self.call(method, &format!("{prefix}{name}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the read must answer 200, got {status} with body {raw}"
        );
        reported_id(case, &raw, family.id_member)
    }
}

/// The `member` a 200 body reports, required to be a string.
fn reported_id(case: &str, raw: &str, member: &str) -> String {
    let body: Value = serde_json::from_str(raw)
        .unwrap_or_else(|error| panic!("case {case:?}: the body must be JSON ({error}): {raw}"));
    body[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the response must report {member}, got {raw}"))
        .to_string()
}

/// Whether `value` is in `form`: the canonical lowercase hyphenated UUID (five groups of
/// lowercase hexadecimal, 8-4-4-4-12) or a hyphen-free lowercase hexadecimal token of the
/// stated width.
///
/// Written out here rather than read off the implementation, so a change to how an id is
/// minted cannot leave a case green.
fn is_of_form(value: &str, form: IdentifierForm) -> bool {
    let lowercase_hex = |text: &str| text.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'));
    match form {
        IdentifierForm::CanonicalUuid => {
            let groups: Vec<&str> = value.split('-').collect();
            groups.len() == 5
                && groups
                    .iter()
                    .zip([8usize, 4, 4, 4, 12])
                    .all(|(group, width)| group.chars().count() == width && lowercase_hex(group))
        }
        IdentifierForm::LowercaseHex(width) => {
            value.chars().count() == width && lowercase_hex(value)
        }
    }
}

/// Assert that `id` is a well-formed identifier of `family`: the form that family's id is
/// minted in, and inside the constraints the member's own shape declares where it declares
/// any.
fn assert_well_formed(case: &str, family: &Family, id: &str) {
    assert!(
        is_of_form(id, family.form),
        "case {case:?}: expected the {:?} identifier form for {}, got {id:?}",
        family.form,
        family.id_member
    );
    if let Some((minimum, maximum)) = family.modeled_length {
        let length = id.chars().count();
        assert!(
            (minimum..=maximum).contains(&length),
            "case {case:?}: {} is modelled @length({minimum}, {maximum}), got {length} \
             characters in {id:?}",
            family.id_member
        );
        assert!(
            id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
            "case {case:?}: {} is modelled @pattern ^[a-zA-Z0-9\\-]+$, got {id:?}",
            family.id_member
        );
    }
}

/// RULE: every record of every family that mints an id is handed one no other record of the
/// plane holds, and every read of that record reports the id its create reported.
#[tokio::test]
async fn every_record_carries_its_own_minted_identifier() {
    let emulator = Emulator::new();
    // id -> the case that was handed it, so a repeat names both holders.
    let mut issued: BTreeMap<String, String> = BTreeMap::new();

    for family in families() {
        for index in 0..RECORDS_PER_FAMILY {
            let name = format!("minted-{}-{index}", family.id_member);
            let case = format!("{} {name}", family.label);
            let minted = emulator.created_id(&case, &family, &name).await;
            assert_well_formed(&case, &family, &minted);
            if let Some(holder) = issued.insert(minted.clone(), case.clone()) {
                panic!(
                    "case {case:?}: expected an identifier no other record of the plane holds, \
                     got {minted:?}, which was already handed to {holder:?}"
                );
            }

            // A read reports the stored value and mints nothing, so any number of reads is
            // one value rather than one per call.
            for read in 1..=READS_PER_RECORD {
                let reported = emulator.read_id(&case, &family, &name).await;
                assert_eq!(
                    reported, minted,
                    "case {case:?} read {read}: expected the read to report the identifier the \
                     create minted ({minted:?}), got {reported:?}"
                );
            }
        }
    }

    let expected = families().len() * RECORDS_PER_FAMILY;
    assert_eq!(
        issued.len(),
        expected,
        "expected one identifier per record, got {} for {expected} records",
        issued.len()
    );
}

/// RULE, read along the axis a constant or a request-derived id would still satisfy above:
/// the id is DRAWN for the record, so the same family asked for the same name twice — in two
/// accounts of this plane, which is what two independently stood-up stores are — hands out
/// two different values, and neither is a function of the name.
#[tokio::test]
async fn the_identifier_is_drawn_for_the_record_and_not_derived_from_the_request() {
    let first = Emulator::new();
    let second = Emulator::new();

    for family in families() {
        let name = format!("drawn-{}", family.id_member);
        let case = format!("{} {name}", family.label);
        let here = first.created_id(&case, &family, &name).await;
        let there = second.created_id(&case, &family, &name).await;
        assert_well_formed(&case, &family, &here);
        assert_well_formed(&case, &family, &there);
        assert_ne!(
            here, there,
            "case {case:?}: expected the identifier to be drawn for the record rather than \
             derived from the request, got {here:?} for the same name in both stores"
        );
        // Each store keeps reporting the value IT minted, so neither read drifts onto the
        // other's.
        let read_here = first.read_id(&case, &family, &name).await;
        let read_there = second.read_id(&case, &family, &name).await;
        assert_eq!(
            read_here, here,
            "case {case:?}: expected the first store's read to report {here:?}, got {read_here:?}"
        );
        assert_eq!(
            read_there, there,
            "case {case:?}: expected the second store's read to report {there:?}, got \
             {read_there:?}"
        );
    }
}
