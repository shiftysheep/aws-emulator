// SPDX-License-Identifier: CC0-1.0

//! The DATASHARES one data warehouse's databases hold, and the statements that
//! change them.
//!
//! A datashare is an object of the PRODUCER's database: `CREATE DATASHARE`
//! defines one, `ALTER DATASHARE … ADD` puts the database's objects into it,
//! and `GRANT USAGE ON DATASHARE … TO` lets a data consumer use it. Amazon
//! Redshift publishes no control-plane API that creates one — `DescribeDataShares`
//! only "shows the status of all datashares of the account" and
//! `AuthorizeDataShare` only "authorizes the sharing of a datashare with one or
//! more consumer accounts" — so SQL is the only thing that mints a datashare,
//! and this is where the ones a warehouse holds live.
//!
//! They are held for the WAREHOUSE rather than inside one engine, exactly as its
//! database USERS are ([`super::warehouse_users`]): a datashare is named by the
//! producer NAMESPACE and its own name (its ARN is
//! `…:datashare:<namespace>/<name>`), so one name is one share of the warehouse
//! whichever of its databases created it — and the record outlives the engines
//! in [`ComAmazonawsRedshiftdataRedshiftdataState::databases`], which are opened
//! on first use and closed again when nothing has used them.
//!
//! The CONTROL PLANE that owns the warehouse reads them through
//! [`producer_data_shares`], which is how the datashare operations of Amazon
//! Redshift report a share this SQL created: the share becomes a datashare of
//! the account once its usage has been granted to a consumer, because the
//! consumer a grant named is what the control plane's own authorization acts on.
//! Nothing here reaches into that control plane; the seam is read-only and in
//! the other direction.

use std::time::SystemTime;

use super::*;

/// The grammar of the statements that change these records, read from the
/// dialect's own token stream.
mod statements;

pub use statements::*;

/// How many datashares ONE warehouse holds.
///
/// Neither the SQL reference nor the model states a number, so this is the
/// emulator's own bound on a collection a client grows one statement at a time —
/// the same reasoning as the bound on a warehouse's database users — and it is
/// far above any workflow an emulator serves. A `CREATE DATASHARE` past it is
/// refused rather than reported as created.
pub const MAX_WAREHOUSE_DATA_SHARES: usize = 128;

/// How many OBJECTS of the database one datashare carries, bounded for the same
/// reason.
pub const MAX_DATA_SHARE_OBJECTS: usize = 512;

/// How many CONSUMERS one datashare's usage is granted to, bounded for the same
/// reason.
pub const MAX_DATA_SHARE_CONSUMERS: usize = 64;

/// One datashare of a warehouse, as the statements that built it left it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProducerDataShare {
    /// The name the `CREATE DATASHARE` created it under.
    pub name: String,
    /// The database that statement ran on, which is the database the share's
    /// objects belong to.
    pub database: String,
    /// `PUBLICACCESSIBLE`: whether the share may reach a publicly accessible
    /// consumer, which the control plane reports as
    /// `DataShare$AllowPubliclyAccessibleConsumers`.
    pub publicly_accessible: bool,
    /// `MANAGEDBY`: the managing entity the create named, which the control
    /// plane reports as `DataShare$ManagedBy`.
    pub managed_by: Option<String>,
    /// The objects of the database it carries, by the key each is held under
    /// ([`SharedObject::key`]), in the order they were added.
    pub objects: Vec<String>,
    /// The consumers its usage is granted to, in the order they were granted.
    pub consumers: Vec<GrantedConsumer>,
    /// When the `CREATE DATASHARE` created it.
    pub created_at: SystemTime,
}

/// One consumer a datashare's usage is granted to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantedConsumer {
    /// The consumer as the grant named it: an account identifier, or a
    /// namespace identifier.
    pub identifier: String,
    /// Whether the grant named a NAMESPACE rather than a whole account.
    pub namespace: bool,
    /// `VIA DATA CATALOG`: whether the consumer reaches the share through its
    /// Glue Data Catalog.
    pub via_data_catalog: bool,
    /// When the grant was made — the instant the association the control plane
    /// reports for this consumer was created at.
    pub granted_at: SystemTime,
}

