// SPDX-License-Identifier: CC0-1.0

//! The segment estimates a domain holds: the query `CreateSegmentEstimate` ran over the
//! domain's profiles, the answer the clock owes it, and the sentences the operations
//! addressing one word their refusals with.
//!
//! `CreateSegmentEstimate` "[c]reates a segment estimate query" and answers an `EstimateId`
//! "[t]he value can be passed to GetSegmentEstimate to retrieve the result of segment
//! estimate status", so the pair is ONE asynchronous query: the create states the criteria
//! and mints the id, and the read reports what the query came to. The estimate itself is
//! "[t]he estimated number of profiles contained in the segment"
//! (`GetSegmentEstimateResponse$Estimate`), so it is COUNTED from the criteria the request
//! carried and the profiles the domain holds — the same reading of criteria
//! `GetSegmentMembership` answers one profile from ([`super::segment_group_membership`]) —
//! and never guessed.
//!
//! The query is a resource OF its domain (every estimate operation is bound to
//! `/domains/{DomainName}/segment-estimates`), so the records live on [`super::Domain`],
//! keyed by the `EstimateId` the create minted, and are dropped with the domain.
//!
//! What the CLOCK owes a created estimate is its ANSWER: a query reports `RUNNING` until
//! [`SEGMENT_ESTIMATE_SPAN`] after the call that created it, and its terminal status from
//! that instant on, so a caller that reads one back immediately still observes the query
//! under way. The count is computed once, by the create call that ran the query, and the
//! instant it falls due is stored, so no handler ever sleeps and two reads of one estimate at
//! the same instant agree.
//!
//! Criteria this service cannot read off a stored profile — a SQL query
//! (`SegmentSqlQuery`), criteria over a calculated attribute, or a reading that runs past its
//! own bounds — count nothing, so the query they state is reported with the modelled `FAILED`
//! status and the sentence `Message` ("[t]he error message if there is any error") carries,
//! rather than with a count nothing computed.

use std::time::{Duration, SystemTime};

use crate::ops::types::{SegmentGroup, SegmentGroupStructure};

/// Emulator resource guard, NOT an AWS quota: the most segment estimates this emulator keeps
/// for one domain. Set well above any realistic emulator workload, and checked before the
/// insert so repeated `CreateSegmentEstimate` calls cannot grow the store without bound.
pub const MAX_SEGMENT_ESTIMATES_PER_DOMAIN: usize = 1_000;

/// The `EstimateStatus` of a query that is still under way — the status every estimate is
/// created in.
pub const ESTIMATE_RUNNING: &str = "RUNNING";

/// The `EstimateStatus` of a query that counted the profiles its criteria select.
pub const ESTIMATE_SUCCEEDED: &str = "SUCCEEDED";

/// The `EstimateStatus` of a query whose criteria this service could not read.
pub const ESTIMATE_FAILED: &str = "FAILED";

/// The `IncludeOptions` value `SegmentGroup$Include` defaults to, which is what a
/// `SegmentGroupStructure` that states none combines its groups by: the member carries no
/// default of its own (`smithy_query(query="shape", shape="SegmentGroupStructure")`), and the
/// same criteria stored on a definition would be combined by the default of the structure
/// that holds them there.
const INCLUDE_DEFAULT: &str = "ALL";

/// How long after the call that created it an estimate's query is treated as finished, which
/// is when the estimate reports its terminal status and its count.
///
/// AWS documents no duration for a segment estimate query, so this is a CHOSEN span. It is
/// deliberately non-zero: a caller that reads the estimate back immediately after creating it
/// must still observe the `RUNNING` state the modelled status set declares.
pub const SEGMENT_ESTIMATE_SPAN: Duration = Duration::from_secs(3);

/// The criteria a `SegmentQuery` states, as the reading of criteria takes them.
///
/// `SegmentGroupStructure` (the create's own `SegmentQuery`) and `SegmentGroup` (the
/// structure a segment definition stores) declare the same two members, so criteria carried
/// by a request are read by exactly the code a stored definition's are
/// ([`super::segment_group_membership`]) rather than by a second reading of their own. The
/// one difference is the combining option: the structure's `Include` carries no default, so a
/// request that states none combines its groups by [`INCLUDE_DEFAULT`].
pub fn segment_query_criteria(query: &SegmentGroupStructure) -> SegmentGroup {
    SegmentGroup {
        groups: query.groups.clone(),
        include: query
            .include
            .clone()
            .unwrap_or_else(|| INCLUDE_DEFAULT.to_string()),
    }
}

/// What one segment estimate query came to: the terminal status it reports once the span
/// falls due, and the two members that status carries.
#[derive(Debug, Clone)]
pub struct EstimateOutcome {
    /// The terminal `EstimateStatus`.
    pub status: String,
    /// `Estimate`, set only by a query that counted.
    pub estimate: Option<String>,
    /// `Message`, set only by a query that failed.
    pub message: Option<String>,
}

impl EstimateOutcome {
    /// The outcome of a query that read its criteria: the number of the domain's profiles
    /// they select, reported as the decimal text `Estimate` is modelled as (`string1To255`).
    pub fn counted(profiles: usize) -> Self {
        Self {
            status: ESTIMATE_SUCCEEDED.to_string(),
            estimate: Some(profiles.to_string()),
            message: None,
        }
    }

