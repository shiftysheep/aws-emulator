// SPDX-License-Identifier: CC0-1.0

//! The SECURITY CONFIGURATION a hub carries: the customer managed key that encrypts its
//! content, recorded as the KEY ARN every read of the hub reports.
//!
//! `HubSecurityConfig$KmsKeyId` admits every spelling of a key reference KMS itself takes —
//! "you can specify a key ID, key ARN, alias name, or alias ARN" — and states which one a
//! read answers: "`DescribeHub` returns the key ARN". So the call that RECORDS the
//! configuration resolves the reference it was given, once, and stores what that resolution
//! answered; every reader replays the stored value rather than resolving again, so a key
//! renamed or deleted afterwards does not change the key a hub already records.
//!
//! The key, its aliases, and the ARN of each, are KMS's OWN records — held in that service's
//! store on this same shared engine — so the ARN comes from that service's own resolution of
//! the reference ([`kms::ComAmazonawsKmsTrentserviceState::resolve`], which takes a raw key
//! id, a key ARN, `alias/<name>` and an alias ARN alike), exactly as the KMS half of a job's
//! object reads is decided by the service that holds the key
//! ([`super::object_key_access`]). Nothing here composes an ARN of its own: a reference that
//! service resolves no key of this Region for — and an emulator with no KMS mounted beside
//! this service — is recorded as the request wrote it, because a key ARN for a key nothing
//! holds would be a claim about a resource that does not exist.
//!
//! LOCKING: this takes KMS's store lock and no lock of this service's own, so it is called
//! before the hub store's guard is taken.

use ::service_com_amazonaws_kms_trentservice::state as kms;

use crate::ops::types::HubSecurityConfig;

/// The security configuration a hub RECORDS for the one a create or an update declared: the
/// same configuration with its key reference resolved to the key ARN a read of the hub
/// reports, and `None` where the request declared no key at all.
///
/// `region` is the Region the request was signed for, which is the endpoint whose keys the
/// reference can name: a KMS key is a regional resource.
#[must_use]
pub fn recorded_hub_security_config<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    region: &str,
    declared: Option<&HubSecurityConfig>,
) -> Option<HubSecurityConfig> {
    // A `KmsKeyId` of no characters names no key, the same reading every other `KmsKeyId`
    // member of this service is given ([`super::declared_output_key`]) — and a configuration
    // that names no key names no customer managed key at all, so there is nothing for a read
    // to report.
    let reference = super::declared_output_key(declared?.kms_key_id.as_deref())?;
    let recorded = resolved_key_arn(engine, region, reference)
        .unwrap_or_else(|| reference.to_string());
    Some(HubSecurityConfig {
        kms_key_id: Some(recorded),
    })
}

/// The ARN of the key `reference` names, as the service that HOLDS the key resolves it, and
/// `None` when nothing that service answered names a key of `region`'s endpoint (see the
/// module docs).
#[must_use]
fn resolved_key_arn<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    region: &str,
    reference: &str,
) -> Option<String> {
    let state = kms::service_state(engine)?;
    let store = state.lock();
    let kms::KeyRef::Found(key) = store.resolve(region, reference) else {
        return None;
    };
    Some(key.arn.clone())
}

#[cfg(test)]
mod tests {
    use super::{recorded_hub_security_config, HubSecurityConfig};

    /// A configuration declaring `reference` as its key, so a row below reads as the request
    /// wrote it.
    fn declaring(reference: Option<&str>) -> HubSecurityConfig {
        HubSecurityConfig {
            kms_key_id: reference.map(str::to_string),
        }
    }

    /// RULE: a hub records the key its security configuration declared, and a configuration
    /// declaring no key records none.
    ///
    /// The rows differ along the FORM the member took — absent, empty, blank, and each of the
    /// four spellings `HubSecurityConfig$KmsKeyId` documents (a key id, a key ARN, an alias
    /// name, an alias ARN) — on an engine holding no KMS store, where no reference resolves to
    /// a key of its own and the reference is recorded as written.
    #[test]
    fn a_configuration_records_the_key_reference_it_declared() {
        // (case, the configuration the request carried, the key the hub records)
        let rows: [(&str, Option<HubSecurityConfig>, Option<&str>); 8] = [
            ("no configuration at all", None, None),
            ("a configuration naming no key", Some(declaring(None)), None),
            ("an empty key", Some(declaring(Some(""))), None),
            ("a blank key", Some(declaring(Some("   "))), None),
            (
                "a key id",
                Some(declaring(Some("1234abcd-12ab-34cd-56ef-1234567890ab"))),
                Some("1234abcd-12ab-34cd-56ef-1234567890ab"),
            ),
            (
                "a key ARN",
                Some(declaring(Some(
                    "arn:aws:kms:us-west-2:111122223333:key/1234abcd-12ab-34cd-56ef-1234567890ab",
                ))),
                Some("arn:aws:kms:us-west-2:111122223333:key/1234abcd-12ab-34cd-56ef-1234567890ab"),
            ),
            (
                "an alias name",
                Some(declaring(Some("alias/hub-content"))),
                Some("alias/hub-content"),
            ),
            (
                "an alias ARN",
                Some(declaring(Some(
                    "arn:aws:kms:us-west-2:111122223333:alias/hub-content",
                ))),
                Some("arn:aws:kms:us-west-2:111122223333:alias/hub-content"),
            ),
        ];

        // No service is mounted on this value, so it holds no KMS store: what every row below
        // records is the reference the request wrote.
        let engine = ();
        for (case, declared, expected) in rows {
            let recorded = recorded_hub_security_config(&engine, "us-west-2", declared.as_ref());
            let key = recorded.as_ref().and_then(|config| config.kms_key_id.clone());
            assert_eq!(
                key.as_deref(),
                expected,
                "case {case:?}: expected the hub to record {expected:?}, got {recorded:?}"
            );
        }
    }
}
