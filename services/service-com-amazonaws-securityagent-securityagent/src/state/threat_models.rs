// SPDX-License-Identifier: CC0-1.0

//! The THREAT MODELS an agent space holds: "a threat model configuration that defines the
//! parameters for automated threat analysis, including target assets and logging
//! configuration" (source: the `ThreatModel` shape doc).
//!
//! One concern, one module: the record `CreateThreatModel` writes, the projection every
//! threat model response is answered from, the form the id takes, how many an agent space
//! may hold, and the rules a request writing one must satisfy. Every operation of a threat
//! model — the create, the batch read, and the update, listing and delete paths
//! implemented after them — reads and writes THIS record, so none of them keeps a second
//! copy of a threat model.
//!
//! A threat model is a configuration rather than a job: it carries no status member in the
//! model and nothing about it is owed by the clock, so a read of one reports exactly what
//! the last write left.

use std::time::SystemTime;

use crate::ops::types::{
    Assets, CloudWatchLog, DocumentInfo, DocumentLocation, ReportDestination, ReportedAssets,
    ThreatModel, ThreatModelSummary,
};

use super::{assets_entry_violation, timestamp, AgentSpaceRecord};

/// The prefix every `threatModelId` this service hands out carries.
///
/// CHOSEN, not recorded: `CreateThreatModelOutput$threatModelId` targets the prelude
/// `String` and carries neither a `@pattern` nor a `@length`, so nothing pins a form. What
/// is chosen is the FORM every resource class of this service already hands its
/// identifiers out in (see [`super::AGENT_SPACE_ID_PREFIX`],
/// [`super::CODE_REVIEW_ID_PREFIX`], [`super::PENTEST_ID_PREFIX`]) — a short lowercase
/// class abbreviation, a hyphen, then a body freshly generated for that one resource — so
/// a client can tell a threat model's id from the id of the space that holds it.
pub const THREAT_MODEL_ID_PREFIX: &str = "tm-";

/// The most threat models ONE agent space holds before `CreateThreatModel` answers the
/// service's `ServiceQuotaExceededException`.
///
/// CHOSEN, not cited, for the same reason as [`super::MAX_PENTESTS_PER_AGENT_SPACE`]: the
/// real service's threat model quota is not in the model. Every threat model is a stored
/// record holding the assets and scoped documents it was configured with, so this bounds
/// what one agent space can accumulate; it is set far above any plausible client's threat
/// model count, so normal use never meets it.
pub const MAX_THREAT_MODELS_PER_AGENT_SPACE: usize = 100;

/// The most entries ONE list a request writes onto a threat model may carry: each of the
/// asset lists and the scoped documents.
///
/// CHOSEN, not cited, for the reason [`super::MAX_CODE_REVIEW_ASSET_ENTRIES`] states:
/// neither the `Assets` lists nor `DocumentList` carries a `@length` in the model, so the
/// boundary validator passes a list of any size, and every entry is kept on the stored
/// record and reported on each later read.
pub const MAX_THREAT_MODEL_LIST_ENTRIES: usize = 100;

/// The most characters the TITLE of a threat model may carry; see
/// [`threat_model_title_violation`] for the whole rule and where it comes from.
pub const MAX_THREAT_MODEL_TITLE_LENGTH: usize = 100;

/// The sentence a refusal of a title the service's title rule rejects states; see
/// [`threat_model_title_violation`] for when it is stated.
///
/// RECORDED, not modelled: `CreateThreatModelInput$title` targets the prelude `String` and
/// carries neither a `@pattern` nor a `@length`
/// (`smithy_query(query="shape",shape="CreateThreatModelInput")`), so the boundary
/// validator admits any string and the rule is recorded behaviour only. The recorded 400
/// `ValidationException` for a title outside the rule states this sentence, which is wholly
/// fixed text: it STATES the rule rather than quoting the title, the member name or the
/// ceiling back, so two requests whose titles break it differently are refused with the one
/// sentence.
pub const THREAT_MODEL_TITLE_INVALID: &str =
    "Title must start with a letter or number and can only contain letters, numbers, \
     hyphens, underscores, and forward slashes. Maximum 100 characters allowed.";

