// SPDX-License-Identifier: CC0-1.0

//! The producer datashare a NAMESPACE REGISTRATION creates, and the
//! authorization of it the clock owes.
//!
//! `DataShare$DataShareType` is documented as "the type of the datashare created
//! by RegisterNamespace" (`smithy_query(query="shape", shape="DataShare")`), so
//! registering a namespace to a consumer account's Glue Data Catalog —
//! `RegisterNamespace` "registers a cluster or serverless namespace to the Amazon
//! Web Services Glue Data Catalog" — CREATES one internal datashare on the
//! registered namespace, associated with that catalog consumer. That datashare is
//! what every datashare read of this service then reports for the producer
//! namespace, and what the registration's release takes away again.
//!
//! The datashare is held where every other datashare of this account is held
//! ([`ComAmazonawsRedshiftRedshiftserviceversion20121201State::data_shares`]), so
//! one record serves `DescribeDataShares`, `DescribeDataSharesForProducer`,
//! `DescribeDataSharesForConsumer` and the five datashare writes alike; the
//! registration record that created it
//! ([`StoredNamespaceRegistration`]) carries its ARN and the instant its
//! authorization falls due, which is what ties the two together without a second
//! copy of either.

use super::*;

/// How an association names the Glue Data Catalog of a consumer account.
///
/// `RegisterNamespace` registers the namespace "to the Amazon Web Services Glue
/// Data Catalog" of the account `ConsumerIdentifiers` names, so the consumer of
/// the datashare that registration creates is that account's CATALOG rather than
/// the account itself — named, as recorded behaviour shows, by the catalog and
/// the account it belongs to. `DataShareAssociation$ConsumerIdentifier` is "the
/// name of the consumer accounts that have an association with a producer
/// datashare", which is this name.
pub const DATA_CATALOG_CONSUMER_PREFIX: &str = "DataCatalog/";

/// The consumer one namespace registration's datashare is associated with: the
/// Glue Data Catalog of `consumer_account`. See [`DATA_CATALOG_CONSUMER_PREFIX`].
#[must_use]
pub fn data_catalog_consumer(consumer_account: &str) -> String {
    format!("{DATA_CATALOG_CONSUMER_PREFIX}{consumer_account}")
}

/// `DataShare$DataShareType` of a datashare a registration created.
///
/// Source: `smithy_query(query="shape", shape="DataShareType")` — the enum
/// carries exactly one value, and the member is documented as the type of the
/// datashare `RegisterNamespace` creates
/// ([`crate::ops::types::DATA_SHARE_TYPE_VALUES`]).
pub const DATA_SHARE_TYPE_INTERNAL: &str = "INTERNAL";

/// `DataShare$DataShareInternalType` of a datashare a registration created: WHICH
/// internal datashare of the service this is.
///
/// The member is one the published model snapshot does not declare (see
/// `smithy-model/LOCAL-ADDITIONS.md`), so its value is recorded behaviour: a
/// namespace registered with the Amazon Web Services Glue Data Catalog is
/// registered with the SageMaker Lakehouse — the integration
/// `ModifyLakehouseConfiguration` configures for a cluster ([`super::lakehouse`])
/// — and the share that registration creates is reported as a share of that
/// integration. A datashare created on a producer's DATABASE is no share of the
/// service's own, so it carries no internal type at all.
pub const REGISTRATION_DATA_SHARE_INTERNAL_TYPE: &str = "SageMakerLakehouse";

/// `DataShareAssociation$Status` while the authorization of a registration's
/// datashare is still being made.
///
/// Source: `smithy_query(query="shape", shape="DataShareStatus")`
/// ([`crate::ops::types::DATA_SHARE_STATUS_VALUES`]). The registration is made
/// asynchronously — `RegisterNamespace` answers
/// [`NAMESPACE_REGISTERING`] rather than a terminal status — so the association
/// the call creates carries this transient status until the registration's own
/// span has passed.
pub const DATA_SHARE_PENDING_AUTHORIZATION: &str = "PENDING_AUTHORIZATION";

/// `DataShareAssociation$Status` of the association once that registration is
/// made: the producer has authorized the consumer the registration named. Same
/// source as [`DATA_SHARE_PENDING_AUTHORIZATION`], and the status
/// `AuthorizeDataShare` leaves an association at, because it is the same state.
pub const DATA_SHARE_AUTHORIZED: &str = "AUTHORIZED";

/// `DataShareAssociation$Status` of an association that is IN FORCE: the
/// consumer has the datashare and can use it.
///
/// Same source as [`DATA_SHARE_PENDING_AUTHORIZATION`]
/// (`smithy_query(query="shape", shape="DataShareStatus")`). It is the status
/// `AssociateDataShareConsumer` leaves an association at — the consumer has taken
/// the datashare up — and the status a grant inside the producer's OWN account
/// leaves one at, because such a share needs no authorization and no association
/// call to be usable.
pub const DATA_SHARE_ACTIVE: &str = "ACTIVE";

