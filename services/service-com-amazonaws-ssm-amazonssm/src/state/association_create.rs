// SPDX-License-Identifier: CC0-1.0

//! What creating ONE State Manager association resolves, refuses and persists.
//!
//! Two operations create an association — one at a time (`CreateAssociation`) and in a
//! batch (`CreateAssociationBatch`, whose `Entries` are "one or more associations") — and
//! they create the same thing: the document is resolved against the store, the version it
//! names is selected from that document, the parameter values are held to the ones that
//! version declares, the schedule has to name a schedule, the output location has to name a
//! bucket the object store holds, `Targets` and `TargetMaps` cannot both be named, the
//! document has to run on the platform every managed node the call NAMED registered, a node
//! already carrying the document's association carries it once, and the Region's association
//! limit still holds. That reading lives HERE once, so the batch creates exactly what the
//! single create does.
//!
//! What differs between the two operations is only how a refusal is REPORTED: a single
//! create answers the modelled error, while a batch admits every entry before it creates the
//! first one and answers an entry the REQUEST is at fault for as the operation's own modelled
//! error, leaving `Failed` ("Information about the associations that failed") for an entry
//! that could not be created because of what the store already HOLDS — an association that is
//! already there, or a limit the entries before it reached.
//! [`AssociationCreateRejection`] is that shared refusal, with the description each
//! operation renders, and [`AssociationCreateRejection::refuses_the_whole_request`] is where
//! that line is drawn. The one refusal a batch does NOT reach through the create at all is an
//! unsupported platform: a document and a node that can never be associated is a fault of the
//! REQUEST, so the batch answers it before anything is admitted
//! ([`ComAmazonawsSsmAmazonssmState::unsupported_association_platform`]).

use std::collections::BTreeMap;
use std::time::SystemTime;

use crate::ops::types::{AssociationDescription, Target};

use super::associations::{
    AssociationRecord, AssociationVersionRecord, MAX_ASSOCIATIONS_PER_REGION,
    MAX_ASSOCIATIONS_TOTAL,
};
use super::ComAmazonawsSsmAmazonssmState;

/// The `FailedCreateAssociation$Fault` of an entry the REQUEST is at fault for — every
/// refusal below is a property of the entry rather than of the service. From the modelled
/// `Fault` enum (`crate::ops::types::FAULT_VALUES`).
pub const FAULT_CLIENT: &str = "Client";

/// The `FailedCreateAssociation$Fault` of an entry the SERVICE could not take — what is
/// left of that enum's two attributable values for a refusal that is no property of the
/// entry at all (`crate::ops::types::FAULT_VALUES`).
pub const FAULT_SERVER: &str = "Server";

/// How State Manager states that the document an association call named is not one this
/// endpoint holds.
///
/// `InvalidDocument` is "the specified SSM document doesn't exist" (its own documentation),
/// and the sentence the association operations answer with is fixed text FOLLOWED by the
/// name the request carried: `Document does not exist: <name>`. One function, so every call
/// that associates a document — a single create, an entry of a batch and an update — reports
/// a document it cannot resolve in the same words, with nothing but that name interpolated.
pub fn association_document_not_found(name: &str) -> String {
    format!("Document does not exist: {name}")
}

/// How this service states an output location that names no bucket, or names one the object
/// store does not hold.
/// `InvalidOutputLocation`'s own documentation is "The output location isn't valid or
/// doesn't exist.", and the error itself carries no message member, so this is the
/// description a batch reports for that entry.
pub const INVALID_OUTPUT_LOCATION: &str = "The output location isn't valid or doesn't exist.";

/// How an association write states a `DocumentVersion` the document holds no version of.
///
/// Fixed text around two facts — the version the call asked to pin the association to and the
/// version that document holds LAST — so the caller is handed the figure it needs to retry
/// rather than being told only that the one it sent was wrong. The sentence names no
/// document: which document was read is already settled by the `Name` the call carried.
///
/// One function, so every write that pins an association to a document version — a single
/// create, an entry of a batch and an update — reports a version the document does not hold in
/// the same words.
pub fn invalid_document_version(version: &str, latest: u64) -> String {
    format!("Document version: {version} is invalid, latest version is {latest}")
}

