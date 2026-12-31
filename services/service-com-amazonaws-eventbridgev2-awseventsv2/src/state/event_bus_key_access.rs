// SPDX-License-Identifier: CC0-1.0

//! The customer managed key an EVENT BUS is encrypted under: whether the CALLER of a
//! request may put that key to the use the request makes of it, and the data key this
//! service holds sealed under it.
//!
//! "If you do not specify a customer managed key identifier, EventBridge uses an Amazon
//! Web Services owned key to encrypt events on the event bus"
//! (`EncryptionConfiguration$KmsKeyIdentifier`), so a bus that DOES name one has its
//! events sealed under a key the account owns — and every authority over such a key is
//! AWS KMS's: the key's own policy, the identity-based policies of the principal asking,
//! the grants in force on it.
//!
//! # What this module decides
//!
//! Each cryptographic operation on that key that a call performs, or commits the bus to,
//! has to be one those authorities permit the CALLING principal:
//!
//! * a key being configured on a bus, and a key already in force, hold the bus's data key,
//!   which opening takes [`DECRYPT_OPERATION`] — so a create naming a key, and a publish
//!   onto a bus encrypted under one, are judged on that operation;
//! * a key a CHANGE moves the bus onto takes the data key on, which sealing it under that
//!   key takes [`ENCRYPT_OPERATION`], while the key it moves OFF has to be opened first —
//!   so a key change is judged on both, each against its own key.
//!
//! A caller the authorities withhold one of those from is refused
//! ([`KMS_ACCESS_DENIED_MESSAGE`]) with nothing written and nothing published, because a
//! bus configured on a key its own caller cannot use would report events as encrypted
//! under a key that encrypts nothing for them, and the failure would surface later or
//! never.
//!
//! The decision itself is KMS's OWN
//! ([`kms_authorization::authorize_use`]) over the key record that service's handlers
//! wrote, so `PutKeyPolicy`, `CreateGrant` and an IAM policy change move it with nothing
//! else changed and the two services cannot disagree about what an authority says. The
//! use is one this service makes for the caller while serving its request, so it is judged
//! as arriving THROUGH this service ([`kms_authorization::RequestedUse::through_service`],
//! which is what a statement scoped by `kms:ViaService` is written against) under the
//! encryption context naming the bus ([`EVENT_BUS_CONTEXT_ENTRY`]).
//!
//! The emulator refuses only what it can SHOW, so each of these is evidence of nothing and
//! lets the call through: an engine carrying no KMS store beside this service, an
//! identifier the KMS store holds no key for — which may name a key of another account or
//! Region — and a key the account does not manage itself, whose policy AWS manages for the
//! service that owns it.
//!
//! # The bus's data key
//!
//! A bus on a customer managed key holds one data key ([`BusDataKey`]), sealed under that
//! key under the bus's own encryption context, and only that key opens it. It is minted the
//! first time a bus is configured onto a customer managed key and REWRAPPED when the bus
//! moves to another: the held copy is opened under the key going out of force and sealed
//! again under the one coming in, which is what makes the new key the only one that opens
//! the bus's data from then on. A bus moved back to the Amazon Web Services owned key
//! holds none.
//!
//! Those calls are not calls a client made, and not ones this service made on a client's
//! behalf either: they are made for a RESOURCE of the account — a rewrap years after the
//! create that stated the key — so the account's event history records them with the
//! service as the identity, `eventSource` `kms.amazonaws.com` and `eventName` the KMS
//! operation, and a `userIdentity` that is this service's principal alone
//! ([`::service_common::on_behalf_of_calls::record_by_service_principal`]). Each record
//! names the key in its `Resources`, so a lookup by that key reports it. No record carries
//! key material. Recording is best effort, like every recorder in this tree.
//!
//! LOCKING: the KMS store is taken with no guard of this service's store held, and this
//! service's own store is then taken on its own for the one write — the order every other
//! reader of that store keeps.

use ::std::collections::HashMap;
use ::std::time::SystemTime;

use ::service_com_amazonaws_kms_trentservice::state as kms_store;
use ::service_com_amazonaws_kms_trentservice::state::authorization as kms_authorization;
use ::service_common::management_events::AuditedResource;
use ::service_common::on_behalf_of_calls::{record_by_service_principal, ServicePrincipalApiCall};

use crate::service::types_local::AccessDeniedException;

