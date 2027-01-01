// SPDX-License-Identifier: CC0-1.0

//! The health check SOURCE a private health check is sent from: the VPC, subnets and
//! security groups Route 53 creates its network interfaces in, and the lifecycle status a
//! source moves through.
//!
//! `HealthCheckSource`'s own documentation: "a health check source: its ID, its status, and
//! the virtual private cloud (VPC), subnets, and security groups from which Route 53 sends
//! health check requests to private endpoints." The configuration is fixed at creation —
//! "You can't change these values after you create the source"
//! (`HealthCheckSourceConfig`) — so the record below holds the configuration the create
//! accepted and never rewrites it.
//!
//! The STATUS is derived from the clock, not stored: a create is accepted before the source
//! exists ("Route 53 accepted the request to create the source and hasn't started creating
//! it"), then Route 53 is creating it, then it is ready to use; a delete moves the source
//! through the same three phases. Deriving it means no caller has to poll the source for it
//! to make progress, and a read never advances it.
//!
//! A creating source is also what a REFUSAL is keyed to — a delete of it is refused until the
//! create has finished — and that refusal is one an AWS SDK client retries by itself. A refused
//! delete does not interrupt the create, and the source is still being created for as long as
//! that caller keeps asking: each refused delete therefore HOLDS the source in the creating
//! phases for a client's retry window past it ([`CREATE_HOLD_AFTER_A_REFUSED_DELETE`]), so every
//! attempt of such a client reads the same refusal and the caller is given it, rather than the
//! service making every create long enough to outlast those retries.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::ops::types::{
    HealthCheckSource, HealthCheckSourceConfig, NoSuchHealthCheckSource, Tag,
};
use crate::state::{tags_to_list, ComAmazonawsRoute53Awsdnsv20130401State};

/// The longest a default AWS SDK client can spend on the automatic retries of ONE refused
/// call before it raises the refusal to the caller.
///
/// `PriorRequestNotComplete` is in the class an AWS SDK retries by itself: the client sends
/// the same call again rather than reporting it, backing off exponentially — up to five
/// attempts, the first retry about a second after the call and each following one double the
/// one before (1 s, 2 s, 4 s, 8 s), so the LAST attempt of such a client can land this long
/// after the first. A refusal the service stops giving inside this window is one the caller
/// never sees: the client's last attempt is answered as a success and the refusal is
/// swallowed by its own retries.
pub const CLIENT_RETRY_WINDOW: Duration = Duration::from_secs(15);

/// How long after an accepted create a health check source reaches `CREATE_COMPLETED`.
///
/// Nothing in the model documents a duration: "Route 53 creates a health check source
/// asynchronously, and the initial `HealthCheckSourceStatus` is `CREATE_PENDING`. Call
/// `GetHealthCheckSource` until the status is `CREATE_COMPLETED` before you create health
/// checks that use the source" states the progression and no span, so the span is this
/// emulator's own.
///
/// It is SHORT, because a source is provisioned in order to be USED: one client session has to
/// observe the whole progression a source is created for — `CREATE_PENDING` /
/// `CREATE_IN_PROGRESS` -> `CREATE_COMPLETED`, the private health checks that name it, then
/// `DELETE_PENDING` / `DELETE_IN_PROGRESS` -> the id answering `NoSuchHealthCheckSource` — and
/// a session that provisions SEVERAL sources, one after the other, waits out this span once per
/// source before it can use any of them. It is never zero, so a caller that reads a source
/// straight back still observes the phase its create started, and the refusals that phase
/// carries.
///
/// The refusal keyed to the creating phases does not need the span to be long: it is kept
/// available to the caller asking for it by [`CREATE_HOLD_AFTER_A_REFUSED_DELETE`], which holds
/// the source creating while that caller is still retrying.
pub const SOURCE_CREATE_SPAN: Duration = Duration::from_secs(3);

