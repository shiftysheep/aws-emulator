// SPDX-License-Identifier: CC0-1.0

//! WHERE a Site-to-Site VPN tunnel's pre-shared key is kept: in the Site-to-Site VPN service
//! itself, or in the account's own Amazon Web Services Secrets Manager store.
//!
//! "Specifies the storage mode for the pre-shared key (PSK). Valid values are `Standard`
//! (stored in the Site-to-Site VPN service) or `SecretsManager` (stored in Amazon Web Services
//! Secrets Manager)" (`CreateVpnConnectionRequest$PreSharedKeyStorage`, and the same member on
//! `ModifyVpnTunnelOptions`). So the member names a PLACE, one of two, and the place decides
//! where the key of the tunnels it covers lives:
//!
//! * `Standard` — the key is the Site-to-Site VPN service's own, reported on the connection's
//!   tunnel options (`TunnelOption$PreSharedKey`), which is where every key this service mints
//!   sits until something moves it.
//! * `SecretsManager` — the key is held in a secret of the account, and the connection reports
//!   that secret instead: "The Amazon Resource Name (ARN) of the Secrets Manager secret
//!   storing the pre-shared key(s) for the VPN connection" (`VpnConnection$PreSharedKeyArn`).
//!   The secret stores one JSON field per tunnel, keyed by the tunnel's own outside IP address
//!   — which is the name every tunnel-scoped operation of this service names a tunnel by
//!   ("The external IP address of the VPN tunnel",
//!   `GetActiveVpnTunnelStatusRequest$VpnTunnelOutsideIpAddress`) — so a reader of the secret
//!   can tell which tunnel each key authenticates.
//!
//! A key is therefore in ONE place at a time: moving a tunnel to `SecretsManager` storage puts
//! its key in the secret and takes it off the reported tunnel options, and moving it back to
//! `Standard` does the reverse. The secret is the one home of the keys it holds, so which
//! tunnels are in it is read from the secret itself rather than from a second record kept
//! here ([`tunnel_keys_in_secret`]).
//!
//! The secret is a real secret of the emulated Secrets Manager, written through that service's
//! OWN state accessor in the shared engine — the way this crate reaches every resource another
//! service owns — so `DescribeSecret`, `ListSecrets` and `GetSecretValue` answer for the ARN a
//! connection reports, and nothing of it exists only inside this service's records. It is a
//! secret this service OWNS rather than one the account created: it reports this service as its
//! `OwningService` and is named under the prefix AWS reserves for such a secret, `<service>!…`,
//! a form no caller's own `CreateSecret` can mint.
//!
//! LOCKING. The Secrets Manager store's lock is taken for the shortest span that performs the
//! read or the write, nothing is awaited under it, and a caller may hold this service's own
//! guard across the call, so the order is always EC2-then-Secrets Manager; Secrets Manager
//! never reaches this service, so no cycle exists. A store this emulator cannot reach at all —
//! an engine that is not the in-memory one — holds no secret to put a key in, which is why
//! every write here answers whether it stored anything.

use std::collections::BTreeMap;
use std::time::SystemTime;

use ::service_com_amazonaws_secretsmanager_secretsmanager::state as secrets;

use super::*;

/// The storage mode whose pre-shared keys Amazon Web Services Secrets Manager holds:
/// "`SecretsManager` (stored in Amazon Web Services Secrets Manager)"
/// (`PreSharedKeyStorage`).
pub const PRE_SHARED_KEY_STORAGE_SECRETS_MANAGER: &str = "SecretsManager";

/// The storage modes `PreSharedKeyStorage` publishes, in the order its documentation lists
/// them: "Valid values are Standard … or SecretsManager".
///
/// The member is a plain string rather than a modelled enum, so the catalog is stated here —
/// once, for both operations that take it — and a value outside it is refused by the one
/// screen below.
pub const PRE_SHARED_KEY_STORAGE_MODES: &[&str] = &[
    PRE_SHARED_KEY_STORAGE_STANDARD,
    PRE_SHARED_KEY_STORAGE_SECRETS_MANAGER,
];

