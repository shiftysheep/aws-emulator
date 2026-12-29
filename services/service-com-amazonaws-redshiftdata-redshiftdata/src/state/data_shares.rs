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

/// How many WAREHOUSES this service tracks datashares for at all.
///
/// The record above is held per warehouse, under a key built from the
/// connection target a submission NAMES — caller-chosen names, exactly as the
/// key an engine is opened under is
/// ([`ComAmazonawsRedshiftdataRedshiftdataState::reserve_database`]) — so a
/// client naming a fresh warehouse each time must not be able to make this
/// service retain one record per name: a bound per warehouse bounds no map
/// whose number of warehouses is the caller's to choose. Above
/// [`super::MAX_OPEN_DATABASES`], because a warehouse keeps its datashares after
/// the engines of its databases have been closed again, and far above any
/// workflow an emulator serves. A `CREATE DATASHARE` on a further warehouse is
/// refused rather than reported as created.
pub const MAX_SHARING_WAREHOUSES: usize = 64;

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

impl GrantedConsumer {
    /// Whether this is the consumer `consumer` names: the same identifier,
    /// matched without regard to case as every other name of this dialect is,
    /// named in the same FORM.
    ///
    /// The form is part of WHICH consumer a grant named: an account that reaches
    /// the share through its Glue Data Catalog (`VIA DATA CATALOG`) is a
    /// different data consumer from the same account reaching it through a
    /// namespace of its own, and so is a namespace from the account it belongs
    /// to — so each is granted, revoked and reported on its own.
    #[must_use]
    fn is(&self, consumer: &DataShareConsumer) -> bool {
        self.identifier.eq_ignore_ascii_case(consumer.identifier())
            && self.namespace == consumer.is_namespace()
            && self.via_data_catalog == consumer.via_data_catalog()
    }
}

impl ProducerDataShare {
    /// Where the consumer `consumer` names is granted this share's usage, if it
    /// is ([`GrantedConsumer::is`]).
    #[must_use]
    fn consumer(&self, consumer: &DataShareConsumer) -> Option<usize> {
        self.consumers
            .iter()
            .position(|granted| granted.is(consumer))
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
        let key = target.key();
        if !self.data_shares.contains_key(&key) {
            // Nothing is RECORDED for a warehouse until a share is created on
            // it: every other statement of this family is about a share the
            // warehouse holds, and one holding no record holds no share — so a
            // statement naming a warehouse this service tracks nothing for is
            // answered exactly as one naming a share that is not there, and
            // leaves no record behind for having asked.
            if !matches!(statement, DataShareStatement::Create { .. }) {
                return Err(does_not_exist(&name));
            }
            // The key is the caller's to choose, so the number of warehouses
            // tracked is bounded as the shares of one warehouse are
            // ([`MAX_SHARING_WAREHOUSES`]).
            if self.data_shares.len() >= MAX_SHARING_WAREHOUSES {
                return Err(format!(
                    "ERROR: datashare limit exceeded: this emulator holds datashares for at most \
                     {MAX_SHARING_WAREHOUSES} data warehouses"
                ));
            }
        }
        let held = self.data_shares.entry(key).or_default();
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
                if share.consumer(consumer).is_some() {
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
                    namespace: consumer.is_namespace(),
                    via_data_catalog: consumer.via_data_catalog(),
                    granted_at: now,
                });
                Ok(())
            }
            DataShareStatement::Revoke { consumer, .. } => {
                let position = position.ok_or_else(|| does_not_exist(&name))?;
                let share = &mut held[position];
                if let Some(granted) = share.consumer(consumer) {
                    share.consumers.remove(granted);
                }
                Ok(())
            }
        }
    }

    /// The datashares the warehouse `target` holds, in the order they were
    /// created — and `None` for a warehouse no datashare has ever been created
    /// on, which this service knows nothing about rather than knows to hold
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
/// warehouse no datashare has been created on — nothing is claimed from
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A `CREATE DATASHARE` of this name, as the grammar reads one.
    fn create(name: &str) -> DataShareStatement {
        DataShareStatement::Create {
            name: name.to_string(),
            publicly_accessible: false,
            managed_by: None,
        }
    }

    /// RULE: the warehouse key these records are held under is the caller's to
    /// choose, so the number of warehouses tracked is bounded exactly as the
    /// shares of one warehouse are — a `CREATE DATASHARE` naming a further
    /// warehouse is refused rather than recorded.
    #[test]
    fn datashares_are_tracked_for_a_bounded_number_of_warehouses() {
        let mut state = ComAmazonawsRedshiftdataRedshiftdataState::default();
        // One share on each of as many warehouses as this service tracks, named
        // the way a submission names one: a fresh cluster each time.
        for index in 0..MAX_SHARING_WAREHOUSES {
            let target = ConnectionTarget::Cluster(format!("warehouse-{index}"));
            let applied = state.apply_data_share(&target, "dev", &create("shared"));
            assert_eq!(
                applied,
                Ok(()),
                "case warehouse {index}: a share of a tracked warehouse is created, got {applied:?}"
            );
        }
        let beyond = ConnectionTarget::Cluster("warehouse-beyond".to_string());
        let refused = state.apply_data_share(&beyond, "dev", &create("shared"));
        assert_eq!(
            refused,
            Err(format!(
                "ERROR: datashare limit exceeded: this emulator holds datashares for at most \
                 {MAX_SHARING_WAREHOUSES} data warehouses"
            )),
            "case one warehouse past the bound: expected the limit refusal, got {refused:?}"
        );
        assert_eq!(
            state.warehouse_data_shares(&beyond),
            None,
            "case one warehouse past the bound: a refused statement records nothing for it"
        );
    }

    /// RULE: a statement about a share is answered by the warehouse's own
    /// records, and a warehouse no share was created on holds none — so every
    /// statement but a create is refused as naming a share that is not there,
    /// and leaves no record behind for having asked.
    #[test]
    fn a_statement_on_an_untracked_warehouse_records_nothing() {
        let mut state = ComAmazonawsRedshiftdataRedshiftdataState::default();
        let target = ConnectionTarget::Cluster("warehouse".to_string());
        let statements = [
            DataShareStatement::Drop {
                name: "shared".to_string(),
            },
            DataShareStatement::SetPubliclyAccessible {
                name: "shared".to_string(),
                publicly_accessible: true,
            },
        ];
        for statement in statements {
            let refused = state.apply_data_share(&target, "dev", &statement);
            assert_eq!(
                refused,
                Err("ERROR: datashare \"shared\" does not exist".to_string()),
                "case {:?}: expected the share to be reported as not there, got {refused:?}",
                statement.verb()
            );
            assert_eq!(
                state.warehouse_data_shares(&target),
                None,
                "case {:?}: a refused statement leaves the warehouse untracked",
                statement.verb()
            );
        }
        // And the create that follows is recorded, which is what makes the
        // warehouse one this service answers for.
        let applied = state.apply_data_share(&target, "dev", &create("shared"));
        assert_eq!(
            applied,
            Ok(()),
            "case the create: a share is created on the warehouse, got {applied:?}"
        );
        let held = state.warehouse_data_shares(&target).unwrap_or_default();
        assert_eq!(
            held.iter().map(|share| share.name.as_str()).collect::<Vec<&str>>(),
            vec!["shared"],
            "case the create: the warehouse now holds exactly that share, got {held:?}"
        );
    }
}
