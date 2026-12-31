// SPDX-License-Identifier: CC0-1.0

//! Every modelled operation of this service, served so that a constraint clause QUOTES the
//! value the request carried.
//!
//! # The rule
//!
//! An AWS constraint clause states the value that broke the constraint as the request sent
//! it — `<N> validation error(s) detected: Value '<the submitted value>' at '<member>' failed
//! to satisfy constraint: <requirement>` — however long that value was. The framework's own
//! validating walk does not: past an echo ceiling of its own it stores a byte-bounded prefix
//! plus a marker naming the whole value's byte count, which is wire text AWS never emits, so
//! a caller that reads the clause to report or repair the value it sent is shown a value it
//! never sent.
//!
//! This service's longest ARN member makes that the NORMAL case rather than an edge: every
//! connection, host and resource ARN it takes is modelled `@length` 0..256
//! (`smithy_query(query="shape", shape="ConnectionArn,HostArn,AmazonResourceName")`), and the
//! framework's ceiling is 256 bytes too, so a value refused for breaking that maximum is by
//! definition past the ceiling and every such clause was elided.
//!
//! # Why it is restored here
//!
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is handed
//! the violations ALONE — by then the elided value is gone and the request it came from is out
//! of reach — so the value is restored where the request still is: around the operation, by
//! the shared wrapper that owns that rule and every bound on what one clause may quote
//! ([`QuotedRefusals`]). That wrapper re-reads the request through the framework's OWN
//! machinery, so it cannot find a different set of violations from the walk behind it.
//!
//! [`QuotedRefusals::restoring_elided_values`] is the mode these refusals need: the clause
//! whose stored text IS the framework's elision of a value is restored to that value, and
//! every other clause keeps the framework's own text. Nothing about the WORDING is restated
//! here — the refusal is rendered through this service's own `override_refusal`
//! ([`super::validation`]) and the generated envelope, exactly as the walk would have rendered
//! it — and no ceiling of this service's own is stated either: the longest `@length` maximum
//! this model declares is `CreateSyncConfiguration`'s `RoleArn` and the repository-link
//! surface's `EncryptionKeyArn` (1,024 characters), which the shared ceiling
//! (`service_common::validation::MAX_RESTORED_ECHO`, 16 KiB) already quotes whole.

use ::service_common::quoted_refusals::QuotedRefusals;
use ::smithy_server_runtime::{ErasedOperation, OperationRoutingTable};
use ::std::sync::Arc;

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each built from the
/// SHARED engine and served behind [`QuotedRefusals`], keyed by its operation shape name —
/// the routing key `ServerHttpProtocol::routing_key` resolves and the generated table is
/// keyed by, so this resolves the operation that table would and never re-routes a request.
macro_rules! quoting_submitted_values {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                stringify!($operation),
                ::std::boxed::Box::new(QuotedRefusals::restoring_elided_values(
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                )) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

/// This service's modelled operations, each built from the SHARED engine and served behind
/// [`QuotedRefusals`].
pub(crate) fn operations<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    quoting_submitted_values!(
        table,
        engine,
        create_connection::CreateConnection,
        create_host::CreateHost,
        create_repository_link::CreateRepositoryLink,
        create_sync_configuration::CreateSyncConfiguration,
        delete_connection::DeleteConnection,
        delete_host::DeleteHost,
        delete_repository_link::DeleteRepositoryLink,
        delete_sync_configuration::DeleteSyncConfiguration,
        get_connection::GetConnection,
        get_host::GetHost,
        get_repository_link::GetRepositoryLink,
        get_repository_sync_status::GetRepositorySyncStatus,
        get_resource_sync_status::GetResourceSyncStatus,
        get_sync_blocker_summary::GetSyncBlockerSummary,
        get_sync_configuration::GetSyncConfiguration,
        list_connections::ListConnections,
        list_hosts::ListHosts,
        list_repository_links::ListRepositoryLinks,
        list_repository_sync_definitions::ListRepositorySyncDefinitions,
        list_sync_configurations::ListSyncConfigurations,
        list_tags_for_resource::ListTagsForResource,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_host::UpdateHost,
        update_repository_link::UpdateRepositoryLink,
        update_sync_blocker::UpdateSyncBlocker,
        update_sync_configuration::UpdateSyncConfiguration,
    );
    table
}