impl ProducerDataShare {
    /// The consumer `identifier` this share is granted to, if any. A consumer is
    /// matched without regard to case, as every other name of this dialect is.
    #[must_use]
    fn consumer(&self, identifier: &str) -> Option<usize> {
        self.consumers
            .iter()
            .position(|granted| granted.identifier.eq_ignore_ascii_case(identifier))
    }
}

impl ComAmazonawsRedshiftdataRedshiftdataState {
    /// Carry out one datasharing statement against the shares of the warehouse
    /// `target`, or report the sentence the data warehouse refuses it with.
    ///
    /// `database` is the database the statement's own connection is open on,
    /// which is the database a share it creates belongs to.
    pub(super) fn apply_data_share(
        &mut self,
        target: &ConnectionTarget,
        database: &str,
        statement: &DataShareStatement,
    ) -> Result<(), String> {
        let now = SystemTime::now();
        let name = statement.data_share().to_string();
        let held = self.data_shares.entry(target.key()).or_default();
        let position = held
            .iter()
            .position(|share| share.name.eq_ignore_ascii_case(&name));
        match statement {
            DataShareStatement::Create {
                publicly_accessible,
                managed_by,
                ..
            } => {
                if position.is_some() {
                    return Err(already_exists(&name));
                }
                if held.len() >= MAX_WAREHOUSE_DATA_SHARES {
                    return Err(format!(
                        "ERROR: datashare limit exceeded: a data warehouse holds at most \
                         {MAX_WAREHOUSE_DATA_SHARES} datashares"
                    ));
                }
                held.push(ProducerDataShare {
                    name,
                    database: database.to_string(),
                    publicly_accessible: *publicly_accessible,
                    managed_by: managed_by.clone(),
                    objects: Vec::new(),
                    consumers: Vec::new(),
                    created_at: now,
                });
                Ok(())
            }
            DataShareStatement::Drop { .. } => {
                let position = position.ok_or_else(|| does_not_exist(&name))?;
                held.remove(position);
                Ok(())
            }
            DataShareStatement::SetPubliclyAccessible {
                publicly_accessible,
                ..
            } => {
                let position = position.ok_or_else(|| does_not_exist(&name))?;
                held[position].publicly_accessible = *publicly_accessible;
                Ok(())
            }
            DataShareStatement::ChangeObjects { add, objects, .. } => {
                let position = position.ok_or_else(|| does_not_exist(&name))?;
                let share = &mut held[position];
                for object in objects {
                    let key = object.key();
                    let found = share.objects.iter().position(|held| held == &key);
                    match (add, found) {
                        (true, None) => {
                            if share.objects.len() >= MAX_DATA_SHARE_OBJECTS {
                                return Err(format!(
                                    "ERROR: datashare object limit exceeded: a datashare carries \
                                     at most {MAX_DATA_SHARE_OBJECTS} objects"
                                ));
                            }
                            share.objects.push(key);
                        }
                        // Adding an object the share already carries and
                        // removing one it does not carry both leave the share as
                        // it stands: what the statement asked for is the case.
                        (true, Some(_)) => {}
                        (false, Some(held)) => {
                            share.objects.remove(held);
                        }
                        (false, None) => {}
                    }
                }
                Ok(())
            }
            DataShareStatement::Grant { consumer, .. } => {
                let position = position.ok_or_else(|| does_not_exist(&name))?;
                let share = &mut held[position];
                if share.consumer(consumer.identifier()).is_some() {
                    return Ok(());
                }
                if share.consumers.len() >= MAX_DATA_SHARE_CONSUMERS {
                    return Err(format!(
                        "ERROR: datashare consumer limit exceeded: a datashare is granted to at \
                         most {MAX_DATA_SHARE_CONSUMERS} consumers"
                    ));
                }
                share.consumers.push(GrantedConsumer {
                    identifier: consumer.identifier().to_string(),
                    namespace: matches!(consumer, DataShareConsumer::Namespace { .. }),
                    via_data_catalog: matches!(
                        consumer,
                        DataShareConsumer::Account {
                            via_data_catalog: true,
                            ..
                        }
                    ),
                    granted_at: now,
                });
                Ok(())
            }
            DataShareStatement::Revoke { consumer, .. } => {
                let position = position.ok_or_else(|| does_not_exist(&name))?;
                let share = &mut held[position];
                if let Some(granted) = share.consumer(consumer.identifier()) {
                    share.consumers.remove(granted);
                }
                Ok(())
            }
        }
    }

