// SPDX-License-Identifier: CC0-1.0

//! The THREATS a threat model job holds: each "a threat identified during threat modeling"
//! (source: the `Threat` shape doc).
//!
//! One concern, one module: the record `CreateThreat` writes, the projection every threat
//! response is answered from, the form the id takes, how many one job may hold, and the
//! value sets a request writing one has to satisfy. Every operation of a threat — the
//! create, the batch read, and the update and listing paths implemented after them — reads
//! and writes THIS record, so none of them keeps a second copy of a threat.
//!
//! A threat is a finding-like record rather than a job: its `ThreatStatus` is a caller's to
//! set and is UNSET until one does, and nothing about it is owed by the clock, so a read of
//! one reports exactly what the last write left — and omits a member no write has filled.

use std::time::SystemTime;

use crate::ops::types::{Threat, ThreatAnchorShape, ThreatEvidenceShape, ThreatSummary};

use super::timestamp;

/// The prefix every `threatId` this service hands out carries.
///
/// RECORDED, not modelled: `CreateThreatOutput$threatId` targets the prelude `String` and
/// carries neither a `@pattern` nor a `@length`, but a recorded threat id is this prefix
/// followed by a hyphenated uuid body freshly generated for that one threat, so the prefix
/// is part of the class's id FORM rather than one run's value. Distinct from the prefixes
/// of the threat model and of its jobs ([`super::THREAT_MODEL_ID_PREFIX`],
/// [`super::THREAT_MODEL_JOB_ID_PREFIX`]), so a client can tell a threat's id from the id
/// of the job that holds it.
pub const THREAT_ID_PREFIX: &str = "t-";

/// The `ThreatActor` a threat created through this API carries: "Threat was created or
/// updated by a customer" (source: the `ThreatActor$CUSTOMER` value's own doc). The other
/// value, `AGENT`, is what the analysis itself would write, and nothing in this emulator
/// analyses a threat model's inputs, so no record here carries it.
pub const THREAT_ACTOR_CUSTOMER: &str = "CUSTOMER";

/// The sentence a refusal of a threat the named agent space does not hold states.
///
/// CHOSEN, not recorded: the corpus carries no such refusal for a threat, so the sentence
/// takes the form the threat model class's own recorded one takes
/// ([`super::THREAT_MODEL_NOT_FOUND`]) — it names the resource class and carries nothing the
/// caller sent. Stated here once, so every operation that fails to resolve a threat answers
/// the same sentence.
pub const THREAT_NOT_FOUND: &str = "Threat not found";

/// The most threats ONE threat model job holds before `CreateThreat` answers the service's
/// `ServiceQuotaExceededException`.
///
/// CHOSEN, not cited, for the same reason as
/// [`super::MAX_THREAT_MODEL_JOBS_PER_THREAT_MODEL`]: the real service's threat quota is
/// not in the model. Every threat is a stored record carrying the statement, the evidence
/// and the asset lists it was written with, and the create never removes one, so this
/// bounds what repeated creates can accumulate; it is set far above any plausible client's
/// threat count, so normal use never meets it.
pub const MAX_THREATS_PER_THREAT_MODEL_JOB: usize = 1_000;

/// The most entries ONE list a request writes onto a threat may carry: the STRIDE
/// categories, the impacted goals, the impacted assets and the evidence files.
///
/// CHOSEN, not cited, for the reason [`super::MAX_THREAT_MODEL_LIST_ENTRIES`] states:
/// neither `StrideCategoryList`, `StringList` nor `ThreatEvidenceList` carries a `@length`
/// in the model, so the boundary validator passes a list of any size, and every entry is
/// kept on the stored record and reported on each later read.
pub const MAX_THREAT_LIST_ENTRIES: usize = 100;

