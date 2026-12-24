// SPDX-License-Identifier: CC0-1.0

//! The KMS grant an attached, CUSTOMER-KEY-ENCRYPTED EBS volume needs on its key.
//!
//! # The rule this module implements
//!
//! A volume encrypted under a customer managed key is read and written by the INSTANCE it is
//! attached to, and that instance's virtualization infrastructure cannot use another
//! principal's key on the strength of Amazon EC2's own say-so: the authorization has to be one
//! KMS itself holds. So an attach of such a volume takes a grant on the key it is encrypted
//! under — for the infrastructure session of the instance the volume is exposed to
//! ([`instance_infrastructure_principal`]), permitting the one cryptographic use reading the
//! volume's data makes of the key (`Decrypt`, [`ATTACHMENT_GRANT_OPERATIONS`]) and constrained
//! to the one volume it was taken for, through the encryption context that use carries
//! ([`crate::state::VOLUME_ENCRYPTION_CONTEXT_KEY`], the same context entry the volume's data
//! key is drawn under) — and the end of the attachment GIVES IT BACK, because an authorization
//! outlives nothing it was taken for. `kms:ListGrants` on the key is then the record of which
//! instance may decrypt which volume, which is what a key owner audits and revokes against.
//!
//! What holds a grant is therefore not a call but a STATE: a live attachment of an encrypted
//! volume to an instance. [`settle_attached_volume_key_grants`] states that once, so every
//! path that changes which attachments exist — the attach, the detach, the delete of a volume,
//! the termination of an instance — leaves the key's grants saying the same thing, and no
//! sequence of those calls grows the key's grants.
//!
//! An attachment is LIVE while the volume holds it and both halves are still there: an
//! attachment being taken down (`detaching`) is on its way out, and an instance that has begun
//! terminating takes its attachments with it, so neither holds a grant any longer.
//!
//! Only a CUSTOMER managed key is granted on ([`kms_store::KEY_MANAGER_CUSTOMER`]): a volume
//! encrypted under an Amazon Web Services managed key is encrypted under a key the account does
//! not administer, which is not the account's key to carry an auditable authorization on.
//!
//! # Where the grant lives
//!
//! In the KMS service's own store, reached through the SAME shared engine this service's
//! handlers reach their own store through — the store `kms:CreateGrant` writes and
//! `kms:ListGrants`, `kms:ListRetirableGrants` and `kms:RevokeGrant` report and move. It is
//! written there rather than through that operation because neither principal of this grant is
//! a form `CreateGrant` takes from a caller: the grantee is an instance's infrastructure
//! session under an Amazon Web Services reserved role name and the retiring principal is this
//! service's own regional service principal
//! (`service_com_amazonaws_kms_trentservice::state::names_a_principal_arn`). The SERVICE takes
//! this grant, so no request could have made it.
//!
//! An engine handing out no KMS store records nothing: there is no KMS to hold a grant, and
//! the attach is served either way.
//!
//! LOCKING: this takes this service's store guard and the KMS store's guard, one at a time and
//! never together, and every caller calls it with its own store lock RELEASED. No KMS
//! operation reads this service's store, so the two can never be taken in opposite orders.
//!
//! # What the account's event history says about these grants
//!
//! The grant is not one a client asked for: the client called Amazon EC2, and the KMS call its
//! attachment needed was made by Amazon EC2 FOR that client. CloudTrail records such a call as
//! a call of the service that was CALLED — `eventSource` `kms.amazonaws.com`, `eventName` the
//! KMS operation — with the CALLER's own `userIdentity` and `invokedBy` naming this service,
//! which is how a key owner tells a call this service made for a client from one the client
//! made itself. The one builder of such a record is shared
//! ([`::service_common::on_behalf_of_calls`]). Recording is best effort, like every recorder in
//! this tree: an engine with no event history records nothing and the call it was made for is
//! served exactly as it would be otherwise.

use ::std::collections::HashMap;
use ::std::time::{Instant, SystemTime};

