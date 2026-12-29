// SPDX-License-Identifier: CC0-1.0

//! The datashares of this account, and the namespaces a datashare operation
//! names one of.
//!
//! A datashare is created on the PRODUCER's database, not through this control
//! plane: Amazon Redshift publishes no API that creates one — `AuthorizeDataShare`
//! only "authorizes the sharing of a datashare with one or more consumer
//! accounts" and `DescribeDataShares` "shows the status of all datashares of the
//! account" (`smithy_query(query="doc", operation="AuthorizeDataShare")`,
//! `smithy_query(query="doc", operation="DescribeDataShares")`). So this
//! collection is like
//! [`ComAmazonawsRedshiftRedshiftserviceversion20121201State::recommendations`]:
//! real state, keyed and ordered like every other collection of this store, which
//! no operation of this service adds to — an account that has created no
//! datashare has none, and every operation that acts on one answers the modelled
//! `InvalidDataShareFault` for an ARN that resolves to nothing.
//!
//! The NAMESPACE arm is resolved rather than held: a producer or consumer ARN
//! names a namespace, and a namespace belongs either to this control plane (a
//! provisioned cluster's `Cluster$ClusterNamespaceArn`) or to Amazon Redshift
//! Serverless — a different service with its own store — so the second is asked
//! of that service over the in-process callback, exactly as a namespace
//! registration and a zero-ETL target are ([`super::serverless`]).

use super::*;

/// A datashare as this service stores it.
///
/// The modelled `DataShare` shape (generated under the name
/// [`crate::ops::types::AssociateDataShareConsumerOutput`], because the
/// operations that act on a datashare return it unwrapped) IS the whole record: a
/// datashare carries no status the clock moves and nothing the shape has no
/// member for, so — like
/// [`ComAmazonawsRedshiftRedshiftserviceversion20121201State::usage_limits`] —
/// this collection needs no `Stored*` wrapper. The alias names what the records
/// are, so a handler does not read the association operation's output type as the
/// stored record by accident.
pub type StoredDataShare = crate::ops::types::AssociateDataShareConsumerOutput;

/// A fresh `DataShareId`.
///
/// Amazon Redshift identifies a datashare by a NUMERIC identifier of its own
/// beside the ARN that names it — the member the published model snapshot does
/// not declare (see `smithy-model/LOCAL-ADDITIONS.md`) — assigned by the service
/// when the share is created. It carries nothing from the request, so it is drawn
/// per datashare and STORED on the record, which is what makes every later read
/// and write of that share report the same one.
///
/// Drawn from the generator this crate already mints its other wire-visible
/// identifiers with (the awsQuery envelope's `<RequestId>`, which
/// [`new_usage_limit_id`] draws a `UsageLimitId` from): its leading hex digits,
/// read as the unsigned 32-bit number a catalog object identifier is, so two
/// datashares created in the same nanosecond still get different ids and no new
/// dependency is needed.
#[must_use]
pub fn new_data_share_id() -> String {
    let minted = crate::service::query_error_envelope::new_request_id();
    let leading: String = minted
        .chars()
        .filter(char::is_ascii_hexdigit)
        .take(8)
        .collect();
    // An identifier is a positive number: the generator's form is fixed, so the
    // parse cannot fail, and the floor only keeps the one draw in four billion
    // whose leading digits are all zero from reading as no identifier at all.
    u32::from_str_radix(&leading, 16)
        .unwrap_or_default()
        .max(1)
        .to_string()
}

/// Why a request naming a `DataShareArn` this account holds no datashare under is
/// refused by the operations that ACT on the datashare — `AuthorizeDataShare`,
/// `DeauthorizeDataShare`, `AssociateDataShareConsumer`,
/// `DisassociateDataShareConsumer` and `RejectDataShare`.
///
/// `smithy_query(query="shape", shape="InvalidDataShareFault")` — "There is an
/// error with the datashare" — leaves the sentence to the service, and Amazon
/// Redshift words this one about the datashare's AVAILABILITY: the share the call
/// would act on is not there. Entirely fixed text, with nothing of the request in
/// it, so one refusal cannot report back a value the caller already holds.
pub const DATA_SHARE_NOT_AVAILABLE: &str =
    "The data share isn't available because it doesn't exist.";