/// How an association write states a document that does not run on a managed node the write
/// NAMED.
///
/// Fixed text around the node the write named and the `PlatformType` that node registered
/// ([`super::commands::unsupported_node_platform`]) — the two facts the refusal is about: the
/// caller is told WHICH of the nodes it named the document cannot be applied to, and which
/// platform that node runs, so it can pick the document that platform takes.
pub fn unsupported_platform_type(instance_id: &str, platform: &str) -> String {
    format!("Cannot perform operation for instance id {instance_id} of platform type {platform}")
}

/// How this service states an association that is already there. `AssociationAlreadyExists`'s
/// own documentation is "The specified association already exists.", and it carries no
/// message member either.
pub const ASSOCIATION_ALREADY_EXISTS: &str = "The specified association already exists.";

/// How this service states the documented association limit:
/// `AssociationLimitExceeded`'s own documentation is "You can have at most 2,000 active
/// associations." ([`MAX_ASSOCIATIONS_PER_REGION`]), and it carries no message member.
pub const ASSOCIATION_LIMIT_EXCEEDED: &str = "You can have at most 2,000 active associations.";

/// How many entries ONE create of a batch of associations carries.
///
/// `CreateAssociationBatchRequestEntries` is modelled `len 1..` — a minimum with no
/// maximum — so nothing the model says bounds how many associations one call asks this
/// process to make. This is the emulator's own ceiling, and the documented limit is where
/// it sits: every entry asks for one association and a Region holds at most
/// [`MAX_ASSOCIATIONS_PER_REGION`] of them, so an entry past that many could not be
/// created whatever the store already held. A request carrying more is refused before
/// anything is read or created.
pub const MAX_BATCH_ENTRIES: usize = MAX_ASSOCIATIONS_PER_REGION;

/// How this service states a batch carrying more entries than it serves.
pub fn batch_entry_limit_exceeded() -> String {
    format!("A CreateAssociationBatch request carries at most {MAX_BATCH_ENTRIES} entries")
}

/// How many associations a create may still add, counted ONCE per request.
///
/// The association limit is a COUNT over the store, so counting it again for every entry
/// of a batch would make one call cost the product of its entries and the associations the
/// store holds. The counts are read once
/// ([`ComAmazonawsSsmAmazonssmState::association_capacity`]) and carried through the
/// creates of one request, each of which reports what it added
/// ([`AssociationCapacity::created_one`]) — so every single insertion is still gated by the
/// same two limits, at the cost of one count per request rather than one per entry.
#[derive(Debug, Clone, Copy)]
pub struct AssociationCapacity {
    /// How many associations the Region this request was signed for holds.
    in_region: usize,
    /// How many this store holds, across every Region.
    in_store: usize,
}

impl AssociationCapacity {
    /// Why no further association can be added, or `None` when one can.
    ///
    /// "You can have at most 2,000 active associations" (`AssociationLimitExceeded`) is
    /// measured over the Region; the total is this emulator's own guard
    /// ([`MAX_ASSOCIATIONS_TOTAL`]), which keeps the process finite however many Regions a
    /// caller signs for.
    pub fn rejection(&self) -> Option<AssociationCreateRejection> {
        if self.in_region >= MAX_ASSOCIATIONS_PER_REGION {
            return Some(AssociationCreateRejection::AssociationLimitExceeded);
        }
        if self.in_store >= MAX_ASSOCIATIONS_TOTAL {
            return Some(AssociationCreateRejection::StoreFull);
        }
        None
    }

    /// Record that one association was added, so the next create of the same request is
    /// gated against what this one left.
    fn created_one(&mut self) {
        self.in_region += 1;
        self.in_store += 1;
    }
}