/// The storage mode a request asked for, or the refusal a value outside the published catalog
/// earns.
///
/// `None` is a request that named no mode at all, which asks for no move: a create then stores
/// its keys where this service mints them, and a modify leaves the tunnel's key where it
/// already is. The refusal is the one this crate words for a value a VPN member does not take
/// ([`invalid_vpn_option_value`]), naming the member, the value the request sent and the
/// catalog that member publishes.
pub fn requested_pre_shared_key_storage<E>(
    requested: Option<&str>,
) -> Result<Option<&str>, Scaffolded<E>> {
    let Some(requested) = requested else {
        return Ok(None);
    };
    if !PRE_SHARED_KEY_STORAGE_MODES.contains(&requested) {
        return Err(invalid_vpn_option_value(
            "preSharedKeyStorage",
            &requested,
            &format!("one of {}", PRE_SHARED_KEY_STORAGE_MODES.join(", ")),
        ));
    }
    Ok(Some(requested))
}

/// The service id the key secrets report as their `OwningService`, and the prefix their names
/// are reserved under: `s2svpn`, the AWS Site-to-Site VPN service — the service that holds a
/// connection's pre-shared keys and therefore owns the secret they are stored in, as the
/// recorded corpus has Secrets Manager reporting it (in the behavioral corpus
/// `simparity-behavioral-aws-v1`, the checks
/// `ec2__secretsmanager.one-tunnel-moved-to-secrets-manager-storage-leaves-the-other-key-\
/// standard` and `ec2__secretsmanager.tunnel-status-for-an-address-outside-the-psk-secret-\
/// rejected`).
///
/// NOT this API's own `ec2` namespace: `OwningService` is "the ID of the service that created
/// this secret", and the service that stores a Site-to-Site VPN pre-shared key is the VPN
/// service whose API this is a part of, not the whole of Amazon EC2.
const OWNING_SERVICE_ID: &str = "s2svpn";

/// The name of the secret holding the pre-shared keys of ONE VPN connection.
///
/// Under the prefix AWS reserves for a secret an Amazon Web Services service creates and
/// manages, `<service>!…` ([`secrets::service_owned::SERVICE_OWNED_NAME_MARK`]), then the
/// connection the keys belong to and what the secret holds — the form the recorded corpus has
/// Secrets Manager reporting for one, `s2svpn!<vpn connection id>-…` (in the behavioral corpus
/// `simparity-behavioral-aws-v1`, the check
/// `ec2__secretsmanager.tunnel-status-for-an-address-outside-the-psk-secret-rejected`). So one
/// account's secrets say which connection each is for and two connections never contend for one
/// name.
///
/// A pure function of the connection id, which is this store's own: the same connection names
/// the same secret on every call, so a second tunnel moving into that storage writes the secret
/// the first one created rather than minting another.
#[must_use]
pub fn pre_shared_key_secret_name(vpn_connection_id: &str) -> String {
    format!(
        "{OWNING_SERVICE_ID}{mark}{vpn_connection_id}-pre-shared-keys",
        mark = secrets::service_owned::SERVICE_OWNED_NAME_MARK
    )
}

/// The pre-shared keys the secret `secret_arn` names holds, by the outside IP address of the
/// tunnel each belongs to.
///
/// WHICH tunnels are in `SecretsManager` storage is read from the secret itself: the document
/// states one field per tunnel whose key it holds, so the secret is the one home of those keys
/// and this service keeps no second copy of them. A secret this emulator cannot reach, one the
/// account no longer holds, one on its way out of service, and one whose value a customer
/// managed key sealed all answer the empty map — no key is reported from evidence that is not
/// there.
pub fn tunnel_keys_in_secret<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    secret_arn: &str,
) -> BTreeMap<String, String> {
    let Some(state) = secrets::service_state(engine) else {
        return BTreeMap::new();
    };
    let store = state.lock();
    let Some(secret) = store
        .get(region, secret_arn)
        .filter(|secret| !secret.scheduled_for_deletion())
    else {
        return BTreeMap::new();
    };
    let Some(value) = secret
        .version_with_stage(secrets::STAGE_CURRENT)
        .and_then(|version| version.value.in_the_clear())
    else {
        return BTreeMap::new();
    };
    let (text, _) = value.into_members();
    let Some(::serde_json::Value::Object(fields)) = text
        .as_deref()
        .and_then(|text| ::serde_json::from_str(text).ok())
    else {
        return BTreeMap::new();
    };
    fields
        .into_iter()
        .filter_map(|(address, key)| match key {
            ::serde_json::Value::String(key) => Some((address, key)),
            _ => None,
        })
        .collect()
}

