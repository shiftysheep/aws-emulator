// SPDX-License-Identifier: CC0-1.0

//! This service's answer to the one question other services ask about its resources: whether
//! the account holds the CORE NETWORK an ARN names.
//!
//! A core network is this service's record — its control plane mints it, holds its policy
//! versions and answers every read of it — and other services take its ARN as an input. Those
//! services resolve such a reference through the register the workspace shares for it
//! (`::service_common::core_networks`), which asks the OWNER at the instant the question is
//! put; this module is this service's side of that: a reading over its own live store, so
//! nothing about which core networks exist is kept twice.
//!
//! Registered when the service is mounted ([`crate::service::EmulatedService::new`]), so an
//! engine this service is not mounted on gets no answer from it at all.

use std::sync::Arc;

use ::service_common::core_networks::{CoreNetworkRegister, CoreNetworks};

/// This service's core networks, read off the store it holds them in.
///
/// Holds the store HANDLE rather than a copy of the records: each question is answered from
/// what the store holds when it is asked, so a core network created or deleted since the
/// service was mounted is answered for as it is now.
struct OwnedCoreNetworks(
    ::engine::ServiceState<crate::state::ComAmazonawsNetworkmanagerNetworkmanagerState>,
);

impl CoreNetworks for OwnedCoreNetworks {
    fn holds_core_network(&self, arn: &str) -> bool {
        self.0
            .lock()
            .core_networks
            .values()
            .any(|core_network| core_network.arn == arn)
    }
}

/// Record this service as the owner of the account's core networks on `engine`.
///
/// Called where the service is built, so the register answers for exactly the engine this
/// service's own store lives in. An engine that vends no register, or no store for this service
/// (one this emulator did not build), records nothing: a referencing service then resolves no
/// reference rather than the mount failing.
pub(super) fn registering(engine: &Arc<::engine::InMemoryEngine>, signing_name: &str) {
    let Some(register) = CoreNetworkRegister::of(&**engine) else {
        return;
    };
    let Some(store) = crate::state::service_state(&**engine) else {
        return;
    };
    register.registering(signing_name, Arc::new(OwnedCoreNetworks(store)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::service_common::core_networks::CoreNetworkResolution;

    /// RULE: once this service is mounted, a core-network ARN resolves against the records its
    /// own store holds — and goes on resolving against them as the store changes.
    ///
    /// The rows span what the reading generalises over: an ARN the store holds, one of the same
    /// form it does not, an ARN of another vendor, and no ARN at all.
    #[test]
    fn a_reference_is_answered_from_this_services_own_store() {
        let engine = Arc::new(::engine::InMemoryEngine::new());
        registering(&engine, "networkmanager");
        let register = CoreNetworkRegister::of(&*engine).expect("the engine vends the register");
        let held = "arn:aws:networkmanager::000000000000:core-network/core-network-0a1b2c3d4e5f6";
        // Nothing is stored yet, so the owner answers that it holds no such core network —
        // which is already a different answer from no owner at all.
        assert_eq!(
            register.resolution(held),
            CoreNetworkResolution::Absent,
            "case \"an empty store\": expected the owner to answer that it holds none"
        );
        let store = crate::state::service_state(&*engine).expect("the store is vended");
        store.lock().core_networks.insert(
            "core-network-0a1b2c3d4e5f6".to_string(),
            crate::state::CoreNetworkRecord {
                id: "core-network-0a1b2c3d4e5f6".to_string(),
                arn: held.to_string(),
                global_network_id: "global-network-00000000000000000".to_string(),
                description: None,
                created_at: ::std::time::SystemTime::UNIX_EPOCH,
                policy_versions: ::std::collections::BTreeMap::new(),
                live_policy_version: None,
                updating_until: None,
                created_with_policy_document: false,
                client_token: None,
                tags: Vec::new(),
            },
        );
        // (case, the ARN asked about, what the register answers)
        let rows = [
            ("the ARN of the stored core network", held, CoreNetworkResolution::Held),
            (
                "an ARN of the same form that is not stored",
                "arn:aws:networkmanager::000000000000:core-network/core-network-0ffffffffffffff",
                CoreNetworkResolution::Absent,
            ),
            (
                "an ARN of another vendor",
                "arn:aws:s3:::a-bucket",
                CoreNetworkResolution::Absent,
            ),
            ("no ARN at all", "", CoreNetworkResolution::Absent),
        ];
        for (case, asked, expected) in rows {
            let answered = register.resolution(asked);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }
}