/// The whole `Message` of the `AccessDeniedException` answered when the authorities KMS
/// holds over an event bus's key withhold from the CALLER the use the request makes of it.
///
/// `AccessDeniedException` documents that "This error is also returned when the operation
/// cannot use the AWS KMS key for the event bus", and the message says WHICH of those it
/// was: the reason code, then the sentence of that reason — the same form the key that is
/// not there is stated in ([`super::KMS_KEY_NOT_FOUND_MESSAGE`]).
///
/// FIXED text of that error class: neither the key, nor the operation, nor the calling
/// identity is interpolated into it.
pub const KMS_ACCESS_DENIED_MESSAGE: &str =
    "KMS_ACCESS_DENIED: The caller is not authorized to use the event bus's KMS key.";

/// The `AccessDeniedException` every operation that puts an event bus's key to use answers
/// when the authorities over that key withhold the use from this caller.
#[must_use]
pub fn kms_access_denied() -> AccessDeniedException {
    AccessDeniedException {
        message: Some(KMS_ACCESS_DENIED_MESSAGE.to_string()),
    }
}

/// The encryption-context entry this service binds an event bus's cryptographic operations
/// to: the ARN of the bus the data belongs to. A key policy statement or a grant
/// conditioned on it is claimed for that one bus and for no other, which is the scoping an
/// account writes a bus key with.
///
/// The entry's NAME is this service's own resource namespace: `aws:`, then the
/// `arnNamespace` of its `aws.api#service` trait ([`super::ARN_SERVICE`]), then the
/// resource type its bus ARNs carry ([`super::ARN_RESOURCE_TYPE`]) and `arn` — which is
/// why a V2 bus is named under `event-busv2` where the EventBridge endpoint's bus is named
/// under `event-bus`. [`the_context_entry_is_this_services_bus_resource`] holds it to that.
pub const EVENT_BUS_CONTEXT_ENTRY: &str = "aws:events:event-busv2:arn";

/// The service principal this service's own calls on a bus's key are made as, and the name
/// a key policy grants it by.
///
/// Built on this service's ARN namespace (`events`, the `arnNamespace` of its
/// `aws.api#service` trait), which is the name the EventBridge service is written under
/// wherever a document names it (`state::subscriber_delivery` states the role-trust side of
/// the same reading).
pub const SERVICE_PRINCIPAL: &str = "events.amazonaws.com";

/// The KMS operation that OPENS what a key sealed, which reading a bus's data key takes.
pub const DECRYPT_OPERATION: &str = "Decrypt";

/// The KMS operation that SEALS material under a key, which taking a bus's data key onto a
/// key the bus is moving to takes.
pub const ENCRYPT_OPERATION: &str = "Encrypt";

/// The KMS operation that MINTS a data key under a key, which a bus takes the first time it
/// is configured onto a customer managed key: "GenerateDataKey returns a unique symmetric
/// data key for use outside of KMS", which is how a service encrypts data under a customer
/// managed key.
pub const GENERATE_DATA_KEY_OPERATION: &str = "GenerateDataKey";

/// The `eventSource` of the service these calls are made TO, in CloudTrail's
/// `<endpoint-prefix>.amazonaws.com` form.
const KMS_EVENT_SOURCE: &str = "kms.amazonaws.com";

/// The resource type an event's `Resources` names a KMS key under, in the
/// `AWS::<service>::<resource>` form CloudTrail reports — the type the key service's own
/// records name a key by.
const KMS_KEY_RESOURCE_TYPE: &str = "AWS::KMS::Key";

/// Whether a cryptographic operation on a KMS key only REPORTS the key: it changes nothing
/// the account holds, which is what CloudTrail records as the event's `readOnly`.
const A_KEY_CALL_IS_READ_ONLY: bool = true;

/// The `KeySpec` of the data key a bus holds, as KMS names the width of a symmetric data
/// key it mints.
const DATA_KEY_SPEC: &str = "AES_256";

/// The encryption algorithm every call on a bus's key is made under: "the default value,
/// SYMMETRIC_DEFAULT, is the algorithm used for symmetric encryption KMS keys", and a bus's
/// key is a symmetric encryption key.
const ENCRYPTION_ALGORITHM: &str = "SYMMETRIC_DEFAULT";

/// ONE use a request makes of ONE key: the identifier the bus names that key by, and the
/// KMS operation that use performs on it.
#[derive(Debug, Clone, Copy)]
pub struct KeyUse<'a> {
    /// The key identifier, in whichever of the four spellings the bus names it by.
    pub identifier: &'a str,
    /// The KMS operation the use performs — one of [`DECRYPT_OPERATION`],
    /// [`ENCRYPT_OPERATION`] and [`GENERATE_DATA_KEY_OPERATION`].
    pub operation: &'a str,
}