/// The document a key secret stores: one field per tunnel, keyed by that tunnel's outside IP
/// address and holding the key that tunnel authenticates with.
fn key_document(keys: &BTreeMap<String, String>) -> String {
    let fields: ::serde_json::Map<String, ::serde_json::Value> = keys
        .iter()
        .map(|(address, key)| {
            (
                address.clone(),
                ::serde_json::Value::String(key.clone()),
            )
        })
        .collect();
    ::serde_json::Value::Object(fields).to_string()
}

/// Store `keys` as the current value of the pre-shared key secret of `vpn_connection_id`,
/// creating that secret when the connection has none yet, and answer the ARN Secrets Manager
/// holds it under — `None` when nothing was stored, which leaves every key where it was.
///
/// The ARN is Secrets Manager's to allocate, from its own allocator
/// ([`secrets::authorization::created_secret_arn`]): the name plus the hyphen and six random
/// characters that service appends when it creates a secret, which is the ARN form every other
/// caller of it reports. A connection whose secret already exists keeps that secret and that
/// ARN — the new value is staked on it as another `AWSCURRENT` version, the way any write of a
/// secret's value is — so moving a second tunnel's key in does not mint a second secret.
pub fn store_tunnel_keys_in_secret<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    vpn_connection_id: &str,
    keys: &BTreeMap<String, String>,
) -> Option<String> {
    let state = secrets::service_state(engine)?;
    let now = SystemTime::now();
    let name = pre_shared_key_secret_name(vpn_connection_id);
    // Allocated before the store's guard is taken, because allocating a secret's ARN is itself
    // a read of that store.
    let arn = secrets::authorization::created_secret_arn(engine, region, &name, now);
    let value = secrets::envelope::SecretValue::from_request(Some(&key_document(keys)), None)?;
    let version = |kms_key_id: Option<String>| secrets::SecretVersion {
        version_id: secrets::new_version_id(),
        value: secrets::envelope::StoredValue::as_sent(&value),
        version_stages: vec![secrets::STAGE_CURRENT.to_string()],
        created_date: now,
        // Never retrieved yet: `LastAccessedDate` "is omitted if the secret has never been
        // retrieved".
        last_accessed_date: None,
        kms_key_id,
    };
    let mut store = state.lock();
    if let Some(held) = store.get_mut(region, &arn) {
        let kms_key_id = held.kms_key_id.clone();
        held.put_version(version(kms_key_id), now);
        return Some(held.arn.clone());
    }
    let mut secret = secrets::Secret::new(name, arn.clone(), region.to_string(), now);
    // "The Amazon Web Services KMS key that Secrets Manager uses to encrypt the secret value":
    // a secret nothing named a key for is on the Amazon Web Services managed key Secrets
    // Manager itself reports for one ([`secrets::DEFAULT_KMS_KEY_ALIAS`]).
    secret.kms_key_id = Some(secrets::DEFAULT_KMS_KEY_ALIAS.to_string());
    // "The ID of the service that created this secret", which is what tells a credential an
    // Amazon Web Services service manages from one a caller created — reported as the member
    // and as the tag Secrets Manager itself applies for it.
    secret.owning_service = Some(OWNING_SERVICE_ID.to_string());
    secret.set_tags(vec![secrets::service_owned::owning_service_tag(
        OWNING_SERVICE_ID,
    )]);
    let kms_key_id = secret.kms_key_id.clone();
    secret.put_version(version(kms_key_id), now);
    store.insert(secret);
    Some(arn)
}