/// `DataShareAssociation$ProducerAllowedWrites` of the association a namespace
/// registration creates.
///
/// The member is "specifies whether write operations were allowed during data
/// share authorization", and the registration request carries no member to ask
/// for or withhold them (`smithy_query(query="operation",
/// operation="RegisterNamespace")` — the input is the namespace and the consumer
/// account alone), so the value is a property of the operation rather than of the
/// request: registering a namespace with a Data Catalog consumer authorizes that
/// consumer to write to the registered namespace, which is what recorded catalog
/// registrations report.
pub const REGISTRATION_ALLOWS_PRODUCER_WRITES: bool = true;

/// `DataShare$AllowPubliclyAccessibleConsumers` of a datashare a registration
/// created.
///
/// The member is "a value that specifies whether the datashare can be shared to a
/// publicly accessible cluster", and nothing in a registration request asks for
/// that, so the datashare this service creates itself is shared with the catalog
/// consumer the registration named and with no publicly accessible cluster.
pub const REGISTRATION_ALLOWS_PUBLIC_CONSUMERS: bool = false;

/// The resource prefixes a namespace ARN of either control plane writes its
/// namespace token behind.
///
/// Source: the `TargetArn` @pattern quoted in [`super::serverless`] —
/// `^arn:aws[a-z\-]*:redshift(-serverless)?:[a-z0-9\-]+:[0-9]{12}:(namespace\/|namespace:)[a-z0-9\-]+$`.
const NAMESPACE_PREFIXES: [&str; 2] = ["namespace/", "namespace:"];

/// The Region field of `arn`, read on its own where the whole SCOPE cannot be
/// ([`arn_scope`]): a datashare of a namespace lives in the Region that namespace
/// does, as far as a value that is no ARN names one.
fn arn_region(arn: &str) -> &str {
    arn.split(':').nth(3).unwrap_or_default()
}

/// The ARN resource-type segment a datashare is named under.
///
/// Source: the Amazon Redshift Cluster Management Guide's ARN construction
/// reference (the page [`super::cluster_arn`] cites), under which every resource
/// of this API is written `arn:<partition>:redshift:<region>:<account>:<type>:<id>`
/// — and this is the type of the ARN the five datashare writes read back in
/// (`smithy_query(query="doc", shape="AuthorizeDataShareMessage",
/// member="DataShareArn")` — "the Amazon Resource Name (ARN) of the datashare that
/// producers are to authorize sharing for").
const ARN_SEGMENT_DATA_SHARE: &str = "datashare";

/// The service field a datashare's ARN carries. See [`ARN_SEGMENT_DATA_SHARE`].
const DATA_SHARE_ARN_SERVICE: &str = "redshift";

/// The SCOPE of the ARN `arn`: the partition, Region and account its resource
/// belongs to.
///
/// `None` when `arn` is not written as an ARN at all — fewer than the six
/// colon-separated fields of one, or not introduced by `arn` — in which case
/// there is no scope to take.
fn arn_scope(arn: &str) -> Option<(&str, &str, &str)> {
    let mut fields = arn.splitn(6, ':');
    if fields.next()? != "arn" {
        return None;
    }
    let partition = fields.next()?;
    let _service = fields.next()?;
    let region = fields.next()?;
    let account = fields.next()?;
    // The resource field, which [`namespace_token`] reads: an ARN missing it is
    // no ARN, and its own text is no part of the scope.
    fields.next()?;
    (!partition.is_empty()).then_some((partition, region, account))
}

/// The namespace token of a namespace ARN of either control plane — the part
/// behind [`NAMESPACE_PREFIXES`] — or the whole resource field when the ARN is
/// written in neither form.
fn namespace_token(namespace_arn: &str) -> &str {
    let resource = namespace_arn.splitn(6, ':').nth(5).unwrap_or_default();
    NAMESPACE_PREFIXES
        .iter()
        .find_map(|prefix| resource.strip_prefix(prefix))
        .unwrap_or(resource)
}

