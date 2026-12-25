// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-lambdacore-lambdacoreapiservice service.
//!
//! This service holds two resource families. The network connector is the first:
//! `CreateNetworkConnector` mints one, `GetNetworkConnector` /
//! `ListNetworkConnectors` / `ListNetworkConnectorVersions` report it,
//! `UpdateNetworkConnector` appends a version to it and
//! `DeleteNetworkConnector` removes it (or one of its historical versions).
//! The records below are the ONE copy of a connector every one of those
//! handlers reads and writes, plus the two projections the model asks for
//! (`NetworkConnectorSummary` and `NetworkConnectorVersionSummary`).
//!
//! The second is the customer-managed RUNTIME and the versions and aliases it
//! parents, which lives in [`runtime`] — one copy of that tree, reached through
//! the same store.

use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, SystemTime};

pub mod identifier;
pub mod network;
pub mod page_tokens;
pub mod runtime;

use crate::ops::types::{
    InvalidParameterValueException, NetworkConnectorConfiguration, NetworkConnectorSummary,
    NetworkConnectorVersionSummary, ResourceConflictException, ResourceNotFoundException,
    ServiceException,
};

/// The region an ARN is built for when the request carries no SigV4 credential
/// scope to read one from.
pub const DEFAULT_REGION: &str = "us-east-1";

/// The only value `NetworkConnectorType` declares: "`VPC_EGRESS` provides VPC
/// egress connectivity", which is what a `VpcEgressConfiguration` configures.
pub const CONNECTOR_TYPE_VPC_EGRESS: &str = "VPC_EGRESS";

/// The `NetworkConnectorType` values whose connector provisions elastic network
/// interfaces in the caller's VPC, and so cannot be created without the
/// `OperatorRole` Lambda assumes to manage them.
///
/// `NetworkConnectorType` declares exactly one value
/// ([`CONNECTOR_TYPE_VPC_EGRESS`], "provides VPC egress connectivity"), and a
/// connector of that type is the one that owns interfaces in a caller's VPC.
pub const CONNECTOR_TYPES_REQUIRING_OPERATOR_ROLE: &[&str] = &[CONNECTOR_TYPE_VPC_EGRESS];

/// Whether a connector of this type needs an `OperatorRole` to be created.
pub fn operator_role_is_required(connector_type: &str) -> bool {
    CONNECTOR_TYPES_REQUIRING_OPERATOR_ROLE.contains(&connector_type)
}

/// `NetworkConnectorState$PENDING` — "Being created, resources provisioning".
pub const STATE_PENDING: &str = "PENDING";
/// `NetworkConnectorState$ACTIVE` — "Active and ready for use".
pub const STATE_ACTIVE: &str = "ACTIVE";
/// `NetworkConnectorState$DELETING` — "Being deleted, cleaning up resources".
pub const STATE_DELETING: &str = "DELETING";
/// `NetworkConnectorState$FAILED` — "Creation or update failed".
pub const STATE_FAILED: &str = "FAILED";

/// The `StateReason` a connector and its first version carry while their initial
/// creation is the event that put them in their current state.
///
/// `StateReason` is "a human-readable explanation of the current state", and the recorded
/// AWS answer for a freshly created connector carries one, so a reported `State` comes
/// with the reason the resource reached it rather than being reserved for a failure. No
/// documented rule computes the text, so the emulator uses the short noun phrase naming
/// the event, and keeps it until another event sets a new state: a connector is `ACTIVE`
/// because the creation that started it finished.
pub const STATE_REASON_INITIAL_CREATION: &str = "Initial creation";

/// The `StateReason` a connector carries once `DeleteNetworkConnector` moved it to
/// `DELETING`: the deletion is the event that put it there.
pub const STATE_REASON_DELETION_REQUESTED: &str = "Deletion requested";

/// The `StateReason` of the transition `UpdateNetworkConnector` accepts, recorded on EVERY
/// resource that transition put in its state: the connector itself and the version the
/// update appends ("each configuration update creates a new immutable version").
///
/// `StateReason` is "a human-readable explanation of the current state", so the text names
/// the lifecycle EVENT behind the state — and one event has ONE narrative. The connector the
/// update moved and the version that update created were both put where they are by the same
/// accepted update, so each of them reports this text rather than a second, differently
/// worded one. The narrative is a property of the record, so it survives unrelated later
/// activity on the connector and changes only when another event sets a new state.
pub const STATE_REASON_UPDATE_INITIATED: &str = "Update initiated";

/// `NetworkConnectorLastUpdateStatus$InProgress`.
pub const LAST_UPDATE_IN_PROGRESS: &str = "InProgress";
/// `NetworkConnectorLastUpdateStatus$Successful`.
pub const LAST_UPDATE_SUCCESSFUL: &str = "Successful";

/// The `LastUpdateStatusReason` reported beside [`LAST_UPDATE_IN_PROGRESS`].
///
/// `LastUpdateStatusReason` is "a human-readable explanation of the last update status", so
/// a reported `LastUpdateStatus` comes with the narrative for it exactly as a reported
/// `State` comes with its `StateReason`. No documented rule computes the text, and the
/// status it explains has no request- or state-derived part, so the narrative is the short
/// sentence naming what the status means: the update was accepted and has not settled.
pub const LAST_UPDATE_REASON_IN_PROGRESS: &str = "Update in progress";

/// The `LastUpdateStatusReason` reported beside [`LAST_UPDATE_SUCCESSFUL`]: the narrative of
/// the status the clock sets once the update in flight finishes.
pub const LAST_UPDATE_REASON_SUCCESSFUL: &str = "Update was successful";

/// The largest page `ListNetworkConnectors` serves, and the page it serves when
/// the request names no `MaxItems`.
///
/// `MaxItems` is modelled `@range(min: 1, max: 100)`, but the answer it fills —
/// `NetworkConnectorsList` — is modelled `@length(min: 0, max: 50)`, so 50 is
/// the most summaries one response can carry.
pub const CONNECTOR_PAGE_LIMIT: i32 = 50;