/// Why the datashare READ — `DescribeDataShares`, whose `DataShareArn` is the
/// optional filter rather than the resource a write acts on — refuses an ARN that
/// resolves to no datashare of this account.
///
/// The read path has its OWN fixed sentence, which speaks about the ARN the
/// filter carried rather than about a share a call would have changed, and names
/// no value of the request either.
pub const DATA_SHARE_ARN_DOES_NOT_EXIST: &str = "The datashare Amazon Resource Name (ARN) isn't \
     valid because the ARN doesn't exist. Use a valid datashare ARN.";

/// Why a datashare authorization change whose `ConsumerIdentifier` is not one of
/// the forms a consumer is named by is refused.
///
/// A REQUEST-VALIDATION refusal — decided on the value alone, before any
/// datashare is resolved — so its text says what was wrong with the value and
/// carries none of it. The code is the parameter-value refusal
/// ([`crate::scaffolded::Scaffolded::invalid_parameter_value`]) rather than the
/// datashare fault, because nothing about a datashare was established.
pub const CONSUMER_IDENTIFIER_INVALID: &str = "The consumer identifier isn't valid.";

/// The managing entities a consumer may be named by instead of an account.
///
/// Source: `smithy_query(query="doc", shape="AuthorizeDataShareMessage",
/// member="ConsumerIdentifier")` — "This identifier is an Amazon Web Services
/// account ID or a keyword, such as ADX" — the one keyword the model names, which
/// is Amazon Web Services Data Exchange as a managing entity
/// (`DataShare$ManagedBy`).
pub const CONSUMER_IDENTIFIER_KEYWORDS: [&str; 1] = ["ADX"];

/// Whether `value` is an Amazon Web Services account id: the one form such an id
/// takes, [`super::ACCOUNT_ID_DIGITS`] decimal digits.
fn is_account_id(value: &str) -> bool {
    value.len() == super::ACCOUNT_ID_DIGITS && value.bytes().all(|byte| byte.is_ascii_digit())
}

/// Whether `value` names a data consumer at all.
///
/// The forms a consumer is named by, from
/// `smithy_query(query="doc", shape="AuthorizeDataShareMessage",
/// member="ConsumerIdentifier")` — "an Amazon Web Services account ID or a
/// keyword, such as ADX" — plus:
///
/// * the namespace ARN a consumer is named by where the authorization is for one
///   namespace rather than a whole account, written in either of the two
///   spellings the model admits (see [`is_provisioned_namespace_arn`]);
/// * the Glue Data Catalog of an account, which is how this service names a
///   consumer that reaches a datashare through its catalog rather than through a
///   namespace of its own ([`DATA_CATALOG_CONSUMER_PREFIX`]) — the same
///   name its own reads report such an association's
///   `DataShareAssociation$ConsumerIdentifier` under, so a consumer this service
///   reports is a consumer its writes accept.
///
/// A value that is none of those names no consumer this authorization could be
/// recorded against.
pub fn is_valid_consumer_identifier(value: &str) -> bool {
    if CONSUMER_IDENTIFIER_KEYWORDS.contains(&value) {
        return true;
    }
    if is_account_id(value) {
        return true;
    }
    if let Some(account) = value.strip_prefix(DATA_CATALOG_CONSUMER_PREFIX) {
        return is_account_id(account);
    }
    is_provisioned_namespace_arn(value)
        || super::serverless::serverless_namespace_token(value).is_some()
}

/// Why a request naming a namespace that resolves to nothing is refused.
///
/// `smithy_query(query="shape", shape="InvalidNamespaceFault")` states the whole
/// sentence — "The namespace isn't valid because the namespace doesn't exist.
/// Provide a valid namespace." — and it is fixed text end to end: it has no slot
/// for the ARN the request carried, so nothing of the request is spliced into it.
/// A caller that branches on the text matches it exactly whichever namespace it
/// named.
pub const INVALID_NAMESPACE: &str =
    "The namespace isn't valid because the namespace doesn't exist. Provide a valid namespace.";

/// What resolving one namespace ARN found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamespaceResolution {
    /// A namespace of this account: a provisioned cluster of this store, or a
    /// serverless namespace the control plane that owns it reported.
    Held,
    /// The ARN was resolved against the control plane that would own it, and
    /// there is no such namespace — so a request naming it names no namespace.
    Absent,
    /// The ARN names a serverless namespace and that control plane could not be
    /// asked, so whether it exists is UNKNOWN. This emulator failing to resolve a
    /// fact about itself is not a caller naming something that does not exist, so
    /// the two are never answered the same way (see
    /// [`super::serverless::ServerlessTarget::Unresolvable`]).
    Undecided,
}

