// SPDX-License-Identifier: CC0-1.0

//! The builtin evaluator catalog this service PUBLISHES: the AWS-owned evaluators every
//! account can evaluate with, which no request of that account creates.
//!
//! WHY THEY ARE NOT IN THE EVALUATOR STORE. `ListEvaluators` "lists all available
//! evaluators, including both builtin evaluators provided by the service and custom
//! evaluators created by the user" (`smithy_query operation=ListEvaluators`), and its
//! `evaluators` member is `@required`: the catalog below belongs to the SERVICE, so it is
//! reported by a fresh account that has created nothing, exactly as the built-in guardrail
//! provider every policy engine carries is ([`super::policy_information_providers`]). Nothing
//! an account does adds to it or takes from it — `UpdateEvaluator` and `DeleteEvaluator`
//! already refuse every `Builtin.` id ([`super::evaluators`]) — so it is declared here and
//! projected into the wire shape on every read, rather than written into the store a create
//! fills.
//!
//! WHAT IS PUBLISHED AND WHAT IS THIS EMULATOR'S. The SHAPE of each entry is the recorded
//! service's: `evaluatorType` `Builtin`, `provider` `AWS`, `status` `ACTIVE`,
//! `lockedForModification` true, an `evaluatorId` and `evaluatorName` that are the
//! `Builtin.<Name>` token itself, and the account-less, region-less ARN
//! `EvaluatorArn`'s pattern admits for exactly that family
//! (`^arn:aws[a-zA-Z-]*:bedrock-agentcore:::evaluator/(Builtin|ThirdParty)\.[a-zA-Z0-9._-]+$`,
//! `smithy_query shape=EvaluatorArn`). The MEMBERSHIP is the `Builtin.<name>` family the
//! AgentCore models document as the evaluators the service itself ships — the names
//! `EvaluatorId`'s first pattern alternative is for, of which the models' own examples name
//! `Helpfulness` and `Correctness` — with the level each evaluates at and a one-sentence
//! description per entry, in the form the recorded catalog words one.
//!
//! A DESCRIPTION IS THE SERVICE'S OWN TEXT, not a paraphrase of it: the catalog is
//! service-owned reference data that no account's request changes, so an entry whose
//! published wording the behavioural recordings disclose carries that wording verbatim —
//! every such entry is marked below with the recording it is read off. An entry whose
//! published wording no recording discloses carries a one-sentence description in the same
//! form, which is this emulator's statement of that entry, as is the level each entry
//! evaluates at.
//!
//! IN WHAT ORDER. The catalog is a published SEQUENCE: the service declares the order its
//! entries are reported in, and the listing reports and resumes through that order rather
//! than re-deriving one from the ids — so a caller that takes the first entry, slices the
//! first few or diffs two pages is served the same positions this service publishes.

use super::*;

use crate::ops::types::EvaluatorSummary;

/// The `EvaluatorType` an evaluator the service provides carries: "`Builtin` – An Amazon Web
/// Services-managed global evaluator" (`smithy_query doc shape=GetEvaluatorResponse
/// member=evaluatorType`).
pub const EVALUATOR_TYPE_BUILTIN: &str = "Builtin";

/// The `Provider` a builtin evaluator carries: its logic is Amazon Web Services' own
/// (`smithy_query shape=Provider`, whose members are `AWS | DeepEval | AutoEval | Custom`).
pub const EVALUATOR_PROVIDER_AWS: &str = "AWS";

/// `EvaluatorLevel`'s members, the scope an evaluator evaluates at: one tool call, one trace
/// (a single agent interaction), or a whole session (`smithy_query shape=EvaluatorLevel`).
const EVALUATOR_LEVEL_TOOL_CALL: &str = "TOOL_CALL";
const EVALUATOR_LEVEL_TRACE: &str = "TRACE";
const EVALUATOR_LEVEL_SESSION: &str = "SESSION";

