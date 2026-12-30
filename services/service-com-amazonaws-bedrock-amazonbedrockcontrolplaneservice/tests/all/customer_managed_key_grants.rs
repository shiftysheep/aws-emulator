// SPDX-License-Identifier: CC0-1.0

//! The KMS GRANT a Bedrock resource encrypted under a customer managed key holds on that key,
//! driven over the real wire path (a restJson1 request through the multi-service router into
//! this service mounted beside AWS KMS, AWS IAM and AWS STS on one engine), so what is asserted
//! is what a client — and a key owner auditing the key with `kms:ListGrants` — sees.
//!
//! The RULE, asserted over a table rather than over one request: creating a Bedrock resource
//! with a customer managed key is admitted only where AWS KMS admits the use that resource makes
//! of the key, decided before the resource exists, so
//!
//! * a GUARDRAIL, whose contents this service encrypts under a grant it takes for itself, is
//!   created only where AWS KMS lets it take that grant — whether the key's own lifecycle state
//!   admits no use, or the authorities in force do not reach it for this caller — and the create
//!   answers the class that answer falls in;
//! * an AUTOMATED REASONING POLICY, which this service encrypts with the CALLER's own
//!   permissions, is created only where those permissions reach the key for the operations
//!   envelope encryption is made of, and takes no grant at all;
//! * a key that DOES admit it carries the guardrail's grant afterwards, confined to the one
//!   resource it was taken for — and, beside it, the unconstrained grant this service holds for
//!   the key operations it performs itself, which no encryption-context constraint could govern;
//! * re-keying the resource MOVES the grants (the new key gains them, the old loses them) and
//!   deleting the resource retires them, because an authorization outlives nothing it was taken
//!   for.
//!
//! The rows differ along what the rule generalises over: the RESOURCE family taking a key (a
//! guardrail, an Automated Reasoning policy), the SPELLING the key is named by (a key ARN, a
//! bare key id, an alias name), the reason a key cannot be used (its state, the key's own policy,
//! the caller's permissions, which permission is missing) and the call that gives the grant back
//! (an update onto another key, a delete).
//!
//! The session, the role and the policy documents are the harness
//! `crate::custom_model_authorization` owns, reused rather than copied.

use serde_json::{json, Value};

use crate::custom_model_authorization::{given_role_policy, given_session, SESSION_KEY_ID};
use crate::support::{emulator_with_kms_and_iam, Emulator, Reply, ACCOUNT, REGION};

/// The signing name AWS KMS claims its requests under, and the `x-amz-target` prefix its
/// awsJson1.1 operations are addressed by (`TrentService`, that model's service shape).
pub(crate) const KMS_SIGNING_NAME: &str = "kms";

/// The encryption-context key a grant taken for a GUARDRAIL is constrained by, as the service
/// holds it.
const GUARDRAIL_CONTEXT_KEY: &str =
    service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice::state::kms_grant::GUARDRAIL_ENCRYPTION_CONTEXT_KEY;

/// The sentence Amazon Bedrock refuses a GUARDRAIL create whose key the caller's permissions do
/// not reach with: the FIXED text of its error class, spelled here so this suite pins the wording
/// a client sees rather than reading it off the service.
pub(crate) const INSUFFICIENT_KMS_PERMISSIONS: &str =
    "You don't have sufficient permissions for this KMS key.";

/// The sentence Amazon Bedrock refuses an AUTOMATED REASONING POLICY create whose key the
/// caller's permissions do not reach with — that operation's own fixed sentence for the same
/// class, spelled here for the same reason.
pub(crate) const NO_KMS_KEY_PERMISSION: &str = "The role you provided doesn't have permissions \
     to access the KMS key you provided. Check your permissions and try again.";

/// The sentence Amazon Bedrock refuses a request whose key is in a state it cannot use with:
/// fixed text naming neither the key nor the state, spelled here for the same reason.
pub(crate) const INCOMPATIBLE_KMS_KEY_STATE: &str = "The state of the KMS key you provided isn't \
     compatible with the operation. Check the state and try again.";

/// A key AWS KMS minted: the key id it issued and the key ARN it reports for it.
pub(crate) struct Key {
    pub(crate) id: String,
    pub(crate) arn: String,
}