/// The name the datashare a registration creates carries in its ARN.
///
/// A datashare ARN names the producer namespace and the datashare's own name
/// (`arn:<partition>:redshift:<region>:<account>:datashare:<namespace>/<name>`). A
/// share created on a producer's DATABASE is named by the `CREATE DATASHARE` that
/// created it; Amazon Redshift publishes no naming rule for the one a
/// registration mints — `RegisterNamespace` carries no name to take it from
/// (`smithy_query(query="operation", operation="RegisterNamespace")`: the input is
/// the namespace and the consumer account alone) — so the name is the emulator's
/// own and says what the share is: the one that registers this namespace with a
/// Data Catalog. It is drawn from the namespace alone, so the same registered
/// namespace always resolves to the same share and nothing here is a per-run
/// value.
const REGISTRATION_DATA_SHARE_NAME: &str = "datacatalog";

/// The ARN of the datashare `name` the namespace `producer_arn` produces.
///
/// A datashare ARN names the producer namespace and the datashare's own name, in
/// the SCOPE of the namespace that produces it — its partition, its Region and
/// its account, every one of them read off that namespace's own ARN
/// ([`arn_scope`]) rather than off this emulator's identity: the datashare is an
/// object OF that namespace, so it cannot be written in a partition or an account
/// the namespace does not belong to. Derived from the namespace and the name
/// alone, so the same share always resolves to the same ARN and nothing here is a
/// per-run value.
///
/// The service field is this control plane's own for either arm: a datashare is
/// a resource of the Amazon Redshift datashare API — the one
/// `DescribeDataShares` answers and the five datashare writes act on — whichever
/// control plane the namespace that produces it belongs to.
///
/// A `producer_arn` that is no ARN at all names no scope, which leaves the share
/// in this emulator's own ([`engine::emulator_arn`]).
#[must_use]
pub fn data_share_arn(producer_arn: &str, name: &str) -> String {
    let resource = format!(
        "{ARN_SEGMENT_DATA_SHARE}:{}/{name}",
        namespace_token(producer_arn)
    );
    match arn_scope(producer_arn) {
        Some((partition, region, account)) => {
            format!("arn:{partition}:{DATA_SHARE_ARN_SERVICE}:{region}:{account}:{resource}")
        }
        None => ::engine::emulator_arn(
            DATA_SHARE_ARN_SERVICE,
            arn_region(producer_arn),
            &resource,
        ),
    }
}

/// The ARN of the datashare the registration of the namespace `producer_arn`
/// creates.
///
/// ONE datashare per registered namespace: the datashare is an object of that
/// namespace and each consumer it is registered to is an association on it
/// (`DataShare$DataShareAssociations` is "a value that specifies when the
/// datashare has an association between producer and data consumers"), so
/// registering the same namespace to a second consumer adds an association
/// rather than a second datashare.
#[must_use]
pub fn namespace_data_share_arn(producer_arn: &str) -> String {
    data_share_arn(producer_arn, REGISTRATION_DATA_SHARE_NAME)
}

impl ComAmazonawsRedshiftRedshiftserviceversion20121201State {
    /// The ARN of the namespace `namespace` names, as the control plane that owns
    /// it reports it: a provisioned cluster's `Cluster$ClusterNamespaceArn` out of
    /// this store, and a serverless namespace's own ARN as Amazon Redshift
    /// Serverless answered it (`serverless_namespace_arn`, from
    /// [`serverless::resolve_registration_target`]).
    ///
    /// `None` when the owning control plane reported none — a cluster this store
    /// no longer holds, or a serverless namespace that could not be resolved — in
    /// which case there is no producer to mint a datashare under.
    #[must_use]
    pub fn registered_namespace_arn(
        &self,
        namespace: &RegisteredNamespace,
        serverless_namespace_arn: Option<String>,
    ) -> Option<String> {
        match namespace {
            RegisteredNamespace::Provisioned { cluster_identifier } => self
                .cluster(cluster_identifier)
                .and_then(|stored| stored.cluster.cluster_namespace_arn.clone()),
            RegisteredNamespace::Serverless { .. } => serverless_namespace_arn,
        }
    }

