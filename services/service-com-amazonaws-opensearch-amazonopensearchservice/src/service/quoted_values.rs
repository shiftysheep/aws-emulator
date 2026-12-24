// SPDX-License-Identifier: CC0-1.0

//! The value half of a constraint refusal's clause: the bytes the caller submitted, however
//! long they were.
//!
//! # The gap this closes
//!
//! An AWS constraint clause is built FROM THE REQUEST — `1 validation error detected: Value
//! '<value>' at '<member path>' failed to satisfy constraint: <requirement>` — and the value
//! between the quotes is the caller's own, in full: the message is the only place the server
//! reports the offending input back, so a client comparing the echo against what it sent, or
//! recovering the rejected value from it, has to find its own bytes there. The framework's own
//! constraint walk renders that value through a ceiling of its own instead — a byte-bounded
//! prefix followed by `... [<n> bytes]`
//! (`vendor/smithy-schema-server/src/constraints.rs`) — which is wire text AWS never emits, so
//! every refusal of a longer value quoted something no caller ever sent and left the sentence
//! unparseable by anything matching the format.
//!
//! The rule is the PROTOCOL's rather than this service's, and the walk it belongs in cannot be
//! edited from a service crate (`vendor/` is read-only), so it is applied at the one seam a
//! service owns: each operation is served behind the shared wrapper
//! ([`QuotedRefusals`]), which re-reads the request through the framework's OWN deserializer
//! and constraint walk — the owner of every bound on what one clause may quote — and hands the
//! violations it finds to this service's own wording
//! ([`crate::service::EmulatedService::override_refusal`], [`crate::service::validation`]) and
//! the generated envelope, exactly as that walk would have. The envelope, the clause count, the
//! member paths, the requirement sentences, the grouping of a collection's element violations
//! and the stated value-set orders are therefore all unchanged.
//!
//! ONE clause is touched, and only its value half: the one whose stored text IS the
//! framework's elision of the value the request carried, which is the wrapper's
//! [`QuotedRefusals::restoring_elided_values`] mode. A clause the framework wrote from
//! something else — the `<n> items` summary of a collection whose own `@length` was broken, a
//! value with no text rendering — keeps the framework's own text, because what AWS quotes
//! there is that operation's own recorded fact rather than this rule.
//!
//! # Which operations are served through it
//!
//! EVERY modelled operation ([`quoting_submitted_values`]). The rule reaches a value wherever a
//! request can carry one past the walk's ceiling, and this model's constrained string members
//! are spread across the whole surface: an identifier or a name bound to the URI
//! (`ApplicationId`, `DomainName`, `PackageID`), a pagination token, a tag key or value, an ARN,
//! and the bodies that carry a document (`AppConfigValue` 1..4096 on every application write,
//! `PolicyDocument` 0..102400 on every domain write). An operation whose request breaks no
//! modelled constraint pays nothing for the row: the walk finds no violation and the wrapper
//! hands the request straight to the operation behind it.
//!
//! The five operations this service serves through a layer of their OWN — the ones whose input
//! it validates before the boundary reports on anything
//! (`crate::service::EmulatedService`'s `StatedInputOperation`) — reach the same wrapper from
//! inside that layer, so the order of the two is kept (the operation's own refusal still
//! replaces the constraint report) and no operation is left quoting an elided value.
//!
//! The ceiling one clause quotes a value up to is a MODEL constant ([`MAX_QUOTED_VALUE`]), so
//! a refusal of the longest member this model declares still quotes it whole and no response is
//! sized by the request.

use service_common::quoted_refusals::QuotedRefusals;
use smithy_server_runtime::{ErasedOperation, Operation, OperationRoutingTable};

/// The largest `@length` maximum any member of this model declares: `PolicyDocument`, the
/// access policy a domain carries (`smithy_query(query="shape",shape="PolicyDocument")` gives
/// `@length` 0..102400).
const LARGEST_DECLARED_LENGTH: usize = 102_400;