/// When the service published its builtin catalog, and when it last revised it, as seconds
/// since the epoch.
///
/// FIXED instants and never a clock read: no call creates these evaluators, so their
/// `createdAt` and `updatedAt` are not per-run values — two reads of the catalog, in one
/// process or in two, report the same instants, and EVERY entry reports these two, because
/// the catalog was published as a whole and revised as a whole. The catalog is service-owned
/// reference data that is identical in every account, so the instants themselves are part of
/// this service's fixture rather than of any account's state: they are the ones the
/// behavioural recording this catalog was implemented against reports on every entry alike,
/// the model stating none. They are DISTINCT — a published catalog that has since been
/// revised reports its revision later than its publication — so a client that asserts an
/// entry has been updated since it was created reads what the service reports.
const BUILTIN_EVALUATOR_PUBLISHED_AT_EPOCH_SECONDS: u64 = 1_764_633_600;
const BUILTIN_EVALUATOR_UPDATED_AT_EPOCH_SECONDS: u64 = 1_790_812_800;

/// One evaluator the service provides: the name after
/// [`BUILTIN_EVALUATOR_ID_PREFIX`](super::evaluators::BUILTIN_EVALUATOR_ID_PREFIX), the scope
/// it evaluates at, and what it measures.
#[derive(Debug, Clone, Copy)]
struct BuiltinEvaluator {
    /// The token after the prefix; the id, the name and the ARN's resource are all built
    /// from it, so one entry cannot name itself two ways.
    name: &'static str,
    /// The `EvaluatorLevel` this evaluator evaluates at.
    level: &'static str,
    /// The one-sentence description the catalog publishes for it, inside
    /// `EvaluatorDescription`'s `@length(1, 200)`.
    description: &'static str,
}

/// The catalog itself, in the order the service DECLARES it — which is the order a page of
/// the listing reports and resumes through, and which is not ascending `evaluatorId` order.
///
/// The leading entries are the catalog order the behavioural recordings this catalog is
/// implemented against report (`Correctness`, `Faithfulness`, `Helpfulness`,
/// `ResponseRelevance`, `Conciseness`, `Coherence`, `InstructionFollowing`, …): each of those
/// entries carries the published `Builtin.<Name>` token at the position the service publishes
/// it at, and the published description sentence for it, and is marked below with that fact.
/// The entries after them
/// continue the grouping that order shows — the response-quality metrics together, then the
/// metrics about what the agent DID — which is this emulator's statement of the rest of the
/// sequence, as the model declares no order and no membership at all
/// (`smithy_query(query="operation",operation="ListEvaluators")` documents only that both the
/// service's own and the account's evaluators are listed, and
/// `smithy_query(query="shape",shape="EvaluatorId")` only the `Builtin.<name>` form of their
/// ids).
///
/// Response-quality metrics evaluate ONE agent interaction, so they publish at `TRACE`; an
/// evaluator about a tool call publishes at `TOOL_CALL`, and one about what the agent did
/// over a whole conversation — whether it reached the goal, which tools it walked through —
/// publishes at `SESSION`.
const BUILTIN_EVALUATORS: [BuiltinEvaluator; 14] = [
    BuiltinEvaluator {
        name: "Correctness",
        level: EVALUATOR_LEVEL_TRACE,
        // The published text of this entry, as the recorded catalog words it.
        description: "Response Quality Metric. Evaluates whether the information in the agent's \
                      response is factually accurate",
    },
    BuiltinEvaluator {
        name: "Faithfulness",
        level: EVALUATOR_LEVEL_TRACE,
        // The published text of this entry, as the recorded catalog words it.
        description: "Response Quality Metric. Evaluates whether information in the response \
                      is supported by provided context/sources",
    },
    BuiltinEvaluator {
        name: "Helpfulness",
        level: EVALUATOR_LEVEL_TRACE,
        // The published text of this entry, as the recorded catalog words it.
        description: "Response Quality Metric. Evaluates from user's perspective how useful \
                      and valuable the agent's response is",
    },
    BuiltinEvaluator {
        name: "ResponseRelevance",
        level: EVALUATOR_LEVEL_TRACE,
        // The published text of this entry, as the recorded catalog words it.
        description: "Response Quality Metric. Evaluates whether the response appropriately \
                      addresses the user's query",
    },
    BuiltinEvaluator {
        name: "Conciseness",
        level: EVALUATOR_LEVEL_TRACE,
        // The published entry at this position, id and text, as the recorded catalog words it.
        description: "Response Quality Metric. Evaluates whether the response is appropriately \
                      brief without missing key information",
    },
    BuiltinEvaluator {
        name: "Coherence",
        level: EVALUATOR_LEVEL_TRACE,
        // The published entry at this position, id and text, as the recorded catalog words it.
        description: "Response Quality Metric. Evaluates whether the response is logically \
                      structured and coherent",
    },
    BuiltinEvaluator {
        name: "InstructionFollowing",
        level: EVALUATOR_LEVEL_TRACE,
        // The published entry at this position, id and text, as the recorded catalog words it.
        description: "Response Quality Metric. Measures how well the agent follows the provided \
                      system instructions",
    },
    BuiltinEvaluator {
        name: "Relevance",
        level: EVALUATOR_LEVEL_TRACE,
        description: "Response Quality Metric. Evaluates whether the agent's response stays on \
                      the subject of the conversation",
    },
    BuiltinEvaluator {
        name: "Completeness",
        level: EVALUATOR_LEVEL_TRACE,
        description: "Response Quality Metric. Evaluates whether the agent's response covers \
                      everything the request asked for",
    },
    BuiltinEvaluator {
        name: "Groundedness",
        level: EVALUATOR_LEVEL_TRACE,
        description: "Response Quality Metric. Evaluates whether the claims in the agent's \
                      response are grounded in the records it retrieved",
    },
    BuiltinEvaluator {
        name: "ToolUse",
        level: EVALUATOR_LEVEL_TOOL_CALL,
        description: "Agent Behavior Metric. Evaluates whether the agent selected the right tool \
                      and called it with the right parameters",
    },
    BuiltinEvaluator {
        name: "Goal.Accuracy",
        level: EVALUATOR_LEVEL_SESSION,
        description: "Agent Behavior Metric. Evaluates whether the agent reached the goal the \
                      session set out to reach",
    },
    BuiltinEvaluator {
        // Published: a recorded batch evaluation of the AgentCore data plane runs this id,
        // so the catalog a client discovers it through offers it.
        name: "GoalSuccessRate",
        level: EVALUATOR_LEVEL_SESSION,
        description: "Agent Behavior Metric. Evaluates how often the agent reached the goal \
                      across the sessions it was measured over",
    },
    BuiltinEvaluator {
        // Published for the same reason as the entry above it.
        name: "TrajectoryExactOrderMatch",
        level: EVALUATOR_LEVEL_SESSION,
        description: "Agent Behavior Metric. Evaluates whether the agent called exactly the \
                      expected tools in exactly the expected order",
    },
];