/// The service field a namespace ARN of this control plane carries, and the
/// resource prefixes such an ARN is written with.
///
/// Source: the `TargetArn` @pattern quoted in [`super::serverless`] —
/// `^arn:aws[a-z\-]*:redshift(-serverless)?:[a-z0-9\-]+:[0-9]{12}:(namespace\/|namespace:)[a-z0-9\-]+$`
/// — which is the one place this service's model states how a namespace ARN of
/// either control plane is spelled.
const PROVISIONED_ARN_SERVICE: &str = "redshift";
const NAMESPACE_RESOURCE_PREFIXES: [&str; 2] = ["namespace/", "namespace:"];

/// Whether `value` is a namespace ARN of THIS control plane: a `redshift` ARN
/// whose resource is a namespace.
pub fn is_provisioned_namespace_arn(value: &str) -> bool {
    let mut fields = value.splitn(6, ':');
    if fields.next() != Some("arn") {
        return false;
    }
    let _partition = fields.next();
    if fields.next() != Some(PROVISIONED_ARN_SERVICE) {
        return false;
    }
    let _region = fields.next();
    let _account = fields.next();
    fields.next().is_some_and(|resource| {
        NAMESPACE_RESOURCE_PREFIXES
            .iter()
            .any(|prefix| resource.strip_prefix(prefix).is_some_and(|token| !token.is_empty()))
    })
}

/// Resolve the namespace `namespace_arn` against the control plane that owns it.
///
/// ONE rule for every datashare operation that names a namespace, so a read and a
/// write cannot resolve the same ARN differently:
///
/// * a namespace ARN of this control plane is a namespace of this account exactly
///   when one of its clusters reports it (`Cluster$ClusterNamespaceArn`);
/// * a namespace ARN of Amazon Redshift Serverless is resolved by ASKING that
///   service ([`super::serverless::resolve_zero_etl_target`]), which is where the
///   namespace lives;
/// * a value that is neither names no namespace at all.
///
/// Call it with NO store guard held: the serverless arm awaits. The provisioned
/// arm is answered from `held`, which the caller reads out of this store under its
/// own guard before calling.
pub async fn resolve_namespace(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    held: bool,
    namespace_arn: &str,
) -> NamespaceResolution {
    if is_provisioned_namespace_arn(namespace_arn) {
        return if held {
            NamespaceResolution::Held
        } else {
            NamespaceResolution::Absent
        };
    }
    match super::serverless::resolve_zero_etl_target(ctx, namespace_arn).await {
        // A serverless namespace that exists is a namespace a datashare can
        // belong to whether or not compute is attached to it right now: what the
        // datashare reads are about is the namespace, not its workgroups.
        Some(serverless::WarehouseTarget::Active | serverless::WarehouseTarget::NotActive) => {
            NamespaceResolution::Held
        }
        Some(serverless::WarehouseTarget::Absent) => NamespaceResolution::Absent,
        Some(serverless::WarehouseTarget::Unresolvable(reason)) => {
            // Visible at default verbosity, for the same reason the registration
            // path logs it: a read served because the owning control plane could
            // not be asked reads exactly like one served because the namespace is
            // really there.
            ::tracing::warn!(
                reason = %reason,
                "the serverless namespace a datashare read names could not be resolved"
            );
            NamespaceResolution::Undecided
        }
        // Not a namespace ARN of either control plane.
        None => NamespaceResolution::Absent,
    }
}

/// What a datashare change that did not ASK for write operations recorded about
/// them.
///
/// `AuthorizeDataShareMessage$AllowWrites` and
/// `AssociateDataShareConsumerMessage$AllowWrites` are each "if set to true,
/// allows write operations for a datashare", and the association states
/// "whether write operations WERE allowed" during that authorization or
/// association (`DataShareAssociation$ProducerAllowedWrites`,
/// `DataShareAssociation$ConsumerAcceptedWrites`) — so a call that asked for
/// none allowed none, and the association answers that question rather than
/// leaving it unanswered.
const WRITES_UNASKED_FOR: bool = false;