/// Remove the pre-shared key secret `secret_arn` names from the account's Secrets Manager
/// store, and answer whether it was removed.
///
/// What this is for: the last tunnel of a connection leaving `SecretsManager` storage leaves
/// the secret holding no key at all, and a secret holding nothing is not what
/// `VpnConnection$PreSharedKeyArn` names — so the connection reports no ARN and the secret
/// itself goes, rather than being left behind holding an empty document. It is removed outright
/// rather than left in a recovery window: the secret is this service's own, so no caller could
/// restore it.
///
/// Only a secret Secrets Manager reports as THIS service's ([`OWNING_SERVICE_ID`]) is removed,
/// so an ARN that has come to name some other secret of the account cannot delete it.
pub fn release_pre_shared_key_secret<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    secret_arn: &str,
) -> bool {
    let Some(state) = secrets::service_state(engine) else {
        return false;
    };
    let mut store = state.lock();
    let Some(key) = store.resolve(region, secret_arn) else {
        return false;
    };
    let is_ours = store
        .secrets
        .get(&key)
        .and_then(|secret| secret.owning_service.as_deref())
        == Some(OWNING_SERVICE_ID);
    is_ours && store.remove(&key).is_some()
}

/// Where the pre-shared keys of one connection's tunnels are kept, as this store records it.
impl ComAmazonawsEc2Amazonec2State {
    /// The ARN of the Secrets Manager secret holding this connection's keys, if it has one.
    pub fn vpn_connection_pre_shared_key_arn(&self, vpn_connection_id: &str) -> Option<String> {
        self.vpn_connection(vpn_connection_id)?
            .view
            .pre_shared_key_arn
            .clone()
    }

    /// The pre-shared key each tunnel of `vpn_connection_id` is reported with, by the outside
    /// IP address that tunnel is named by — the keys in `Standard` storage, since a key in
    /// `SecretsManager` storage is reported by no tunnel.
    pub fn vpn_tunnel_pre_shared_keys(&self, vpn_connection_id: &str) -> BTreeMap<String, String> {
        let Some(record) = self.vpn_connection(vpn_connection_id) else {
            return BTreeMap::new();
        };
        record
            .tunnels()
            .iter()
            .filter_map(|tunnel| {
                Some((
                    tunnel.outside_ip_address.clone()?,
                    tunnel.pre_shared_key.clone()?,
                ))
            })
            .collect()
    }

    /// Put `key` in the place `PreSharedKeyStorage` names for the tunnel of
    /// `vpn_connection_id` addressed `outside_ip_address`: reported on the tunnel's own options
    /// for a key in `Standard` storage, and on no member of the connection for one whose key a
    /// secret holds.
    ///
    /// The one write path for that member, so the store's byte account and the customer
    /// gateway configuration document — which states the key the two ends of a tunnel
    /// authenticate with — follow the key wherever it goes. Answers whether a tunnel at that
    /// address was written.
    pub fn put_vpn_tunnel_reported_pre_shared_key(
        &mut self,
        vpn_connection_id: &str,
        outside_ip_address: &str,
        key: Option<String>,
    ) -> bool {
        let Some(held) = self
            .vpn_connections
            .get_mut(vpn_connection_id)
            .and_then(|record| record.view.options.as_mut())
            .and_then(|options| options.tunnel_options.as_mut())
            .and_then(|tunnels| {
                tunnels
                    .iter_mut()
                    .find(|held| held.outside_ip_address.as_deref() == Some(outside_ip_address))
            })
        else {
            return false;
        };
        let refund = held.pre_shared_key.as_deref().map_or(0, str::len);
        let charge = key.as_deref().map_or(0, str::len);
        held.pre_shared_key = key;
        self.release_stored_bytes(refund);
        self.add_stored_bytes(charge);
        self.rebuild_vpn_connection_configuration(vpn_connection_id);
        true
    }

    /// Record `secret_arn` as the secret this connection's keys are stored in, or clear the
    /// member for a connection whose keys are all back in `Standard` storage.
    pub fn set_vpn_connection_pre_shared_key_arn(
        &mut self,
        vpn_connection_id: &str,
        secret_arn: Option<String>,
    ) {
        if let Some(record) = self.vpn_connections.get_mut(vpn_connection_id) {
            record.view.pre_shared_key_arn = secret_arn;
        }
    }