/// The violation the `title` of a threat model fails, or `None` when the title is one the
/// service accepts.
///
/// The rule, as [`THREAT_MODEL_TITLE_INVALID`] states it: the title begins with a letter or
/// a digit, carries only letters, digits, hyphens, underscores and forward slashes, and is
/// at most [`MAX_THREAT_MODEL_TITLE_LENGTH`] characters long. So a title with a space, a
/// dot, a colon or any other punctuation, one that opens with a hyphen, an underscore or a
/// slash, and one past the ceiling are all outside it, while a path-like title such as one
/// naming a component under a team is inside it.
///
/// Stated here once, so every operation that writes the title of a threat model enforces
/// the one rule and answers the one sentence.
pub fn threat_model_title_violation(title: &str) -> Option<&'static str> {
    let opens_with_letter_or_number = title
        .chars()
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric());
    let carries_only_accepted_characters = title
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '/'));
    let within_ceiling = title.chars().count() <= MAX_THREAT_MODEL_TITLE_LENGTH;
    (!(opens_with_letter_or_number && carries_only_accepted_characters && within_ceiling))
        .then_some(THREAT_MODEL_TITLE_INVALID)
}

/// The sentence a refusal of a threat model the named agent space does not hold states.
///
/// RECORDED, not modelled: the model declares no error for a `threatModelId` that resolves
/// to nothing, and the recorded 404 for one states this sentence — wholly fixed text
/// naming the resource class, carrying nothing the caller sent. Stated here once, so every
/// operation that fails to resolve a threat model answers the same sentence.
pub const THREAT_MODEL_NOT_FOUND: &str = "Threat model not found";

/// The member path and the violation the `assets` of a threat model fail, or `None` when
/// every list it names is one the service can store.
///
/// The walk itself is the service's one `Assets` check ([`assets_entry_violation`]), so a
/// code review, a pentest and a threat model cannot disagree about which member of the
/// shape was at fault, only about the ceiling each applies.
pub fn threat_model_assets_violation(assets: &Assets) -> Option<(String, String)> {
    assets_entry_violation(assets, MAX_THREAT_MODEL_LIST_ENTRIES)
}

/// The violation the `scopeDocs` of a threat model fail, or `None` when the list is one
/// the service can store — the same ceiling the asset lists carry, for the same reason.
pub fn scope_docs_violation(scope_docs: &[DocumentInfo]) -> Option<String> {
    (scope_docs.len() > MAX_THREAT_MODEL_LIST_ENTRIES).then(|| {
        format!("member must have at most {MAX_THREAT_MODEL_LIST_ENTRIES} items")
    })
}

/// Whether `assets` names an input the threat model analysis READS: a source code
/// repository or an integrated repository.
///
/// `Assets` is a bag of seven lists shared with the pentest configuration
/// (`smithy_query(query="shape",shape="Assets")`), and only two of them name material a
/// threat model is analysed over: `sourceCode`, "the list of source code repositories to
/// analyze", and `integratedRepositories`, "the list of integrated repositories". The
/// other five — endpoints, actors, documents, trusted CA certificates and client
/// certificates — configure how a target is reached or who acts against it, so naming only
/// those still configures nothing to analyse (see [`threat_model_inputs_violation`]).
pub fn assets_name_analysable_inputs(assets: &Assets) -> bool {
    let analysable = [
        assets.source_code.as_ref().map_or(0, Vec::len),
        assets.integrated_repositories.as_ref().map_or(0, Vec::len),
    ];
    analysable.iter().any(|entries| *entries > 0)
}