/// How much longer a source stays in the creating phases after a delete it had to refuse
/// because it was still being created.
///
/// "The request also fails … if the status of the health check source is CREATE_PENDING or
/// CREATE_IN_PROGRESS. Wait until the status is CREATE_COMPLETED or CREATE_FAILED, and then try
/// again" (`DeleteHealthCheckSource`), which this service answers with
/// `PriorRequestNotComplete` — a refusal an AWS SDK client retries by itself. The refused delete
/// leaves the create running and asks Route 53 about a source it is still creating, so the
/// source is held in the creating phases from that attempt on: the hold outlasts the gap
/// between any two attempts of such a client ([`CLIENT_RETRY_WINDOW`] bounds the whole of them),
/// so every attempt — the last one, whose answer the caller is given, included — reads a source
/// still being created, and the source settles that long after the caller stops asking.
///
/// A source nothing asked to delete while it was creating is never held: it reaches
/// `CREATE_COMPLETED` [`SOURCE_CREATE_SPAN`] after the create, so a session that only waits for
/// its sources waits that span and no more.
pub const CREATE_HOLD_AFTER_A_REFUSED_DELETE: Duration = CLIENT_RETRY_WINDOW;

/// How long after an accepted delete a health check source reaches `DELETE_COMPLETED`.
///
/// The model documents no duration for the deleting phases either, and no refusal is keyed to
/// them: a delete of a source that is already being deleted is not refused but answered with
/// "the current status if deletion of the health check source was already in progress"
/// (`DeleteHealthCheckSourceResponse$HealthCheckSourceStatus`), and every other operation
/// addressing such a source answers from the status it reads. Nothing a client retries
/// therefore has to survive these phases, so the span is the SHORT one — never zero, so a
/// caller that reads the source straight back still observes the phase its delete started.
pub const SOURCE_DELETE_SPAN: Duration = Duration::from_secs(3);

/// The status of a source Route 53 has accepted the request to create and has not started
/// creating (`HealthCheckSourceStatus$CREATE_PENDING`).
pub const CREATE_PENDING: &str = "CREATE_PENDING";
/// The status of a source Route 53 is creating (`CREATE_IN_PROGRESS`).
pub const CREATE_IN_PROGRESS: &str = "CREATE_IN_PROGRESS";
/// The status of a source that "is ready to use" (`CREATE_COMPLETED`).
pub const CREATE_COMPLETED: &str = "CREATE_COMPLETED";
/// The status of a source Route 53 has accepted the request to delete and has not started
/// deleting (`DELETE_PENDING`).
pub const DELETE_PENDING: &str = "DELETE_PENDING";
/// The status of a source Route 53 is deleting (`DELETE_IN_PROGRESS`).
pub const DELETE_IN_PROGRESS: &str = "DELETE_IN_PROGRESS";
/// The status of a source Route 53 "has deleted" (`DELETE_COMPLETED`).
pub const DELETE_COMPLETED: &str = "DELETE_COMPLETED";

/// The most health check sources the account may hold.
///
/// `TooManyHealthCheckSources` is the modelled refusal — "the current account has reached
/// its maximum number of health check sources", counting "every health check source that
/// hasn't reached `DELETE_COMPLETED` status" — and the model publishes no number for it, so
/// the cap is this emulator's own: a source is created with a caller-chosen
/// `CallerReference`, so without one a caller could add sources without end.
pub const MAX_HEALTH_CHECK_SOURCES: usize = 20;

/// A health check source, as `CreateHealthCheckSource` persists it and every source read
/// reports it.
#[derive(Debug, Clone)]
pub struct StoredHealthCheckSource {
    /// The source's id, which is also its key in
    /// [`ComAmazonawsRoute53Awsdnsv20130401State::health_check_sources`].
    pub id: String,
    /// The `CallerReference` the source was created with — the index a repeated create is
    /// recognised by.
    pub caller_reference: String,
    /// The VPC, subnets and security groups the create accepted, held verbatim: they cannot
    /// be changed after the create, so every read reports what the create was given.
    pub config: HealthCheckSourceConfig,
    /// The source's tags, keyed by tag key — the set `ChangeTagsForResource` edits and the
    /// tag reads report for `healthchecksource`. Held ON the source, so deleting it takes
    /// its tags with it.
    pub tags: BTreeMap<String, String>,
    /// The instant the create was accepted, which is what the creating phases are measured
    /// from.
    pub created_at: Instant,
    /// The instant a delete was accepted, for a source a delete has been accepted for;
    /// `None` for a source nothing has asked to delete.
    pub deleting_at: Option<Instant>,
    /// The instant until which this source is held in the creating phases by the deletes it
    /// had to refuse while it was being created — the last such attempt plus
    /// [`CREATE_HOLD_AFTER_A_REFUSED_DELETE`] — and `None` for a source no delete was refused
    /// for.
    ///
    /// Written by the delete that is refused ([`StoredHealthCheckSource::hold_while_creating`])
    /// and read by the derived status, so a client retrying that refusal keeps reading the
    /// source it is waiting on and nothing else is slowed down by it.
    pub creating_held_until: Option<Instant>,
}

