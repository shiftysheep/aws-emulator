// SPDX-License-Identifier: CC0-1.0

//! Which Certificate Manager certificates a TLS inspection configuration of this
//! service references, as the service that HOLDS those certificates has to see
//! it.
//!
//! A TLS inspection configuration decrypts traffic with certificates this service
//! does not own: each is Certificate Manager's resource, and that service reports
//! the resources using one and protects it while any of them does. It cannot see
//! this store, so the fact has to be written where it can read it — the ONE shared
//! directory
//! ([`::service_common::acm_certificate_associations::CertificateAssociationDirectory`]),
//! which the engine keys by TYPE, so a copy of its own in this service's state
//! would be invisible to the reader.
//!
//! One call rewrites a configuration's WHOLE set ([`record_certificate_consumers`])
//! from the record the store now holds, so every operation that changes which
//! certificates a configuration references — the create, the update that replaces
//! its document, and the delete, which takes its references with it — leaves
//! exactly the references this store still holds.
//!
//! A reference a configuration gives up stays accounted for for
//! [`super::FIREWALL_PROVISIONING_SPAN`]: the firewalls whose policies use the
//! configuration were decrypting with that certificate and have to stop before it
//! is really free, and this service accepts that work rather than completing it
//! inside the call — the same span its other clock-owed moves take. Nothing sleeps
//! for it.
//!
//! LOCK ORDER: the caller holds this service's own store and this module takes the
//! directory under it, never the other way round, so two services cannot invert
//! the order between them.

use std::time::SystemTime;

use super::tls_inspection_configurations::referenced_certificate_arns;
use super::{ComAmazonawsNetworkfirewallNetworkfirewall20201112State, FIREWALL_PROVISIONING_SPAN};

/// The SHARED certificate-association directory in the shared engine: call it with
/// a handler's `&*self.engine`.
///
/// Answer `None` by leaving the directory unwritten: the record is an aid to the
/// service that holds the certificate, never part of this operation's own answer,
/// so an engine carrying no directory still serves the call.
pub fn certificate_association_directory<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<
    ::engine::ServiceState<
        ::service_common::acm_certificate_associations::CertificateAssociationDirectory,
    >,
> {
    ::service_common::acm_certificate_associations::CertificateAssociationDirectory::of_engine(
        engine,
    )
}

/// Record in the shared directory exactly which certificates the TLS inspection
/// configuration `configuration_arn` references, as `store` now holds it.
///
/// Called with this service's own store already locked and holding the result of
/// the change. The directory entry is REPLACED, so a reference the store no longer
/// holds cannot survive the call, and a configuration this store holds nothing for
/// — one just deleted — ends up referencing nothing.
pub fn record_certificate_consumers<Eng: Send + Sync + 'static>(
    engine: &Eng,
    store: &ComAmazonawsNetworkfirewallNetworkfirewall20201112State,
    configuration_arn: &str,
    now: SystemTime,
) {
    let Some(directory) = certificate_association_directory(engine) else {
        return;
    };
    let referenced = store
        .tls_inspection_configuration_arn_index
        .get(configuration_arn)
        .and_then(|key| store.tls_inspection_configurations.get(key))
        .map(|record| referenced_certificate_arns(&record.configuration))
        .unwrap_or_default();
    directory.lock().record_resource(
        configuration_arn,
        referenced,
        now,
        FIREWALL_PROVISIONING_SPAN,
    );
}