/// The violation a threat model that would name nothing to analyse fails, or `None` when
/// the configuration names at least one of the three inputs the analysis reads.
///
/// A threat model "defines the parameters for automated threat analysis" (source: the
/// `CreateThreatModel` operation doc) over the documents and the code it is pointed at:
/// the scoped documents ("The scoped documents for the agent to focus on during threat
/// modeling", source: `CreateThreatModelInput$scopeDocs`) and, of the asset bag, the
/// source code repositories and the integrated repositories (see
/// [`assets_name_analysable_inputs`]). A request naming none of those three paths has
/// nothing to analyse and is refused rather than stored, with the sentence that states
/// exactly those three paths. Stated here once, so every operation that writes the inputs
/// of a threat model enforces the one rule and answers the one sentence.
pub fn threat_model_inputs_violation(
    assets: &Assets,
    scope_docs: &[DocumentInfo],
) -> Option<&'static str> {
    (!assets_name_analysable_inputs(assets) && scope_docs.is_empty())
        .then_some(THREAT_MODEL_INPUTS_REQUIRED)
}

/// The sentence a refusal of a threat model naming nothing to analyse states; see
/// [`threat_model_inputs_violation`] for when it is stated.
///
/// RECORDED, not modelled: the model declares no error for a configuration naming nothing
/// to analyse, and the recorded 400 `ValidationException` for one states this sentence —
/// wholly fixed text naming the three request paths that satisfy the rule, by the member
/// PATHS the service's own shapes give them (`assets` is a bag of lists, so the two of its
/// members that count are named under it), and carrying nothing the caller sent. So two
/// requests that name no input are refused with one sentence, whichever members they left
/// out.
pub const THREAT_MODEL_INPUTS_REQUIRED: &str =
    "At least one of scopeDocs, assets.sourceCode, or assets.integratedRepositories \
     must be provided";

/// The sentence a refusal of a `serviceRole` the agent space does not associate with
/// itself states: fixed text naming the list the role is not in, with the role the request
/// sent as its only variable part.
///
/// RECORDED, not modelled: the model constrains `serviceRole` only as a string, and the
/// recorded refusal of a role the space does not list states this sentence — the service's
/// own name for an agent space (an agent instance) included. Stated here once, so every
/// operation that writes the role a threat model runs as answers the same sentence.
pub fn service_role_not_listed(service_role: &str) -> String {
    format!("Service role '{service_role}' not found in agent instance IAM roles")
}

/// Whether the agent space `space` associates the IAM role `service_role` with itself,
/// i.e. whether that role is one the service may assume for work in that space.
///
/// MODELLED: an agent space carries "the IAM roles associated with the agent space" under
/// `AWSResources$iamRoles`, whose member targets the very `ServiceRole` shape a threat
/// model's `serviceRole` targets ("ARN of an IAM role that the service can assume to
/// access customer resources", sources:
/// `smithy_query(query="shape",shape="AWSResources,IamRoles,ServiceRole")`), so the roles
/// a space lists are the roles its work may run as.
pub fn agent_space_lists_role(space: &AgentSpaceRecord, service_role: &str) -> bool {
    space
        .aws_resources
        .iam_roles
        .iter()
        .any(|role| role == service_role)
}

/// The CloudWatch Logs configuration a threat model logs under when the request that
/// wrote it named none: the service's own log group for that threat model.
///
/// RECORDED, not modelled: `logConfig` is optional on the create and the model says
/// nothing about a default, but the recorded create answers a `logConfig` even when the
/// request carries none, so the service assigns the destination it will write that threat
/// model's logs to. The group names the agent space that holds the threat model (by the
/// NAME that space was created under) and then the threat model's own id, under the prefix
/// AWS vends a service's own log groups with, so each threat model has its own destination
/// and the name is read back out of stored state rather than out of the request.
pub fn default_log_config(agent_space_name: &str, threat_model_id: &str) -> CloudWatchLog {
    CloudWatchLog {
        log_group: Some(format!(
            "{THREAT_MODEL_LOG_GROUP_PREFIX}{agent_space_name}/{threat_model_id}"
        )),
        log_stream: None,
    }
}