use ::service_com_amazonaws_kms_trentservice::ops::types::GrantConstraints;
use ::service_com_amazonaws_kms_trentservice::service::acted_on_keys::KEY_RESOURCE_TYPE;
use ::service_com_amazonaws_kms_trentservice::service::management_events::EVENT_SOURCE as KMS_EVENT_SOURCE;
use ::service_com_amazonaws_kms_trentservice::state as kms_store;
use ::service_common::management_events::AuditedResource;
use ::service_common::on_behalf_of_calls::{record_on_behalf_of, OnBehalfOfCall};

use super::VOLUME_ENCRYPTION_CONTEXT_KEY;

/// The Amazon Web Services reserved role an instance's virtualization infrastructure acts as
/// while it reads and writes the volumes attached to that instance.
///
/// Reserved names carry the `aws:` prefix AWS keeps for its own use, which is why this is not a
/// role the account holds and why a session of it is not a principal `kms:CreateGrant` accepts
/// from a caller (see the module docs).
pub const EC2_INFRASTRUCTURE_ROLE: &str = "aws:ec2-infrastructure";

/// What one of these grants permits: `Decrypt`, and nothing else.
///
/// The one use reading an attached volume's data makes of the key — the volume's data key is
/// held encrypted under it, so it is decrypted to be used. A grant is "a policy instrument that
/// allows Amazon Web Services principals to use KMS keys in cryptographic operations", so
/// nothing that is not such a use is in it: no management operation, and not the encrypt half,
/// which belongs to the create that drew the volume's data key rather than to the instance
/// reading it. The value is one of the KMS model's `GrantOperation` enum
/// (`smithy_query(query="shape",shape="GrantOperation",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`).
pub const ATTACHMENT_GRANT_OPERATIONS: [&str; 1] = ["Decrypt"];

/// The KMS operation that takes one of these grants, as KMS's model names it.
const CREATE_GRANT_OPERATION: &str = "CreateGrant";

/// The KMS operation that gives one back again.
const RETIRE_GRANT_OPERATION: &str = "RetireGrant";

/// Whether taking or retiring a grant only REPORTS the key: it does not — each one changes
/// which authorizations the key carries, which is what `kms:ListGrants` then reports.
const A_CHANGE_TO_THE_KEYS_GRANTS: bool = false;

/// The principal one of these grants is for: the infrastructure session of the instance
/// `instance_id` names, under the Amazon Web Services reserved role
/// [`EC2_INFRASTRUCTURE_ROLE`], in the account this emulator serves.
///
/// An assumed-role session ARN is `arn:<partition>:sts::<account>:assumed-role/<role>/<session>`
/// (`service_common::iam_role`), and the session an instance's infrastructure opens is named by
/// the instance itself — which is what makes the authorization ONE instance's: two instances
/// holding one volume hold a grant each, and retiring one leaves the other's.
#[must_use]
pub fn instance_infrastructure_principal(instance_id: &str) -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{EC2_INFRASTRUCTURE_ROLE}/{instance_id}",
        ::engine::emulator_account_id()
    )
}

/// The principal one of these grants nominates to retire it: this service, in `region`.
///
/// An AWS service principal is `<service>.amazonaws.com`, and the REGIONAL form
/// `<service>.<region>.amazonaws.com` names the service in ONE Region — which is the Region the
/// grant belongs to, since the volume, the instance and the key all answer at that Region's
/// endpoint. The namespace is this service's own, the one its ARNs and its endpoint carry.
#[must_use]
pub fn ec2_retiring_principal(region: &str) -> String {
    format!("ec2.{region}.amazonaws.com")
}

/// One LIVE attachment that needs a grant: the volume, the instance it is exposed to, and the
/// reference the volume names its encryption key by.
#[derive(Debug, Clone)]
struct GrantedAttachment {
    /// The volume the grant is constrained to, by the id this service minted for it.
    volume_id: String,
    /// The instance whose infrastructure session the grant is for.
    instance_id: String,
    /// The key the volume is encrypted under, as the volume reports it
    /// ([`crate::state::VolumeRecord::kms_key`]) — an ARN for a volume whose reference was
    /// resolved, and the reference as given otherwise, both of which KMS resolves.
    key_reference: String,
}