impl ComAmazonawsRedshiftRedshiftserviceversion20121201State {
    /// Apply one change to the datashare `data_share_arn` holds, and answer the
    /// datashare as it stands afterwards — or `None` when this account holds no
    /// datashare under that ARN, which is what every datashare operation answers
    /// `InvalidDataShareFault` for.
    ///
    /// ONE rule for what each of the five datashare writes DOES, held beside the
    /// state it changes: they all move the same thing — the association between
    /// the datashare and one consumer — so no two of them can report the same
    /// datashare differently.
    pub fn change_data_share(
        &mut self,
        data_share_arn: &str,
        consumer: &str,
        consumer_region: Option<&str>,
        change: DataShareChange,
        now: ::aws_smithy_types::DateTime,
    ) -> Option<StoredDataShare> {
        let held = self
            .data_shares
            .iter_mut()
            .find(|held| held.data_share_arn.as_deref() == Some(data_share_arn))?;
        let associations = held.data_share_associations.get_or_insert_default();
        match change.status() {
            // A disassociation removes the association rather than moving its
            // status: "removes association of a datashare from the consumer".
            None => {
                associations.retain(|association| {
                    association.consumer_identifier.as_deref() != Some(consumer)
                });
            }
            Some(status) => {
                let association = association_entry(associations, consumer, status, now);
                association.consumer_region = consumer_region
                    .map(str::to_string)
                    .or_else(|| association.consumer_region.clone());
                match change {
                    // "Specifies whether write operations were allowed during
                    // data share authorization": the producer's decision, which
                    // a request that asked for none decided in the negative.
                    DataShareChange::Authorize { allow_writes } => {
                        association.producer_allowed_writes =
                            Some(allow_writes.unwrap_or(WRITES_UNASKED_FOR));
                    }
                    // "Specifies whether write operations were allowed during
                    // data share association": the consumer's, decided the same
                    // way.
                    DataShareChange::Associate { allow_writes } => {
                        association.consumer_accepted_writes =
                            Some(allow_writes.unwrap_or(WRITES_UNASKED_FOR));
                    }
                    DataShareChange::Deauthorize
                    | DataShareChange::Reject
                    | DataShareChange::Disassociate => {}
                }
            }
        }
        Some(held.clone())
    }
}

/// The datashare of `shares` with this `DataShareArn`, if any.
///
/// A free function over the records rather than a method on the store, because a
/// datashare READ answers from the account's datashares as a whole — the ones
/// this store holds and the ones the producer databases hold
/// ([`super::account_data_shares`]) — and must resolve an ARN against exactly
/// what it reports.
#[must_use]
pub fn data_share_of<'a>(
    shares: &'a [StoredDataShare],
    data_share_arn: &str,
) -> Option<&'a StoredDataShare> {
    shares
        .iter()
        .find(|held| held.data_share_arn.as_deref() == Some(data_share_arn))
}

/// Whether the datashare `share` is produced by the namespace `producer_arn`.
/// The one rule the producer's read filters by, wherever the records come from.
#[must_use]
pub fn is_produced_by(share: &StoredDataShare, producer_arn: &str) -> bool {
    share.producer_arn.as_deref() == Some(producer_arn)
}

/// Whether the datashare `share` reaches the consumer namespace `consumer_arn`:
/// one of its associations names that namespace
/// ([`association_names_consumer`]). The one rule the consumer's read filters by
/// — a datashare reaches a consumer through its associations
/// (`DataShare$DataShareAssociations`), each of which names the consumer it is an
/// association with, so the consumer's own view is read off those rather than
/// held beside them.
#[must_use]
pub fn reaches_consumer(share: &StoredDataShare, consumer_arn: &str) -> bool {
    share
        .data_share_associations
        .as_deref()
        .unwrap_or_default()
        .iter()
        .any(|association| {
            association
                .consumer_identifier
                .as_deref()
                .is_some_and(|identifier| association_names_consumer(identifier, consumer_arn))
        })
}

/// Whether the association identifier `identifier` names the consumer namespace
/// `consumer_arn`.
///
/// A consumer namespace is named three ways, and an association recorded under
/// any of them is an association that namespace reads the datashare through:
///
/// * by its own ARN, which is how `AssociateDataShareConsumer$ConsumerArn` names
///   it;
/// * by the namespace identifier that ARN ends with, which is how a `GRANT USAGE
///   ON DATASHARE … TO NAMESPACE` on the producer's database names it;
/// * by the ACCOUNT the namespace belongs to —
///   `AssociateDataShareConsumerMessage$AssociateEntireAccount` is "a value that
///   specifies whether the datashare is associated with the entire account", so
///   an association with the account is an association with every namespace of
///   it, and `AuthorizeDataShareMessage$ConsumerIdentifier` is "an Amazon Web
///   Services account ID" for the same reason.
#[must_use]
pub fn association_names_consumer(identifier: &str, consumer_arn: &str) -> bool {
    if identifier == consumer_arn {
        return true;
    }
    let mut fields = consumer_arn.splitn(6, ':');
    let account = fields.nth(4).unwrap_or_default();
    let token = consumer_arn.rsplit([':', '/']).next().unwrap_or_default();
    if token.is_empty() || !consumer_arn.starts_with("arn:") {
        return false;
    }
    identifier.eq_ignore_ascii_case(token) || (!account.is_empty() && identifier == account)
}