/// The encryption context a call on the key of the bus `bus_arn` is made under (see the
/// module docs).
#[must_use]
pub fn encryption_context(bus_arn: &str) -> HashMap<String, String> {
    HashMap::from([(
        EVENT_BUS_CONTEXT_ENTRY.to_string(),
        bus_arn.to_string(),
    )])
}

/// Whether the authorities KMS holds withhold any of `uses` from the CALLER of this
/// request — the one decision every operation that puts an event bus's key to use takes
/// before it writes or publishes anything.
///
/// `region` is the Region the call was signed for, which is where a key named by an id or
/// an alias lives; `bus_arn` is the bus the use is for, which is the encryption context
/// every one of these calls carries.
///
/// `false` — refuse nothing — for every use this emulator cannot show was withheld: see
/// the module docs for which those are.
///
/// Call it with NO store of this service locked: the KMS guard is taken here and released
/// before it answers.
#[must_use]
pub fn withheld_from_caller<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bus_arn: &str,
    uses: &[KeyUse<'_>],
) -> bool {
    if uses.iter().all(|use_of| use_of.identifier.is_empty()) {
        return false;
    }
    let Some(keys) = kms_store::service_state(engine) else {
        // Visible to an operator: a lookup nothing answered lets the call through, so
        // without this line it would be indistinguishable from an authority that allowed
        // it.
        ::tracing::warn!(
            "no KMS service is mounted beside EventBridge V2; an event bus's customer managed \
             key is put to use unauthorized"
        );
        return false;
    };
    // Who this request speaks for and what the authorities in force on that principal say
    // is read through the KEY service's own reading of a caller
    // ([`kms_authorization::caller`]), which reaches the STS and IAM stores — so it is
    // resolved before the key store's guard is taken.
    let caller = kms_authorization::caller(engine, ctx);
    let via_service = via_service(region);
    let context = encryption_context(bus_arn);
    let store = keys.lock();
    uses.iter()
        .filter(|use_of| !use_of.identifier.is_empty())
        .any(|use_of| {
            let kms_store::KeyRef::Found(key) = store.resolve(region, use_of.identifier) else {
                return false;
            };
            if key.key_manager != kms_store::KEY_MANAGER_CUSTOMER {
                return false;
            }
            let withheld = kms_authorization::authorize_use(
                &caller,
                &store,
                region,
                key,
                kms_authorization::RequestedUse::through_service(use_of.operation, &via_service),
                Some(&context),
                None,
            )
            .err();
            if let Some(reason) = withheld.as_deref() {
                // WHICH authority withheld it is diagnostic: the caller is told which
                // permission to repair, in the one sentence this error class carries.
                ::tracing::debug!(
                    operation = use_of.operation,
                    reason,
                    "the authorities over an event bus's KMS key withhold this use from the caller"
                );
            }
            withheld.is_some()
        })
}

/// The regional endpoint name this service reaches a key through — the value of
/// `kms:ViaService` for a call it makes on a caller's behalf.
fn via_service(region: &str) -> String {
    format!("{}.{region}.amazonaws.com", super::ARN_SERVICE)
}

/// Whether the authorities KMS holds over the key the bus `bus_arn` is encrypted under
/// withhold a PUBLICATION onto it from the caller of this request.
///
/// Every event on such a bus is sealed under that key and opened under it again, so the
/// use a publish makes of it is [`DECRYPT_OPERATION`] on the key in force. `false` for a
/// bus on the Amazon Web Services owned key, for a bus this store does not hold — a
/// publish onto which is refused as the resource it names — and for every use this
/// emulator cannot show was withheld.
///
/// The store's guard is taken for the key lookup alone and released before the key
/// service's is, which is the order every reader of that store keeps.
#[must_use]
pub fn publication_withheld<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    store: &::engine::ServiceState<super::ComAmazonawsEventbridgev2Awseventsv2State>,
    bus_arn: &str,
) -> bool {
    let Some(identifier) = store
        .lock()
        .bus(bus_arn)
        .and_then(super::EventBus::encryption_key_identifier)
    else {
        return false;
    };
    withheld_from_caller(
        engine,
        ctx,
        &super::request_region(ctx),
        bus_arn,
        &[KeyUse {
            identifier: &identifier,
            operation: DECRYPT_OPERATION,
        }],
    )
}