impl StoredHealthCheckSource {
    /// The `HealthCheckSourceStatus` a read reports for this source.
    ///
    /// Derived from the clock and from whether a delete has been accepted, so the source
    /// moves through the phases on its own: `CREATE_PENDING` -> `CREATE_IN_PROGRESS` ->
    /// `CREATE_COMPLETED` after an accepted create, and the three `DELETE_` phases after an
    /// accepted delete.
    ///
    /// The two FAILED statuses are never reported: nothing this store does to a source can
    /// fail, so no source carries a `StatusReasonCode` — the member Route 53 "returns only
    /// when the status is one of those values".
    pub fn status(&self) -> &'static str {
        self.status_at(Instant::now())
    }

    /// The status this source reports to a read taken at `now` — what
    /// [`StoredHealthCheckSource::status`] answers, with the instant it reads the clock at
    /// named rather than taken.
    ///
    /// The seam the lifecycle is stated through: the phases are a function of how far the
    /// clock has moved since the request that started them was accepted, so the span can be
    /// asserted over without anything waiting for it to pass. A create also ends when the hold
    /// a refused delete put on it does, whichever is later
    /// ([`StoredHealthCheckSource::creating_until`]).
    pub fn status_at(&self, now: Instant) -> &'static str {
        match self.deleting_at {
            Some(accepted_at) => phase_of(
                accepted_at,
                now,
                SOURCE_DELETE_SPAN,
                DELETE_PENDING,
                DELETE_IN_PROGRESS,
                DELETE_COMPLETED,
            ),
            None if now >= self.creating_until() => CREATE_COMPLETED,
            None if now >= self.created_at + SOURCE_CREATE_SPAN / 2 => CREATE_IN_PROGRESS,
            None => CREATE_PENDING,
        }
    }

    /// The instant this source's create finishes: [`SOURCE_CREATE_SPAN`] after the create was
    /// accepted, or the end of the hold a refused delete put on the creating phases where that
    /// is later ([`StoredHealthCheckSource::hold_while_creating`]).
    pub fn creating_until(&self) -> Instant {
        let settles_at = self.created_at + SOURCE_CREATE_SPAN;
        match self.creating_held_until {
            Some(held_until) if held_until > settles_at => held_until,
            _ => settles_at,
        }
    }

    /// Hold this source in the creating phases for [`CREATE_HOLD_AFTER_A_REFUSED_DELETE`] past
    /// `now`, as the delete refused at `now` because the source was still being created leaves
    /// it.
    ///
    /// The hold only ever moves the end of the creating phases FORWARD, so the attempts of one
    /// client arriving in any order leave the source creating until the last of them is that
    /// window behind.
    pub fn hold_while_creating(&mut self, now: Instant) {
        let held_until = now + CREATE_HOLD_AFTER_A_REFUSED_DELETE;
        if self.creating_held_until.is_none_or(|held| held < held_until) {
            self.creating_held_until = Some(held_until);
        }
    }

    /// Whether this source still exists as far as the API is concerned.
    ///
    /// A source that has reached `DELETE_COMPLETED` is one Route 53 "has deleted": "You
    /// can't retrieve a health check source in this status: `GetHealthCheckSource` returns
    /// `NoSuchHealthCheckSource`" — so it is reported by no read and counts against no
    /// quota.
    pub fn is_live(&self) -> bool {
        self.is_live_at(Instant::now())
    }

    /// Whether this source still exists as far as a read taken at `now` is concerned; see
    /// [`StoredHealthCheckSource::is_live`] and the seam
    /// [`StoredHealthCheckSource::status_at`] is.
    pub fn is_live_at(&self, now: Instant) -> bool {
        self.status_at(now) != DELETE_COMPLETED
    }

    /// Whether a health check may be sent from this source: "You can't use the source in a
    /// health check until its status is `CREATE_COMPLETED`."
    pub fn is_usable(&self) -> bool {
        self.is_usable_at(Instant::now())
    }

    /// Whether a health check created at `now` may be sent from this source; see
    /// [`StoredHealthCheckSource::is_usable`].
    pub fn is_usable_at(&self, now: Instant) -> bool {
        self.status_at(now) == CREATE_COMPLETED
    }

    /// The modelled `HealthCheckSource` for this source.
    ///
    /// `StatusReasonCode` and `StatusReason` are absent for the reason
    /// [`StoredHealthCheckSource::status`] gives: they report why a create or a delete
    /// FAILED, and nothing here fails.
    pub fn to_health_check_source(&self) -> HealthCheckSource {
        HealthCheckSource {
            health_check_source_id: self.id.clone(),
            health_check_source_status: self.status().to_string(),
            health_check_source_config: self.config.clone(),
            status_reason_code: None,
            status_reason: None,
        }
    }

    /// This source's tag set as `ResourceTagSet$Tags` carries it; see
    /// [`crate::state::tags_to_list`].
    pub fn to_tag_list(&self) -> Vec<Tag> {
        tags_to_list(&self.tags)
    }

    /// Whether this source was created with exactly `config` — what tells a REPEATED create
    /// (the same reference and the same configuration) from a create that reuses a
    /// reference for a different source.
    pub fn was_created_with(&self, config: &HealthCheckSourceConfig) -> bool {
        config_key(&self.config) == config_key(config)
    }
}