/// The largest single value one constraint clause of this service quotes.
///
/// An AWS constraint clause states the value that broke the constraint as the request carried
/// it, and a value that BREAKS a declared maximum is longer than that maximum — so a ceiling
/// able to quote the refusal of this model's longest member has to sit above
/// [`LARGEST_DECLARED_LENGTH`]. Twice it: a value some way past that member's bound is still
/// quoted whole while one clause can never carry request-sized content, which makes this a
/// MODEL constant rather than a request-sized one. Past it the framework's own bounded
/// rendering stands, which is the fail-safe direction.
const MAX_QUOTED_VALUE: usize = 2 * LARGEST_DECLARED_LENGTH;

/// One modelled operation, built from the SHARED engine and served behind the wrapper in the
/// mode this service's refusals need: the one that restores ONLY the clause whose stored text
/// is the framework's elision of the submitted value, and leaves every clause the framework
/// wrote from something else as that walk recorded it.
///
/// Erased here, so the two callers — the table below and the layer that validates an
/// operation's input first — hand the router the same wrapper rather than two spellings of it.
pub(crate) fn quoting_refused_values<O: Operation + ErasedOperation + 'static>(
    operation: O,
) -> Box<dyn ErasedOperation> {
    Box::new(QuotedRefusals::restoring_elided_values_quoting_up_to::<
        MAX_QUOTED_VALUE,
        _,
    >(operation))
}

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each built from the
/// SHARED engine and served behind [`quoting_refused_values`], keyed by its operation shape
/// name — the routing key `ServerHttpProtocol::routing_key` resolves and the generated table is
/// keyed by.
macro_rules! quoting_submitted_values {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                stringify!($operation),
                quoting_refused_values(
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone(&$engine)),
                ),
            );
        )+
    };
}