/// The association of a datashare with `consumer`, moved to `status` at `now` —
/// created, dated and pushed when the datashare has none with that consumer yet.
///
/// ONE rule for what an association of this service looks like, so the five
/// datashare writes ([`ComAmazonawsRedshiftRedshiftserviceversion20121201State::change_data_share`])
/// and the namespace registration that CREATES a datashare
/// ([`ComAmazonawsRedshiftRedshiftserviceversion20121201State::open_namespace_data_share`])
/// cannot record the same thing differently: an association carries the consumer
/// it is with, the status it is in, the date it was created on and the date that
/// status last moved. What is particular to each write — the writes the producer
/// or the consumer allowed, the consumer's Region — is set by the caller on the
/// association this answers.
pub fn association_entry<'a>(
    associations: &'a mut Vec<crate::ops::types::DataShareAssociation>,
    consumer: &str,
    status: &str,
    now: ::aws_smithy_types::DateTime,
) -> &'a mut crate::ops::types::DataShareAssociation {
    let position = associations
        .iter()
        .position(|association| association.consumer_identifier.as_deref() == Some(consumer))
        .unwrap_or_else(|| {
            associations.push(crate::ops::types::DataShareAssociation {
                consumer_identifier: Some(consumer.to_string()),
                created_date: Some(now),
                ..Default::default()
            });
            // Pushed just above, so the last entry is this one.
            associations.len() - 1
        });
    let association = &mut associations[position];
    association.status = Some(status.to_string());
    association.status_change_date = Some(now);
    association
}

/// What one datashare write does to the association it names.
///
/// The five writes of this family, as the one rule that applies them
/// ([`ComAmazonawsRedshiftRedshiftserviceversion20121201State::change_data_share`])
/// takes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataShareChange {
    /// `AuthorizeDataShare`: the producer authorizes the consumer, with the
    /// writes it allows.
    Authorize {
        /// `AuthorizeDataShareMessage$AllowWrites`.
        allow_writes: Option<bool>,
    },
    /// `DeauthorizeDataShare`: the producer takes that authorization back.
    Deauthorize,
    /// `AssociateDataShareConsumer`: the consumer takes the datashare up, with
    /// the writes it accepted.
    Associate {
        /// `AssociateDataShareConsumerMessage$AllowWrites`.
        allow_writes: Option<bool>,
    },
    /// `DisassociateDataShareConsumer`: the consumer gives it up again.
    Disassociate,
    /// `RejectDataShare`: the consumer refuses it.
    Reject,
}

impl DataShareChange {
    /// The `DataShareAssociation$Status` this change leaves the association at,
    /// or `None` for the one change that REMOVES the association instead.
    ///
    /// Source: `smithy_query(query="shape", shape="DataShareStatus")` — the
    /// enum's values are `ACTIVE`, `AUTHORIZED`, `AVAILABLE`, `DEAUTHORIZED`,
    /// `PENDING_AUTHORIZATION` and `REJECTED`
    /// ([`crate::ops::types::DATA_SHARE_STATUS_VALUES`]).
    fn status(self) -> Option<&'static str> {
        match self {
            Self::Authorize { .. } => Some(DATA_SHARE_AUTHORIZED),
            Self::Deauthorize => Some("DEAUTHORIZED"),
            Self::Associate { .. } => Some(DATA_SHARE_ACTIVE),
            Self::Reject => Some("REJECTED"),
            Self::Disassociate => None,
        }
    }
}

/// What a consumer the `AssociateEntireAccount` arm names is recorded as.
///
/// `AssociateDataShareConsumerMessage$AssociateEntireAccount` is "a value that
/// specifies whether the datashare is associated with the entire account", so the
/// consumer is the ACCOUNT rather than one namespace of it — recorded under the
/// account's own id, which is the identifier a consumer account is named by
/// (`DataShareAssociation$ConsumerIdentifier` is "the name of the consumer
/// accounts that have an association with a producer datashare").
pub fn entire_account_consumer() -> String {
    ::engine::emulator_account_id().to_string()
}