/// Why one association could not be created.
///
/// Every variant is a refusal of the ENTRY: each maps to the modelled error a single
/// create answers with, and carries what that error's description names (the document, the
/// version, the parameter that was wrong), so the same refusal reads alike whether it
/// travels as an error or as a `Failed` entry of a batch.
#[derive(Debug, Clone)]
pub enum AssociationCreateRejection {
    /// "The specified SSM document doesn't exist" (`InvalidDocument`), for the name that
    /// resolved to no document reachable through this endpoint.
    InvalidDocument { name: String },
    /// "The document version isn't valid or doesn't exist" (`InvalidDocumentVersion`), for
    /// a version the resolved document does not hold, beside the version that document holds
    /// last ([`invalid_document_version`]).
    InvalidDocumentVersion { version: String, latest: u64 },
    /// "The document doesn't support the platform type of the given managed node IDs"
    /// (`UnsupportedPlatformType`), for a managed node the write NAMED whose registered
    /// `PlatformType` the document's own platforms leave out
    /// ([`unsupported_platform_type`]).
    UnsupportedPlatformType {
        instance_id: String,
        platform: String,
    },
    /// "You must specify values for all required parameters … You can only supply values to
    /// parameters defined in the SSM document" (`InvalidParameters`), carrying the sentence
    /// the association plane words that refusal with: the parameter at fault
    /// ([`super::commands::association_parameter_rejection`]), or the one sentence
    /// `TargetMaps` named for a document that is no Automation runbook is refused with
    /// ([`super::associations::TARGET_MAPS_ONLY_IN_AUTOMATION`]).
    InvalidParameters { why: String },
    /// "The schedule is invalid" (`InvalidSchedule`), carrying that error's own wording
    /// ([`super::associations::schedule_rejection`]).
    InvalidSchedule { why: String },
    /// An offset named for an association that is not applied only at its cron interval:
    /// "to use offsets, you must specify the ApplyOnlyAtCronInterval parameter"
    /// (`CreateAssociationRequest$ScheduleOffset`). Not a modelled failure of the
    /// operation — it is a combination of members that cannot hold together, which is what
    /// `ValidationException` reports — so the single create answers it as a bad request
    /// ([`super::associations::SCHEDULE_OFFSET_WITHOUT_CRON_INTERVAL`]).
    ScheduleOffsetWithoutCronInterval,
    /// "The output location isn't valid or doesn't exist" (`InvalidOutputLocation`): a
    /// location naming no bucket, and one naming a bucket the object store does not hold
    /// ([`output_bucket_is_absent`]).
    InvalidOutputLocation,
    /// "Both Targets and TargetMaps can't be specified together"
    /// (`CreateAssociationRequest$TargetMaps`), which `InvalidTargetMaps` reports.
    InvalidTargetMaps,
    /// "The specified association already exists" (`AssociationAlreadyExists`).
    AssociationAlreadyExists,
    /// "You can have at most 2,000 active associations" (`AssociationLimitExceeded`),
    /// measured over the Region the request was signed for.
    AssociationLimitExceeded,
    /// This emulator's own total guard across every Region
    /// ([`MAX_ASSOCIATIONS_TOTAL`]) — not a modelled failure of the service, so the
    /// operations refuse it as a bad request rather than as one of the modelled errors.
    StoreFull,
}

impl AssociationCreateRejection {
    /// How this refusal is described: the message member of the modelled error that carries
    /// one, and the `FailedCreateAssociation$Message` ("A description of the failure") of a
    /// batch entry either way.
    pub fn message(&self) -> String {
        match self {
            Self::InvalidDocument { name } => association_document_not_found(name),
            Self::InvalidDocumentVersion { version, latest } => {
                invalid_document_version(version, *latest)
            }
            Self::UnsupportedPlatformType {
                instance_id,
                platform,
            } => unsupported_platform_type(instance_id, platform),
            Self::InvalidParameters { why } | Self::InvalidSchedule { why } => why.clone(),
            Self::ScheduleOffsetWithoutCronInterval => {
                super::associations::SCHEDULE_OFFSET_WITHOUT_CRON_INTERVAL.to_string()
            }
            Self::InvalidOutputLocation => INVALID_OUTPUT_LOCATION.to_string(),
            Self::InvalidTargetMaps => super::associations::TARGETS_AND_TARGET_MAPS.to_string(),
            Self::AssociationAlreadyExists => ASSOCIATION_ALREADY_EXISTS.to_string(),
            Self::AssociationLimitExceeded => ASSOCIATION_LIMIT_EXCEEDED.to_string(),
            Self::StoreFull => format!(
                "This emulator holds at most {MAX_ASSOCIATIONS_TOTAL} associations across \
                 every Region"
            ),
        }
    }