    /// Rebuild the customer gateway configuration document of `vpn_connection_id` out of the
    /// connection as it now stands, the way the write path of a modified tunnel rebuilds it.
    fn rebuild_vpn_connection_configuration(&mut self, vpn_connection_id: &str) {
        let Some(view) = self
            .vpn_connections
            .get(vpn_connection_id)
            .map(|record| record.view.clone())
        else {
            return;
        };
        let configuration = self.customer_gateway_configuration(&view);
        if let Some(record) = self.vpn_connections.get_mut(vpn_connection_id) {
            record.view.customer_gateway_configuration = Some(configuration);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The catalog screen takes every mode the member publishes and refuses everything else,
    /// naming the member and the catalog. The rows span the published values, a value of
    /// another case, a value that names a third place and the empty value.
    #[test]
    fn only_the_published_storage_modes_are_taken() {
        for mode in PRE_SHARED_KEY_STORAGE_MODES {
            let taken: Result<Option<&str>, Scaffolded<()>> =
                requested_pre_shared_key_storage(Some(mode));
            assert_eq!(
                taken.ok().flatten(),
                Some(*mode),
                "case {mode:?}: expected the published mode to be taken"
            );
        }
        for outside in ["secretsmanager", "STANDARD", "Vault", "", "Standard "] {
            let refused: Result<Option<&str>, Scaffolded<()>> =
                requested_pre_shared_key_storage(Some(outside));
            assert!(
                refused.is_err(),
                "case {outside:?}: expected a value outside the catalog to be refused"
            );
        }
        let absent: Result<Option<&str>, Scaffolded<()>> = requested_pre_shared_key_storage(None);
        assert_eq!(
            absent.ok().flatten(),
            None,
            "case \"no mode at all\": expected no mode to be asked for"
        );
    }

    /// One connection's secret is named under the prefix AWS reserves for a secret this
    /// service owns and carries the connection it belongs to, so Secrets Manager accepts the
    /// name from this owner and no two connections contend for one.
    #[test]
    fn a_key_secret_is_named_under_this_service_s_reserved_prefix() {
        let owner = secrets::service_owned::OwningService {
            service_id: OWNING_SERVICE_ID.to_string(),
        };
        let mut seen: Vec<String> = Vec::new();
        for vpn_connection_id in ["vpn-0abcdef1234567890", "vpn-00000000000000000", "vpn-0ff"] {
            let name = pre_shared_key_secret_name(vpn_connection_id);
            assert_eq!(
                secrets::service_owned::claimed_owner(&name),
                Some(OWNING_SERVICE_ID),
                "case {vpn_connection_id:?}: expected the name to claim \
                 {OWNING_SERVICE_ID:?}, got {name:?}"
            );
            assert!(
                owner.may_name(&name),
                "case {vpn_connection_id:?}: {name:?} must be a name this owner may create"
            );
            assert!(
                name.starts_with(&format!("{OWNING_SERVICE_ID}!{vpn_connection_id}-")),
                "case {vpn_connection_id:?}: expected the name to carry the reserved prefix and \
                 the connection, got {name:?}"
            );
            assert!(
                !seen.contains(&name),
                "case {vpn_connection_id:?}: two connections must not contend for {name:?}"
            );
            seen.push(name);
        }
    }

    /// The stored document states one field per tunnel, keyed by that tunnel's outside
    /// address, whatever keys and however many tunnels it holds.
    #[test]
    fn the_document_states_one_field_per_tunnel() {
        let rows: [&[(&str, &str)]; 4] = [
            &[],
            &[("203.0.113.1", "Key1key1key1")],
            &[("203.0.113.1", "Key1key1key1"), ("203.0.113.2", "Key2key2")],
            &[("2001:db8::1", "Sixteen.chars_1")],
        ];
        for row in rows {
            let keys: BTreeMap<String, String> = row
                .iter()
                .map(|(address, key)| ((*address).to_string(), (*key).to_string()))
                .collect();
            let document = key_document(&keys);
            let read: BTreeMap<String, String> = ::serde_json::from_str(&document)
                .unwrap_or_else(|error| panic!("case {row:?}: the document reads as a JSON object, got {error}"));
            assert_eq!(
                read, keys,
                "case {row:?}: expected the document to state every tunnel's key, got {document}"
            );
        }
    }
}