    /// The outcome of a query whose criteria this service could not read, carrying the
    /// sentence that says the count was not computed.
    pub fn not_computed() -> Self {
        Self {
            status: ESTIMATE_FAILED.to_string(),
            estimate: None,
            message: Some(estimate_not_computed()),
        }
    }
}

/// The query one `CreateSegmentEstimate` call ran: when it ran, when its answer falls due,
/// and what it came to.
#[derive(Debug, Clone)]
pub struct SegmentEstimateRun {
    /// The instant the call that ran the query made it.
    pub started_at: SystemTime,
    /// The instant the answer falls due, one [`SEGMENT_ESTIMATE_SPAN`] later.
    pub due_at: SystemTime,
    /// What the query came to, reported from `due_at` on.
    pub outcome: EstimateOutcome,
}

impl SegmentEstimateRun {
    /// The run a query made at `now` records.
    pub fn new(now: SystemTime, outcome: EstimateOutcome) -> Self {
        Self {
            started_at: now,
            due_at: now + SEGMENT_ESTIMATE_SPAN,
            outcome,
        }
    }

    /// Whether this run has fallen due as of `now`.
    pub fn is_due(&self, now: SystemTime) -> bool {
        now >= self.due_at
    }
}

/// One stored segment estimate: the identifier the create minted and the query it ran.
#[derive(Debug, Clone)]
pub struct StoredSegmentEstimate {
    /// `EstimateId`, as minted (also this record's key in
    /// [`super::Domain::segment_estimates`]).
    pub estimate_id: String,
    /// The instant the create ran. Not a member of this surface; kept so the record is
    /// anchored to the call that made it, as every other stored resource of this service is.
    pub created_at: SystemTime,
    /// The query the create ran, and so the answer the clock owes it.
    pub run: SegmentEstimateRun,
}

impl StoredSegmentEstimate {
    /// The estimate a query made at `now` with `outcome` records.
    pub fn new(estimate_id: String, now: SystemTime, outcome: EstimateOutcome) -> Self {
        Self {
            estimate_id,
            created_at: now,
            run: SegmentEstimateRun::new(now, outcome),
        }
    }

    /// This estimate as the wire reports it at `now`: `RUNNING` until the query's answer
    /// falls due, and what the query came to from then on.
    pub fn reported(&self, now: SystemTime) -> ReportedSegmentEstimate {
        if self.run.is_due(now) {
            ReportedSegmentEstimate {
                status: self.run.outcome.status.clone(),
                estimate: self.run.outcome.estimate.clone(),
                message: self.run.outcome.message.clone(),
            }
        } else {
            ReportedSegmentEstimate {
                status: ESTIMATE_RUNNING.to_string(),
                estimate: None,
                message: None,
            }
        }
    }
}

/// One estimate as the wire reports it at an instant: the three members whose value depends
/// on how far the query has got.
#[derive(Debug, Clone)]
pub struct ReportedSegmentEstimate {
    /// `Status`.
    pub status: String,
    /// `Estimate`.
    pub estimate: Option<String>,
    /// `Message`.
    pub message: Option<String>,
}

/// A fresh `EstimateId`: a v4 UUID's simple (undashed) form, the same minter shape every
/// identifier of this service takes ([`super::new_snapshot_id`]). The member is modelled as
/// `string1To255` with no pattern, so what identifies it is that it is unique and opaque.
pub fn new_estimate_id() -> String {
    ::uuid::Uuid::new_v4().simple().to_string()
}

/// The `ResourceNotFoundException` message for an estimate the domain holds no query under,
/// as this surface words that refusal: one fixed sentence naming the member that could not be
/// resolved and the two reasons it cannot be — an id this domain never issued, and one whose
/// query the service no longer holds the result of — with the id the request's `{EstimateId}`
/// label carried as its only variable part. The domain is the one the request addressed, so it
/// is not restated.
pub fn segment_estimate_not_found(estimate_id: &str) -> String {
    format!("Unable to find estimateId or the estimate job has expired: {estimate_id}")
}

/// The `BadRequestException` message for a create that carries NEITHER kind of criteria:
/// there is nothing to estimate from, and the service words that one class of refusal in its
/// own fixed sentence — the query the request had to state is the thing missing, so the
/// sentence states that and nothing else. It interpolates NO value of the request or of the
/// store: the domain, the member names and everything else the caller sent are in the request
/// it sent, so a message that restated them would differ from one run to the next while this
/// refusal is one constant.
pub fn estimate_criteria_required() -> String {
    "Segment query is null".to_string()
}

/// The `BadRequestException` message for a create that carries BOTH kinds of criteria: an
/// estimate is the count of the profiles ONE segment query selects, so two queries in one
/// request state no single segment to count.
pub fn estimate_criteria_ambiguous(domain_name: &str) -> String {
    format!(
        "Must specify only one of SegmentSqlQuery or SegmentQuery. Domain: {domain_name}"
    )
}

/// The `Message` an estimate whose criteria this service could not read reports beside the
/// `FAILED` status: the fixed sentence for that failure class, which interpolates nothing —
/// the response carries the `EstimateId` the sentence would otherwise name.
pub fn estimate_not_computed() -> String {
    "Segment estimate could not be computed".to_string()
}