/// One grant this service already holds, as the KMS store reports it.
#[derive(Debug, Clone)]
struct HeldAttachmentGrant {
    /// The `GrantId` the grant is identified and retired by.
    grant_id: String,
    /// The ARN of the key the grant is on, which is what a record of the call names.
    key_arn: String,
    /// The volume the grant's encryption-context constraint is written against.
    volume_id: String,
    /// The instance the grant's grantee principal names.
    instance_id: String,
}

/// Bring the grants KMS holds for this service's volume attachments in `region` into line with
/// the attachments that exist NOW: one grant per live attachment of an encrypted volume to an
/// instance, and none anywhere else (see the module docs).
///
/// `parts` is the request of the call the CLIENT made, because that is whose identity the
/// record of each grant call names.
///
/// Called by every operation that changes which attachments exist, with this service's own
/// store lock released. Idempotent: an attachment that already holds its grant keeps the grant
/// it has rather than taking a second one.
pub fn settle_attached_volume_key_grants<Eng: Send + Sync + 'static>(
    engine: &Eng,
    parts: &::http::request::Parts,
    region: &str,
) {
    let Some(keys) = kms_store::service_state(engine) else {
        return;
    };
    let live = live_attachments(engine);

    // What was taken and what was given back, collected under the KMS guard and recorded with
    // it released: a record goes into the account's event history, which is a store of its own.
    let mut took: Vec<(GrantedAttachment, String, String)> = Vec::new();
    let mut gave_back: Vec<(String, String)> = Vec::new();
    {
        let mut store = keys.lock();
        let held: Vec<HeldAttachmentGrant> = store
            .grants_in(region)
            .into_iter()
            .filter_map(held_attachment_grant)
            .collect();
        // An attachment that is gone — detached, deleted with its volume, taken down with its
        // instance — takes its authorization with it.
        for grant in &held {
            let still_attached = live.iter().any(|attachment| {
                attachment.volume_id == grant.volume_id
                    && attachment.instance_id == grant.instance_id
            });
            if !still_attached && store.remove_grant(region, &grant.grant_id).is_some() {
                gave_back.push((grant.key_arn.clone(), grant.grant_id.clone()));
            }
        }
        for attachment in &live {
            if held.iter().any(|grant| {
                grant.volume_id == attachment.volume_id
                    && grant.instance_id == attachment.instance_id
            }) {
                continue;
            }
            let Some((key_id, key_arn)) =
                customer_managed_key(&store, region, &attachment.key_reference)
            else {
                continue;
            };
            // The KMS store is bounded, by the same bounds its own `CreateGrant` keeps: past
            // them no grant is written, exactly as that operation writes none.
            if !store.has_room_for_another_grant()
                || store.grants_for_key(region, &key_id).len() >= kms_store::MAX_GRANTS_PER_KEY
            {
                continue;
            }
            // A grant id is drawn from the OS CSPRNG, as every KMS grant id is; a platform that
            // refuses entropy leaves no grant rather than a predictable id.
            let Some(grant_id) = kms_store::mint_grant_id() else {
                continue;
            };
            store.insert_grant(kms_store::Grant {
                grant_id: grant_id.clone(),
                key_id,
                key_arn: key_arn.clone(),
                region: region.to_string(),
                issuing_account: kms_store::issuing_account_arn(),
                // "If a name was provided in the CreateGrant request, that name is returned.
                // Otherwise this value is null"
                // (`smithy_query(query="doc",shape="GrantListEntry",member="Name",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`):
                // no request made this grant, so it carries no name.
                name: None,
                creation_date: SystemTime::now(),
                grantee_principal: Some(instance_infrastructure_principal(
                    &attachment.instance_id,
                )),
                grantee_service_principal: None,
                retiring_principal: Some(ec2_retiring_principal(region)),
                retiring_service_principal: None,
                operations: ATTACHMENT_GRANT_OPERATIONS
                    .iter()
                    .map(|operation| (*operation).to_string())
                    .collect(),
                constraints: Some(attachment_grant_constraints(&attachment.volume_id)),
            });
            took.push((attachment.clone(), key_arn, grant_id));
        }
    }

    for (attachment, key_arn, grant_id) in took {
        // The grant this service took for the caller, in the account's event history: the terms
        // it was taken under, and the id KMS holds it by as what the call answered — a grant id
        // is what a key owner revokes by, and no part of it is key material.
        record(
            engine,
            parts,
            region,
            CREATE_GRANT_OPERATION,
            &key_arn,
            ::serde_json::json!({
                "keyId": key_arn,
                "granteePrincipal": instance_infrastructure_principal(&attachment.instance_id),
                "retiringPrincipal": ec2_retiring_principal(region),
                "operations": ATTACHMENT_GRANT_OPERATIONS,
                "constraints": {
                    "encryptionContextSubset": {
                        VOLUME_ENCRYPTION_CONTEXT_KEY: attachment.volume_id,
                    },
                },
            }),
            Some(::serde_json::json!({"grantId": grant_id})),
        );
    }
    for (key_arn, grant_id) in gave_back {
        record(
            engine,
            parts,
            region,
            RETIRE_GRANT_OPERATION,
            &key_arn,
            ::serde_json::json!({"keyId": key_arn, "grantId": grant_id}),
            // Retiring a grant answers nothing.
            None,
        );
    }
}