/// The violation a list of `entries` entries written onto a threat fails, or `None` when it
/// is one the service can store.
///
/// Stated here once, so every operation that writes a list of a threat enforces the one
/// ceiling and answers the one sentence.
pub fn threat_list_violation(entries: usize) -> Option<String> {
    (entries > MAX_THREAT_LIST_ENTRIES)
        .then(|| format!("member must have at most {MAX_THREAT_LIST_ENTRIES} items"))
}

/// One stored threat: the record `CreateThreat` wrote, carrying the members the caller
/// supplied plus the identity and the timestamps the service mints.
///
/// A threat belongs to exactly ONE threat model job, which belongs to exactly one agent
/// space — every operation that names a threat names the space beside it — so both owning
/// ids are part of the record and a read resolves the PAIR of the space and the threat
/// rather than the threat id alone.
///
/// The modelled shapes are stored as they arrived rather than flattened into local
/// mirrors, so a read projects the stored record and never reconstructs one from request
/// text.
#[derive(Debug, Clone)]
pub struct ThreatRecord {
    pub threat_id: String,
    /// The service's own NUMERIC handle for this threat, beside the opaque `threatId`
    /// every operation addresses it by.
    ///
    /// RECORDED, not modelled: no threat shape of the model declares it, but every recorded
    /// threat response carries it beside the id. It is drawn from the account's one mint
    /// together with the id
    /// ([`super::ComAmazonawsSecurityagentSecurityagentState::mint_threat_identity`]), so two
    /// threats of this account never share one, and it is STORED rather than derived per
    /// call, so every later read of the threat reports the same handle and no write of the
    /// record moves it.
    pub numeric_id: String,
    /// The mitigations linked to this threat, by id.
    ///
    /// RECORDED, not modelled: every recorded threat response carries the list — empty when
    /// nothing is linked — so it is a stored member of the record rather than a value a
    /// response invents. Nothing this service's API exposes links a mitigation to a threat
    /// (the model declares no mitigation resource and no operation of one), so a record
    /// carries the empty list its create left until such an operation exists.
    pub mitigation_ids: Vec<String>,
    /// The agent space the threat's job runs in.
    pub agent_space_id: String,
    /// The threat model job this threat was created under.
    pub threat_job_id: String,
    pub title: Option<String>,
    pub statement: Option<String>,
    /// The threat's `ThreatSeverity`.
    pub severity: Option<String>,
    /// The threat's `ThreatStatus`, or `None` while no caller has set one.
    ///
    /// A status is a CALLER's to set: no operation that creates a threat takes one
    /// (`smithy_query(query="operation",operation="CreateThreat")` declares no `status`
    /// input member) and the member is optional on every threat shape with no `@default`,
    /// so the service assigns none and the record holds "unset" until an update writes one.
    /// [`Self::modelled`] omits the member for exactly that state, so a client can tell a
    /// threat whose status has never been set from one set to any value of the enum.
    pub status: Option<String>,
    pub comments: Option<String>,
    /// The threat's `StrideCategory` list.
    pub stride: Option<Vec<String>>,
    pub threat_source: Option<String>,
    pub prerequisites: Option<String>,
    pub threat_action: Option<String>,
    pub threat_impact: Option<String>,
    pub impacted_goal: Option<Vec<String>>,
    pub impacted_assets: Option<Vec<String>>,
    pub anchor: Option<ThreatAnchorShape>,
    pub evidence: Option<Vec<ThreatEvidenceShape>>,
    pub recommendation: Option<String>,
    /// The `ThreatActor` that created this threat, and the one that last wrote it.
    pub created_by: String,
    pub updated_by: String,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
}

/// The identity of a newly created threat, as
/// [`super::ComAmazonawsSecurityagentSecurityagentState::mint_threat_identity`] hands it
/// out: the id the threat is addressed by, and the numeric handle its stored record carries
/// beside it.
#[derive(Debug, Clone)]
pub struct ThreatIdentity {
    /// The `threatId` every response and every store key carries for this threat.
    pub threat_id: String,
    /// See [`ThreatRecord::numeric_id`].
    pub numeric_id: String,
}