/// The prefix the log group of [`default_log_config`] carries, the form AWS vends a
/// service's own log groups under (`/aws/<service>/<resource>`).
pub const THREAT_MODEL_LOG_GROUP_PREFIX: &str = "/aws/securityagent/";

/// One document as a RESPONSE reports it: the descriptor the request supplied, plus where
/// the document LIVES when it names an S3 object — the bucket and the key that location's
/// URI names.
///
/// RECORDED, not modelled: `DocumentInfo` declares neither `purpose` nor `location` in this
/// model copy (`smithy_query(query="shape",shape="DocumentInfo")` lists `s3Location`,
/// `artifactId` and `integratedDocument` alone), and the recorded read of a threat model and
/// of its jobs carries a `location` of a bucket and a key beside the members the request
/// supplied, both of them the values the supplied URI names — so the member is the stored
/// location RESOLVED rather than a second value the caller sent. A document that names no S3
/// object (an artifact of the agent space, a document of an integrated provider) lives
/// nowhere this service can name a bucket and a key for, so it carries no location at all.
///
/// The URI is read through the tree's ONE `s3://` reader
/// ([`::service_common::s3_uri::object_address`]), so no second interpretation of an S3
/// address is written here.
pub fn resolved_document(document: &DocumentInfo) -> DocumentInfo {
    let mut resolved = document.clone();
    if resolved.location.is_none() {
        resolved.location = document
            .s3_location
            .as_deref()
            .and_then(::service_common::s3_uri::object_address)
            .map(|(bucket, key)| DocumentLocation {
                bucket: Some(bucket),
                key: Some(key),
            });
    }
    resolved
}

/// Every document of a stored list, each as [`resolved_document`] reports it; a list the
/// record does not hold is an empty one, because a read reports the collections of a record
/// present rather than absent.
pub fn resolved_documents(documents: Option<&Vec<DocumentInfo>>) -> Vec<DocumentInfo> {
    documents
        .map(|documents| documents.iter().map(resolved_document).collect())
        .unwrap_or_default()
}

/// The `purpose` a SCOPED document carries when the request that supplied it named none.
///
/// RECORDED, not modelled: `purpose` is not a member of `DocumentInfo` in this model copy
/// (see [`resolved_document`]), and the recorded read of a threat model and of its jobs
/// carries one on EVERY scoped document — this fixed string where the request that wrote the
/// document named no purpose of its own. Wholly fixed text: it carries nothing of the
/// request, so every document the caller gave no purpose for reports the same value.
pub const SCOPE_DOCUMENT_PURPOSE_DEFAULT: &str = "TEMP_DEFAULT_VALUE";

/// One SCOPED document as a response reports it: [`resolved_document`], plus the purpose the
/// service fills in for a document the request gave none ([`SCOPE_DOCUMENT_PURPOSE_DEFAULT`]).
///
/// A scoped document says what the agent is to focus on ("The scoped documents for the agent
/// to focus on during threat modeling", source: `CreateThreatModelInput$scopeDocs`), so the
/// service states what each one is there for whether or not the caller did. The documents of
/// the asset bag are NOT given one: the recorded wire fills a purpose on the scoped
/// documents alone, so an `assets.documents` entry reports the descriptor it arrived under
/// and nothing more.
pub fn scoped_document(document: &DocumentInfo) -> DocumentInfo {
    let mut reported = resolved_document(document);
    if reported
        .purpose
        .as_ref()
        .is_none_or(|purpose| purpose.is_empty())
    {
        reported.purpose = Some(SCOPE_DOCUMENT_PURPOSE_DEFAULT.to_string());
    }
    reported
}

