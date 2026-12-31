// SPDX-License-Identifier: CC0-1.0

//! Which modelled operations of this service are served so a request that omits SEVERAL
//! `@required` members is refused with a clause for each of them.
//!
//! A refusal of a request that omits a required member is decided while the request is
//! READ: the generated input read assembles the shape's members in declaration order and
//! stops at the first slot nothing filled, so the framework's refusal carries ONE violation
//! however many members the request omitted. This service states one clause per omitted
//! member — a caller fixing the request is told every member it has to add, not just the one
//! the read happened to reach first.
//!
//! Nothing of that is implemented here. The wrapper, the re-reading walk it asks, the
//! decision to ask it only where something can be hidden, the delegation of every other
//! request and the auth-scheme passthrough are the tree's one copy of this wiring
//! (`service_common::unstated_members::StatingEveryAbsence`); this module is the list of
//! operations it is wired in front of, which is the only part that is this service's own.
//!
//! Which members an input requires is a property of the INPUT SHAPE, so the wrapper goes in
//! front of EVERY operation — implemented or still scaffolded — rather than in front of the
//! ones a report happened to name: a stub answers 501 for a request it could serve and the
//! modelled 400 for one no operation could, which is the order the real service evaluates
//! them in. An operation left out of the list below would silently keep the single-clause
//! refusal, so the list is not left to review: the cases at the end of this file read every
//! operation the model declares — off the model file itself, at run time — and fail when one
//! of them is missing.

use std::collections::HashMap;

use ::smithy_server_runtime::{ErasedOperation, ErasedServiceDefinition};
use ::service_common::unstated_members::StatingEveryAbsence;