impl ThreatRecord {
    /// This threat projected onto the [`Threat`] shape every threat response carries: the
    /// stored record's own fields, never request input.
    ///
    /// The create echo and the batch read are answered through THIS one projection, so
    /// what a create tells its caller is what a later read of the store reports, member for
    /// member.
    pub fn modelled(&self) -> Threat {
        Threat {
            threat_id: Some(self.threat_id.clone()),
            threat_job_id: Some(self.threat_job_id.clone()),
            title: self.title.clone(),
            statement: self.statement.clone(),
            severity: self.severity.clone(),
            // Omitted while the record holds no status: an optional enum member nothing has
            // written is absent from the body rather than carried with a service-chosen
            // value (see the field's own documentation).
            status: self.status.clone(),
            comments: self.comments.clone(),
            threat_source: self.threat_source.clone(),
            prerequisites: self.prerequisites.clone(),
            threat_action: self.threat_action.clone(),
            threat_impact: self.threat_impact.clone(),
            // Every collection of a threat is reported PRESENT: one the record holds
            // nothing in is an empty array rather than an absent member, so a client
            // iterates it instead of telling "not returned" from "returned empty" — the
            // same way every other record of this service reports its collections.
            impacted_goal: Some(self.impacted_goal.clone().unwrap_or_default()),
            impacted_assets: Some(self.impacted_assets.clone().unwrap_or_default()),
            anchor: self.anchor.clone(),
            evidence: Some(self.evidence.clone().unwrap_or_default()),
            stride: Some(self.stride.clone().unwrap_or_default()),
            recommendation: self.recommendation.clone(),
            created_by: Some(self.created_by.clone()),
            updated_by: Some(self.updated_by.clone()),
            created_at: Some(timestamp(self.created_at)),
            updated_at: Some(timestamp(self.updated_at)),
            // RECORDED, not modelled, and reported by every threat response: the stored
            // handle, the stored (possibly empty) mitigation list, and the agent space the
            // threat belongs to under both names the service reports it by.
            numeric_id: self.numeric_id.clone(),
            mitigation_ids: self.mitigation_ids.clone(),
            // The agent INSTANCE backing the threat's agent space is that space: the
            // service's own name for an agent space is an agent instance — its ARN's resource
            // type is `agent-instance/<agentSpaceId>` (see `super::agent_space_arn`) and
            // `BatchGetAgentSpaces` answers the same records under `agentInstances` with `id`
            // equal to `agentSpaceId` — so the instance's id is the space's id, exactly as
            // the threat model that holds this threat's job reports it
            // (`super::ThreatModelRecord::modelled`).
            agent_instance_id: self.agent_space_id.clone(),
            agent_space_id: self.agent_space_id.clone(),
        }
    }

    /// This threat projected onto the [`ThreatSummary`] shape a listing of a job's threats
    /// carries: the eleven members that shape declares
    /// (`smithy_query(query="shape",shape="ThreatSummary")`), every one of them read off the
    /// stored record.
    ///
    /// A summary is the SAME record [`Self::modelled`] projects, narrowed to the members the
    /// summary shape declares, so a listing and a batch read of one threat can never
    /// disagree about its id, the job that holds it, its title, its statement, its severity,
    /// its status, its STRIDE categories, the actors that wrote it or its timestamps.
    pub fn summary(&self) -> ThreatSummary {
        let modelled = self.modelled();
        ThreatSummary {
            threat_id: modelled.threat_id,
            threat_job_id: modelled.threat_job_id,
            title: modelled.title,
            statement: modelled.statement,
            severity: modelled.severity,
            status: modelled.status,
            stride: modelled.stride,
            created_by: modelled.created_by,
            updated_by: modelled.updated_by,
            created_at: modelled.created_at,
            updated_at: modelled.updated_at,
            // The one member beyond that shape's own that a recorded listing of a job's
            // threats carries: the same stored handle the full projection reports, so a
            // listed threat and a read of it carry one handle.
            numeric_id: modelled.numeric_id,
        }
    }
}