    /// The datashares the warehouse `target` holds, in the order they were
    /// created — and `None` for a warehouse no datasharing statement has ever
    /// run on, which this service knows nothing about rather than knows to hold
    /// none.
    ///
    /// The difference matters to the control plane that READS these: a warehouse
    /// this service cannot answer for leaves its datashares to whatever that
    /// control plane already holds, while one it can answer for answers for all
    /// of them — so a share a `DROP DATASHARE` took away is gone there too.
    #[must_use]
    pub(super) fn warehouse_data_shares(
        &self,
        target: &ConnectionTarget,
    ) -> Option<Vec<ProducerDataShare>> {
        self.data_shares.get(&target.key()).cloned()
    }
}

/// Why a statement that would create a datashare the warehouse already holds is
/// refused.
///
/// Worded as this PostgreSQL-derived engine words every other object it already
/// holds — a relation, a schema, a group ([`super::engine_messages`]) — because
/// Amazon Redshift publishes no sentence of its own for this one: the object
/// kind, the name the statement wrote, and the condition.
fn already_exists(name: &str) -> String {
    format!("ERROR: datashare \"{name}\" already exists")
}

/// Why a statement acting on a datashare the warehouse does not hold is refused.
/// Worded like [`already_exists`], and for the same reason.
fn does_not_exist(name: &str) -> String {
    format!("ERROR: datashare \"{name}\" does not exist")
}

/// Why a statement naming a schema the database does not hold is refused: the
/// sentence every other statement of this emulator that resolves a schema is
/// refused with ([`super::create_schema_on`]).
fn no_such_schema(name: &str) -> String {
    format!("ERROR: schema \"{name}\" does not exist")
}

/// Hold `statement` to the DATABASE it runs on: every schema it names has to be
/// a schema that database holds.
///
/// The objects a datashare carries are objects of the producer's database, so a
/// statement naming a schema that is not there names nothing to share — and the
/// front end that reads the statement is where the database's own catalogue is,
/// which is why this is a check of its own rather than part of the apply above.
/// The standard schemas every database of this warehouse has are schemas it
/// holds ([`super::STANDARD_SCHEMAS`]), whether or not a statement created them.
pub fn resolve_schemas(
    statement: &DataShareStatement,
    schemas: &redshift_sql::SchemaSet,
) -> Result<(), String> {
    for named in statement.named_schemas() {
        let held = redshift_sql::holds_schema(schemas, &named)
            || STANDARD_SCHEMAS
                .iter()
                .any(|standard| standard.eq_ignore_ascii_case(&named));
        if !held {
            return Err(no_such_schema(&named));
        }
    }
    Ok(())
}

/// The datashares the databases of the warehouse `target` hold, for the CONTROL
/// PLANE that owns that warehouse.
///
/// The one seam the datashare operations of Amazon Redshift read a share this
/// SQL created through: a datashare is created on the producer's database and
/// this crate owns the engine those databases live in, so the control plane asks
/// here rather than keeping a second copy of a share nothing of its own creates.
///
/// `None` when this emulator's engine vends no Data API store, and for a
/// warehouse no datasharing statement has run on — nothing is claimed from
/// silence (see
/// [`ComAmazonawsRedshiftdataRedshiftdataState::warehouse_data_shares`]).
#[must_use]
pub fn producer_data_shares<Eng: Send + Sync + 'static>(
    engine: &Eng,
    target: &ConnectionTarget,
) -> Option<Vec<ProducerDataShare>> {
    let state = service_state(engine)?;
    let held = state.lock();
    held.warehouse_data_shares(target)
}