/// The largest page `ListNetworkConnectorVersions` serves, and the page it
/// serves when the request names no `MaxItems`: `NetworkConnectorVersionsList`
/// is modelled `@length(min: 0, max: 100)`.
pub const VERSION_PAGE_LIMIT: i32 = 100;

/// The ceiling `MaxHundredListItems` declares (`@range(min: 1, max: 100)`).
pub const MAX_ITEMS_CEILING: i32 = 100;

/// How many connectors the store holds before `CreateNetworkConnector` refuses
/// with the modelled `NetworkConnectorLimitExceededException` ("the account has
/// reached the maximum number of network connectors allowed").
///
/// AWS publishes an adjustable per-account quota and this emulator models
/// neither Service Quotas nor an account's adjustments, so this is the
/// emulator's OWN bound on the store rather than a claim about any account's
/// limit. It is far above any workflow an emulator serves, and it is what stops
/// the state growing without end.
pub const CONNECTOR_QUOTA: usize = 1_000;

/// How many versions one connector holds before `UpdateNetworkConnector`
/// refuses with the modelled `NetworkConnectorLimitExceededException` ("for
/// UpdateNetworkConnector, the connector has reached the maximum number of
/// versions allowed", which `UpdateNetworkConnector`'s own documentation says
/// holds "until you delete older versions").
///
/// Grounded in the model: `NetworkConnectorVersionsList` is
/// `@length(min: 0, max: 100)`, so 100 versions is the most the versions list
/// can describe.
pub const MAX_VERSIONS_PER_CONNECTOR: usize = 100;

/// How many `ClientToken`s the store remembers at once, across every connector.
///
/// A client token is caller-supplied input, so the map that remembers one needs
/// a bound of its own: nothing else caps how many distinct tokens a caller may
/// present, and a token is released early only when the connector it named is
/// deleted. Past this count the oldest remembered token is evicted (see
/// [`ComAmazonawsLambdacoreLambdacoreapiserviceState::remember_token`]). The
/// value is the emulator's own choice, set well above the retry depth any
/// workflow needs.
pub const MAX_IDEMPOTENCY_TOKENS: usize = 1_000;

/// How long the asynchronous work a call of this control plane starts stays owed before its
/// outcome falls due — the length of the window the transient state occupies.
///
/// `CreateNetworkConnector` is "asynchronous", starts the connector "in `PENDING` state while
/// ENIs are provisioned in your VPC" and tells a client to "use `GetNetworkConnector` to poll
/// the connector state until it reaches `ACTIVE`"; an update's status "transitions through
/// `InProgress` to `Successful`". A window of NO LENGTH leaves every behaviour the model states
/// over the transient unreachable, because no request a client can send would ever meet the
/// resource in it: the reads that report `PENDING` ("being created, resources provisioning"),
/// and the two refusals stated over a connector that is not `ACTIVE` —
/// `UpdateNetworkConnector`'s "the connector must be in `ACTIVE` state to accept updates" and
/// `DeleteNetworkConnector`'s "you can delete connectors in `ACTIVE` or `FAILED` states", both
/// modelled `ResourceConflictException`. So the window is never empty: the call a client makes
/// straight after the starting one still meets the transient.
///
/// Its length is the emulator's OWN, not a duration AWS publishes: AWS provisions ENIs in
/// however long that takes ("provisioning typically takes up to 10 minutes" is a typical, not a
/// rule) and states no duration for an update or for a runtime child either. It is measured in
/// the REQUESTS a client sends — wide enough that the exchange a client makes next lands inside
/// it, and short enough that the poll the documentation prescribes converges far inside the
/// budget any client gives that loop.
pub const PROVISIONING_COMPLETES_AFTER: Duration = Duration::from_secs(3);

/// The instant the outcome of the asynchronous work a call `started` falls due.
///
/// That work is provisioning a new connector (`PENDING` -> `ACTIVE`, on the connector and
/// on the version the create minted), a configuration update (`LastUpdateStatus`
/// `InProgress` -> `Successful`, with the version it appends provisioning in turn) and the
/// asynchronous half of a runtime create or update (`CREATING` / `UPDATING` -> `ACTIVE`).
///
/// It falls due [`PROVISIONING_COMPLETES_AFTER`] past the call that started it: the transient
/// is the value that starting call reports (the create's own `202` carries `PENDING`, which the
/// model documents for it) AND the value the record carries from then until the outcome is due,
/// so the calls a client sends next are answered from a resource that is genuinely still
/// provisioning. The work the connector and the version it minted both owe falls due together,
/// because they provision as one resource rather than one after the other.
///
/// Nothing sleeps, and no read advances anything: the instant is stored on the record and
/// materialised by whichever later call reports it ([`NetworkConnector::settle`]), so the
/// outcome is owed whether or not anybody calls, and a record carrying a due instant that
/// has not been reached still reports its transient through every operation. The other window
/// this clock holds is a deletion in flight ([`DELETION_COMPLETES_AFTER`]), whose repeat delete
/// "succeeds without error" only while the record is still there.
pub fn settles_at(started: SystemTime) -> SystemTime {
    started
        .checked_add(PROVISIONING_COMPLETES_AFTER)
        .unwrap_or(started)
}

/// How long a connector a delete has been accepted for stays in the store before the clock
/// forgets the record — the `DELETING` -> the-record-is-gone transition.
///
/// This one is NOT due when the delete answers, because the model states a behaviour over
/// the window it opens: `DeleteNetworkConnector` is `idempotent: true` and documented
/// "calling delete on a connector that is already deleting or has been deleted succeeds
/// without error", while the recorded answer for a delete of an identifier this account
/// holds no connector for is the modelled `ResourceNotFoundException`. The repeat that
/// succeeds is therefore exactly the one that arrives while the record is still there, so a
/// window of no length at all would leave that arm of the operation unreachable. Within it
/// every read reports `DELETING` — "being deleted, cleaning up resources" — which is the
/// state the model documents for a deletion in flight rather than a value withheld from the
/// caller.
///
/// Its length is the emulator's OWN — AWS cleans a connector's interfaces up in however long
/// that takes — and it is measured in the REQUESTS a client sends rather than in anything AWS
/// takes: wide enough that the repeat delete, and the read that finds the connector `DELETING`,
/// arrive while the record is still there, and still inside the budget a client gives the loop
/// it runs over a deletion. Half a second is two orders of magnitude above one network round
/// trip, so a client's whole next exchange lands inside it.
pub const DELETION_COMPLETES_AFTER: Duration = Duration::from_millis(500);

