// SPDX-License-Identifier: CC0-1.0

//! The operations of this service that answer with one of the records the shared `rds` Query
//! front door publishes elements on — a DB CLUSTER, a DB INSTANCE or one of the door's
//! published catalogs — served with those elements.
//!
//! A cluster record of this door carries `DocdbAnalyticsEnabled` and `CustomDataGroupPresent`
//! on every answer that holds one and the cluster's `DBActivityStreamStatus` on the record a
//! cluster READ answers with; an instance record carries `HttpEndpointEnabled`; an
//! ENGINE-VERSION record carries the line its release belongs to, that release's status and
//! the capability set the door reports per version, each of its UPGRADE TARGETS the target's
//! own version components and the two upgrade capabilities of reaching it, and an ORDERABLE
//! OPTION the two optimizations of the combination and whether an order of it must supply
//! processor features. None of those names is a member of this view's model
//! (`smithy_query(query="shape",shape="DBCluster,DBInstance,DBEngineVersion,UpgradeTarget,OrderableDBInstanceOption")`),
//! so no handler of this crate can write one: a generated shape is validated against its model
//! shape member for member.
//! They are written at the one seam a response of this door is rendered through, in the crate
//! the three views of this door share
//! (`service_common::rds_front_door_catalog_elements`, whose module documentation states the
//! rule and the published scope of every element), which is where the Amazon RDS view of this
//! same door serves its operations from too
//! (`services/service-com-amazonaws-rds-amazonrdsv19/src/service/management_events.rs`). That
//! seam carries the door's OTHER rendering with it: this door speaks an XML protocol, whose
//! floating-point members carry a fractional part the framework's writer drops for a whole
//! value (`service_common::query_decimal_floats`), so a capacity or a ratio this view answers
//! reads `256.0` as AWS writes it and as the Amazon RDS view of the same door already answers
//! it — one record, one rendering, whichever view a client addresses.
//!
//! The table below holds the SAME operations the generated routing table holds, under the same
//! keys and each constructed from the same shared engine, so routing stays the model's and the
//! only difference is the serializer the output is written with. What decides which operations
//! are in it is the RECORD and not the call: every operation whose response carries one of
//! those records is served through it, the creates and the reads as much as the restores,
//! the failover and the stop — so a client reading a cluster, an instance or a catalog record
//! off any of them finds the same record. The operations that answer with none of them carry
//! nothing this seam writes and are left with the generated table's own;
//! `tests/all/front_door_record_elements.rs` holds the list to the model's own operation set,
//! in both directions.
//!
//! The door publishes one element on a DB CLUSTER SNAPSHOT record too — the full size of the
//! data the snapshot holds — and that one is not read off the record but out of the store of
//! the service that took the snapshot (`service_common::rds_front_door_catalog_elements`'s
//! `DoorRecordState`). This view hands this seam no such reader, so its snapshot-answering
//! operations would publish nothing here and are left where they are rather than routed
//! through a wrapper that writes no element.

use std::sync::Arc;

use ::service_common::query_error_envelope::RequestIdReportingOperation;
use ::service_common::rds_front_door_catalog_elements::CatalogElementsInDecimalText;
use smithy_server_runtime::{
    ErasedOperation, Operation, OperationRoutingTable, PreDispatchProtocol,
};

use super::query_error_envelope::with_request_id;

/// The envelope the framework renders a pre-dispatch failure of one of these operations in:
/// this service speaks `awsQuery` (not the EC2 dialect), which is the same value the generated
/// per-operation shim passes.
const QUERY_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Query { ec2: false };

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, under its own modelled
/// name — the routing key the protocol resolves and the key the generated table is keyed by —
/// serving it with the elements this front door publishes on the records of its response, and
/// reporting the request id on whatever it answered exactly as this service reports it on an
/// operation reached through the generated table
/// ([`with_request_id`](super::query_error_envelope::with_request_id), applied through the
/// shared wrapper for an operation a service serves already wrapped).
macro_rules! serve_with_published_elements {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident ),* $(,)?
    ) => {{
        $(
            $table.add_operation(
                <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                Box::new(RequestIdReportingOperation::reported(
                    CatalogElementsInDecimalText::new(
                        crate::ops::$module::$operation::new(Arc::clone($engine)),
                        QUERY_ENVELOPE,
                    ),
                    with_request_id,
                )) as Box<dyn ErasedOperation>,
            );
        )*
    }};
}

/// Every operation of this service that answers with a DB cluster or a DB instance record,
/// each constructed from the shared engine and served with this door's published record
/// elements.
pub fn published_record_table<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    serve_with_published_elements!(
        table,
        engine,
        // The operations that answer with a DB cluster record.
        create_db_cluster::CreateDBCluster,
        delete_db_cluster::DeleteDBCluster,
        describe_db_clusters::DescribeDBClusters,
        failover_db_cluster::FailoverDBCluster,
        modify_db_cluster::ModifyDBCluster,
        restore_db_cluster_from_snapshot::RestoreDBClusterFromSnapshot,
        restore_db_cluster_to_point_in_time::RestoreDBClusterToPointInTime,
        start_db_cluster::StartDBCluster,
        stop_db_cluster::StopDBCluster,
        // The operations that answer with a DB instance record.
        create_db_instance::CreateDBInstance,
        delete_db_instance::DeleteDBInstance,
        describe_db_instances::DescribeDBInstances,
        modify_db_instance::ModifyDBInstance,
        reboot_db_instance::RebootDBInstance,
        // The reads that answer with one of this door's published catalog records: an
        // engine-version record with its upgrade targets, and an orderable instance option.
        describe_db_engine_versions::DescribeDBEngineVersions,
        describe_orderable_db_instance_options::DescribeOrderableDBInstanceOptions,
    );
    table
}