    /// "The source of the failure" (`FailedCreateAssociation$Fault`): every refusal above
    /// but the store's own guard is a property of the entry the caller sent, and that one
    /// is a property of this emulator.
    pub fn fault(&self) -> &'static str {
        match self {
            Self::StoreFull => FAULT_SERVER,
            _ => FAULT_CLIENT,
        }
    }

    /// Whether this refusal is a property of the REQUEST rather than of what the store holds
    /// at this instant.
    ///
    /// A batch of creates admits every entry before it creates the first one, so a refusal has
    /// to be placed: an entry naming a document version, a parameter set, a schedule, a target
    /// map or an output location the service does not take could never be created, whatever
    /// the store held, so the whole request is refused with the modelled error for it and
    /// nothing is written. What is left — an association that is already there, and the
    /// limits — is a property of the store at this instant and of that entry alone, which is
    /// what `Failed` ("information about the associations that failed") reports beside the
    /// entries the same call did create.
    pub fn refuses_the_whole_request(&self) -> bool {
        !matches!(
            self,
            Self::AssociationAlreadyExists
                | Self::AssociationLimitExceeded
                | Self::StoreFull
        )
    }
}

/// What ONE create of an association supplies — the same things whether it arrived on
/// its own or as an entry of a batch.
#[derive(Debug, Clone)]
pub struct AssociationCreate<'a> {
    /// "The managed node ID" a call that named one through the deprecated `InstanceId`
    /// member gives.
    pub instance_id: Option<&'a str>,
    /// The tag set the create persists on the association. A batch entry carries none:
    /// `Tags` is a member of the single create only.
    pub tags: BTreeMap<String, String>,
    /// Whether the bucket this create's output location names is one the object store does
    /// NOT hold ([`output_bucket_is_absent`]).
    ///
    /// Resolved by the handler before this service's store is locked, because the bucket
    /// lives in another service's store and the two guards are never held together — so what
    /// reaches the create is the ANSWER rather than the lookup.
    pub output_bucket_is_absent: bool,
    /// The FIRST version of the association, holding everything the call set
    /// ([`AssociationVersionRecord`]) — including the document it names, in whichever
    /// spelling the call named it by
    /// ([`AssociationVersionRecord::document_name`]); the create resolves that spelling to
    /// the name the document is held under before anything is persisted.
    pub version: AssociationVersionRecord,
}

/// Whether the bucket `location` names is one the object store does NOT hold.
///
/// "An Amazon Simple Storage Service (Amazon S3) bucket where you want to store the output
/// details of the request" (`CreateAssociationRequest$OutputLocation`): the location is a
/// destination the association's output is written to, so a name no bucket answers to is no
/// output location at all — which is what `InvalidOutputLocation` ("the output location isn't
/// valid or doesn't exist") reports. The bucket is resolved against the store that OWNS
/// buckets, so what an association is held to is what a `CreateBucket` of this emulator
/// actually left there.
///
/// A location naming no bucket at all is not this reading's subject
/// ([`super::associations::names_no_output_bucket`] refuses that one), and an engine with no
/// object store in it resolves nothing: the association is served rather than refused on a
/// resolution that never happened.
///
/// Called with NO guard of this service's store held: the object store takes its own guard,
/// and the two are never held together.
pub fn output_bucket_is_absent<Eng: Send + Sync + 'static>(
    engine: &Eng,
    location: Option<&crate::ops::types::InstanceAssociationOutputLocation>,
) -> bool {
    let Some(bucket) = location
        .and_then(|location| location.s3_location.as_ref())
        .and_then(|s3| super::non_empty(s3.output_s3_bucket_name.as_deref()))
    else {
        return false;
    };
    let Some(objects) = ::service_com_amazonaws_s3_amazons3::state::service_state(engine) else {
        return false;
    };
    let held = objects.lock().bucket(bucket).is_some();
    !held
}