/// What the clock owes a connector once its transition falls due.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingChange {
    /// Provisioning finishes and the connector carries this state from then on.
    State(String),
    /// Deletion finishes: the record is forgotten, so a later read answers
    /// `ResourceNotFoundException`.
    Removal,
}

/// A change the clock owes: the instant it falls due, and what it does.
#[derive(Debug, Clone)]
pub struct PendingTransition {
    /// When the change falls due, after which the first call that reports the record
    /// materialises it: [`settles_at`] for the work a call starts and whose transient its
    /// own answer carries, and [`DELETION_COMPLETES_AFTER`] past the delete for a removal.
    pub due: SystemTime,
    pub change: PendingChange,
    /// The human-readable narrative to record beside the status this transition sets, so
    /// the status the clock reaches is reported with the reason for it just as the status a
    /// call sets is. `None` keeps the narrative already recorded, which is what a
    /// transition that only completes the event that set it needs: a connector is `ACTIVE`
    /// because the creation that provisioned it finished.
    pub reason: Option<String>,
}

/// One immutable version of a connector: "each configuration update creates a
/// new immutable version".
#[derive(Debug, Clone)]
pub struct ConnectorVersion {
    pub version: i64,
    /// `<unqualified Arn>:<version>`.
    pub version_arn: String,
    pub configuration: NetworkConnectorConfiguration,
    pub operator_role: Option<String>,
    /// One of `NetworkConnectorState`'s values.
    pub state: String,
    /// The human-readable explanation of [`ConnectorVersion::state`]: the event that set
    /// it (see [`STATE_REASON_INITIAL_CREATION`]). Set by whatever sets `state`, so the
    /// two are always reported together.
    pub state_reason: Option<String>,
    /// The state this version takes once its provisioning falls due.
    pub pending: Option<PendingTransition>,
    pub last_modified: SystemTime,
}

impl ConnectorVersion {
    /// Materialise the state change the clock owes this version.
    fn settle(&mut self, now: SystemTime) {
        let Some(pending) = self.pending.as_ref() else {
            return;
        };
        if now < pending.due {
            return;
        }
        if let PendingChange::State(state) = &pending.change {
            self.state = state.clone();
            if let Some(reason) = pending.reason.clone() {
                self.state_reason = Some(reason);
            }
        }
        self.pending = None;
    }
}

/// One network connector, as this emulator persists it.
#[derive(Debug, Clone)]
pub struct NetworkConnector {
    pub name: String,
    /// Minted by [`ComAmazonawsLambdacoreLambdacoreapiserviceState::mint_connector_id`].
    pub id: String,
    /// The unqualified ARN: `arn:aws:lambda:<region>:<account>:network-connector:<Id>`.
    pub arn: String,
    /// One of `NetworkConnectorType`'s values.
    pub connector_type: String,
    /// One of `NetworkConnectorState`'s values.
    pub state: String,
    /// The change the clock owes this connector, if any.
    pub pending: Option<PendingTransition>,
    /// The human-readable explanation of [`NetworkConnector::state`]: the event that set
    /// it (see [`STATE_REASON_INITIAL_CREATION`]). Set by whatever sets `state`, so the
    /// two are always reported together.
    pub state_reason: Option<String>,
    pub state_reason_code: Option<String>,
    /// One of `NetworkConnectorLastUpdateStatus`'s values; unset until the
    /// connector has been updated at all.
    pub last_update_status: Option<String>,
    /// The human-readable explanation of [`NetworkConnector::last_update_status`]: the
    /// narrative of the update status reported beside it (see
    /// [`LAST_UPDATE_REASON_IN_PROGRESS`]). Set by whatever sets `last_update_status`, so
    /// the two are always reported together.
    pub last_update_status_reason: Option<String>,
    pub last_update_status_reason_code: Option<String>,
    /// The `LastUpdateStatus`, and the narrative for it, the clock owes once the update in
    /// flight finishes.
    pub pending_update: Option<PendingTransition>,
    pub last_modified: SystemTime,
    pub tags: BTreeMap<String, String>,
    pub latest_version: i64,
    /// Every persisted version, ordered by version number.
    pub versions: BTreeMap<i64, ConnectorVersion>,
}

impl NetworkConnector {
    /// Materialise every change the clock owes this connector and its versions.
    ///
    /// Answers `true` when the record is due to be forgotten, which only the
    /// owner of the map can do.
    pub fn settle(&mut self, now: SystemTime) -> bool {
        for version in self.versions.values_mut() {
            version.settle(now);
        }

        if let Some(pending) = self.pending.clone() {
            if now >= pending.due {
                match pending.change {
                    PendingChange::State(state) => {
                        self.state = state;
                        if let Some(reason) = pending.reason {
                            self.state_reason = Some(reason);
                        }
                        self.pending = None;
                    }
                    PendingChange::Removal => return true,
                }
            }
        }

        if let Some(pending) = self.pending_update.clone() {
            if now >= pending.due {
                if let PendingChange::State(status) = pending.change {
                    self.last_update_status = Some(status);
                    // The status the clock reaches carries its own narrative, so the
                    // member that explains `LastUpdateStatus` moves with it rather than
                    // keeping the one the in-flight update stated.
                    if let Some(reason) = pending.reason {
                        self.last_update_status_reason = Some(reason);
                    }
                }
                self.pending_update = None;
            }
        }

        false
    }

