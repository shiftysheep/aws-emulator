// SPDX-License-Identifier: CC0-1.0

//! The schema introspection of ONE endpoint: the record `RefreshSchemas` persists,
//! `DescribeRefreshSchemasStatus` reports and `DescribeSchemas` reads the schema names off.
//!
//! Introspection is not a resource a caller creates on its own: `RefreshSchemas` "populates
//! the schema for the specified endpoint", and the three operations that are about it all
//! address it by the endpoint's ARN, so the record is held under that ARN rather than under
//! an identifier of its own — a second refresh of the same endpoint replaces what the
//! previous one found instead of adding a second reading beside it.
//!
//! Two consequences follow from the record being about an endpoint:
//!
//! * an endpoint that has never been refreshed has NO record, which is a different answer
//!   from an endpoint that was refreshed and holds no schema
//!   ([`schemas_never_refreshed_message`]), and an ARN naming no endpoint at all is a
//!   different answer again ([`refresh_endpoint_not_found_message`]);
//! * the record does not outlive the endpoint: one whose endpoint has left the account is
//!   about a resource that is no longer there, so the store drops it when the endpoint goes
//!   ([`settle_refresh_schemas`]).
//!
//! The refresh a call starts is not finished when that call answers: it is reported
//! [`REFRESH_SCHEMAS_REFRESHING`] until the transition the clock owes it falls due, and
//! [`REFRESH_SCHEMAS_SUCCESSFUL`] from then on.
//!
//! [`settle_refresh_schemas`]: ComAmazonawsDatabasemigrationserviceAmazondmsv20160101State::settle_refresh_schemas

use std::time::SystemTime;

use crate::ops::types::RefreshSchemasStatus;

use super::{
    tstamp, ComAmazonawsDatabasemigrationserviceAmazondmsv20160101State, Owed, Pending,
};

/// The status an endpoint's schemas carry while the refresh that was asked for is being
/// performed, which is what `RefreshSchemas` answers with: the call starts the refresh, it
/// does not finish it. One of the values `RefreshSchemasStatusTypeValue` declares.
pub const REFRESH_SCHEMAS_REFRESHING: &str = "refreshing";

/// The status an endpoint's schemas carry once the refresh has read what the endpoint's own
/// data plane holds. One of the values `RefreshSchemasStatusTypeValue` declares; the third,
/// `failed`, belongs to a refresh that could not be performed and carries the
/// `LastFailureMessage` of what went wrong, which is an outcome nothing here produces — a
/// refusal this emulator can establish is answered to the call itself.
pub const REFRESH_SCHEMAS_SUCCESSFUL: &str = "successful";

/// What DMS answers an endpoint ARN that is written as one but names no endpoint the account
/// holds, for the operations that introspect an endpoint's schemas.
///
/// Fixed text — "No endpoint found for endpointArn " — around one variable part, the
/// `EndpointArn` the request carried, exactly as carried. One wording for the one fact, so
/// `RefreshSchemas`, `DescribeSchemas` and `DescribeRefreshSchemasStatus` report it
/// identically, including for an endpoint the account has deleted.
pub fn refresh_endpoint_not_found_message(arn: &str) -> String {
    format!("No endpoint found for endpointArn {arn}")
}

/// What DMS answers a read of the schemas of an endpoint the account holds and nobody has
/// refreshed yet.
///
/// The schemas of an endpoint are populated by `RefreshSchemas` and by nothing else, so
/// until one has run there is no reading of them to report — a state the caller fixes by
/// asking for that refresh, which is why it is the modelled resource-state fault rather than
/// an absent resource or an empty answer. Fixed text — "Schemas were never refreshed for
/// endpointArn " — around the one variable part, the `EndpointArn` the request carried.
pub fn schemas_never_refreshed_message(arn: &str) -> String {
    format!("Schemas were never refreshed for endpointArn {arn}")
}

/// One endpoint's schema introspection: the refresh that was asked for, the replication
/// instance that performed it, and the schema names it found at the endpoint.
#[derive(Debug, Clone)]
pub struct RefreshSchemasRecord {
    /// "The Amazon Resource Name (ARN) string that uniquely identifies the endpoint" the
    /// schemas were refreshed for, which is also this record's store key.
    pub endpoint_arn: String,
    /// "The Amazon Resource Name (ARN) of the replication instance" that performed the
    /// refresh.
    pub replication_instance_arn: String,
    /// "The status of the schema", one of the values `RefreshSchemasStatusTypeValue`
    /// declares.
    pub status: String,
    /// "The date the schema was last refreshed" — the instant of the call that read it.
    pub last_refresh_date: SystemTime,
    /// "The last failure message for the schema", which a refresh that read the endpoint
    /// carries none of.
    pub last_failure_message: Option<String>,
    /// The schema names the refresh found at the endpoint's own data plane, in the order
    /// `DescribeSchemas` reports them.
    pub schemas: Vec<String>,
    /// The transition the clock owes this record: the status the running refresh settles on.
    pub pending: Option<Pending>,
}

impl RefreshSchemasRecord {
    /// This record as the modelled `RefreshSchemasStatus` shape — the ONE projection both
    /// operations that answer with one go through, so the refresh and every later reading of
    /// it describe the same introspection identically.
    pub fn to_shape(&self) -> RefreshSchemasStatus {
        RefreshSchemasStatus {
            endpoint_arn: Some(self.endpoint_arn.clone()),
            replication_instance_arn: Some(self.replication_instance_arn.clone()),
            status: Some(self.status.clone()),
            last_refresh_date: Some(tstamp(self.last_refresh_date)),
            last_failure_message: self.last_failure_message.clone(),
        }
    }
}

impl ComAmazonawsDatabasemigrationserviceAmazondmsv20160101State {
    /// Materialise what the clock owes every schema introspection, called from the store's
    /// own [`settle`] once the endpoints whose removal has fallen due have left it.
    ///
    /// Two things are owed. A record is about an endpoint, so one whose endpoint the account
    /// no longer holds is about something that is not there and leaves with it. And a record
    /// whose refresh has run its course carries the status that refresh settled on.
    ///
    /// [`settle`]: ComAmazonawsDatabasemigrationserviceAmazondmsv20160101State::settle
    pub fn settle_refresh_schemas(&mut self, now: SystemTime) {
        let orphaned: Vec<String> = self
            .refresh_schemas
            .values()
            .filter(|record| !self.endpoints.contains_key(&record.endpoint_arn))
            .map(|record| record.endpoint_arn.clone())
            .collect();
        for endpoint_arn in orphaned {
            self.refresh_schemas.remove(&endpoint_arn);
        }

        for record in self.refresh_schemas.values_mut() {
            if let Some(pending) = record.pending {
                if now >= pending.due {
                    record.pending = None;
                    if let Owed::ToStatus(next) = pending.owed {
                        record.status = next.to_string();
                    }
                }
            }
        }
    }
}
