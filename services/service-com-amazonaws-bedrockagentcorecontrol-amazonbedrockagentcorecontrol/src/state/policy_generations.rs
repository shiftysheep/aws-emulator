// SPDX-License-Identifier: CC0-1.0

//! The policy GENERATION plane: one [`PolicyGenerationRecord`] per
//! `policyGenerationId`, held inside the policy engine that provides its
//! context, the ARN it carries, the transition the clock owes it and the
//! refusals a missing generation or a missing generated asset is reported with.
//!
//! A generation lives inside its engine record for the same reason a policy
//! does: it is addressed only THROUGH that engine
//! (`/policy-engines/{policyEngineId}/policy-generations/{policyGenerationId}`)
//! and is gone when the engine is.
//!
//! A started generation reports [`POLICY_GENERATION_STATUS_GENERATING`] and the
//! terminal status the clock owes it is due [`POLICY_SETTLE_DELAY`] later: the
//! due instant is stored and the status is materialised by the next read, so a
//! caller reading the generation straight back still observes the transient
//! status, and nothing sleeps for it.
//!
//! That terminal status is [`POLICY_GENERATION_STATUS_GENERATE_FAILED`],
//! carrying [`POLICY_GENERATION_NOT_PERFORMED_REASON`]: turning a natural
//! language description into Dogwood policy statements means running a
//! generative model over that description, which this emulator does not do, so
//! no request of it produces policy statements and none reaches the status that
//! says generated assets are there to review. The record states that outcome
//! where the service states it — the status, and the `statusReasons` the model
//! declares for "additional information about the generation status" — rather
//! than reporting work that nothing performed. For the same reason
//! [`PolicyGenerationRecord::assets`] stays empty: a policy is created from a
//! generated asset only when the generation that produced it holds one
//! ([`generated_asset_definition`]), and the documented seven-day deletion of
//! generated assets therefore has nothing of its own to retire.

use std::collections::BTreeMap;
use std::time::SystemTime;

use crate::ops::types::{
    Content, GetPolicyGenerationOutput, GetPolicyGenerationSummaryOutput, PolicyDefinition,
    PolicyGenerationDetails, Resource, StartPolicyGenerationInput, StartPolicyGenerationOutput,
};

use super::*;

/// The ARN resource type a policy generation is nested under its engine as
/// (`PolicyGenerationArn`'s
/// `…:policy-engine/{policyEngineId}/policy-generation/{policyGenerationId}`).
pub const ARN_TYPE_POLICY_GENERATION: &str = "policy-generation";

/// `PolicyGenerationStatus` members this plane drives. The enum's full value
/// list is `GENERATING | GENERATED | GENERATE_FAILED | DELETE_FAILED`
/// (`smithy_query shape=PolicyGenerationStatus`); AWS documents this one as the
/// status a generation request carries while the translation is under way.
pub const POLICY_GENERATION_STATUS_GENERATING: &str = "GENERATING";
/// See [`POLICY_GENERATION_STATUS_GENERATING`]: the modelled status of a request
/// whose generated assets are there to review. It records the modelled enum
/// member, not a status a generation of this emulator reaches — no asset is
/// generated here, so nothing schedules it (see the module docs).
pub const POLICY_GENERATION_STATUS_GENERATED: &str = "GENERATED";
/// See [`POLICY_GENERATION_STATUS_GENERATING`]: the modelled status of a request
/// that generated nothing, which is the terminal status every generation this
/// plane records is owed.
pub const POLICY_GENERATION_STATUS_GENERATE_FAILED: &str = "GENERATE_FAILED";

/// Why a generation this plane recorded reaches
/// [`POLICY_GENERATION_STATUS_GENERATE_FAILED`] rather than the status that says
/// generated assets are ready to review.
///
/// Fixed text: nothing of the request is interpolated, because what was not
/// performed does not depend on the description it was asked of. It is reported
/// through `statusReasons`, the member the model declares for "additional
/// information about the generation status".
pub const POLICY_GENERATION_NOT_PERFORMED_REASON: &str =
    "No Dogwood policy statements were generated for this content: this emulator runs no \
     generative model for the translation.";