    /// The qualified ARN of version `version` of this connector.
    pub fn version_arn(&self, version: i64) -> String {
        format!("{}:{version}", self.arn)
    }

    /// The version `version` names, or the latest one when `version` is `None`.
    pub fn version(&self, version: Option<i64>) -> Option<&ConnectorVersion> {
        self.versions.get(&version.unwrap_or(self.latest_version))
    }

    /// The qualified ARN of the connector's latest version.
    pub fn latest_version_arn(&self) -> String {
        self.version_arn(self.latest_version)
    }

    /// The `NetworkConnectorSummary` projection `ListNetworkConnectors`
    /// returns.
    pub fn to_summary(&self) -> NetworkConnectorSummary {
        NetworkConnectorSummary {
            arn: self.arn.clone(),
            name: self.name.clone(),
            id: self.id.clone(),
            r#type: self.connector_type.clone(),
            state: Some(self.state.clone()),
            last_modified: Some(::aws_smithy_types::DateTime::from(self.last_modified)),
            latest_version_arn: Some(self.latest_version_arn()),
            latest_version: Some(self.latest_version),
        }
    }

    /// The `NetworkConnectorVersionSummary` projection
    /// `ListNetworkConnectorVersions` returns for one of this connector's
    /// versions.
    pub fn to_version_summary(&self, version: &ConnectorVersion) -> NetworkConnectorVersionSummary {
        NetworkConnectorVersionSummary {
            arn: self.arn.clone(),
            version_arn: version.version_arn.clone(),
            name: self.name.clone(),
            id: self.id.clone(),
            version: version.version,
            state: version.state.clone(),
            // `StateReason` explains the state this answer reports, so it is
            // the reason the record holds for it.
            state_reason: version.state_reason.clone(),
            // `StateReasonCode` is one of `NetworkConnectorStateReasonCode`'s
            // values, every one of which names a provisioning FAILURE
            // (`InvalidSubnet`, `InternalError`, …). No version this emulator
            // provisions fails, so none of those codes describes its state and
            // the member stays unset.
            state_reason_code: None,
            last_modified: Some(::aws_smithy_types::DateTime::from(version.last_modified)),
        }
    }
}

/// What an `Identifier` names: the connector key (its name or id, or the name
/// carried by an ARN) and the version an ARN qualified, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedIdentifier {
    pub key: String,
    pub version: Option<i64>,
}

/// Split an `Identifier` into the connector it names and the version it
/// qualifies.
///
/// `NetworkConnectorIdentifier` is "a flexible identifier that accepts a
/// network connector ID, name, or ARN", and `GetNetworkConnectorRequest$Identifier`
/// documents the two ARN forms: an unqualified one naming the connector, and a
/// version-qualified one "that includes the immutable version suffix". A name is
/// `[a-zA-Z0-9_-]{1,64}` and an id carries no colon either, so the last
/// colon-separated segment is a version suffix exactly when it is a positive
/// integer.
pub fn parse_identifier(identifier: &str) -> ParsedIdentifier {
    // An ARN's resource part is `network-connector:<resource>[:<version>]`; the
    // segments before it (partition, region, account) say nothing about which
    // connector is meant in a single-account emulator.
    let tail = match identifier.split_once(ARN_RESOURCE_INFIX) {
        Some((_, tail)) => tail,
        None => identifier,
    };

    match tail.rsplit_once(':') {
        Some((key, suffix)) => match suffix.parse::<i64>() {
            Ok(version) if version >= 1 && !key.is_empty() => ParsedIdentifier {
                key: key.to_string(),
                version: Some(version),
            },
            _ => ParsedIdentifier {
                key: tail.to_string(),
                version: None,
            },
        },
        None => ParsedIdentifier {
            key: tail.to_string(),
            version: None,
        },
    }
}

/// What a connector's ARN carries before the resource it names, which is also what
/// tells an identifier that IS an ARN from one that is a bare name or id.
pub const ARN_RESOURCE_INFIX: &str = ":network-connector:";

/// The prefix of every `NetworkConnectorId` this service assigns
/// ([`ComAmazonawsLambdacoreLambdacoreapiserviceState::mint_connector_id`]).
pub const CONNECTOR_ID_PREFIX: &str = "nc-";

/// How many hex digits that prefix is followed by.
const CONNECTOR_ID_DIGITS: usize = 16;

/// One OPAQUE identifier token: the canonical rendering of a version-4 UUID, drawn from the
/// host's randomness by the maintained `uuid` crate.
///
/// An identifier the SERVICE mints for a resource carries nothing a caller can predict and
/// nothing of the order the store's resources were created in — so an id minted in one run of
/// this emulator never names a resource of another run, and holding one id says nothing about
/// any other. A counter is both of those things: the first resource of every run carries the
/// same id text, and the next id is the one after it.
fn opaque_token() -> String {
    ::uuid::Uuid::new_v4().hyphenated().to_string()
}

/// The first `digits` hexadecimal digits of such a token, for an identifier whose WIDTH is
/// fixed because the form is what tells it from a name ([`names_a_connector_id`]).
fn opaque_token_digits(digits: usize) -> String {
    let mut hex = ::uuid::Uuid::new_v4().simple().to_string();
    hex.truncate(digits);
    hex
}

/// Whether `value` has the form of a `NetworkConnectorId` this service ASSIGNS, rather
/// than of a `NetworkConnectorName` a caller chose.
///
/// The two identifier forms overlap as grammars — `NetworkConnectorName` is
/// `[a-zA-Z0-9_-]{1,64}`, which admits an id's spelling too — so what tells them apart is
/// the form the SERVICE mints
/// ([`ComAmazonawsLambdacoreLambdacoreapiserviceState::mint_connector_id`]): `nc-` and
/// sixteen hex digits. It matters because an id determines the connector's ARN (the ARN's
/// resource part IS the id) while a name determines nothing of it.
pub fn names_a_connector_id(value: &str) -> bool {
    value
        .strip_prefix(CONNECTOR_ID_PREFIX)
        .is_some_and(|digits| {
            digits.len() == CONNECTOR_ID_DIGITS
                && digits.bytes().all(|digit| digit.is_ascii_hexdigit())
        })
}