/// The managed nodes an association write NAMES by id, as opposed to the ones its criteria
/// describe.
///
/// A write names a node through the deprecated `InstanceId` member or through a target that
/// is an IDENTITY rather than a criterion ([`super::commands::node_ids_a_target_names`]) —
/// the two spellings of the same selection — while a tag or a resource group describes
/// whatever matches. The nodes a document's platform compatibility is read against are these:
/// "the platform type of the GIVEN managed node IDs" (`UnsupportedPlatformType`).
pub fn association_named_nodes<'a>(
    instance_id: Option<&'a str>,
    targets: &'a [Target],
) -> Vec<&'a str> {
    let mut named: Vec<&str> = super::non_empty(instance_id).into_iter().collect();
    for target in targets {
        for id in super::commands::node_ids_a_target_names(target) {
            if !named.contains(&id) {
                named.push(id);
            }
        }
    }
    named
}

impl ComAmazonawsSsmAmazonssmState {
    /// How many associations `region` and this store hold, as the capacity one request's
    /// creates are gated against ([`AssociationCapacity`]). Counted once: this is the only
    /// walk of the store the limits cost, however many associations one call creates.
    pub fn association_capacity(&self, region: &str) -> AssociationCapacity {
        AssociationCapacity {
            in_region: self.associations_in_region_count(region),
            in_store: self.associations.len(),
        }
    }

    /// Why the document an association write applies cannot be applied to a managed node that
    /// write NAMED, or `None` when every node it named can take it.
    ///
    /// The nodes read are the ones the write names by id ([`association_named_nodes`]) —
    /// "the platform type of the GIVEN managed node IDs" (`UnsupportedPlatformType`) — and
    /// each is read against the platforms the document version being associated declares
    /// ([`super::ParsedDocumentContent::platform_types`]), through the one reading a send is
    /// held to ([`super::commands::unsupported_node_platform`]). A node this Region does not
    /// hold is left to the readings that resolve a node, and the FIRST node the document
    /// cannot be applied to is the one the refusal names.
    fn unsupported_named_node_platform(
        &self,
        region: &str,
        platform_types: &[String],
        instance_id: Option<&str>,
        targets: &[Target],
    ) -> Option<AssociationCreateRejection> {
        for named in association_named_nodes(instance_id, targets) {
            let Some(node) = self.managed_node(region, named) else {
                continue;
            };
            if let Some(platform) = super::commands::unsupported_node_platform(platform_types, node)
            {
                return Some(AssociationCreateRejection::UnsupportedPlatformType {
                    instance_id: named.to_string(),
                    platform: platform.to_string(),
                });
            }
        }
        None
    }

    /// The same reading for a write that has not resolved its document yet: the document and
    /// the version it names are resolved here and the platforms they declare are read against
    /// the nodes the write named. The answer is always
    /// [`AssociationCreateRejection::UnsupportedPlatformType`] or `None`.
    ///
    /// This is what lets `CreateAssociationBatch` answer the refusal as the OPERATION's error
    /// rather than as one entry's `Failed` report, which is what an unsupported platform is:
    /// a name and a node that can never be associated, whatever the entries beside it asked
    /// for. A document or a version that resolves to nothing is no subject of this reading —
    /// those refusals are the create's own.
    pub fn unsupported_association_platform(
        &mut self,
        region: &str,
        document_name: &str,
        document_version: Option<&str>,
        instance_id: Option<&str>,
        targets: &[Target],
        now: SystemTime,
    ) -> Option<AssociationCreateRejection> {
        let document = self.resolve_document_for_request(document_name, region, now)?;
        let selector =
            super::non_empty(document_version).unwrap_or(super::DOCUMENT_VERSION_DEFAULT);
        let platform_types = document.select(selector)?.parsed.platform_types.clone();
        self.unsupported_named_node_platform(region, &platform_types, instance_id, targets)
    }