/// Why a request that names neither the consumer namespace nor the whole account
/// is refused.
///
/// The two members are the two ways of naming the consumer an association is
/// with, so a request carrying neither names none.
pub const DATA_SHARE_CONSUMER_REQUIRED: &str =
    "Either ConsumerArn or AssociateEntireAccount must be specified to name the consumer the \
     datashare is associated with.";

/// Why a disassociation that names neither is refused. See
/// [`DATA_SHARE_CONSUMER_REQUIRED`].
pub const DATA_SHARE_DISASSOCIATE_CONSUMER_REQUIRED: &str =
    "Either ConsumerArn or DisassociateEntireAccount must be specified to name the consumer the \
     datashare is disassociated from.";

/// One stored datashare as the modelled `DataShare` the AUTHORIZE path answers
/// with.
///
/// The five writes and the three reads of this family all answer the SAME modelled
/// shape, which the generated types project once per operation — so each
/// projection is filled from the one stored record here, and no two operations can
/// report a datashare differently.
pub fn authorize_view(held: &StoredDataShare) -> crate::ops::types::AuthorizeDataShareOutput {
    crate::ops::types::AuthorizeDataShareOutput {
        data_share_arn: held.data_share_arn.clone(),
        producer_arn: held.producer_arn.clone(),
        allow_publicly_accessible_consumers: held.allow_publicly_accessible_consumers,
        data_share_associations: held.data_share_associations.clone(),
        managed_by: held.managed_by.clone(),
        data_share_type: held.data_share_type.clone(),
        data_share_id: held.data_share_id.clone(),
        producer_namespace_arn: held.producer_namespace_arn.clone(),
        data_share_internal_type: held.data_share_internal_type.clone(),
    }
}

/// One stored datashare as the DEAUTHORIZE path answers it. See
/// [`authorize_view`].
pub fn deauthorize_view(held: &StoredDataShare) -> crate::ops::types::DeauthorizeDataShareOutput {
    crate::ops::types::DeauthorizeDataShareOutput {
        data_share_arn: held.data_share_arn.clone(),
        producer_arn: held.producer_arn.clone(),
        allow_publicly_accessible_consumers: held.allow_publicly_accessible_consumers,
        data_share_associations: held.data_share_associations.clone(),
        managed_by: held.managed_by.clone(),
        data_share_type: held.data_share_type.clone(),
        data_share_id: held.data_share_id.clone(),
        producer_namespace_arn: held.producer_namespace_arn.clone(),
        data_share_internal_type: held.data_share_internal_type.clone(),
    }
}

/// One stored datashare as the DISASSOCIATE path answers it. See
/// [`authorize_view`].
pub fn disassociate_view(
    held: &StoredDataShare,
) -> crate::ops::types::DisassociateDataShareConsumerOutput {
    crate::ops::types::DisassociateDataShareConsumerOutput {
        data_share_arn: held.data_share_arn.clone(),
        producer_arn: held.producer_arn.clone(),
        allow_publicly_accessible_consumers: held.allow_publicly_accessible_consumers,
        data_share_associations: held.data_share_associations.clone(),
        managed_by: held.managed_by.clone(),
        data_share_type: held.data_share_type.clone(),
        data_share_id: held.data_share_id.clone(),
        producer_namespace_arn: held.producer_namespace_arn.clone(),
        data_share_internal_type: held.data_share_internal_type.clone(),
    }
}

/// One stored datashare as the REJECT path answers it. See [`authorize_view`].
pub fn reject_view(held: &StoredDataShare) -> crate::ops::types::RejectDataShareOutput {
    crate::ops::types::RejectDataShareOutput {
        data_share_arn: held.data_share_arn.clone(),
        producer_arn: held.producer_arn.clone(),
        allow_publicly_accessible_consumers: held.allow_publicly_accessible_consumers,
        data_share_associations: held.data_share_associations.clone(),
        managed_by: held.managed_by.clone(),
        data_share_type: held.data_share_type.clone(),
        data_share_id: held.data_share_id.clone(),
        producer_namespace_arn: held.producer_namespace_arn.clone(),
        data_share_internal_type: held.data_share_internal_type.clone(),
    }
}