/// How many policy generations one policy engine will hold.
///
/// `StartPolicyGeneration` models `ServiceQuotaExceededException` (HTTP 402) for
/// exceeding the real service's quota. The number is not a fidelity claim about
/// a published quota: it is this emulator's own ceiling, set generously so no
/// realistic workflow meets it, so that a caller looping on start cannot grow
/// this process's memory without bound.
pub const MAX_POLICY_GENERATIONS_PER_POLICY_ENGINE: usize = 1_000;

/// `…:policy-engine/{policyEngineId}/policy-generation/{policyGenerationId}` —
/// `PolicyGenerationArn`'s pattern, which nests the generation under the engine
/// that provides its context.
pub fn policy_generation_arn(
    region: &str,
    policy_engine_id: &str,
    policy_generation_id: &str,
) -> String {
    ::engine::emulator_arn(
        ARN_SERVICE,
        region,
        &format!(
            "{ARN_TYPE_POLICY_ENGINE}/{policy_engine_id}/\
             {ARN_TYPE_POLICY_GENERATION}/{policy_generation_id}"
        ),
    )
}

/// The modelled not-found error for a policy generation no engine of this
/// account holds, worded as this plane words every missing resource: the
/// resource and the id the request carried for it.
pub fn policy_generation_not_found(policy_generation_id: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(format!(
            "Policy generation with ID {policy_generation_id} not found"
        )),
    }
}

/// The generation `policy_generation_id` names inside the engine
/// `policy_engine_id` names, or the modelled 404 for whichever of the two the
/// account does not hold.
///
/// A generation read is addressed THROUGH the engine that "provides the context
/// for the generation operation and schema validation" (`smithy_query doc
/// shape=GetPolicyGenerationRequest member=policyEngineId`), so the engine is
/// the first resource the read resolves: a path naming no engine of this
/// account is refused for the ENGINE, echoing the `policyEngineId` the path
/// carried, and only a path whose engine resolves can be refused for the
/// generation. Shared by every read of the generation plane, so the two reads
/// of one record cannot report a missing resource differently.
pub fn read_policy_generation<'store>(
    store: &'store ComAmazonawsBedrockagentcorecontrolAmazonbedrockagentcorecontrolState,
    policy_engine_id: &str,
    policy_generation_id: &str,
) -> Result<&'store PolicyGenerationRecord, ResourceNotFoundException> {
    store
        .policy_engines
        .get(policy_engine_id)
        .ok_or_else(|| policy_engine_not_found(policy_engine_id))?
        .policy_generations
        .get(policy_generation_id)
        .ok_or_else(|| policy_generation_not_found(policy_generation_id))
}

/// The modelled not-found error for a generated policy asset the generation a
/// request names does not hold, worded as [`policy_generation_not_found`] words
/// a missing generation.
pub fn policy_generation_asset_not_found(
    policy_generation_asset_id: &str,
) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(format!(
            "Policy generation asset with ID {policy_generation_asset_id} not found"
        )),
    }
}

/// The policy definition a `PolicyDefinition::policyGeneration` reference
/// resolves to: the statement the named asset of the named generation carries.
///
/// That member "contains information identifying a generated policy asset from
/// the AI-powered policy generation process" (`smithy_query doc
/// shape=PolicyDefinition member=policyGeneration`) and carries no statement of
/// its own, so a policy created from one is created from the asset the reference
/// names — and a reference naming a generation this engine does not hold, or an
/// asset that generation did not produce, resolves to nothing and is refused the
/// modelled 404 for whichever of the two is missing. A policy is never stored
/// holding a reference to an asset that does not exist: nothing could then
/// evaluate it.
pub fn generated_asset_definition(
    engine: &PolicyEngineRecord,
    details: &PolicyGenerationDetails,
) -> Result<PolicyDefinition, ResourceNotFoundException> {
    let generation = engine
        .policy_generations
        .get(&details.policy_generation_id)
        .ok_or_else(|| policy_generation_not_found(&details.policy_generation_id))?;
    generation
        .assets
        .get(&details.policy_generation_asset_id)
        .map(|asset| asset.definition.clone())
        .ok_or_else(|| policy_generation_asset_not_found(&details.policy_generation_asset_id))
}