/// Per-service state for com-amazonaws-lambdacore-lambdacoreapiservice. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsLambdacoreLambdacoreapiserviceState {
    /// Every connector, keyed by name — the name is unique "within your account
    /// and Region". A `BTreeMap` is what gives `ListNetworkConnectors` the
    /// stable total order its `Marker` indexes into.
    pub connectors: BTreeMap<String, NetworkConnector>,
    /// A `ClientToken` to the connector and version the call carrying it
    /// produced, so a replayed `@idempotencyToken` request answers with that
    /// resource instead of making a second one.
    ///
    /// BOUNDED: at most [`MAX_IDEMPOTENCY_TOKENS`] entries, written only
    /// through [`ComAmazonawsLambdacoreLambdacoreapiserviceState::remember_token`],
    /// which evicts the oldest entry rather than letting caller-supplied tokens
    /// accumulate without end.
    pub idempotency: HashMap<String, TokenOutcome>,
    /// The counter that orders remembered client tokens, so the oldest can be
    /// identified for eviction.
    pub token_seq: u64,
    /// Every customer-managed runtime, keyed by name — `RuntimeName` is unique within the
    /// account and Region. A `BTreeMap` is what gives `ListRuntimes` the stable total order
    /// its `NextToken` indexes into, and each runtime holds its own versions and aliases in
    /// maps of the same kind.
    pub runtimes: BTreeMap<String, runtime::Runtime>,
    /// The secret this store's paginated listings authenticate their `NextToken`s under,
    /// drawn from the system's randomness when the store is created
    /// ([`page_tokens`]). It is what lets a listing tell a token it ISSUED from a value a
    /// caller assembled, so a position no page of this store ever offered is refused
    /// rather than served.
    pub page_token_key: page_tokens::PageTokenKey,
}

/// What an already-seen `ClientToken` produced: the connector it named and the
/// version that call created, plus the parameters the call carried.
#[derive(Debug, Clone)]
pub struct TokenOutcome {
    pub name: String,
    pub version: i64,
    /// The parameter set the call that first presented this token carried, so a
    /// later call presenting it can be told apart from a retry of that one.
    pub fingerprint: TokenFingerprint,
    /// The value of [`ComAmazonawsLambdacoreLambdacoreapiserviceState::token_seq`]
    /// when this token was first remembered: the smallest one is the oldest.
    pub remembered: u64,
}

/// The parameters a call presenting a `ClientToken` asked for.
///
/// `@idempotencyToken` holds for the retry of "a request that completed
/// successfully using the same client token" — the token stands for THAT
/// request, so the service can only replay it for a call asking for the same
/// thing. Every member a caller can vary is recorded, so a call that changed
/// any of them is not a retry; the token itself is the key, not part of the set.
#[derive(Debug, Clone, PartialEq)]
pub struct TokenFingerprint {
    /// The connector the request named: the `Name` a create asked for, the
    /// `Identifier` an update addressed.
    pub target: String,
    /// The `Configuration` the request carried, absent when it carried none.
    pub configuration: Option<NetworkConnectorConfiguration>,
    /// The `OperatorRole` the request carried, absent when it carried none.
    pub operator_role: Option<String>,
    /// The `Tags` the request carried, ordered so two equal tag sets compare
    /// equal whatever order they arrived in.
    pub tags: BTreeMap<String, String>,
}

impl ComAmazonawsLambdacoreLambdacoreapiserviceState {
    /// Mint an unused connector id.
    ///
    /// `NetworkConnectorId` is "assigned by the service at creation time" and
    /// carries no pattern, so the shape is the emulator's: [`CONNECTOR_ID_PREFIX`]
    /// and [`CONNECTOR_ID_DIGITS`] hex digits of an opaque token
    /// ([`opaque_token_digits`]). The loop skips an id already taken.
    pub fn mint_connector_id(&mut self) -> String {
        loop {
            let id = format!(
                "{CONNECTOR_ID_PREFIX}{}",
                opaque_token_digits(CONNECTOR_ID_DIGITS)
            );
            if self.connectors.values().all(|c| c.id != id) {
                return id;
            }
        }
    }

    /// Materialise every change the clock owes, for a caller about to report on
    /// all of them: a connector whose deletion has completed is forgotten,
    /// along with the client tokens that named it.
    pub fn settle_all(&mut self, now: SystemTime) {
        let mut forgotten = Vec::new();
        for (name, connector) in &mut self.connectors {
            if connector.settle(now) {
                forgotten.push(name.clone());
            }
        }
        for name in forgotten {
            self.forget(&name);
        }
        self.settle_runtimes(now);
    }

    /// The same for the runtime tree: every runtime, version and alias is reported as of
    /// `now`, so the transitions the clock already owes them — a create finishing, a
    /// scheduled deletion coming due, a deletion completing — are materialised first.
    ///
    /// A runtime whose deletion has completed is forgotten, and with it the versions and
    /// aliases it parented: the name is free for a new runtime from then on, and every
    /// identifier that named it names nothing.
    pub fn settle_runtimes(&mut self, now: SystemTime) {
        let forgotten: Vec<String> = self
            .runtimes
            .iter_mut()
            .filter_map(|(name, runtime)| runtime.settle(now).then(|| name.clone()))
            .collect();
        for name in forgotten {
            self.runtimes.remove(&name);
        }
    }

    /// The runtime a `RuntimeIdentifier` names, with every change the clock owes the tree
    /// below it already materialised.
    ///
    /// Answers `None` when the store holds no live runtime for it, which includes one whose
    /// deletion completed before this call: the identifier names no runtime of this account
    /// and Region from then on, which every operation answers
    /// `ResourceNotFoundException` for.
    pub fn settled_runtime_mut(
        &mut self,
        identifier: &str,
        now: SystemTime,
    ) -> Option<&mut runtime::Runtime> {
        self.settle_runtimes(now);
        self.runtimes.get_mut(runtime::runtime_name_of(identifier))
    }