/// The `evaluatorId` — and `evaluatorName`, which is the same token — of one builtin
/// evaluator.
fn builtin_evaluator_id(name: &str) -> String {
    format!("{BUILTIN_EVALUATOR_ID_PREFIX}{name}")
}

/// `arn:aws:bedrock-agentcore:::evaluator/Builtin.<Name>` — the account-less, region-less
/// form `EvaluatorArn` admits for the evaluators the service itself provides.
///
/// Built here rather than through the shared ARN helper: that helper stamps the request's
/// region and this emulator's account id into the ARN, and this family of ARNs carries
/// NEITHER — a builtin evaluator is one global resource, not one per account.
pub fn builtin_evaluator_arn(evaluator_id: &str) -> String {
    format!("arn:aws:{ARN_SERVICE}:::evaluator/{evaluator_id}")
}

/// The two sections of the listing, in the order it reports them: the evaluators the SERVICE
/// publishes, in the order it declares them ([`BUILTIN_EVALUATORS`]), and then the ones this
/// account created, in ascending `evaluatorId`.
///
/// The marker leads the order key of every entry of its section, so one ascending key order
/// over the merged set IS the reported order and a page resumes strictly after the key it
/// ended on, whatever happened to the entry in between.
const SECTION_PUBLISHED: &str = "0";
const SECTION_ACCOUNT_OWNED: &str = "1";

/// How wide the position an order key of the published section carries is written, so the
/// keys of that section compare in declared order rather than in digit order (`10` after `9`,
/// not after `1`). The catalog is a fixed, small sequence, so four digits are far more than
/// it can need.
const PUBLISHED_POSITION_WIDTH: usize = 4;