/// One policy generation request: what `StartPolicyGeneration` recorded, and the
/// terminal status the clock owes it.
#[derive(Debug, Clone)]
pub struct PolicyGenerationRecord {
    pub policy_generation_id: String,
    pub policy_generation_arn: String,
    pub policy_engine_id: String,
    pub name: String,
    /// The resource the generation was asked to produce policies for, as the
    /// request carried it: every read of the generation reports it back.
    pub resource: Resource,
    /// The content the generation was requested over, exactly as the request
    /// carried it, so the store holds what the caller asked for rather than an
    /// interpretation of it.
    pub content: Content,
    pub created_at: SystemTime,
    /// The instant the generation was last changed by a CALL; the transition the
    /// clock owes moves what a read reports on from
    /// [`settles_at`](Self::settles_at) ([`Self::last_updated_at`]).
    pub updated_at: SystemTime,
    /// The status until [`settles_at`](Self::settles_at) passes.
    pub transient_status: String,
    /// The status from [`settles_at`](Self::settles_at) onwards.
    pub settled_status: String,
    /// The instant the transient status is owed its transition. Stored, never
    /// slept on: a read materialises the transition the clock already made due.
    pub settles_at: SystemTime,
    /// What the settled status says about itself, reported from
    /// [`settles_at`](Self::settles_at) onwards.
    pub settled_status_reasons: Vec<String>,
    /// The generated policy assets this generation produced, keyed by
    /// `policyGenerationAssetId` — the id a `PolicyDefinition` references one by.
    ///
    /// A generation of this emulator produces none: the translation is the
    /// generative step nothing here performs, which is what the terminal status
    /// and its reason say (see the module docs). The map is what
    /// [`generated_asset_definition`] resolves a reference against, so a policy
    /// is created from a generated asset exactly when the generation holds it.
    pub assets: BTreeMap<String, PolicyGenerationAssetRecord>,
}

/// One generated policy asset: the fragment of the description it addresses and
/// the statement generated for it, which a `CreatePolicy` reference resolves to.
#[derive(Debug, Clone)]
pub struct PolicyGenerationAssetRecord {
    pub policy_generation_asset_id: String,
    pub raw_text_fragment: String,
    pub definition: PolicyDefinition,
}

impl PolicyGenerationRecord {
    /// The generation a start records for the request `requested` in `region`,
    /// under the id that start minted: `GENERATING`, with the terminal status the
    /// clock owes it one settle span later.
    ///
    /// The engine id is the one the lookup resolved rather than the raw path
    /// member, so the stored generation and its ARN name the engine that actually
    /// holds it.
    pub fn started(
        region: &str,
        policy_engine_id: String,
        policy_generation_id: String,
        requested: StartPolicyGenerationInput,
        now: SystemTime,
    ) -> Self {
        Self {
            policy_generation_arn: policy_generation_arn(
                region,
                &policy_engine_id,
                &policy_generation_id,
            ),
            policy_generation_id,
            policy_engine_id,
            name: requested.name,
            resource: requested.resource,
            content: requested.content,
            created_at: now,
            updated_at: now,
            transient_status: POLICY_GENERATION_STATUS_GENERATING.to_string(),
            settled_status: POLICY_GENERATION_STATUS_GENERATE_FAILED.to_string(),
            settles_at: now + POLICY_SETTLE_DELAY,
            settled_status_reasons: vec![POLICY_GENERATION_NOT_PERFORMED_REASON.to_string()],
            assets: BTreeMap::new(),
        }
    }