/// The constraint one of these grants carries: the volume it was taken for, named in the
/// encryption context the use of the key carries
/// ([`crate::state::VOLUME_ENCRYPTION_CONTEXT_KEY`]).
///
/// "Allow the permissions in the grant only when the encryption context in the request …
/// includes (EncryptionContextSubset) the encryption context specified in the constraint"
/// (`smithy_query(query="doc",shape="CreateGrantRequest",member="Constraints",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`),
/// which is what confines the permission to ONE volume: the volume is not the caller's to
/// choose — it is the volume being attached — so the grant permits the key's use for that
/// volume and for nothing else.
fn attachment_grant_constraints(volume_id: &str) -> GrantConstraints {
    GrantConstraints {
        encryption_context_subset: Some(HashMap::from([(
            VOLUME_ENCRYPTION_CONTEXT_KEY.to_string(),
            volume_id.to_string(),
        )])),
        ..GrantConstraints::default()
    }
}

/// Every LIVE attachment of an encrypted volume to an instance this store holds (see the module
/// docs for what makes one live).
///
/// Read off the VOLUME store, the one place an attachment lives, so what holds a grant and what
/// `DescribeVolumes` reports are the same record. The guard is taken and given back here, so
/// no caller holds it while the KMS store is reached.
fn live_attachments<Eng: Send + Sync + 'static>(engine: &Eng) -> Vec<GrantedAttachment> {
    let Some(state) = super::service_state(engine) else {
        return Vec::new();
    };
    let store = state.lock();
    let now = Instant::now();
    let mut live = Vec::new();
    for (volume_id, record) in &store.volumes {
        // A volume that is not encrypted is protected by no key, and a withdrawn one is GONE —
        // no read reports it — so neither carries an authorization on anything.
        if record.view.encrypted != Some(true) || record.is_withdrawn_at(now) {
            continue;
        }
        let Some(key_reference) = record.kms_key().filter(|key| !key.trim().is_empty()) else {
            continue;
        };
        for attachment in record.attachments_at(now) {
            // An attachment being taken down is on its way out, so it holds nothing.
            if attachment.state.as_deref() == Some(super::VOLUME_ATTACHMENT_STATE_DETACHING) {
                continue;
            }
            // An attachment to an Amazon Web Services-managed resource names no instance ("if
            // the volume is attached to an Amazon Web Services-managed resource, this parameter
            // returns null", `VolumeAttachment$InstanceId`), so there is no instance session to
            // authorize.
            let Some(instance_id) = attachment.instance_id else {
                continue;
            };
            // An instance that has begun terminating takes its attachments with it
            // ([`crate::state::ComAmazonawsEc2Amazonec2State::release_volumes_of_terminated_instances`]),
            // and one the account no longer holds has no session to authorize at all.
            let still_running = store
                .instances
                .get(&instance_id)
                .is_some_and(|instance| !instance.state.is_terminating());
            if !still_running {
                continue;
            }
            live.push(GrantedAttachment {
                volume_id: volume_id.clone(),
                instance_id,
                key_reference: key_reference.clone(),
            });
        }
    }
    live
}