/// Which of the three phases of an accepted DELETE the clock stood in at `now`, for a request
/// whose phases take `span` in all.
///
/// The first half of the span is the accepted-but-not-started phase, the second half the
/// in-progress one, and from the end of the span the request is complete. The span is never
/// zero, so a caller that reads straight back still sees the first phase
/// ([`SOURCE_DELETE_SPAN`]). The creating phases are derived the same way, from
/// [`SOURCE_CREATE_SPAN`] and the hold a refused delete puts on them
/// ([`StoredHealthCheckSource::creating_until`]).
fn phase_of(
    accepted_at: Instant,
    now: Instant,
    span: Duration,
    pending: &'static str,
    in_progress: &'static str,
    completed: &'static str,
) -> &'static str {
    if now >= accepted_at + span {
        completed
    } else if now >= accepted_at + span / 2 {
        in_progress
    } else {
        pending
    }
}

/// The comparable identity of a source's configuration: the VPC and, for each subnet, the
/// subnet, its Availability Zone and its security groups.
///
/// Two requests describe the same source when they describe the same VPC and the same
/// subnet configurations; the ORDER the subnets were listed in is not part of that (the
/// source sends checks from all of them), so the key is sorted.
fn config_key(config: &HealthCheckSourceConfig) -> (String, Vec<(String, String, Vec<String>)>) {
    let mut subnets: Vec<(String, String, Vec<String>)> = config
        .subnet_configuration_list
        .iter()
        .map(|subnet| {
            let mut groups = subnet.security_group_id_list.clone();
            groups.sort();
            (
                subnet.subnet_id.clone(),
                subnet.availability_zone_id.clone(),
                groups,
            )
        })
        .collect();
    subnets.sort();
    (config.vpc_id.clone(), subnets)
}

/// The modelled `NoSuchHealthCheckSource` (HTTP 404) for an id that names no health check
/// source in this store — a source that has reached `DELETE_COMPLETED` among them.
///
/// The ONE place this service words that refusal, so every source-addressed operation and
/// every tag operation answers a missing source identically. REQUEST-DERIVED, in the form
/// this service words a missing health check in (`crate::state::no_such_health_check`): the
/// fact about the id the request asked about, as the request wrote it.
pub fn no_such_health_check_source(requested_id: &str) -> NoSuchHealthCheckSource {
    NoSuchHealthCheckSource {
        message: Some(format!(
            "A health check source with id {requested_id} does not exist."
        )),
    }
}

/// How the service words the refusal of a private health check that names no source.
///
/// `HealthCheckConfig$HealthCheckSourceId` is "required when `EndpointType` is `PRIVATE`",
/// because a private endpoint can only be reached from the network interfaces a source owns.
pub const PRIVATE_NEEDS_SOURCE: &str =
    "HealthCheckSourceId is required when EndpointType is PRIVATE";