    /// The status this generation reports at `now`: the transient one until the
    /// transition the clock owes comes due, the settled one afterwards — the rule
    /// the policy engine and the policies beside it follow.
    pub fn status_at(&self, now: SystemTime) -> &str {
        if now < self.settles_at {
            &self.transient_status
        } else {
            &self.settled_status
        }
    }

    /// The reasons this generation's status at `now` carries: nothing while the
    /// translation is still under way — it has failed in no way yet — and what
    /// became of the work once the transition the clock owes has come due.
    pub fn status_reasons_at(&self, now: SystemTime) -> Vec<String> {
        if now < self.settles_at {
            Vec::new()
        } else {
            self.settled_status_reasons.clone()
        }
    }

    /// The instant this generation was last updated at `now`: the instant the
    /// clock-owed transition fell due once it has, so the timestamp moves when
    /// the status does and not when the generation is read.
    pub fn last_updated_at(&self, now: SystemTime) -> SystemTime {
        if now < self.settles_at {
            self.updated_at
        } else {
            self.settles_at.max(self.updated_at)
        }
    }

    /// This generation as `StartPolicyGeneration`'s response envelope.
    ///
    /// `StartPolicyGenerationResponse` and `GetPolicyGenerationResponse` declare
    /// the SAME members, so both envelopes are rendered from the one stored
    /// record here rather than in either handler: a member the start reports and
    /// the read does not would be a difference no stored state justifies.
    pub fn start_output(&self, now: SystemTime) -> StartPolicyGenerationOutput {
        StartPolicyGenerationOutput {
            policy_engine_id: self.policy_engine_id.clone(),
            policy_generation_id: self.policy_generation_id.clone(),
            name: self.name.clone(),
            policy_generation_arn: self.policy_generation_arn.clone(),
            resource: self.resource.clone(),
            created_at: timestamp(self.created_at),
            updated_at: timestamp(self.last_updated_at(now)),
            status: self.status_at(now).to_string(),
            // "Findings and insights from this policy generation process": the
            // analysis that produces them is the generative step nothing here
            // performs, so there is no finding to report and what became of the
            // work is reported where the model puts it, in `statusReasons`.
            findings: None,
            status_reasons: self.status_reasons_at(now),
        }
    }

    /// This generation as `GetPolicyGeneration`'s response envelope — the same
    /// members the start reported, read off the one stored record.
    pub fn get_output(&self, now: SystemTime) -> GetPolicyGenerationOutput {
        let started = self.start_output(now);
        GetPolicyGenerationOutput {
            policy_engine_id: started.policy_engine_id,
            policy_generation_id: started.policy_generation_id,
            name: started.name,
            policy_generation_arn: started.policy_generation_arn,
            resource: started.resource,
            created_at: started.created_at,
            updated_at: started.updated_at,
            status: started.status,
            findings: started.findings,
            status_reasons: started.status_reasons,
        }
    }

    /// This generation as `GetPolicyGenerationSummary`'s response envelope: the
    /// same record projected onto the summary's own members.
    ///
    /// `PolicyGenerationSummary` is "a metadata-only summary … without
    /// customer-encrypted fields such as status reasons" (`smithy_query doc
    /// shape=PolicyGenerationSummary`), which is exactly the member the summary
    /// response leaves out; every member it does declare is the one the full read
    /// reports, so the two cannot drift.
    pub fn summary_output(&self, now: SystemTime) -> GetPolicyGenerationSummaryOutput {
        let read = self.get_output(now);
        GetPolicyGenerationSummaryOutput {
            policy_engine_id: read.policy_engine_id,
            policy_generation_id: read.policy_generation_id,
            name: read.name,
            policy_generation_arn: read.policy_generation_arn,
            resource: read.resource,
            created_at: read.created_at,
            updated_at: read.updated_at,
            status: read.status,
            findings: read.findings,
        }
    }
}