/// Mint a key through AWS KMS's own `CreateKey`, answering the key id and key ARN KMS reports.
pub(crate) async fn create_key(emu: &Emulator, case: &str) -> Key {
    let reply = emu
        .call_awsjson(KMS_SIGNING_NAME, "TrentService.CreateKey", json!({}))
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: CreateKey must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    let metadata = reply.get("KeyMetadata");
    let read = |member: &str| {
        metadata
            .get(member)
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: CreateKey reported no {member}: {metadata:?}"))
            .to_string()
    };
    Key {
        id: read("KeyId"),
        arn: read("Arn"),
    }
}

/// The grants AWS KMS holds on `key_id`, as `kms:ListGrants` reports them.
async fn grants_on(emu: &Emulator, case: &str, key_id: &str) -> Vec<Value> {
    let reply = emu
        .call_awsjson(
            KMS_SIGNING_NAME,
            "TrentService.ListGrants",
            json!({ "KeyId": key_id }),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: ListGrants must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply
        .get("Grants")
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The grant on `key_id` whose `EncryptionContextSubset` names the guardrail `guardrail_id`, or
/// `None` when the key carries none — which is what a key owner auditing the key reads.
async fn guardrail_grant(
    emu: &Emulator,
    case: &str,
    key_id: &str,
    guardrail_id: &str,
) -> Option<Value> {
    grants_on(emu, case, key_id).await.into_iter().find(|grant| {
        grant
            .get("Constraints")
            .and_then(|constraints| constraints.get("EncryptionContextSubset"))
            .and_then(|context| context.get(GUARDRAIL_CONTEXT_KEY))
            .and_then(Value::as_str)
            == Some(guardrail_id)
    })
}

/// The grants on `key_id` that carry NO constraints at all — the ones a key owner reads as
/// authorization the service holds for its own use of the key rather than for one resource's.
async fn unconstrained_grants(emu: &Emulator, case: &str, key_id: &str) -> Vec<Value> {
    grants_on(emu, case, key_id)
        .await
        .into_iter()
        .filter(|grant| grant.get("Constraints").is_none())
        .collect()
}

/// One guardrail create naming `kms_key_id`, under the name `name`.
fn guardrail_body(name: &str, kms_key_id: Option<&str>) -> Value {
    let mut body = json!({
        "name": name,
        "blockedInputMessaging": "blocked input",
        "blockedOutputsMessaging": "blocked output",
    });
    if let Some(kms_key_id) = kms_key_id {
        body["kmsKeyId"] = json!(kms_key_id);
    }
    body
}

/// One Automated Reasoning policy create naming `kms_key_id`, under the name `name`.
fn policy_body(name: &str, kms_key_id: Option<&str>) -> Value {
    let mut body = json!({ "name": name });
    if let Some(kms_key_id) = kms_key_id {
        body["kmsKeyId"] = json!(kms_key_id);
    }
    body
}

/// Put `document` on the key `key_id` as its key policy, through AWS KMS's own `PutKeyPolicy`.
async fn put_key_policy(emu: &Emulator, case: &str, key_id: &str, document: &Value) {
    let reply = emu
        .call_awsjson(
            KMS_SIGNING_NAME,
            "TrentService.PutKeyPolicy",
            json!({
                "KeyId": key_id,
                "PolicyName": "default",
                "Policy": document.to_string(),
            }),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: PutKeyPolicy must answer 200, got {} {:?}",
        reply.status, reply.body
    );
}

/// One AWS KMS call that changes the key's own lifecycle state, asserted to be served.
async fn kms_call(emu: &Emulator, case: &str, operation: &str, body: Value) {
    let reply = emu
        .call_awsjson(
            KMS_SIGNING_NAME,
            &format!("TrentService.{operation}"),
            body,
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: {operation} must answer 200, got {} {:?}",
        reply.status, reply.body
    );
}

// ---------------------------------------------------------------------------------------
// 1. A key that admits the grant carries it, and the grant moves with the key.
// ---------------------------------------------------------------------------------------

/// RULE: a guardrail created with a customer managed key holds a grant on that key whose
/// `EncryptionContextSubset` names the guardrail; pointing the guardrail at another key moves
/// the grant, and deleting the guardrail retires it.
///
/// The rows differ along the SPELLING the create names the key by — the three forms `KmsKeyId`
/// admits for a key of this account — because which key the grant lands on is the key the
/// identifier RESOLVES to, not the text it was written as.
#[tokio::test]
async fn a_customer_managed_key_carries_the_grant_its_guardrail_needs() {
    let emu = emulator_with_kms_and_iam();
    let first = create_key(&emu, "the first key").await;
    let second = create_key(&emu, "the second key").await;
    let alias = "alias/bedrock-guardrail-key";
    let aliased = emu
        .call_awsjson(
            KMS_SIGNING_NAME,
            "TrentService.CreateAlias",
            json!({ "AliasName": alias, "TargetKeyId": first.id }),
        )
        .await;
    assert_eq!(
        aliased.status, 200,
        "CreateAlias must answer 200, got {} {:?}",
        aliased.status, aliased.body
    );

    // (case, the spelling the create names the first key by)
    let rows: Vec<(&str, String)> = vec![
        ("the key's own ARN", first.arn.clone()),
        ("a bare key id", first.id.clone()),
        ("an alias name", alias.to_string()),
        (
            "an alias ARN",
            format!("arn:aws:kms:{REGION}:{ACCOUNT}:{alias}"),
        ),
    ];
    for (index, (case, spelling)) in rows.iter().enumerate() {
        let name = format!("grant-{index}");
        let created = emu.create(guardrail_body(&name, Some(spelling))).await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: CreateGuardrail must answer 202, got {} {:?}",
            created.status, created.body
        );
        let id = created.text("guardrailId");

        // The key the identifier resolved to carries the grant, confined to this guardrail.
        let grant = guardrail_grant(&emu, case, &first.arn, &id).await;
        let held = grants_on(&emu, case, &first.arn).await;
        let grant = grant.unwrap_or_else(|| {
            panic!("case {case:?}: the key must carry a grant naming {id:?}, got {held:?}")
        });
        assert_eq!(
            grant.get("GranteePrincipal").and_then(Value::as_str),
            Some(format!("bedrock.{REGION}.amazonaws.com").as_str()),
            "case {case:?}: the grantee is this service's regional principal, got {grant:?}"
        );
        let mut operations: Vec<&str> = grant
            .get("Operations")
            .and_then(Value::as_array)
            .map(|values| values.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        operations.sort_unstable();
        assert_eq!(
            operations,
            vec!["Decrypt", "GenerateDataKey"],
            "case {case:?}: the grant permits the data-key operations alone, got {grant:?}"
        );
        assert_eq!(
            grant
                .get("Constraints")
                .and_then(|constraints| constraints.get("EncryptionContextSubset"))
                .cloned()
                .unwrap_or(Value::Null),
            json!({ GUARDRAIL_CONTEXT_KEY: id.clone() }),
            "case {case:?}: the grant is confined to this guardrail's encryption context, got \
             {grant:?}"
        );

        // And BESIDE it, the authorization this service holds on the key for the key operations
        // it performs itself: an encryption-context constraint governs only the operations that
        // carry an encryption context, so reading the key and retiring a grant are held in a
        // grant with NO constraints at all. A key owner auditing the key therefore reads
        // strictly more grants than the subset carrying constraints.
        let held = grants_on(&emu, case, &first.arn).await;
        let unconstrained = unconstrained_grants(&emu, case, &first.arn).await;
        assert_eq!(
            unconstrained.len(),
            1,
            "case {case:?}: the key carries one unconstrained grant for the service itself, got \
             {held:?}"
        );
        let service_grant = &unconstrained[0];
        assert_eq!(
            service_grant.get("GranteePrincipal").and_then(Value::as_str),
            Some(format!("bedrock.{REGION}.amazonaws.com").as_str()),
            "case {case:?}: the unconstrained grant is the service's own, got {service_grant:?}"
        );
        let mut service_operations: Vec<&str> = service_grant
            .get("Operations")
            .and_then(Value::as_array)
            .map(|values| values.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        service_operations.sort_unstable();
        assert_eq!(
            service_operations,
            vec!["DescribeKey", "RetireGrant"],
            "case {case:?}: the unconstrained grant permits the key operations this service \
             performs itself, got {service_grant:?}"
        );

        // Pointing the guardrail at ANOTHER key moves the grant: the new key gains it and the
        // old one loses it.
        let updated = emu
            .update(&id, guardrail_body(&name, Some(&second.arn)))
            .await;
        assert_eq!(
            updated.status, 202,
            "case {case:?}: UpdateGuardrail must answer 202, got {} {:?}",
            updated.status, updated.body
        );
        assert!(
            guardrail_grant(&emu, case, &second.arn, &id).await.is_some(),
            "case {case:?}: the new key must gain the grant, got {:?}",
            grants_on(&emu, case, &second.arn).await
        );
        assert!(
            guardrail_grant(&emu, case, &first.arn, &id).await.is_none(),
            "case {case:?}: the old key must lose the grant, got {:?}",
            grants_on(&emu, case, &first.arn).await
        );
        // Both halves move together: the key the guardrail no longer uses carries no
        // authorization of this service's at all.
        let left_behind = grants_on(&emu, case, &first.arn).await;
        assert!(
            left_behind.is_empty(),
            "case {case:?}: the old key must lose every grant the guardrail held, got \
             {left_behind:?}"
        );
        assert_eq!(
            unconstrained_grants(&emu, case, &second.arn).await.len(),
            1,
            "case {case:?}: the new key gains the service's own grant too, got {:?}",
            grants_on(&emu, case, &second.arn).await
        );

        // And deleting the guardrail retires what is left.
        let deleted = emu.delete(&id, None).await;
        assert_eq!(
            deleted.status, 202,
            "case {case:?}: DeleteGuardrail must answer 202, got {} {:?}",
            deleted.status, deleted.body
        );
        assert!(
            guardrail_grant(&emu, case, &second.arn, &id).await.is_none(),
            "case {case:?}: a guardrail that is gone leaves no grant, got {:?}",
            grants_on(&emu, case, &second.arn).await
        );
        let left_behind = grants_on(&emu, case, &second.arn).await;
        assert!(
            left_behind.is_empty(),
            "case {case:?}: a guardrail that is gone leaves neither of its grants, got \
             {left_behind:?}"
        );
    }

    // ...and a guardrail naming NO key of this account takes no grant at all: it is encrypted
    // under a key AWS manages, which is no key of the account to authorize on.
    let name = "grant-none".to_string();
    let created = emu.create(guardrail_body(&name, None)).await;
    assert_eq!(
        created.status, 202,
        "case \"no customer managed key\": CreateGuardrail must answer 202, got {} {:?}",
        created.status, created.body
    );
    let held = grants_on(&emu, "no customer managed key", &first.arn).await;
    assert!(
        held.is_empty(),
        "case \"no customer managed key\": no key of this account carries a grant, got {held:?}"
    );
}

// ---------------------------------------------------------------------------------------
// 2. A key that cannot carry the grant creates nothing.
// ---------------------------------------------------------------------------------------

/// RULE: a request naming a key whose own lifecycle state admits no cryptographic use is refused
/// with the modelled `ValidationException` carrying THIS service's fixed sentence for a key whose
/// state it cannot use — which names neither the key nor the state — and nothing is written.
///
/// The rows differ along the RESOURCE family taking the key (a guardrail, an Automated Reasoning
/// policy), along the CALL that takes it (a create, an update that re-keys a guardrail) and along
/// the state the key is in — the two a key owner puts a key into.
#[tokio::test]
async fn a_key_whose_state_admits_no_use_creates_nothing() {
    let emu = emulator_with_kms_and_iam();

    // (case, the KMS call that puts the key in that state, the extra members it carries)
    let states: Vec<(&str, &str, Value)> = vec![
        (
            "a key whose deletion is scheduled",
            "ScheduleKeyDeletion",
            json!({ "PendingWindowInDays": 7 }),
        ),
        ("a disabled key", "DisableKey", json!({})),
    ];
    for (index, (case, operation, extra)) in states.iter().enumerate() {
        let key = create_key(&emu, case).await;
        let mut body = extra.clone();
        body["KeyId"] = json!(key.id.clone());
        kms_call(&emu, case, operation, body).await;

        let guardrail = format!("state-{index}");
        let refused = emu
            .create(guardrail_body(&guardrail, Some(&key.arn)))
            .await;
        assert_refused(
            &refused,
            &format!("{case}, a guardrail"),
            400,
            "ValidationException",
            INCOMPATIBLE_KMS_KEY_STATE,
        );
        let listed = emu.list("maxResults=100").await;
        assert!(
            !listed_guardrail_names(&listed).contains(&guardrail),
            "case {case:?}: a refused create leaves no guardrail, got {:?}",
            listed.body
        );

        let policy = format!("state-policy-{index}");
        let refused = emu
            .call(
                "POST",
                "/automated-reasoning-policies",
                Some(policy_body(&policy, Some(&key.arn))),
            )
            .await;
        assert_refused(
            &refused,
            &format!("{case}, an automated reasoning policy"),
            400,
            "ValidationException",
            INCOMPATIBLE_KMS_KEY_STATE,
        );
        let held = policy_count(&emu, case).await;
        assert_eq!(
            held, 0,
            "case {case:?}: a refused create leaves no policy, got {held} of them"
        );

        // The same sentence answers an UPDATE that would point a guardrail at such a key, and
        // the guardrail keeps the key it stood on.
        let usable = create_key(&emu, case).await;
        let moving = format!("state-update-{index}");
        let created = emu
            .create(guardrail_body(&moving, Some(&usable.arn)))
            .await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: a guardrail on a usable key must be created, got {} {:?}",
            created.status, created.body
        );
        let moving_id = created.text("guardrailId");
        let refused = emu
            .update(&moving_id, guardrail_body(&moving, Some(&key.arn)))
            .await;
        assert_refused(
            &refused,
            &format!("{case}, a guardrail update"),
            400,
            "ValidationException",
            INCOMPATIBLE_KMS_KEY_STATE,
        );
        let read = emu.get(&moving_id, None).await;
        assert_eq!(
            read.get("kmsKeyArn"),
            json!(usable.arn),
            "case {case:?}: a refused update leaves the guardrail on the key it stood on, got \
             {:?}",
            read.body
        );
    }
}

/// RULE: a create naming a key whose own key policy withholds the grant from this service's path
/// to it is refused with the modelled `AccessDeniedException` carrying this service's own
/// sentence for a key the caller's permissions do not reach, and nothing is created.
#[tokio::test]
async fn a_key_denying_the_grant_through_this_service_creates_nothing() {
    let emu = emulator_with_kms_and_iam();
    let key = create_key(&emu, "a key denying the grant").await;
    // The key owner keeps full control of the key and denies exactly the grant creation that
    // arrives through this service's endpoint — the `kms:ViaService` value a call made on a
    // caller's behalf carries.
    put_key_policy(
        &emu,
        "a key denying the grant",
        &key.id,
        &json!({
            "Version": "2012-10-17",
            "Statement": [
                {
                    "Sid": "Enable IAM User Permissions",
                    "Effect": "Allow",
                    "Principal": { "AWS": format!("arn:aws:iam::{ACCOUNT}:root") },
                    "Action": "kms:*",
                    "Resource": "*",
                },
                {
                    "Sid": "DenyGrantsThroughBedrock",
                    "Effect": "Deny",
                    "Principal": { "AWS": "*" },
                    "Action": "kms:CreateGrant",
                    "Resource": "*",
                    "Condition": {
                        "StringEquals": {
                            "kms:ViaService": format!("bedrock.{REGION}.amazonaws.com"),
                        },
                    },
                },
            ],
        }),
    )
    .await;

    let name = "denied-grant".to_string();
    let refused = emu.create(guardrail_body(&name, Some(&key.arn))).await;
    assert_refused(
        &refused,
        "a key whose policy denies grants through this service",
        403,
        "AccessDeniedException",
        INSUFFICIENT_KMS_PERMISSIONS,
    );
    let listed = emu.list("maxResults=100").await;
    assert!(
        !listed_guardrail_names(&listed).contains(&name),
        "a guardrail must not be created with a key that denies the grant, got {:?}",
        listed.body
    );
    let held = grants_on(&emu, "a key denying the grant", &key.arn).await;
    assert!(
        held.is_empty(),
        "a refused create leaves no grant on the key, got {held:?}"
    );
}

/// RULE: a create naming a key the CALLING principal may not use is refused with the modelled
/// `AccessDeniedException` and nothing is created — and the identical request is served once that
/// principal is granted the KMS permissions encrypting the resource under the key makes need:
/// reading the key, asking it for a data key and decrypting that data key. The authorization this
/// service takes FOR ITSELF is not among them.
///
/// Driven for an assumed-role session, because the account's own published credential holds no
/// identity-based policies at all: the rows differ along exactly the KMS statement in force on the
/// session — none at all, the grant action alone, part of the cryptographic use, and the whole of
/// it.
#[tokio::test]
async fn a_caller_without_permission_on_the_key_creates_nothing() {
    let emu = emulator_with_kms_and_iam();
    given_session(&emu.engine);
    let key = create_key(&emu, "a key the caller may not use").await;

    /// Everything this service's own gate asks for, with the KMS actions `kms` adds to it.
    fn policy(kms: &[&str]) -> Value {
        let mut statements = vec![json!({
            "Effect": "Allow",
            "Action": "bedrock:*",
            "Resource": "*",
        })];
        if !kms.is_empty() {
            statements.push(json!({
                "Effect": "Allow",
                "Action": kms.iter().map(|action| format!("kms:{action}")).collect::<Vec<_>>(),
                "Resource": "*",
            }));
        }
        json!({ "Version": "2012-10-17", "Statement": statements })
    }

    // (case, the KMS actions the calling session holds on the key, whether the create is served)
    let rows: Vec<(&str, Vec<&str>, bool)> = vec![
        ("no KMS permission at all", vec![], false),
        (
            "the grant action this service takes for itself, and none of the use",
            vec!["CreateGrant"],
            false,
        ),
        ("part of the cryptographic use only", vec!["DescribeKey"], false),
        (
            "the data-key operations without the read",
            vec!["GenerateDataKey", "Decrypt"],
            false,
        ),
        (
            "the whole of the use encrypting under the key makes",
            vec!["DescribeKey", "GenerateDataKey", "Decrypt"],
            true,
        ),
    ];
    for (index, (case, kms, served)) in rows.iter().enumerate() {
        given_role_policy(&emu.engine, Some(&policy(kms)));
        let name = format!("caller-{index}");
        let answered = emu
            .call_as(
                SESSION_KEY_ID,
                "POST",
                "/automated-reasoning-policies",
                Some(policy_body(&name, Some(&key.arn))),
            )
            .await;
        if *served {
            assert_eq!(
                answered.status, 200,
                "case {case:?}: the identical request must be served, got {} {:?}",
                answered.status, answered.body
            );
            // A policy's key is used with the CALLER's permissions, so this service holds no
            // authorization of its own on it: the key carries no grant for the policy either
            // way, which is what a key owner auditing it reads.
            let held = grants_on(&emu, case, &key.arn).await;
            assert!(
                held.is_empty(),
                "case {case:?}: a served create takes no grant on the key, got {held:?}"
            );
            continue;
        }
        assert_refused(
            &answered,
            case,
            403,
            "AccessDeniedException",
            NO_KMS_KEY_PERMISSION,
        );
        let held = grants_on(&emu, case, &key.arn).await;
        assert!(
            held.is_empty(),
            "case {case:?}: a refused create leaves no grant on the key, got {held:?}"
        );
    }
}

/// The names of the guardrails `ListGuardrails` reports, which is how a suite reads whether a
/// refused create left one behind.
fn listed_guardrail_names(listed: &Reply) -> Vec<String> {
    listed
        .get("guardrails")
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry.get("name").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// How many Automated Reasoning policies this account holds, as
/// `ListAutomatedReasoningPolicies` reports them: the policy's own `name` is `@sensitive`, so
/// what a suite reads to see whether a refused create left one behind is the COUNT.
async fn policy_count(emu: &Emulator, case: &str) -> usize {
    let listed = emu
        .call("GET", "/automated-reasoning-policies?maxResults=100", None)
        .await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: ListAutomatedReasoningPolicies must answer 200, got {} {:?}",
        listed.status, listed.body
    );
    listed
        .get("automatedReasoningPolicySummaries")
        .as_array()
        .map_or(0, Vec::len)
}

/// One refusal, asserted whole: the status, the wire error code and the sentence.
pub(crate) fn assert_refused(
    reply: &Reply,
    case: &str,
    status: u16,
    code: &str,
    message: &str,
) {
    assert_eq!(
        reply.status, status,
        "case {case:?}: expected HTTP {status}, got {} {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error.as_deref(),
        Some(code),
        "case {case:?}: expected {code}, got {:?}",
        reply.error
    );
    assert_eq!(
        reply.get("message"),
        json!(message),
        "case {case:?}: expected {message:?}, got {:?}",
        reply.body
    );
}