    /// Mint an unused runtime id.
    ///
    /// `Id` is "the unique identifier of the runtime", a plain `String` the model puts no
    /// pattern or length on, so it is an OPAQUE token and nothing more: the whole canonical
    /// rendering of one ([`opaque_token`]), with no prefix, because nothing addresses a
    /// runtime by its id — `RuntimeIdentifier` admits a `RuntimeName` or an ARN, and neither
    /// carries it — so there is no name grammar to be told apart from (the connector id's
    /// prefix and width are owed to exactly that, [`names_a_connector_id`]). The loop skips an
    /// id already taken.
    pub fn mint_runtime_id(&mut self) -> String {
        loop {
            let id = opaque_token();
            if self.runtimes.values().all(|held| held.id != id) {
                return id;
            }
        }
    }

    /// The connector `identifier` names, with every change the clock owes it
    /// already materialised, plus the version the identifier qualified.
    ///
    /// Answers `None` when the store holds no live connector for it, which
    /// includes one whose deletion completed before this call: the identifier
    /// names no connector of this account and Region from then on, which every
    /// operation answers `ResourceNotFoundException` for.
    pub fn settled_mut(
        &mut self,
        identifier: &str,
        now: SystemTime,
    ) -> Option<(&mut NetworkConnector, Option<i64>)> {
        let parsed = parse_identifier(identifier);
        let name = self.name_of(&parsed.key)?;
        let forget = self.connectors.get_mut(&name)?.settle(now);
        if forget {
            self.forget(&name);
            return None;
        }
        self.connectors
            .get_mut(&name)
            .map(|connector| (connector, parsed.version))
    }

    /// The name of the connector `key` names, where `key` is a name or an id.
    pub fn name_of(&self, key: &str) -> Option<String> {
        if self.connectors.contains_key(key) {
            return Some(key.to_string());
        }
        self.connectors
            .values()
            .find(|connector| connector.id == key)
            .map(|connector| connector.name.clone())
    }

    /// Remember what a `ClientToken` produced, within the store's bound.
    ///
    /// A token already known keeps its place in the eviction order and only has
    /// its outcome refreshed. A new token past [`MAX_IDEMPOTENCY_TOKENS`] evicts
    /// the oldest remembered token first, so a caller replaying requests with a
    /// fresh token each time cannot grow this map without end — a request whose
    /// token was evicted is simply treated as a request the service has not seen
    /// before.
    pub fn remember_token(
        &mut self,
        token: String,
        name: String,
        version: i64,
        fingerprint: TokenFingerprint,
    ) {
        if let Some(existing) = self.idempotency.get_mut(&token) {
            existing.name = name;
            existing.version = version;
            existing.fingerprint = fingerprint;
            return;
        }
        while self.idempotency.len() >= MAX_IDEMPOTENCY_TOKENS {
            let oldest = self
                .idempotency
                .iter()
                .min_by_key(|(_, outcome)| outcome.remembered)
                .map(|(token, _)| token.clone());
            match oldest {
                Some(token) => {
                    self.idempotency.remove(&token);
                }
                None => break,
            }
        }
        self.token_seq = self.token_seq.saturating_add(1);
        self.idempotency.insert(
            token,
            TokenOutcome {
                name,
                version,
                fingerprint,
                remembered: self.token_seq,
            },
        );
    }

    /// Complete a connector's deletion: the record and every client token that
    /// named it go, so the token map can never outlive the resources it points
    /// at.
    ///
    /// The name is free for a new connector from here on, and the identifiers
    /// that named this one name nothing.
    pub fn forget(&mut self, name: &str) {
        self.connectors.remove(name);
        self.idempotency.retain(|_, outcome| outcome.name != *name);
    }
}

/// The unqualified ARN of the connector whose `Id` is `id`, in `region`.
///
/// `Id` is "the unique identifier for a network connector, assigned by the service at
/// creation time", and `NetworkConnectorArn`'s resource part is
/// `network-connector:<resource>`: the resource segment is that Id, so the `Arn` and the
/// `Id` of one answer always name the same resource and a client can build either from
/// the other. The Id is therefore minted BEFORE the ARN; a caller that addresses the
/// connector by name still resolves through [`parse_identifier`] and
/// [`ComAmazonawsLambdacoreLambdacoreapiserviceState::name_of`].
pub fn connector_arn(region: &str, id: &str) -> String {
    ::engine::emulator_arn("lambda", region, &format!("network-connector:{id}"))
}

/// The region this request was signed for — what a connector ARN names.
pub fn request_region(parts: &::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .map(|scope| scope.region)
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// The `ResourceNotFoundException` payload for an identifier that names no connector (or
/// no such version of one), for the operations that name the RESOURCE the identifier
/// determines: `GetNetworkConnector`, `DeleteNetworkConnector` and
/// `ListNetworkConnectorVersions`.
///
/// `NetworkConnectorIdentifier` is "a flexible identifier that accepts a network connector
/// ID, name, or ARN", and an `Id` IS an ARN's resource part ([`connector_arn`]), so an ARN
/// is the resource already and an id determines the ARN that carries it, while a NAME
/// determines no ARN (the resource part being an id a name does not carry) and is stated
/// exactly as supplied. A version-qualified identifier keeps its suffix: the version is
/// part of what was not found.
///
/// `UpdateNetworkConnector` words the same refusal differently — it names the identifier
/// the request supplied, whichever form that is
/// ([`connector_not_found_naming_the_identifier`]) — so the two are stated separately
/// rather than one being derived from the other.
///
/// The service states it as `Network connector not found: <the resource addressed>`
/// ([`NOT_FOUND_PREFIX`]).
pub fn connector_not_found(region: &str, identifier: &str) -> ResourceNotFoundException {
    let parsed = parse_identifier(identifier);
    if identifier.contains(ARN_RESOURCE_INFIX) || !names_a_connector_id(&parsed.key) {
        return not_found(identifier);
    }
    let arn = connector_arn(region, &parsed.key);
    match parsed.version {
        Some(version) => not_found(&format!("{arn}:{version}")),
        None => not_found(&arn),
    }
}

/// The same refusal as `UpdateNetworkConnector` states it: naming the identifier the
/// request SUPPLIED, exactly as it supplied it.
///
/// That operation rewrites no identifier into another form — a caller that addressed a
/// connector by id is told that id was not found, and one that addressed it by name or by
/// ARN is told the name or the ARN. Nothing is read off a record, because there is none.
pub fn connector_not_found_naming_the_identifier(identifier: &str) -> ResourceNotFoundException {
    not_found(identifier)
}

/// The refusal naming `addressed` exactly, which is what [`connector_not_found`]
/// resolved the request's identifier to.
fn not_found(addressed: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        // `Type` is "the exception type", a value no documented rule gives, so
        // it is left unset rather than invented.
        r#type: None,
        message: Some(format!("{NOT_FOUND_PREFIX}{addressed}")),
    }
}