/// The order key of one entry of the PUBLISHED section: its position in the declared catalog
/// order, with the id after it so one key names one entry.
fn published_order_key(position: usize, evaluator_id: &str) -> String {
    format!("{SECTION_PUBLISHED}/{position:0PUBLISHED_POSITION_WIDTH$}/{evaluator_id}")
}

/// The order key of one entry of the ACCOUNT-OWNED section: its `evaluatorId`, which orders
/// that section ascending and sorts after every published entry.
pub fn account_evaluator_order_key(evaluator_id: &str) -> String {
    format!("{SECTION_ACCOUNT_OWNED}/{evaluator_id}")
}

/// The published catalog as the listing reports it, keyed by the order key the listing walks
/// and resumes by — NOT by `evaluatorId`, which would re-sort the published sequence.
///
/// Every entry is `ACTIVE` and locked for modification: these evaluators are the service's,
/// so no account's request changes one — which is what `lockedForModification` reports of
/// them, and what `UpdateEvaluator` and `DeleteEvaluator` already refuse. Every entry also
/// carries the catalog's own two instants, because the catalog was published as a whole and
/// revised as a whole rather than an entry at a time.
pub fn builtin_evaluator_summaries() -> BTreeMap<String, EvaluatorSummary> {
    let published = timestamp(
        SystemTime::UNIX_EPOCH + Duration::from_secs(BUILTIN_EVALUATOR_PUBLISHED_AT_EPOCH_SECONDS),
    );
    let revised = timestamp(
        SystemTime::UNIX_EPOCH + Duration::from_secs(BUILTIN_EVALUATOR_UPDATED_AT_EPOCH_SECONDS),
    );
    BUILTIN_EVALUATORS
        .iter()
        .enumerate()
        .map(|(position, builtin)| {
            let evaluator_id = builtin_evaluator_id(builtin.name);
            let order_key = published_order_key(position, &evaluator_id);
            let summary = EvaluatorSummary {
                evaluator_arn: builtin_evaluator_arn(&evaluator_id),
                evaluator_id: evaluator_id.clone(),
                evaluator_name: evaluator_id.clone(),
                description: Some(builtin.description.to_string()),
                evaluator_type: EVALUATOR_TYPE_BUILTIN.to_string(),
                provider: Some(EVALUATOR_PROVIDER_AWS.to_string()),
                level: Some(builtin.level.to_string()),
                status: EVALUATOR_STATUS_ACTIVE.to_string(),
                created_at: published,
                updated_at: revised,
                locked_for_modification: Some(true),
                // No customer managed key encrypts an evaluator the service owns: the member
                // "is only present for evaluators encrypted with a customer managed key"
                // (`smithy_query shape=EvaluatorSummary`).
                kms_key_arn: None,
            };
            (order_key, summary)
        })
        .collect()
}

impl ComAmazonawsBedrockagentcorecontrolAmazonbedrockagentcorecontrolState {
    /// Every evaluator this endpoint reports, keyed by the ORDER KEY the listing walks and
    /// resumes by: the service's own catalog, in the order the service declares it, and then
    /// the evaluators THIS account created, in ascending `evaluatorId`.
    ///
    /// One keyed, ordered collection, so the listing pages over the whole set by one cursor
    /// rather than walking two: a page boundary can fall anywhere in it and the next page
    /// resumes strictly after the key the last one ended on. The key is the reported ORDER
    /// and not the id, so the published sequence reaches the wire as published instead of
    /// re-sorted. Each account-owned entry is summarised off the same record a read of it
    /// answers from, status and modification lock included, so a listing and a read cannot
    /// disagree about one evaluator.
    ///
    /// The collection it builds is bounded whatever the caller did: the published catalog is
    /// fixed, and the account's own evaluators are capped at [`MAX_EVALUATORS`] by the create
    /// that fills them.
    pub fn evaluator_catalog(&self, now: SystemTime) -> BTreeMap<String, EvaluatorSummary> {
        let mut catalog = builtin_evaluator_summaries();
        for (evaluator_id, record) in &self.evaluators {
            catalog.insert(
                account_evaluator_order_key(evaluator_id),
                record.summary(now, self.evaluator_locked_for_modification(evaluator_id)),
            );
        }
        catalog
    }
}