/// Every scoped document of a stored list, each as [`scoped_document`] reports it; a list
/// the record does not hold is an empty one, for the reason [`resolved_documents`] gives.
pub fn scoped_documents(documents: Option<&Vec<DocumentInfo>>) -> Vec<DocumentInfo> {
    documents
        .map(|documents| documents.iter().map(scoped_document).collect())
        .unwrap_or_default()
}

/// The stored asset bag as a RESPONSE reports it: every list the shape declares PRESENT —
/// empty where the configuration named no entry of it — with the documents resolved to where
/// they live. See [`ReportedAssets`] for why a response projects onto a structure of its own.
pub fn reported_assets(assets: &Assets) -> ReportedAssets {
    ReportedAssets {
        endpoints: assets.endpoints.clone().unwrap_or_default(),
        actors: assets.actors.clone().unwrap_or_default(),
        documents: resolved_documents(assets.documents.as_ref()),
        source_code: assets.source_code.clone().unwrap_or_default(),
        integrated_repositories: assets.integrated_repositories.clone().unwrap_or_default(),
        trusted_ca_certificates: assets.trusted_ca_certificates.clone().unwrap_or_default(),
        client_certificates: assets.client_certificates.clone().unwrap_or_default(),
        // RECORDED, not modelled, and not a projection of anything stored: no member of this
        // model copy carries an entry for either list (see [`ReportedAssets`]), so a record
        // can hold none and the recorded wire renders both as empty arrays. They are listed
        // here, rather than left off the structure, so a client iterates the member the
        // recorded answer carries; the moment the model declares them, they project off the
        // record like the seven above.
        exclude_paths: Vec::new(),
        allowed_domains: Vec::new(),
    }
}

/// The sentence a refusal of a write that supplies documents with no service role beside
/// them states; see [`documents_require_service_role`] for when it is stated.
///
/// RECORDED, not modelled: `UpdateThreatModel` declares no error of its own
/// (`smithy_query(query="operation",operation="UpdateThreatModel")`), and the recorded 400
/// for an update whose assets carry documents while the request names no service role states
/// this sentence — wholly fixed text stating the rule, carrying no member name, no id and no
/// value the caller sent.
pub const SERVICE_ROLE_REQUIRED_FOR_DOCUMENTS: &str =
    "Service role is required when documents are provided";

/// The violation a write that supplies documents while naming no service role fails, or
/// `None` when the request is one the service accepts.
///
/// The agent reads a customer's documents by assuming the role the request names ("ARN of an
/// IAM role that the service can assume to access customer resources", source: the
/// `ServiceRole` shape), so a request that points it at documents names the role it reads
/// them under in the SAME call. DOCUMENTS are the two lists of `DocumentInfo` a write of a
/// threat model carries — the asset bag's `documents`, "the list of documents that provide
/// context", and `scopeDocs`, "the scoped documents for the agent to focus on"
/// (`smithy_query(query="shape",shape="Assets,DocumentInfo")`) — so either of them supplied
/// without a role is refused.
///
/// That is what `CreateThreatModel` enforces by declaring `serviceRole` `@required` beside
/// both lists (`smithy_query(query="operation",operation="CreateThreatModel")`), and a write
/// whose `serviceRole` is optional — the update of a threat model — is held to the same
/// requirement. The role already stored on the record does not answer for it: it is the
/// request that supplies the documents, so it is the request that names the role they are
/// read under.
///
/// Stated here once, so every operation that writes the documents of a threat model enforces
/// the one rule and answers the one sentence.
pub fn documents_require_service_role(
    assets: Option<&Assets>,
    scope_docs: Option<&[DocumentInfo]>,
    service_role: Option<&str>,
) -> Option<&'static str> {
    let supplies_documents = assets
        .and_then(|assets| assets.documents.as_deref())
        .is_some_and(|documents| !documents.is_empty())
        || scope_docs.is_some_and(|documents| !documents.is_empty());
    let names_role = service_role.is_some_and(|role| !role.trim().is_empty());
    (supplies_documents && !names_role).then_some(SERVICE_ROLE_REQUIRED_FOR_DOCUMENTS)
}