/// How the service words the refusal of a PUBLIC health check that names a source: "You
/// can't add it to a public health check" (`HealthCheckConfig$HealthCheckSourceId`).
pub const PUBLIC_CANNOT_NAME_SOURCE: &str =
    "HealthCheckSourceId can only be specified when EndpointType is PRIVATE";

/// How the service words the refusal of a health check sent from a source that is not ready
/// to use yet: "You can't use the source in a health check until its status is
/// CREATE_COMPLETED" (`HealthCheckSource$HealthCheckSourceStatus`).
pub fn source_not_usable_message(source_id: &str, status: &str) -> String {
    format!(
        "The health check source {source_id} has status {status}; a health check can use a \
         source only while its status is {CREATE_COMPLETED}"
    )
}

/// Why a health check's `EndpointType`/`HealthCheckSourceId` pair cannot be served, or
/// `None` when the pair is one this store can serve.
///
/// The ONE gate both the create and the update of a health check go through, so neither can
/// accept a pairing the other refuses:
///
/// * a PRIVATE check must name a source, and a PUBLIC one must not;
/// * a named source must be one the account holds, and must be ready to use.
///
/// A READ of the source store: nothing here writes, so gating a health check never changes
/// what a later caller sees.
pub fn endpoint_source_problem(
    store: &ComAmazonawsRoute53Awsdnsv20130401State,
    endpoint_type: Option<&str>,
    source_id: Option<&str>,
) -> Option<String> {
    let private = endpoint_type == Some(ENDPOINT_TYPE_PRIVATE);
    match (private, source_id) {
        (true, None) => return Some(PRIVATE_NEEDS_SOURCE.to_string()),
        (false, Some(_)) => return Some(PUBLIC_CANNOT_NAME_SOURCE.to_string()),
        _ => {}
    }
    let source_id = source_id?;
    match store.live_health_check_source(source_id) {
        None => Some(no_such_health_check_source(source_id).message.unwrap_or_default()),
        Some(source) if !source.is_usable() => {
            Some(source_not_usable_message(source_id, source.status()))
        }
        Some(_) => None,
    }
}

/// The `EndpointType` of a health check that "targets a private endpoint in your virtual
/// private cloud" — the one that needs a source.
pub const ENDPOINT_TYPE_PRIVATE: &str = "PRIVATE";

#[cfg(test)]
mod tests {
    use super::*;

    /// A source whose create was accepted at `accepted_at` and which nothing has asked to
    /// delete — the only fields the lifecycle reads.
    fn creating(accepted_at: Instant) -> StoredHealthCheckSource {
        StoredHealthCheckSource {
            id: "00000000-0000-0000-0000-000000000000".to_string(),
            caller_reference: "a-reference".to_string(),
            config: HealthCheckSourceConfig::default(),
            tags: BTreeMap::new(),
            created_at: accepted_at,
            deleting_at: None,
            creating_held_until: None,
        }
    }