/// The data key ONE event bus holds: sealed under the bus's customer managed key, under
/// the bus's own encryption context, so only that key opens it.
#[derive(Clone)]
pub struct BusDataKey {
    /// The ARN of the KMS key the data key is sealed under, as the key service reports
    /// that key.
    pub key_arn: String,
    /// The sealed copy of the data key.
    sealed: Vec<u8>,
}

impl ::std::fmt::Debug for BusDataKey {
    /// The sealed copy is rendered as its LENGTH: nothing reads key material, sealed or
    /// not, out of a debug line.
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("BusDataKey")
            .field("key_arn", &self.key_arn)
            .field("sealed_bytes", &self.sealed.len())
            .finish()
    }
}

impl BusDataKey {
    /// How many bytes the sealed copy carries, which is what a reader of this record can
    /// learn about it without the key that opens it.
    #[must_use]
    pub fn sealed_len(&self) -> usize {
        self.sealed.len()
    }
}

/// Put the bus `bus_arn`'s data key in force under the key `identifier` names, and report
/// the calls that took in the account's event history.
///
/// Rewraps rather than replaces where the bus already holds one: the held copy is opened
/// under the key that sealed it and sealed again under this one, so the data key itself
/// survives the key change and only the new key opens it afterwards. A bus holding none —
/// one moving off the Amazon Web Services owned key — has one minted under the new key
/// instead.
///
/// Nothing is held, and nothing is reported, where the key cannot be put to use at all: an
/// engine with no KMS store, an identifier that store holds no key for, a key that is not a
/// symmetric encryption key or whose key state admits no cryptographic operation, and a bus
/// this store no longer holds by the time the sealed copy is written.
///
/// Call it with NO store of this service locked (see the module docs).
pub fn put_key_in_force<Eng: Send + Sync + 'static>(
    engine: &Eng,
    store: &::engine::ServiceState<super::ComAmazonawsEventbridgev2Awseventsv2State>,
    region: &str,
    bus_arn: &str,
    identifier: &str,
) {
    // The data key the bus holds now, read and released before the key store is reached.
    let held = store
        .lock()
        .bus(bus_arn)
        .and_then(|bus| bus.data_key.clone());
    let Some(rewrapped) = sealed_data_key(engine, region, bus_arn, identifier, held.as_ref()) else {
        return;
    };
    if !store
        .lock()
        .hold_bus_data_key(bus_arn, Some(rewrapped.data_key))
    {
        return;
    }
    record_key_calls(engine, region, bus_arn, &rewrapped.calls);
}

/// Take the bus `bus_arn`'s data key out of force: a bus back on the Amazon Web Services
/// owned key holds none of its own.
pub fn take_key_out_of_force(
    store: &::engine::ServiceState<super::ComAmazonawsEventbridgev2Awseventsv2State>,
    bus_arn: &str,
) {
    store.lock().hold_bus_data_key(bus_arn, None);
}

