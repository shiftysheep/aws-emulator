// SPDX-License-Identifier: CC0-1.0

//! Which of this service's operations are served so that the error bodies they answer with
//! are the ones THIS service answers with.
//!
//! One fact is this service's own and is stated here: which operations are served through
//! which layer. Everything else is shared: the `errorCode` every modelled error body carries
//! ([`super::modelled_error_code`]), and the halves of a constraint refusal only the request
//! can answer ([`super::validation`]).
//!
//! EVERY operation of this model is listed, because the member an error body names its class
//! in is a property of this service's error bodies rather than of any one operation. The
//! collection pass is listed separately: an operation whose model declares a bounded LIST
//! member is the only kind whose refusal can carry a clause about a collection, and it pays a
//! second read of the request's body for it.

use std::sync::Arc;

use service_common::submitted_collections::AnsweringAs;
use smithy_server_runtime::OperationRoutingTable;

/// Serve `$operation` so that a clause about a collection states the collection the request
/// submitted and a clause about its elements is stated at the collection member, and its
/// error bodies name their own class: one `crate::ops::<module>::<Operation>` per line, filed
/// under its own modelled name.
macro_rules! quoting {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                <crate::ops::$module::$operation<Eng> as ::smithy_server_runtime::Operation>::NAME,
                Box::new(super::validation::StatingSubmittedValues::new(
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                )),
            );
        )+
    };
}

/// Serve `$operation` with its error bodies naming their own class and no collection pass at
/// all — for an operation whose model declares no bounded collection member, where that pass
/// could never produce a clause and would only read the body a second time.
macro_rules! answering {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                <crate::ops::$module::$operation<Eng> as ::smithy_server_runtime::Operation>::NAME,
                Box::new(AnsweringAs::new(
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                    super::modelled_error_code::with_modelled_error_code,
                )),
            );
        )+
    };
}

/// The same modelled operations the generated table holds, each wrapped so that the error
/// bodies it answers with are the ones this service answers with, and built from the SAME
/// shared engine, so a wrapped operation reads and writes the one store.
///
/// The operations served `quoting` are the ones whose input declares a bounded collection
/// member (`smithy_query(query="shape", shape="<Operation>Request")`): the tag writes and the
/// two creates carrying `tags` (`TagList` 1..50), `CreateMountTarget` and `UpdateMountTarget`
/// (`SecurityGroups` ..100 over elements with a `@length` and a `@pattern`), `UntagResource`
/// (`TagKeys` 1..50) and `PutSynchronizationConfiguration` (`ImportDataRuleList` 1..10,
/// `ExpirationDataRuleList` 1..1). Every other operation takes the cheap path.
pub(super) fn stated_error_bodies<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    quoting!(
        table,
        engine,
        create_access_point::CreateAccessPoint,
        create_file_system::CreateFileSystem,
        create_mount_target::CreateMountTarget,
        put_synchronization_configuration::PutSynchronizationConfiguration,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_mount_target::UpdateMountTarget,
    );
    answering!(
        table,
        engine,
        create_mount_session::CreateMountSession,
        delete_access_point::DeleteAccessPoint,
        delete_file_system::DeleteFileSystem,
        delete_file_system_policy::DeleteFileSystemPolicy,
        delete_mount_target::DeleteMountTarget,
        get_access_point::GetAccessPoint,
        get_file_system::GetFileSystem,
        get_file_system_policy::GetFileSystemPolicy,
        get_mount_target::GetMountTarget,
        get_synchronization_configuration::GetSynchronizationConfiguration,
        list_access_points::ListAccessPoints,
        list_file_systems::ListFileSystems,
        list_mount_targets::ListMountTargets,
        list_tags_for_resource::ListTagsForResource,
        put_file_system_policy::PutFileSystemPolicy,
    );
    table
}