    /// Create ONE association in `region`, or report why the request names none that can be
    /// created.
    ///
    /// The association is dispatched to the managed nodes its targets select right away,
    /// because "State Manager … applies the configuration when the association is created",
    /// and the run finishes on the clock rather than on this call
    /// ([`super::associations::ASSOCIATION_EXECUTION_DELAY`]).
    ///
    /// Nothing is persisted when the request is refused, so a batch entry that fails leaves
    /// the store as it was for the entries beside it.
    ///
    /// The two halves of the create are stated apart ([`Self::admit_association_create`] and
    /// [`Self::persist_admitted_association`]) because a BATCH has to know that every entry it
    /// carries can be created before it creates the first one: it admits them all, then
    /// persists them all.
    pub fn create_one_association(
        &mut self,
        create: AssociationCreate<'_>,
        capacity: &mut AssociationCapacity,
        region: &str,
        now: SystemTime,
    ) -> Result<AssociationDescription, AssociationCreateRejection> {
        let admitted = self.admit_association_create(create, capacity, region, now)?;
        Ok(self.persist_admitted_association(admitted, region, now))
    }

    /// Resolve ONE create against the store and report why the association it names cannot be
    /// created, or hand back everything persisting it needs.
    ///
    /// Every refusal of a create is decided HERE and nothing is written, so a caller may admit
    /// several creates before persisting any of them. The capacity the create was gated against
    /// records the association this admission reserved, so the next create of the same request
    /// is gated against what this one will take.
    pub fn admit_association_create(
        &mut self,
        create: AssociationCreate<'_>,
        capacity: &mut AssociationCapacity,
        region: &str,
        now: SystemTime,
    ) -> Result<AdmittedAssociationCreate, AssociationCreateRejection> {
        let AssociationCreate {
            instance_id,
            tags,
            output_bucket_is_absent,
            mut version,
        } = create;
        // "You can specify Amazon Web Services-predefined documents, documents you created,
        // or a document that is shared with you from another Amazon Web Services account…
        // you must specify the complete SSM document ARN" (`Name`), so either spelling names
        // the same document.
        let name = version.document_name.clone();
        let Some(document) = self.resolve_document_for_request(&name, region, now) else {
            return Err(AssociationCreateRejection::InvalidDocument { name });
        };
        // Whichever spelling named the document, the version applies the document by the
        // name it is held under: `AssociationDescription$Name` is "the name of the SSM
        // document", and the version in force is where the association reads it from.
        version.document_name = document.name.clone();
        // "The document version you want to associate with the targets. Can be a specific
        // version or the default version" (`DocumentVersion`): each names one of the
        // versions the document holds, and a number it does not hold names none. A request
        // that names none associates the document's default version.
        let requested_version = super::non_empty(version.document_version.as_deref())
            .unwrap_or(super::DOCUMENT_VERSION_DEFAULT)
            .to_string();
        let Some(document_version) = document.select(&requested_version) else {
            return Err(AssociationCreateRejection::InvalidDocumentVersion {
                version: requested_version,
                latest: document.latest_version(),
            });
        };
        // "A key-value mapping of document parameters to target resources" (`TargetMaps`) is
        // Automation's own targeting, so an association applying a document of another type
        // is refused the maps for the DOCUMENT it named them for
        // ([`super::associations::TARGET_MAPS_ONLY_IN_AUTOMATION`]) — read before the
        // document's parameters, which is the order the refusals are recorded in.
        if !version.target_maps.is_empty()
            && document.document_type != super::automation::AUTOMATION_DOCUMENT_TYPE
        {
            return Err(AssociationCreateRejection::InvalidParameters {
                why: super::associations::TARGET_MAPS_ONLY_IN_AUTOMATION.to_string(),
            });
        }
        // "You must specify values for all required parameters in the Amazon Web Services
        // Systems Manager document (SSM document). You can only supply values to parameters
        // defined in the SSM document" (`InvalidParameters`) — the one reading of a
        // document's parameters this service has, applied to every parameter this write
        // SUPPLIES a value for. An automation association supplies some of them through its
        // TARGETING rather than through `Parameters`: "the parameter name used as the target
        // resource for the rate-controlled association"
        // (`AutomationTargetParameterName`) is the parameter each target's value is bound to,
        // and "a key-value mapping of document parameters to target resources" (`TargetMaps`)
        // has runbook parameters for its keys — so both count as named, exactly as they do for
        // an Automation start of the same runbook
        // ([`super::automation::named_parameters`], the one statement of that reading).
        let named = super::automation::named_parameters(
            &version.parameters,
            super::non_empty(version.automation_target_parameter_name.as_deref()),
            &version.target_maps,
        );
        if let Some(why) =
            super::commands::association_parameter_rejection(&document_version.parsed, &named)
        {
            return Err(AssociationCreateRejection::InvalidParameters { why });
        }
        // "The parameters for the runtime configuration of the document" (`Parameters`): what
        // the association is configured to RUN the document with is that document's declared
        // parameters RESOLVED — a declared parameter the write named no value for is applied at
        // the default the document declares for it, which is what makes such a parameter
        // optional at all — so the configuration a read of the association reports is the one it
        // would run with rather than only the members the write spelled out. The same resolution
        // an Automation start's own parameters go through
        // ([`super::automation::resolved_parameters`]), applied once here, where a version is
        // written, so the create of an association and the create of a batch of them resolve
        // alike; the update applies it to the version it appends.
        version.parameters = super::automation::resolved_parameters(
            &document_version.parsed.parameters,
            &version.parameters,
        );
        // Which of those parameters stands for the association ITSELF, read off the document
        // version here, where it is resolved, and bound once the id this create mints is known
        // ([`super::associations::AssociationVersionRecord::bind_own_association_id`]).
        let declared_parameters = document_version.parsed.parameters.clone();
        // "A cron expression when the association will be applied to the targets"
        // (`ScheduleExpression`): a value in neither of the two forms such an expression is
        // written in names no schedule at all.
        if let Some(expression) = super::non_empty(version.schedule_expression.as_deref()) {
            if let Some(why) = super::associations::schedule_rejection(expression) {
                return Err(AssociationCreateRejection::InvalidSchedule { why });
            }
        }
        // "To use offsets, you must specify the ApplyOnlyAtCronInterval parameter"
        // (`ScheduleOffset`): an offset is a wait measured from the scheduled day, so it is
        // admitted only with the option that keeps the association to its schedule.
        if super::associations::schedule_offset_rejection(
            version.schedule_offset,
            version.apply_only_at_cron_interval,
        )
        .is_some()
        {
            return Err(AssociationCreateRejection::ScheduleOffsetWithoutCronInterval);
        }
        // "An Amazon Simple Storage Service (Amazon S3) bucket where you want to store the
        // output details of the request" (`OutputLocation`): a location that names no bucket
        // is no output location, and so is one naming a bucket nothing answers to
        // ([`output_bucket_is_absent`], resolved before this store was locked).
        if super::associations::names_no_output_bucket(version.output_location.as_ref())
            || output_bucket_is_absent
        {
            return Err(AssociationCreateRejection::InvalidOutputLocation);
        }
        // "Both Targets and TargetMaps can't be specified together" (`TargetMaps`).
        if !version.targets.is_empty() && !version.target_maps.is_empty() {
            return Err(AssociationCreateRejection::InvalidTargetMaps);
        }
        // The managed node this create was written FOR, read once for the two readings about
        // it below.
        let instance_id = super::non_empty(instance_id);
        // "The document doesn't support the platform type of the given managed node IDs. For
        // example, you sent an document for a Windows managed node to a Linux node"
        // (`UnsupportedPlatformType`): the nodes this create NAMED have to be nodes the
        // document can be applied to, so an association that could never run on the node it
        // was written for is refused instead of being bound to it.
        if let Some(rejection) = self.unsupported_named_node_platform(
            region,
            &document_version.parsed.platform_types,
            instance_id,
            &version.targets,
        ) {
            return Err(rejection);
        }
        // "The specified association already exists" (`AssociationAlreadyExists`): a node
        // named through the deprecated `InstanceId` member carries the association of one
        // document once, so a second create of the same pair names the association that is
        // already there.
        if let Some(instance_id) = instance_id {
            if self
                .association_of_node(region, &document.name, instance_id)
                .is_some()
            {
                return Err(AssociationCreateRejection::AssociationAlreadyExists);
            }
        }
        // The documented per-Region limit and the store's own total guard, read from the
        // counts this request carries rather than counted again here: EVERY create of a
        // request passes this gate, including each entry of a batch, because the capacity
        // records what the creates before it added.
        if let Some(rejection) = capacity.rejection() {
            return Err(rejection);
        }
        capacity.created_one();
        Ok(AdmittedAssociationCreate {
            instance_id: instance_id.map(str::to_string),
            tags,
            version,
            declared_parameters,
        })
    }