/// Every modelled operation of this service, each behind the shared wrapper, keyed by the
/// routing key the model names it by ([`Operation::NAME`], the same key the generated
/// routing table uses).
///
/// `served` is this service's own generated definition, whose routing table holds the one
/// instance of each operation: every wrapper is built from it, so each reports the auth
/// schemes of the operation it fronts.
pub(super) fn absence_table<Eng: Send + Sync + 'static>(
    served: &dyn ErasedServiceDefinition,
) -> HashMap<&'static str, Box<dyn ErasedOperation>> {
    let mut wrapped: HashMap<&'static str, Box<dyn ErasedOperation>> = HashMap::new();
    macro_rules! register {
        ($($module:ident :: $operation:ident),+ $(,)?) => {
            $({
                let (key, door) = StatingEveryAbsence::serving::<
                    crate::ops::$module::$operation<Eng>,
                >(served);
                wrapped.insert(key, door);
            })+
        };
    }
    register!(
        accept_marketplace_registration::AcceptMarketplaceRegistration,
        associate_iam_role_to_resource::AssociateIamRoleToResource,
        associate_virtual_machines_to_cloud_vm_cluster::AssociateVirtualMachinesToCloudVmCluster,
        associate_virtual_machines_to_exadb_vm_cluster::AssociateVirtualMachinesToExadbVmCluster,
        create_autonomous_database::CreateAutonomousDatabase,
        create_autonomous_database_backup::CreateAutonomousDatabaseBackup,
        create_autonomous_database_wallet::CreateAutonomousDatabaseWallet,
        create_cloud_autonomous_vm_cluster::CreateCloudAutonomousVmCluster,
        create_cloud_exadata_infrastructure::CreateCloudExadataInfrastructure,
        create_cloud_vm_cluster::CreateCloudVmCluster,
        create_exadb_vm_cluster::CreateExadbVmCluster,
        create_exascale_db_storage_vault::CreateExascaleDbStorageVault,
        create_odb_network::CreateOdbNetwork,
        create_odb_peering_connection::CreateOdbPeeringConnection,
        delete_autonomous_database::DeleteAutonomousDatabase,
        delete_autonomous_database_backup::DeleteAutonomousDatabaseBackup,
        delete_cloud_autonomous_vm_cluster::DeleteCloudAutonomousVmCluster,
        delete_cloud_exadata_infrastructure::DeleteCloudExadataInfrastructure,
        delete_cloud_vm_cluster::DeleteCloudVmCluster,
        delete_exadb_vm_cluster::DeleteExadbVmCluster,
        delete_exascale_db_storage_vault::DeleteExascaleDbStorageVault,
        delete_odb_network::DeleteOdbNetwork,
        delete_odb_peering_connection::DeleteOdbPeeringConnection,
        disassociate_iam_role_from_resource::DisassociateIamRoleFromResource,
        disassociate_virtual_machines_from_cloud_vm_cluster::DisassociateVirtualMachinesFromCloudVmCluster,
        disassociate_virtual_machines_from_exadb_vm_cluster::DisassociateVirtualMachinesFromExadbVmCluster,
        failover_autonomous_database::FailoverAutonomousDatabase,
        get_autonomous_database::GetAutonomousDatabase,
        get_autonomous_database_backup::GetAutonomousDatabaseBackup,
        get_autonomous_database_wallet_details::GetAutonomousDatabaseWalletDetails,
        get_cloud_autonomous_vm_cluster::GetCloudAutonomousVmCluster,
        get_cloud_exadata_infrastructure::GetCloudExadataInfrastructure,
        get_cloud_exadata_infrastructure_unallocated_resources::GetCloudExadataInfrastructureUnallocatedResources,
        get_cloud_vm_cluster::GetCloudVmCluster,
        get_db_node::GetDbNode,
        get_db_server::GetDbServer,
        get_exadb_vm_cluster::GetExadbVmCluster,
        get_exascale_db_storage_vault::GetExascaleDbStorageVault,
        get_oci_onboarding_status::GetOciOnboardingStatus,
        get_odb_network::GetOdbNetwork,
        get_odb_peering_connection::GetOdbPeeringConnection,
        initialize_service::InitializeService,
        list_autonomous_database_backups::ListAutonomousDatabaseBackups,
        list_autonomous_database_character_sets::ListAutonomousDatabaseCharacterSets,
        list_autonomous_database_clones::ListAutonomousDatabaseClones,
        list_autonomous_database_peers::ListAutonomousDatabasePeers,
        list_autonomous_database_refreshable_clones::ListAutonomousDatabaseRefreshableClones,
        list_autonomous_database_versions::ListAutonomousDatabaseVersions,
        list_autonomous_databases::ListAutonomousDatabases,
        list_autonomous_virtual_machines::ListAutonomousVirtualMachines,
        list_cloud_autonomous_vm_clusters::ListCloudAutonomousVmClusters,
        list_cloud_exadata_infrastructures::ListCloudExadataInfrastructures,
        list_cloud_vm_clusters::ListCloudVmClusters,
        list_db_nodes::ListDbNodes,
        list_db_servers::ListDbServers,
        list_db_system_shapes::ListDbSystemShapes,
        list_exadb_vm_clusters::ListExadbVmClusters,
        list_exascale_db_storage_vaults::ListExascaleDbStorageVaults,
        list_flex_components::ListFlexComponents,
        list_gi_minor_versions::ListGiMinorVersions,
        list_gi_versions::ListGiVersions,
        list_odb_networks::ListOdbNetworks,
        list_odb_peering_connections::ListOdbPeeringConnections,
        list_system_versions::ListSystemVersions,
        list_tags_for_resource::ListTagsForResource,
        reboot_autonomous_database::RebootAutonomousDatabase,
        reboot_db_node::RebootDbNode,
        restore_autonomous_database::RestoreAutonomousDatabase,
        shrink_autonomous_database::ShrinkAutonomousDatabase,
        start_autonomous_database::StartAutonomousDatabase,
        start_autonomous_database_refresh::StartAutonomousDatabaseRefresh,
        start_db_node::StartDbNode,
        stop_autonomous_database::StopAutonomousDatabase,
        stop_db_node::StopDbNode,
        switchover_autonomous_database::SwitchoverAutonomousDatabase,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_autonomous_database::UpdateAutonomousDatabase,
        update_autonomous_database_backup::UpdateAutonomousDatabaseBackup,
        update_cloud_autonomous_vm_cluster::UpdateCloudAutonomousVmCluster,
        update_cloud_exadata_infrastructure::UpdateCloudExadataInfrastructure,
        update_cloud_exadata_infrastructure_storage_capacity::UpdateCloudExadataInfrastructureStorageCapacity,
        update_cloud_vm_cluster::UpdateCloudVmCluster,
        update_exadb_vm_cluster::UpdateExadbVmCluster,
        update_exascale_cloud_exadata_infrastructure::UpdateExascaleCloudExadataInfrastructure,
        update_exascale_db_storage_vault::UpdateExascaleDbStorageVault,
        update_odb_network::UpdateOdbNetwork,
        update_odb_peering_connection::UpdateOdbPeeringConnection,
    );
    wrapped
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::Arc;

    use ::serde_json::Value;
    use ::smithy_server_runtime::Service;

    /// Where this service's Smithy model sits in the crate that ships it: the one place the
    /// set of operations it declares can be read from rather than listed again.
    ///
    /// READ at run time rather than embedded: nothing of the model belongs in a binary that
    /// only has to know which operations the model declares, and a crate that does embed one
    /// embeds the build's compressed facts-only copy instead
    /// (`services/smithy-model-embed`).
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-odb-odb.json"
    );

    /// The shape name of every operation the model declares, which is the routing key the
    /// generated table files that operation under.
    fn modelled_operations() -> Vec<String> {
        let source = ::std::fs::read_to_string(MODEL_PATH).expect("the model is readable");
        let model: Value = ::serde_json::from_str(&source).expect("the model parses");
        let shapes = model
            .get("shapes")
            .and_then(Value::as_object)
            .expect("the model declares shapes");
        shapes
            .iter()
            .filter(|(_, shape)| {
                shape.get("type").and_then(Value::as_str) == Some("operation")
            })
            .map(|(id, _)| {
                id.rsplit_once('#')
                    .map_or_else(|| id.clone(), |(_, name)| name.to_string())
            })
            .collect()
    }

    /// One service over the shared engine, as the router builds it.
    fn service() -> crate::EmulatedService<::engine::InMemoryEngine> {
        crate::EmulatedService::new(Arc::new(::engine::InMemoryEngine::new()))
    }

    /// RULE: every operation the model declares is served behind the wrapper, so no
    /// operation keeps the single-clause refusal because a list was not extended.
    #[test]
    fn every_modelled_operation_states_every_absence() {
        let served = service();
        let table = absence_table::<::engine::InMemoryEngine>(served.definition());
        let declared = modelled_operations();
        assert!(
            !declared.is_empty(),
            "expected the model to declare operations, found none"
        );
        for operation in &declared {
            assert!(
                table.contains_key(operation.as_str()),
                "case {operation:?}: expected it to be served behind the wrapper, which only \
                 these keys are: {:?}",
                {
                    let mut keys: Vec<&str> = table.keys().copied().collect();
                    keys.sort_unstable();
                    keys
                }
            );
        }
        assert_eq!(
            table.len(),
            declared.len(),
            "expected one wrapper per modelled operation, got {} for {} operations",
            table.len(),
            declared.len()
        );
    }

    /// RULE: a wrapped operation is held to the authentication the MODEL declares for it —
    /// the wrapper answers the generated operation's own schemes, so standing in front of
    /// one can neither drop a scheme nor add one.
    #[test]
    fn every_wrapped_operation_reports_the_schemes_of_the_operation_it_fronts() {
        let served = service();
        let generated = served.definition().routing_table();
        let table = absence_table::<::engine::InMemoryEngine>(served.definition());
        for (operation, door) in &table {
            let fronted = generated
                .get(operation)
                .unwrap_or_else(|| panic!("case {operation:?}: the model declares it"));
            assert_eq!(
                door.auth_schemes(),
                fronted.auth_schemes(),
                "case {operation:?}: expected the fronted operation's schemes {:?}, got {:?}",
                fronted.auth_schemes(),
                door.auth_schemes()
            );
        }
    }
}