    /// Record the internal producer datashare the registration of the namespace
    /// `producer_arn` to `consumer_account` creates, and answer its ARN.
    ///
    /// The association it carries is the one between this producer namespace and
    /// that account's Data Catalog, created in the status the authorization is
    /// still being made in ([`DATA_SHARE_PENDING_AUTHORIZATION`]); the move to
    /// [`DATA_SHARE_AUTHORIZED`] is what the clock owes, applied by
    /// [`Self::settle_namespace_data_shares`] once the registration's span has
    /// passed.
    ///
    /// The namespace has ONE such datashare however many consumers it is
    /// registered to (see [`namespace_data_share_arn`]), so a second consumer adds
    /// a second association to it. Registering the same pair again is the SAME
    /// association put back under way, exactly as it is the same registration
    /// record: it keeps the date it was created on and its status change is dated
    /// now.
    pub fn open_namespace_data_share(
        &mut self,
        producer_arn: &str,
        consumer_account: &str,
        wall: ::aws_smithy_types::DateTime,
    ) -> String {
        let consumer = data_catalog_consumer(consumer_account);
        let data_share_arn = namespace_data_share_arn(producer_arn);
        let held = match self
            .data_shares
            .iter()
            .position(|held| held.data_share_arn.as_deref() == Some(data_share_arn.as_str()))
        {
            Some(position) => &mut self.data_shares[position],
            None => {
                self.data_shares.push(StoredDataShare {
                    data_share_arn: Some(data_share_arn.clone()),
                    producer_arn: Some(producer_arn.to_string()),
                    allow_publicly_accessible_consumers: Some(
                        REGISTRATION_ALLOWS_PUBLIC_CONSUMERS,
                    ),
                    data_share_associations: Some(Vec::new()),
                    managed_by: None,
                    data_share_type: Some(DATA_SHARE_TYPE_INTERNAL.to_string()),
                    // The identifier the service assigns the share, drawn once
                    // here and held on the record, so every later read and write
                    // of this datashare reports the same one.
                    data_share_id: Some(new_data_share_id()),
                    // The namespace that PRODUCES the share is the one being
                    // registered: the same ARN the producer member names, which
                    // is a namespace ARN of the control plane that owns it.
                    producer_namespace_arn: Some(producer_arn.to_string()),
                    data_share_internal_type: Some(
                        REGISTRATION_DATA_SHARE_INTERNAL_TYPE.to_string(),
                    ),
                });
                self.data_shares
                    .last_mut()
                    .expect("the datashare pushed just above")
            }
        };
        // The association itself is written through the ONE rule every datashare
        // write of this service records an association by
        // ([`association_entry`]); what is this operation's own is the writes the
        // producer allowed on it.
        let association = association_entry(
            held.data_share_associations.get_or_insert_default(),
            &consumer,
            DATA_SHARE_PENDING_AUTHORIZATION,
            wall,
        );
        association.producer_allowed_writes = Some(REGISTRATION_ALLOWS_PRODUCER_WRITES);
        data_share_arn
    }

    /// Materialise what the clock owes the datashares namespace registrations
    /// created, at `now`.
    ///
    /// Two things fall due, both started by the call that asked for them and both
    /// owed at this instant whether or not anybody called: the authorization a
    /// registration started is in force once the registration's span has passed,
    /// and the association a deregistration released is GONE once that release's
    /// span has passed — the namespace shares nothing with that catalog consumer
    /// any more, and the datashare itself goes with the last association on it.
    pub(super) fn settle_namespace_data_shares(
        &mut self,
        now: Instant,
        wall: ::aws_smithy_types::DateTime,
    ) {
        let authorized: Vec<(String, String)> = self
            .namespace_registrations
            .iter()
            .filter(|registration| {
                registration.removed_at.is_none() && now >= registration.data_share_authorized_at
            })
            .filter_map(|registration| {
                Some((
                    registration.data_share_arn.clone()?,
                    data_catalog_consumer(&registration.consumer_identifier),
                ))
            })
            .collect();
        for (data_share_arn, consumer) in authorized {
            let Some(held) = self
                .data_shares
                .iter_mut()
                .find(|held| held.data_share_arn.as_deref() == Some(data_share_arn.as_str()))
            else {
                continue;
            };
            for association in held
                .data_share_associations
                .get_or_insert_default()
                .iter_mut()
                .filter(|association| {
                    association.consumer_identifier.as_deref() == Some(consumer.as_str())
                        && association.status.as_deref() == Some(DATA_SHARE_PENDING_AUTHORIZATION)
                })
            {
                association.status = Some(DATA_SHARE_AUTHORIZED.to_string());
                association.status_change_date = Some(wall);
            }
        }

        let released: Vec<(String, String)> = self
            .namespace_registrations
            .iter()
            .filter(|registration| registration.removed_at.is_some_and(|due| now >= due))
            .filter_map(|registration| {
                Some((
                    registration.data_share_arn.clone()?,
                    data_catalog_consumer(&registration.consumer_identifier),
                ))
            })
            .collect();
        for (data_share_arn, consumer) in released {
            let Some(position) = self
                .data_shares
                .iter()
                .position(|held| held.data_share_arn.as_deref() == Some(data_share_arn.as_str()))
            else {
                continue;
            };
            let associations = self.data_shares[position]
                .data_share_associations
                .get_or_insert_default();
            associations
                .retain(|association| association.consumer_identifier.as_deref() != Some(consumer.as_str()));
            // A datashare the registration created and no consumer is registered
            // to any more is a datashare nothing shares: it goes with its last
            // association.
            if associations.is_empty() {
                self.data_shares.remove(position);
            }
        }
    }
}