    /// Write an association this store already ADMITTED ([`Self::admit_association_create`]),
    /// and report it the way the create that asked for it reports it.
    ///
    /// Nothing here can fail: every refusal was decided while the create was admitted.
    pub fn persist_admitted_association(
        &mut self,
        admitted: AdmittedAssociationCreate,
        region: &str,
        now: SystemTime,
    ) -> AssociationDescription {
        let AdmittedAssociationCreate {
            instance_id,
            tags,
            mut version,
            declared_parameters,
        } = admitted;
        let instance_id = instance_id.as_deref();

        // An association whose resources are named through a target map or a target location
        // rather than through criteria is registered against the no-op automation target, and
        // one created FOR a node against the criteria that name that node
        // ([`super::associations::AssociationVersionRecord::registered_targets`]).
        version.registered_targets(instance_id);
        // The id this association is held under, minted before the version is written because
        // the version carries it: a document parameter reserved for the association's own
        // identity is bound to it
        // ([`super::associations::AssociationVersionRecord::bind_own_association_id`]), so the
        // create, the describe and every stored version report one value for it.
        let association_id = super::new_uuid();
        version.bind_own_association_id(&declared_parameters, &association_id);
        // The version the association is created with is also the version it is DESCRIBED
        // from, so it is read here rather than selected back out of the record: a create
        // reports the version it minted, never none.
        let first = version.clone();
        let mut record = AssociationRecord::new(
            association_id,
            region.to_string(),
            instance_id.map(str::to_string),
            now,
            version,
            tags,
        );
        // An association that selects no registered node reaches none, which is why the
        // nodes are resolved here rather than assumed — and a create that asks for the
        // schedule to be the only trigger dispatches nothing at all
        // ([`super::associations::AssociationRecord::runs_when_applied`]).
        if record.runs_when_applied() {
            let nodes = self.association_run_nodes(&record);
            // "An OPEN calendar indicates that actions are allowed to proceed": the gate is
            // read at the instant State Manager comes to dispatch the run, so a create made
            // inside a change freeze records the execution it did not perform
            // ([`super::change_calendar`]).
            let gated = self.calendars_closed_at(
                &first.calendar_names,
                region,
                now,
                now,
            );
            record.start_run_gated(nodes, now, gated);
        }
        let description = record.to_association_description(&first, now);
        self.insert_association(record);
        description
    }
}

/// One create this store ADMITTED: everything persisting the association needs, with every
/// refusal already decided ([`ComAmazonawsSsmAmazonssmState::admit_association_create`]).
#[derive(Debug, Clone)]
pub struct AdmittedAssociationCreate {
    /// The managed node the create was written FOR, if it named one.
    instance_id: Option<String>,
    /// The tag set the create persists on the association.
    tags: BTreeMap<String, String>,
    /// The association's first version, with its document name and parameters RESOLVED.
    version: AssociationVersionRecord,
    /// The parameters the document version being applied declares, which is what the
    /// association's own id is bound into.
    declared_parameters: Vec<crate::ops::types::DocumentParameter>,
}