    /// RULE: an accepted create holds the source in a creating status — `CREATE_PENDING`,
    /// then `CREATE_IN_PROGRESS` — for the whole creating span and reports `CREATE_COMPLETED`
    /// from its end, and that span is short enough that one client session observes the whole
    /// lifecycle a source is created for: a create AND the delete that follows it, back to
    /// back.
    ///
    /// The rows span what the rule generalises over — how far the clock has moved since the
    /// create was accepted — with each boundary of the span and one instant either side of
    /// it. Nothing waits for the clock: the instant the status is read at is named.
    #[test]
    fn a_created_source_reaches_the_usable_status_within_one_client_session() {
        // What bounds the spans: a caller provisions a source in order to use it and then to
        // take it down again, so the create, the retries of the delete refused while it is
        // creating, and the delete all have to fit in ONE client's call sequence.
        let whole_session = SOURCE_CREATE_SPAN + CLIENT_RETRY_WINDOW + SOURCE_DELETE_SPAN;
        assert!(
            whole_session <= Duration::from_secs(60),
            "case the spans themselves: a create, the retries of a delete refused while it is \
             creating, and the delete take {whole_session:?} together, which no single client \
             session can wait out"
        );

        let accepted_at = Instant::now();
        let tick = Duration::from_millis(1);
        // (case, how far the clock has moved since the create was accepted, the status)
        let rows: [(&str, Duration, &str); 6] = [
            (
                "the instant the create was accepted",
                Duration::ZERO,
                CREATE_PENDING,
            ),
            (
                "the last instant before Route 53 starts creating",
                SOURCE_CREATE_SPAN / 2 - tick,
                CREATE_PENDING,
            ),
            (
                "the instant Route 53 starts creating",
                SOURCE_CREATE_SPAN / 2,
                CREATE_IN_PROGRESS,
            ),
            (
                "the last instant before the create finishes",
                SOURCE_CREATE_SPAN - tick,
                CREATE_IN_PROGRESS,
            ),
            (
                "the instant the create finishes",
                SOURCE_CREATE_SPAN,
                CREATE_COMPLETED,
            ),
            (
                "long after the create finished",
                SOURCE_CREATE_SPAN * 10,
                CREATE_COMPLETED,
            ),
        ];
        for (case, elapsed, want) in rows {
            let source = creating(accepted_at);
            let got = source.status_at(accepted_at + elapsed);
            assert_eq!(
                got, want,
                "case {case:?}, {elapsed:?} after the create: expected {want}, got {got}"
            );
            assert_eq!(
                source.is_usable_at(accepted_at + elapsed),
                want == CREATE_COMPLETED,
                "case {case:?}, {elapsed:?} after the create: a source in {got} is one a health \
                 check can use only while it is {CREATE_COMPLETED}"
            );
        }

        // Every instant inside the span is a creating one, wherever in it a caller's attempt
        // falls, which is what the delete of such a source is refused for.
        for tenth in 0..10 {
            let elapsed = SOURCE_CREATE_SPAN * tenth / 10;
            let source = creating(accepted_at);
            let got = source.status_at(accepted_at + elapsed);
            assert!(
                matches!(got, CREATE_PENDING | CREATE_IN_PROGRESS),
                "case an attempt {elapsed:?} after the create: expected a creating status, got \
                 {got}"
            );
        }
    }

    /// RULE: an accepted delete moves the source through the same three phases of its own
    /// span, and the source is one the account still holds until the last of them, from which
    /// instant every read of it is a not-found.
    ///
    /// The rows are the delete half of the table above: the same boundaries, read through the
    /// same seam.
    #[test]
    fn an_accepted_delete_moves_the_source_through_the_deleting_phases_of_its_span() {
        let accepted_at = Instant::now();
        let tick = Duration::from_millis(1);
        // (case, how far the clock has moved since the delete was accepted, the status)
        let rows: [(&str, Duration, &str); 6] = [
            (
                "the instant the delete was accepted",
                Duration::ZERO,
                DELETE_PENDING,
            ),
            (
                "the last instant before Route 53 starts deleting",
                SOURCE_DELETE_SPAN / 2 - tick,
                DELETE_PENDING,
            ),
            (
                "the instant Route 53 starts deleting",
                SOURCE_DELETE_SPAN / 2,
                DELETE_IN_PROGRESS,
            ),
            (
                "the last instant before the delete finishes",
                SOURCE_DELETE_SPAN - tick,
                DELETE_IN_PROGRESS,
            ),
            (
                "the instant the delete finishes",
                SOURCE_DELETE_SPAN,
                DELETE_COMPLETED,
            ),
            (
                "long after the delete finished",
                SOURCE_DELETE_SPAN * 10,
                DELETE_COMPLETED,
            ),
        ];
        for (case, elapsed, want) in rows {
            // A delete is accepted only once the create has finished, so the source's create
            // is already behind it.
            let mut source = creating(accepted_at);
            let deleting_at = accepted_at + SOURCE_CREATE_SPAN;
            source.deleting_at = Some(deleting_at);
            let now = deleting_at + elapsed;
            let got = source.status_at(now);
            assert_eq!(
                got, want,
                "case {case:?}, {elapsed:?} after the delete: expected {want}, got {got}"
            );
            assert_eq!(
                source.is_live_at(now),
                want != DELETE_COMPLETED,
                "case {case:?}, {elapsed:?} after the delete: a source in {got} is held by the \
                 account for as long as it has not reached {DELETE_COMPLETED}"
            );
        }
    }