/// What [`connector_not_found`] states before the resource the request addressed.
pub const NOT_FOUND_PREFIX: &str = "Network connector not found: ";

/// The `ResourceConflictException` payload for a request that conflicts with
/// what the store already holds.
pub fn connector_conflict(message: String) -> ResourceConflictException {
    ResourceConflictException {
        r#type: None,
        message: Some(message),
    }
}

/// What a name already held in this account is refused with: the `Name` is "a
/// unique name for the network connector within your account and Region", and
/// the sentence names the colliding name in its quoted slot.
pub fn duplicate_connector_name(name: &str) -> ResourceConflictException {
    connector_conflict(format!(
        "A network connector with name '{name}' already exists in this account"
    ))
}

/// What a `ClientToken` presented again with a different parameter set is
/// refused with — a fixed sentence, because the conflict is between the request
/// and one the service no longer has to describe.
pub const TOKEN_PARAMETER_MISMATCH: &str =
    "A request with the same client token but different parameters was already submitted";

/// The `NetworkConnectorState` value `state` as the service SPELLS it in a sentence: the
/// name of the state rather than the screaming-snake wire value, so each `_`-separated
/// word is capitalised and the rest lowercased (`PENDING` -> `Pending`, `DELETE_FAILED` ->
/// `DeleteFailed`).
fn state_in_words(state: &str) -> String {
    state
        .split('_')
        .map(|word| {
            let mut characters = word.chars();
            match characters.next() {
                Some(first) => {
                    first.to_uppercase().collect::<String>() + &characters.as_str().to_lowercase()
                }
                None => String::new(),
            }
        })
        .collect()
}

/// What an update of a connector that is not `ACTIVE` is refused with: "the connector must
/// be in ACTIVE state to accept updates", which is what `ResourceConflictException` is
/// modelled for ("for example, attempting to update a connector that is not in ACTIVE
/// state").
///
/// The sentence is BUILT FROM THE RESOURCE: it names the connector by the `Id` the service
/// assigned it — the identifier every answer about that connector carries, whichever of
/// the three forms the request addressed it in — and the state it is in, spelled as the
/// service spells a state's name ([`state_in_words`]), then states the requirement.
pub fn update_requires_active(id: &str, state: &str) -> ResourceConflictException {
    connector_conflict(format!(
        "Network connector {id} is in state {} and cannot be updated. Only {STATE_ACTIVE} \
         connectors can be updated.",
        state_in_words(state)
    ))
}

/// What a delete of a connector in a state it cannot be deleted from is refused with:
/// "you can delete connectors in ACTIVE or FAILED states", so a connector in any other
/// state conflicts with the request.
///
/// The sentence names the state the connector is in, as the wire value of
/// `NetworkConnectorState` spells it, and nothing else: the deletion is refused by the
/// state of the resource the identifier already named.
pub fn delete_refused_in_state(state: &str) -> ResourceConflictException {
    connector_conflict(format!(
        "Network connector is in {state} state and cannot be deleted"
    ))
}

/// The `ResourceConflictException` payload for a reused `ClientToken` whose
/// parameters are not the ones it was first presented with.
pub fn token_parameter_mismatch() -> ResourceConflictException {
    connector_conflict(TOKEN_PARAMETER_MISMATCH.to_string())
}

/// The `Type` every `InvalidParameterValueException` this service answers carries.
///
/// `Type` is "the exception type", and the recorded refusals of this class report the fault
/// as the CALLER's: a parameter the request carried is the thing at fault, so the value is
/// the same for every refusal of the class and is set in one place
/// ([`invalid_parameter`]). The other error classes this service answers report none, which
/// is what their recordings show, so nothing else sets it.
pub const EXCEPTION_TYPE_USER: &str = "User";

/// The `InvalidParameterValueException` payload for a parameter the service will not accept:
/// the sentence, and the `Type` the class carries ([`EXCEPTION_TYPE_USER`]).
pub fn invalid_parameter(message: String) -> InvalidParameterValueException {
    InvalidParameterValueException {
        r#type: Some(EXCEPTION_TYPE_USER.to_string()),
        message: Some(message),
    }
}

/// What a request that omits the `OperatorRole` its connector type needs is
/// refused with: the role is "the IAM role that Lambda assumes to manage elastic
/// network interfaces in your VPC", so a connector of a type that provisions
/// them cannot be created without one. `connector_type` is the
/// `NetworkConnectorType` the request's `Configuration` selects.
pub fn operator_role_required(connector_type: &str) -> InvalidParameterValueException {
    invalid_parameter(format!(
        "NetworkConnectorOperatorRole is required for {connector_type} connector type"
    ))
}

/// The `ServiceException` payload for a store this emulator could not reach.
pub fn store_unavailable() -> ServiceException {
    ServiceException {
        r#type: None,
        message: Some("the network connector store is unavailable".to_string()),
    }
}