/// What sealing a bus's data key under a key came to: the sealed copy, and the KMS calls it
/// took.
struct Rewrapped {
    /// The data key as the bus now holds it.
    data_key: BusDataKey,
    /// The calls this service made on a key, each as the operation and the key's own ARN,
    /// in the order they were made.
    calls: Vec<(&'static str, String)>,
}

/// The bus's data key sealed under the key `identifier` names, with the calls that took.
///
/// The one place this service seals a bus's data key, so every path that puts a key in
/// force asks the same thing of the same key under the same encryption context.
fn sealed_data_key<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    bus_arn: &str,
    identifier: &str,
    held: Option<&BusDataKey>,
) -> Option<Rewrapped> {
    if identifier.is_empty() {
        return None;
    }
    let keys = kms_store::service_state(engine)?;
    let context = encryption_context(bus_arn);
    let mut calls: Vec<(&'static str, String)> = Vec::new();
    // The guard on the key service's store is BOUND to this block, so it is released
    // before anything is held or recorded with what was sealed under it.
    let (key_arn, sealed) = {
        let store = keys.lock();
        let kms_store::KeyRef::Found(key) = store.resolve(region, identifier) else {
            return None;
        };
        // What a key admits is the key service's own judgement: a key that is not a
        // symmetric encryption key seals no data key under an encryption context, and one
        // whose key state admits no cryptographic operation admits none of these either.
        if !key.is_symmetric_encryption() || !key.is_usable() {
            return None;
        }
        // The data key itself: the one the bus already holds, opened under the key that
        // sealed it, or a fresh one minted under this key for a bus that holds none.
        let rewrapped = held
            .and_then(|held| Some((held, opened(&store, region, held, &context)?)))
            .map(|(held, material)| {
                calls.push((DECRYPT_OPERATION, held.key_arn.clone()));
                calls.push((ENCRYPT_OPERATION, key.arn.clone()));
                material
            });
        let material = match rewrapped {
            Some(material) => material,
            None => {
                calls.push((GENERATE_DATA_KEY_OPERATION, key.arn.clone()));
                kms_store::random_bytes(kms_store::MATERIAL_LEN)?
            }
        };
        (key.arn.clone(), kms_store::seal(key, &material, Some(&context))?)
    };
    Some(Rewrapped {
        data_key: BusDataKey { key_arn, sealed },
        calls,
    })
}

/// The data key `held` carries, opened under the key that sealed it — `None` where that
/// key no longer opens it: a key this endpoint has stopped holding, one whose material is
/// gone, or a sealed copy another context authenticated.
fn opened(
    store: &kms_store::ComAmazonawsKmsTrentserviceState,
    region: &str,
    held: &BusDataKey,
    context: &HashMap<String, String>,
) -> Option<Vec<u8>> {
    let kms_store::KeyRef::Found(previous) = store.resolve(region, &held.key_arn) else {
        return None;
    };
    if !previous.is_usable() {
        return None;
    }
    let envelope = kms_store::parse_envelope(&held.sealed)?;
    Some(kms_store::unseal(previous, &envelope, Some(context))?.plaintext)
}

/// Record each call in `calls` in the account's event history, as a call this service made
/// as its own service principal for the bus `bus_arn` (see the module docs).
fn record_key_calls<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    bus_arn: &str,
    calls: &[(&'static str, String)],
) {
    let now = SystemTime::now();
    for (operation, key_arn) in calls {
        record_by_service_principal(
            engine,
            ServicePrincipalApiCall {
                event_name: (*operation).to_string(),
                event_source: KMS_EVENT_SOURCE.to_string(),
                principal: SERVICE_PRINCIPAL.to_string(),
                aws_region: region.to_string(),
                read_only: A_KEY_CALL_IS_READ_ONLY,
                request_parameters: request_parameters(operation, key_arn, bus_arn),
                // The answer is a data key and its ciphertext, which no record carries.
                response_elements: None,
                // The KEY the call acted on, which this service resolved before it made
                // the call: a lookup by that key reports this record.
                resources: vec![AuditedResource::new(KMS_KEY_RESOURCE_TYPE, key_arn)],
                // Only a call the key service SERVED is recorded here.
                answered_as: None,
            },
            now,
        );
    }
}

/// The parameters one of these calls carried, as its record's `requestParameters`: the key
/// it named, the terms the call was made under, and the encryption context that binds it to
/// its bus — never the material itself.
fn request_parameters(operation: &str, key_arn: &str, bus_arn: &str) -> ::serde_json::Value {
    let mut parameters = ::serde_json::json!({
        "keyId": key_arn,
        "encryptionContext": { EVENT_BUS_CONTEXT_ENTRY: bus_arn },
    });
    // A data-key mint states the WIDTH of the key it asks for; a call on material already
    // in hand states the algorithm it is sealed or opened under.
    let (member, value) = if operation == GENERATE_DATA_KEY_OPERATION {
        ("keySpec", DATA_KEY_SPEC)
    } else {
        ("encryptionAlgorithm", ENCRYPTION_ALGORITHM)
    };
    if let Some(object) = parameters.as_object_mut() {
        object.insert(member.to_string(), ::serde_json::json!(value));
    }
    parameters
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One symmetric encryption key of `region`, minted in the key service's own store
    /// under its default key policy, as its `CreateKey` mints one.
    fn minted_key(
        store: &mut kms_store::ComAmazonawsKmsTrentserviceState,
        region: &str,
        key_id: &str,
    ) -> String {
        let key = kms_store::Cmk::new(
            key_id.to_string(),
            region.to_string(),
            String::new(),
            kms_store::KEY_USAGE_ENCRYPT_DECRYPT.to_string(),
            kms_store::KEY_SPEC_SYMMETRIC_DEFAULT.to_string(),
            kms_store::ORIGIN_AWS_KMS.to_string(),
            false,
            kms_store::default_key_policy(),
            ::std::collections::BTreeMap::new(),
            kms_store::KeyMaterial::Aes256([0x5a; kms_store::MATERIAL_LEN]),
        );
        let arn = key.arn.clone();
        store.insert_key(key);
        arn
    }

    /// RULE: the encryption-context entry a bus's cryptographic operations are bound to
    /// names THIS service's own bus resource — `aws:<arn namespace>:<resource type>:arn` —
    /// so it cannot drift from the ARNs this service mints its buses under.
    #[test]
    fn the_context_entry_is_this_services_bus_resource() {
        let derived = format!(
            "aws:{}:{}:arn",
            super::super::ARN_SERVICE,
            super::super::ARN_RESOURCE_TYPE
        );
        assert_eq!(
            EVENT_BUS_CONTEXT_ENTRY, derived,
            "case \"the bus encryption context\": expected {derived}, got \
             {EVENT_BUS_CONTEXT_ENTRY}"
        );
    }

    /// RULE: the data key a bus holds is sealed under the bus's own key and opens under
    /// that key alone, under that bus's own encryption context — so a key change REWRAPS
    /// the same data key and nothing else opens it afterwards.
    #[test]
    fn a_bus_data_key_is_sealed_under_its_key_and_bound_to_its_bus() {
        let region = "us-west-2";
        let engine = ::engine::InMemoryEngine::new();
        let keys = kms_store::service_state(&engine).expect("the engine carries the key store");
        let (first, second) = {
            let mut store = keys.lock();
            (
                minted_key(&mut store, region, "11111111-1111-1111-1111-111111111111"),
                minted_key(&mut store, region, "22222222-2222-2222-2222-222222222222"),
            )
        };
        let bus_arn = super::super::event_bus_arn(region, "sealed-bus", &"a".repeat(25));

        // Minted under the first key: a bus holding no data key yet.
        let minted = sealed_data_key(&engine, region, &bus_arn, &first, None)
            .expect("a usable key mints the bus's data key");
        assert_eq!(
            (minted.data_key.key_arn.as_str(), minted.calls.len()),
            (first.as_str(), 1),
            "case \"a bus taking its first key\": expected one call on {first}, got {:?}",
            minted.calls
        );
        assert_eq!(
            minted.calls.first().map(|(operation, _)| *operation),
            Some(GENERATE_DATA_KEY_OPERATION),
            "case \"a bus taking its first key\": expected a data-key mint, got {:?}",
            minted.calls
        );

        // The material it sealed, read back through the key service's own reader.
        let store = keys.lock();
        let context = encryption_context(&bus_arn);
        let material = opened(&store, region, &minted.data_key, &context)
            .expect("the sealed copy opens under its own key and context");
        assert_eq!(
            material.len(),
            kms_store::MATERIAL_LEN,
            "case \"the minted data key\": expected {} bytes, got {}",
            kms_store::MATERIAL_LEN,
            material.len()
        );
        // And under ANOTHER bus's context it opens for nobody.
        let foreign = encryption_context(&super::super::event_bus_arn(
            region,
            "another-bus",
            &"b".repeat(25),
        ));
        assert!(
            opened(&store, region, &minted.data_key, &foreign).is_none(),
            "case \"another bus's context\": a bus's data key must not open under it"
        );
        drop(store);

        // Rewrapped onto the second key: the SAME data key, sealed under the new key, and
        // two calls — the open under the old key and the seal under the new one.
        let rewrapped = sealed_data_key(
            &engine,
            region,
            &bus_arn,
            &second,
            Some(&minted.data_key),
        )
        .expect("a key change rewraps the bus's data key");
        assert_eq!(
            rewrapped.data_key.key_arn, second,
            "case \"a key change\": expected the data key sealed under {second}, got {:?}",
            rewrapped.data_key
        );
        let operations: Vec<&str> = rewrapped
            .calls
            .iter()
            .map(|(operation, _)| *operation)
            .collect();
        assert_eq!(
            operations,
            vec![DECRYPT_OPERATION, ENCRYPT_OPERATION],
            "case \"a key change\": expected the old key opened and the new key sealed, got {:?}",
            rewrapped.calls
        );
        let store = keys.lock();
        let moved = opened(&store, region, &rewrapped.data_key, &context)
            .expect("the rewrapped copy opens under the new key");
        assert_eq!(
            moved, material,
            "case \"a key change\": the rewrap must carry the same data key over"
        );
    }
}