    /// RULE: a creating source is what the refusal of its delete is keyed to, and that
    /// refusal is one an AWS SDK client retries by itself, so EVERY attempt such a client
    /// makes — the last one included, the one whose answer the caller is given — reads a
    /// source that is still being created: each refused attempt HOLDS the source in the
    /// creating phases past itself, so the refusal survives those retries without the create
    /// of every source being made long enough to outlast them. A source no delete was refused
    /// for is held by nothing and settles at the end of its own span.
    ///
    /// The rows span what the rule generalises over: how many attempts the client makes. An
    /// AWS SDK retries a throttling-class refusal three times over by default in its standard
    /// retry mode and five in its legacy one, each retry backing off about twice as long as
    /// the one before from about a second, so the rows are three, four and five attempts and
    /// each attempt lands at the running sum of that backoff. Nothing waits for the clock: the
    /// instant of every attempt is named.
    #[test]
    fn a_source_is_still_creating_at_every_attempt_of_a_client_retrying_a_refused_delete() {
        // (case, how many attempts the client makes before it raises the refusal)
        let rows: [(&str, u32); 3] = [
            (
                "a client of three attempts, the standard retry mode default",
                3,
            ),
            ("a client of four attempts", 4),
            (
                "a client of five attempts, the legacy retry mode default",
                5,
            ),
        ];
        let accepted_at = Instant::now();
        for (case, attempts) in rows {
            // Where each attempt of this client falls, measured from the create it follows:
            // the first right after it, and every retry one backoff further on.
            let mut lands_at = Vec::with_capacity(attempts as usize);
            let mut at = Duration::ZERO;
            let mut backoff = Duration::from_secs(1);
            for _ in 0..attempts {
                lands_at.push(at);
                at += backoff;
                backoff *= 2;
            }
            let last = *lands_at.last().expect("a client makes at least one attempt");
            assert!(
                last <= CLIENT_RETRY_WINDOW,
                "case {case:?}: its last attempt lands {last:?} after the create, which is \
                 outside the window the hold is measured against ({CLIENT_RETRY_WINDOW:?})"
            );
            // ONE source, read and held by every attempt of this client in turn, which is how
            // a retried delete meets it.
            let mut source = creating(accepted_at);
            for (attempt, at) in lands_at.iter().copied().enumerate() {
                let now = accepted_at + at;
                let got = source.status_at(now);
                assert!(
                    matches!(got, CREATE_PENDING | CREATE_IN_PROGRESS),
                    "case {case:?}: attempt {} lands {at:?} after the create and must still \
                     read a source being created, got {got}",
                    attempt + 1
                );
                assert!(
                    !source.is_usable_at(now),
                    "case {case:?}: attempt {} lands {at:?} after the create, when the source \
                     is still {got} and so not one a health check may use",
                    attempt + 1
                );
                // The delete this attempt sends is refused, which is what holds the source.
                source.hold_while_creating(now);
            }
            // The caller stops asking once it has been given the refusal, and the source
            // settles a hold after the last attempt it had to answer.
            let settles_at = accepted_at + last + CREATE_HOLD_AFTER_A_REFUSED_DELETE;
            assert_eq!(
                source.status_at(settles_at),
                CREATE_COMPLETED,
                "case {case:?}: the source must settle once the hold its last refused delete \
                 put on it is up"
            );
            assert!(
                matches!(
                    source.status_at(settles_at - Duration::from_millis(1)),
                    CREATE_PENDING | CREATE_IN_PROGRESS
                ),
                "case {case:?}: the source is still being created for the whole of that hold"
            );
        }

        // What the rows stand on: the hold outlasts the whole window a client spends on those
        // retries, so no gap between two of its attempts can fall outside one.
        assert!(
            CREATE_HOLD_AFTER_A_REFUSED_DELETE >= CLIENT_RETRY_WINDOW,
            "the hold a refused delete puts on a creating source is \
             {CREATE_HOLD_AFTER_A_REFUSED_DELETE:?}, which does not cover the \
             {CLIENT_RETRY_WINDOW:?} a client spends retrying the refusal it carries"
        );
        // And a source nothing asked to delete is held by nothing: it settles at the end of
        // its own span, so a session provisioning several sources waits only that.
        let unasked = creating(accepted_at);
        assert_eq!(
            unasked.status_at(accepted_at + SOURCE_CREATE_SPAN),
            CREATE_COMPLETED,
            "a source no delete was refused for must settle at the end of its own creating span"
        );
    }
}