/// The grant `grant` is, read as one of THIS service's attachment grants: the volume its
/// encryption-context constraint is written against and the instance its grantee principal
/// names, or `None` for any other grant on the key.
///
/// A grant is recognised by what it SAYS rather than by an id this service would have to
/// remember, so one attachment holds one grant whichever call took it, and a grant a key owner
/// revoked stays revoked.
fn held_attachment_grant(grant: &kms_store::Grant) -> Option<HeldAttachmentGrant> {
    let volume_id = grant
        .constraints
        .as_ref()
        .and_then(|constraints| constraints.encryption_context_subset.as_ref())
        .and_then(|context| context.get(VOLUME_ENCRYPTION_CONTEXT_KEY))?
        .clone();
    let instance_id = grant
        .grantee_identity()?
        .strip_prefix(&instance_infrastructure_principal(""))?
        .to_string();
    (!instance_id.is_empty()).then_some(HeldAttachmentGrant {
        grant_id: grant.grant_id.clone(),
        key_arn: grant.key_arn.clone(),
        volume_id,
        instance_id,
    })
}

/// The key id and ARN of the CUSTOMER managed key the reference `key_reference` names at
/// `region`'s KMS endpoint, or `None` when it names no key of the account, names an Amazon Web
/// Services managed key, or names a key of another Region.
///
/// The reference is resolved rather than taken as the key's name: a volume's `KmsKeyId` is "a
/// key ID, key alias, key ARN, or alias ARN" (`CreateVolumeRequest$KmsKeyId`), while a grant
/// names the key it is on by the key's own ARN, which is also what it is retired by.
fn customer_managed_key(
    store: &kms_store::ComAmazonawsKmsTrentserviceState,
    region: &str,
    key_reference: &str,
) -> Option<(String, String)> {
    match store.resolve(region, key_reference) {
        kms_store::KeyRef::Found(key) if key.key_manager == kms_store::KEY_MANAGER_CUSTOMER => {
            Some((key.key_id.clone(), key.arn.clone()))
        }
        _ => None,
    }
}