/// The page size a `MaxItems` asks for, bounded by what the answering list can
/// carry (`limit`).
///
/// `MaxItems` is modelled `@range(min: 1, max: 100)` and the boundary validator
/// refused anything outside it before a handler ran, so the only case left is
/// an absent value: serve the largest page the answer admits.
pub fn page_size(max_items: Option<i32>, limit: i32) -> usize {
    let requested = max_items.unwrap_or(limit);
    debug_assert!(
        (1..=MAX_ITEMS_CEILING).contains(&requested),
        "MaxItems {requested} should have been refused at the boundary"
    );
    usize::try_from(requested.clamp(1, limit)).expect("a page size clamped into 1..=100 fits usize")
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsLambdacoreLambdacoreapiserviceState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsLambdacoreLambdacoreapiserviceState>)
}

/// The account's MANAGEMENT-EVENT (audit) log in the SAME shared engine — the one store
/// CloudTrail's `LookupEvents` reads: call it with `&*engine`.
///
/// A SHARED type ([`::service_common::management_events::ManagementEventLog`]) and not a
/// field of this service's own state, because the service that SERVES a call is the one
/// that knows the call happened while the service that REPORTS it is CloudTrail; the engine
/// keys state by TYPE, so a copy of its own here would be invisible to that reader.
///
/// Answer `None` by leaving the call unrecorded: the record is the account's audit trail
/// and never part of this operation's own answer, so an engine carrying no log still serves
/// the call.
pub fn management_event_log<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<::service_common::management_events::ManagementEventLog>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(
            ::engine::InMemoryEngine::state::<
                ::service_common::management_events::ManagementEventLog,
            >,
        )
}

/// The account's SESSION directory in that same shared engine: the sessions STS minted,
/// each keyed by the access key id it was minted under, which is what lets the record of a
/// call made with one name the session it was made by.
///
/// A SHARED type, for the same reason as the log above: the service that MINTS a session
/// and the services that record the calls made WITH it are not the same service.
pub fn session_audit_directory<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<::service_common::management_events::SessionAuditDirectory>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(
            ::engine::InMemoryEngine::state::<
                ::service_common::management_events::SessionAuditDirectory,
            >,
        )
}

#[cfg(test)]
mod tests {
    //! The rules this module settles, each over a SET of inputs.

    use super::*;

    /// How many ids a case mints from one store: enough that a minter repeating itself, or
    /// walking a visible sequence, shows up.
    const MINTED_PER_STORE: usize = 25;

    /// RULE: an identifier this service mints for a resource of its own is an OPAQUE token —
    /// unique inside a store, carrying nothing of the order that store's resources were
    /// created in, and not the same text as the identifier another store mints in its place.
    ///
    /// The rows are both identifiers this service assigns: the connector `Id`, whose width is
    /// fixed because its FORM is what tells an id from a name ([`names_a_connector_id`]), and
    /// the runtime `Id`, which nothing addresses a resource by and which therefore carries the
    /// whole token. Each is minted many times from one store (uniqueness within a run) and
    /// once more from a second, independent store standing for another RUN of the emulator: a
    /// counter would make the two stores agree on every id in order, an opaque token on none.
    #[test]
    fn a_minted_identifier_is_an_opaque_token_rather_than_a_store_ordinal() {
        type Mint = fn(&mut ComAmazonawsLambdacoreLambdacoreapiserviceState) -> String;
        let rows: [(&str, Mint, usize); 2] = [
            (
                "a connector id",
                ComAmazonawsLambdacoreLambdacoreapiserviceState::mint_connector_id,
                CONNECTOR_ID_PREFIX.len() + CONNECTOR_ID_DIGITS,
            ),
            (
                "a runtime id",
                ComAmazonawsLambdacoreLambdacoreapiserviceState::mint_runtime_id,
                opaque_token().len(),
            ),
        ];

        for (case, mint, width) in rows {
            let mut store = ComAmazonawsLambdacoreLambdacoreapiserviceState::default();
            let mut other = ComAmazonawsLambdacoreLambdacoreapiserviceState::default();
            let mut seen: Vec<String> = Vec::new();

            for index in 0..MINTED_PER_STORE {
                let id = mint(&mut store);
                assert_eq!(
                    id.len(),
                    width,
                    "case {case:?} #{index}: expected {width} characters, got {id:?}"
                );
                assert!(
                    id.chars()
                        .all(|character| character.is_ascii_lowercase()
                            || character.is_ascii_digit()
                            || character == '-'),
                    "case {case:?} #{index}: an identifier is written in lowercase \
                     hexadecimal under its prefix, got {id:?}"
                );
                assert!(
                    !seen.contains(&id),
                    "case {case:?} #{index}: every identifier of a store is its own, got \
                     {id:?} again among {seen:?}"
                );
                assert_ne!(
                    mint(&mut other),
                    id,
                    "case {case:?} #{index}: another run of this emulator mints another \
                     identifier in its place, got {id:?} twice"
                );
                seen.push(id);
            }
        }
    }

    /// RULE: a connector id keeps the FORM that tells it from a `NetworkConnectorName` a caller
    /// chose, whatever the opaque token under its prefix is.
    #[test]
    fn a_minted_connector_id_is_recognised_as_an_id_and_not_as_a_name() {
        let mut store = ComAmazonawsLambdacoreLambdacoreapiserviceState::default();
        for index in 0..MINTED_PER_STORE {
            let id = store.mint_connector_id();
            assert!(
                names_a_connector_id(&id),
                "#{index}: the id the service mints must be recognised as an id, got {id:?}"
            );
        }
        // And a name of that spelling is still a name: the prefix alone does not make one.
        for (case, value) in [
            ("a bare name", "my-connector"),
            ("the prefix with too few digits", "nc-0123"),
            ("the prefix with a non-hex digit", "nc-0123456789abcdeg"),
        ] {
            assert!(
                !names_a_connector_id(value),
                "case {case:?}: {value:?} is not an id this service mints"
            );
        }
    }
}