/// One stored threat model: the configuration `CreateThreatModel` wrote, carrying the
/// members the caller supplied plus the identity and the timestamps the service mints.
///
/// A threat model belongs to exactly ONE agent space — every operation that names a threat
/// model names the space beside it — so the owning id is part of the record and a read
/// resolves the PAIR rather than the threat model id alone.
///
/// The modelled shapes are stored as they arrived rather than flattened into local
/// mirrors, so a read projects the stored record and never reconstructs one from request
/// text.
#[derive(Debug, Clone)]
pub struct ThreatModelRecord {
    pub threat_model_id: String,
    /// The agent space the threat model was created in.
    pub agent_space_id: String,
    pub title: String,
    pub description: Option<String>,
    pub assets: Assets,
    pub scope_docs: Option<Vec<DocumentInfo>>,
    pub service_role: Option<String>,
    pub log_config: Option<CloudWatchLog>,
    pub report_destination: Option<ReportDestination>,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
}

impl ThreatModelRecord {
    /// This threat model projected onto the [`ThreatModel`] shape every threat model
    /// response carries: the stored record's own fields, never request input.
    ///
    /// The create echo and the batch read are answered through THIS one projection, so
    /// what a create tells its caller is what a later read of the store reports, member
    /// for member.
    pub fn modelled(&self) -> ThreatModel {
        ThreatModel {
            threat_model_id: self.threat_model_id.clone(),
            agent_space_id: self.agent_space_id.clone(),
            title: self.title.clone(),
            description: self.description.clone(),
            // The asset bag as a response reports it: every list present, the documents
            // resolved to where they live (see [`reported_assets`]).
            assets: reported_assets(&self.assets),
            // The scoped documents as a response reports them: each one resolved to where it
            // lives and carrying what it is there for (see [`scoped_document`]).
            scope_docs: Some(scoped_documents(self.scope_docs.as_ref())),
            service_role: self.service_role.clone(),
            log_config: self.log_config.clone(),
            report_destination: self.report_destination.clone(),
            created_at: Some(timestamp(self.created_at)),
            updated_at: Some(timestamp(self.updated_at)),
            // The account every resource of this emulator belongs to, as every other record
            // of this service reports its owner (compare `super::AgentSpaceRecord::modelled`).
            owner_id: ::engine::emulator_account_id().to_string(),
            // The agent INSTANCE backing the threat model's agent space is that space: the
            // service's own name for an agent space is an agent instance — its ARN's resource
            // type is `agent-instance/<agentSpaceId>` (see `super::agent_space_arn`) and
            // `BatchGetAgentSpaces` answers the same records under `agentInstances` with `id`
            // equal to `agentSpaceId` — so the instance's id is the space's id, exactly as a
            // job of this threat model reports it
            // (`super::ThreatModelJobRecord::modelled`).
            agent_instance_id: self.agent_space_id.clone(),
        }
    }

    /// This threat model projected onto the [`ThreatModelSummary`] shape a listing of an
    /// agent space's threat models carries: the five members that shape declares
    /// (`smithy_query(query="shape",shape="ThreatModelSummary")`), every one of them read
    /// off the stored record.
    ///
    /// A summary is the SAME record [`Self::modelled`] projects, narrowed to the members
    /// the summary shape declares, so a listing and a batch read of one threat model can
    /// never disagree about its id, the space that holds it, its title or its timestamps.
    pub fn summary(&self) -> ThreatModelSummary {
        let modelled = self.modelled();
        ThreatModelSummary {
            threat_model_id: modelled.threat_model_id,
            agent_space_id: modelled.agent_space_id,
            title: modelled.title,
            created_at: modelled.created_at,
            updated_at: modelled.updated_at,
        }
    }
}