/// Record one KMS call this service made on behalf of the caller of `parts` (see the module
/// docs).
///
/// `request_parameters` states the call as the record carries it, and `response_elements` what
/// it answered with for a call whose answer a record carries.
fn record<Eng: Send + Sync + 'static>(
    engine: &Eng,
    parts: &::http::request::Parts,
    region: &str,
    operation: &str,
    key_arn: &str,
    request_parameters: ::serde_json::Value,
    response_elements: Option<::serde_json::Value>,
) {
    record_on_behalf_of(
        engine,
        parts,
        OnBehalfOfCall {
            event_name: operation.to_string(),
            event_source: KMS_EVENT_SOURCE.to_string(),
            invoked_by: crate::service::management_events::EVENT_SOURCE.to_string(),
            aws_region: region.to_string(),
            read_only: A_CHANGE_TO_THE_KEYS_GRANTS,
            request_parameters,
            response_elements,
            // The key the call was made on, which this service RESOLVED through the KMS store
            // before it made the call, so a lookup by `ResourceName` reports it as fact.
            resources: vec![AuditedResource::new(KEY_RESOURCE_TYPE, key_arn)],
            // Only a call KMS served is recorded: nothing here is refused.
            answered_as: None,
        },
        SystemTime::now(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The grantee of an attachment grant names the instance's infrastructure session, and the
    /// retiring principal names this service in the Region the grant belongs to — over several
    /// instance ids and Regions, because both are what tell one attachment's grant from
    /// another's.
    #[test]
    fn the_grant_principals_name_the_instance_and_this_service() {
        let account = ::engine::emulator_account_id();
        for instance_id in ["i-0123456789abcdef0", "i-00000000000000001", "i-abc"] {
            let grantee = instance_infrastructure_principal(instance_id);
            let expected =
                format!("arn:aws:sts::{account}:assumed-role/aws:ec2-infrastructure/{instance_id}");
            assert_eq!(
                grantee, expected,
                "case {instance_id:?}: expected {expected:?}, got {grantee:?}"
            );
        }
        for region in ["us-east-1", "eu-west-3", "ap-southeast-2"] {
            let retiring = ec2_retiring_principal(region);
            assert_eq!(
                retiring,
                format!("ec2.{region}.amazonaws.com"),
                "case {region:?}: expected this service's regional principal, got {retiring:?}"
            );
        }
    }

    /// Which grants on a key this service reads as its own: one naming an instance session and
    /// constrained to a volume is one of them, whatever else the key carries.
    #[test]
    fn only_a_volume_scoped_instance_grant_is_read_as_this_services_own() {
        let grant = |grantee: Option<String>, context: Option<(&str, &str)>| kms_store::Grant {
            grant_id: "grant-1".to_string(),
            key_id: "key-1".to_string(),
            key_arn: "arn:aws:kms:us-east-1:000000000000:key/key-1".to_string(),
            region: "us-east-1".to_string(),
            issuing_account: kms_store::issuing_account_arn(),
            name: None,
            creation_date: SystemTime::now(),
            grantee_principal: grantee,
            grantee_service_principal: None,
            retiring_principal: None,
            retiring_service_principal: None,
            operations: vec!["Decrypt".to_string()],
            constraints: context.map(|(key, value)| GrantConstraints {
                encryption_context_subset: Some(HashMap::from([(
                    key.to_string(),
                    value.to_string(),
                )])),
                ..GrantConstraints::default()
            }),
        };
        let instance = "i-0123456789abcdef0";
        let volume = "vol-0123456789abcdef0";
        /// One row: the case, the grant it stands for, and the volume and instance that grant
        /// names when it is one of this service's own.
        type GrantRow = (&'static str, kms_store::Grant, Option<(&'static str, &'static str)>);

        let cases: Vec<GrantRow> = vec![
            (
                "an attachment grant",
                grant(
                    Some(instance_infrastructure_principal(instance)),
                    Some((VOLUME_ENCRYPTION_CONTEXT_KEY, volume)),
                ),
                Some((volume, instance)),
            ),
            (
                "a grant for a role of the account, volume-scoped",
                grant(
                    Some(format!(
                        "arn:aws:sts::{}:assumed-role/reader/session-1",
                        ::engine::emulator_account_id()
                    )),
                    Some((VOLUME_ENCRYPTION_CONTEXT_KEY, volume)),
                ),
                None,
            ),
            (
                "an attachment principal with no volume constraint",
                grant(Some(instance_infrastructure_principal(instance)), None),
                None,
            ),
            (
                "an attachment principal constrained on another context key",
                grant(
                    Some(instance_infrastructure_principal(instance)),
                    Some(("aws:ecr:arn", volume)),
                ),
                None,
            ),
            (
                "a grant with no grantee at all",
                grant(None, Some((VOLUME_ENCRYPTION_CONTEXT_KEY, volume))),
                None,
            ),
            (
                "an attachment principal naming no instance",
                grant(
                    Some(instance_infrastructure_principal("")),
                    Some((VOLUME_ENCRYPTION_CONTEXT_KEY, volume)),
                ),
                None,
            ),
        ];
        for (case, grant, expected) in cases {
            let read = held_attachment_grant(&grant);
            let actual = read
                .as_ref()
                .map(|held| (held.volume_id.as_str(), held.instance_id.as_str()));
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// The constraint names the volume under the SAME encryption-context entry the volume's own
    /// data key is drawn under, so the permission is confined to that one volume.
    #[test]
    fn the_constraint_names_the_volume_under_the_data_keys_context_entry() {
        for volume_id in ["vol-0123456789abcdef0", "vol-00000000000000001"] {
            let constraints = attachment_grant_constraints(volume_id);
            let context = constraints
                .encryption_context_subset
                .unwrap_or_else(|| panic!("case {volume_id:?}: expected a context subset"));
            assert_eq!(
                context,
                HashMap::from([(
                    VOLUME_ENCRYPTION_CONTEXT_KEY.to_string(),
                    volume_id.to_string()
                )]),
                "case {volume_id:?}: expected the volume's own context entry, got {context:?}"
            );
            assert!(
                constraints.encryption_context_equals.is_none(),
                "case {volume_id:?}: the grant states no EncryptionContextEquals, got {:?}",
                constraints.encryption_context_equals
            );
        }
    }
}