/// Every modelled operation of this service EXCEPT the five served through the layer that runs
/// their own validation first, each of which reaches the same wrapper from inside that layer
/// (`crate::service::EmulatedService`'s `StatedInputOperation`), so no operation is left
/// quoting an elided value and the order of the two layers is kept.
///
/// One line per operation, so an operation added to the model and left out here keeps the
/// generated table's own refusal wording rather than silently losing its handler:
/// `Service::override_operation` falls back to that table for a key this one does not hold.
/// Regenerate with `ls src/ops/*.rs`, which names exactly these modules; each entry is compiled
/// against the operation type, so a name this list gets wrong does not build.
pub(crate) fn quoting_submitted_values<Eng: Send + Sync + 'static>(
    engine: ::std::sync::Arc<Eng>,
) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    quoting_submitted_values!(
        table,
        engine,
        accept_inbound_connection::AcceptInboundConnection,
        add_replication_peer::AddReplicationPeer,
        add_tags::AddTags,
        associate_package::AssociatePackage,
        associate_packages::AssociatePackages,
        attach_data_source::AttachDataSource,
        authorize_vpc_endpoint_access::AuthorizeVpcEndpointAccess,
        cancel_domain_config_change::CancelDomainConfigChange,
        cancel_ingestion_job::CancelIngestionJob,
        cancel_service_software_update::CancelServiceSoftwareUpdate,
        compare_domain_configuration::CompareDomainConfiguration,
        create_application::CreateApplication,
        create_domain::CreateDomain,
        create_index::CreateIndex,
        create_ingestion_job::CreateIngestionJob,
        create_ingestion_stream::CreateIngestionStream,
        create_outbound_connection::CreateOutboundConnection,
        create_package::CreatePackage,
        create_vpc_endpoint::CreateVpcEndpoint,
        delete_application::DeleteApplication,
        delete_data_source::DeleteDataSource,
        delete_direct_query_data_source::DeleteDirectQueryDataSource,
        delete_domain::DeleteDomain,
        delete_inbound_connection::DeleteInboundConnection,
        delete_index::DeleteIndex,
        delete_ingestion_stream::DeleteIngestionStream,
        delete_outbound_connection::DeleteOutboundConnection,
        delete_package::DeletePackage,
        delete_vpc_endpoint::DeleteVpcEndpoint,
        deregister_capability::DeregisterCapability,
        describe_data_source_attachment::DescribeDataSourceAttachment,
        describe_domain::DescribeDomain,
        describe_domain_auto_tunes::DescribeDomainAutoTunes,
        describe_domain_change_progress::DescribeDomainChangeProgress,
        describe_domain_config::DescribeDomainConfig,
        describe_domain_health::DescribeDomainHealth,
        describe_domain_nodes::DescribeDomainNodes,
        describe_domain_replication::DescribeDomainReplication,
        describe_domains::DescribeDomains,
        describe_dry_run_progress::DescribeDryRunProgress,
        describe_inbound_connections::DescribeInboundConnections,
        describe_insight_details::DescribeInsightDetails,
        describe_instance_type_limits::DescribeInstanceTypeLimits,
        describe_outbound_connections::DescribeOutboundConnections,
        describe_packages::DescribePackages,
        describe_reserved_instance_offerings::DescribeReservedInstanceOfferings,
        describe_reserved_instances::DescribeReservedInstances,
        describe_vpc_endpoints::DescribeVpcEndpoints,
        detach_data_source::DetachDataSource,
        dissociate_package::DissociatePackage,
        dissociate_packages::DissociatePackages,
        failover_replication::FailoverReplication,
        get_application::GetApplication,
        get_capability::GetCapability,
        get_compatible_versions::GetCompatibleVersions,
        get_data_source::GetDataSource,
        get_default_application_setting::GetDefaultApplicationSetting,
        get_direct_query_data_source::GetDirectQueryDataSource,
        get_domain_maintenance_status::GetDomainMaintenanceStatus,
        get_index::GetIndex,
        get_ingestion_job::GetIngestionJob,
        get_ingestion_stream::GetIngestionStream,
        get_migration::GetMigration,
        get_package_version_history::GetPackageVersionHistory,
        get_upgrade_history::GetUpgradeHistory,
        get_upgrade_status::GetUpgradeStatus,
        insight_feedback::InsightFeedback,
        list_applications::ListApplications,
        list_data_source_attachments::ListDataSourceAttachments,
        list_data_sources::ListDataSources,
        list_direct_query_data_sources::ListDirectQueryDataSources,
        list_domain_maintenances::ListDomainMaintenances,
        list_domain_names::ListDomainNames,
        list_domains_for_package::ListDomainsForPackage,
        list_ingestion_jobs::ListIngestionJobs,
        list_ingestion_streams::ListIngestionStreams,
        list_insights::ListInsights,
        list_instance_type_details::ListInstanceTypeDetails,
        list_migrations::ListMigrations,
        list_packages_for_domain::ListPackagesForDomain,
        list_scheduled_actions::ListScheduledActions,
        list_tags::ListTags,
        list_versions::ListVersions,
        list_vpc_endpoint_access::ListVpcEndpointAccess,
        list_vpc_endpoints::ListVpcEndpoints,
        list_vpc_endpoints_for_domain::ListVpcEndpointsForDomain,
        purchase_reserved_instance_offering::PurchaseReservedInstanceOffering,
        put_default_application_setting::PutDefaultApplicationSetting,
        register_capability::RegisterCapability,
        reject_inbound_connection::RejectInboundConnection,
        remove_replication_peer::RemoveReplicationPeer,
        remove_tags::RemoveTags,
        revoke_vpc_endpoint_access::RevokeVpcEndpointAccess,
        rollback_service_software_update::RollbackServiceSoftwareUpdate,
        start_domain_maintenance::StartDomainMaintenance,
        start_service_software_update::StartServiceSoftwareUpdate,
        switchover_replication::SwitchoverReplication,
        update_application::UpdateApplication,
        update_clone::UpdateClone,
        update_domain_config::UpdateDomainConfig,
        update_index::UpdateIndex,
        update_package::UpdatePackage,
        update_package_scope::UpdatePackageScope,
        update_scheduled_action::UpdateScheduledAction,
        update_vpc_endpoint::UpdateVpcEndpoint,
        upgrade_domain::UpgradeDomain,
    );
    table
}
