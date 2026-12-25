// SPDX-License-Identifier: CC0-1.0

//! `AWS::IoT::JobTemplate`, as it lives in the AWS IoT service's own job-template store.
//!
//! A job template is a resource of AWS IoT: `iot:CreateJobTemplate` creates one,
//! `iot:DescribeJobTemplate` reports it, `iot:ListJobTemplates` enumerates them and
//! `iot:DeleteJobTemplate` removes it — and `CreateJob$jobTemplateArn` then names it. The
//! record of it lives in that service's state in the same shared engine, so this provider
//! holds a handle to THAT store and nothing of its own: a template created through this API is
//! one `iot:DescribeJobTemplate` then reports and a job can be created from, one that service
//! holds is one Cloud Control API resolves whichever API created it, and one it no longer
//! holds is one Cloud Control API reports as not found.
//!
//! The resource model is the type's registry schema. Catalog source: the
//! `AWS::IoT::JobTemplate` resource provider schema's `properties` — the `JobTemplateId` the
//! create supplies, the `Description` and the `Document`/`DocumentSource` the template deploys,
//! the `JobArn` a template may be based on, the rollout, abort, retry, timeout and
//! pre-signed-url configuration a job created from it is deployed under, its
//! `MaintenanceWindows`, its `DestinationPackageVersions`, its `Tags`, and the read-only `Arn`
//! the owning service mints. `primaryIdentifier` is `/properties/JobTemplateId`, the id the
//! REQUEST supplies, which is why this type's identifier is read off the model rather than
//! minted (`crate::state::primary_identifiers`).
//!
//! The configuration STRUCTURES among those properties are not applied by this handler: the
//! owning service persists each of them as the modelled shape its own API carried, and nothing
//! here composes one, so a model that asks for one is refused in the shared wording for a
//! property of the type this emulator's handler does not apply ([`super::unsupported`]) rather
//! than accepted and dropped. What it does apply is the template's identity, what it deploys
//! and the metadata on it, which is what a template created through this API is read back by.
//!
//! The job-template store is ONE namespace for the account rather than one per Region — the id
//! is the template's identity and the `@httpLabel` of every single-template operation — so an
//! id is resolved in that one store, and the Region a resource operation carried travels only
//! into the ARN a create mints for the template (`iot::job_template_arn`), exactly as that
//! service's own create does with the Region its caller signed for.

use ::std::collections::BTreeMap;
use ::std::time::SystemTime;

use ::serde_json::{Map, Value};
use ::service_com_amazonaws_iot_awsiotservice::state as iot;

use super::{text, IotState, NativeRefusal, NativeResourceProvider};

/// The `TypeName` this provider stands behind.
pub const TYPE_NAME: &str = "AWS::IoT::JobTemplate";

/// The property that carries the type's primary identifier, which the schema's
/// `primaryIdentifier` points at (`/properties/JobTemplateId`).
pub const IDENTIFIER_PROPERTY: &str = "JobTemplateId";

/// The template's own ARN (`Arn`), which the schema declares read-only.
const ARN: &str = "Arn";

/// What the job document does (`Description`), which the owning service's own create makes
/// `@required`.
const DESCRIPTION: &str = "Description";

/// The job document the template deploys (`Document`).
const DOCUMENT: &str = "Document";

/// The S3 link to that document, for a template that names it that way instead
/// (`DocumentSource`).
const DOCUMENT_SOURCE: &str = "DocumentSource";

/// The package versions a job created from the template deploys
/// (`DestinationPackageVersions`).
const DESTINATION_PACKAGE_VERSIONS: &str = "DestinationPackageVersions";

/// The template's tag set (`Tags`), a list of `{ Key, Value }` pairs.
const TAGS: &str = "Tags";

/// The job a template may be BASED on (`JobArn`) — a property of that one act, applied by
/// nothing here; see this module's header.
const JOB_ARN: &str = "JobArn";

/// The in-progress timeout a job created from the template runs under (`TimeoutConfig`).
const TIMEOUT_CONFIG: &str = "TimeoutConfig";

/// The pre-signed url configuration such a job uses (`PresignedUrlConfig`).
const PRESIGNED_URL_CONFIG: &str = "PresignedUrlConfig";

/// How such a job is rolled out (`JobExecutionsRolloutConfig`).
const ROLLOUT_CONFIG: &str = "JobExecutionsRolloutConfig";

/// What aborts such a job (`AbortConfig`).
const ABORT_CONFIG: &str = "AbortConfig";

/// What is retried in such a job (`JobExecutionsRetryConfig`).
const RETRY_CONFIG: &str = "JobExecutionsRetryConfig";

/// The windows such a job may run in (`MaintenanceWindows`).
const MAINTENANCE_WINDOWS: &str = "MaintenanceWindows";

/// EVERY property this type's registry schema declares, which is the set a resource model of
/// it may carry and no more.
pub const DECLARED_PROPERTIES: &[&str] = &[
    ABORT_CONFIG,
    ARN,
    DESCRIPTION,
    DESTINATION_PACKAGE_VERSIONS,
    DOCUMENT,
    DOCUMENT_SOURCE,
    JOB_ARN,
    RETRY_CONFIG,
    ROLLOUT_CONFIG,
    IDENTIFIER_PROPERTY,
    MAINTENANCE_WINDOWS,
    PRESIGNED_URL_CONFIG,
    TAGS,
    TIMEOUT_CONFIG,
];

/// The properties of this type whose value is a configuration STRUCTURE the owning service
/// persists as the modelled shape its own API carried — the ones this handler does not apply;
/// see this module's header.
const UNAPPLIED_PROPERTIES: &[&str] = &[
    ABORT_CONFIG,
    JOB_ARN,
    MAINTENANCE_WINDOWS,
    PRESIGNED_URL_CONFIG,
    RETRY_CONFIG,
    ROLLOUT_CONFIG,
    TIMEOUT_CONFIG,
];

/// The AWS IoT job templates of one engine, as Cloud Control API resources.
pub struct JobTemplateProvider {
    /// The owning service's store. A handle, so every answer is read from the live store.
    state: ::engine::ServiceState<IotState>,
}

impl JobTemplateProvider {
    /// The provider for the AWS IoT store THIS engine carries, or `None` when it carries none.
    pub fn for_engine<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<Self> {
        iot::service_state(engine).map(|state| Self { state })
    }
}

impl NativeResourceProvider for JobTemplateProvider {
    fn type_name(&self) -> &'static str {
        TYPE_NAME
    }

    fn identifier_property(&self) -> &'static str {
        IDENTIFIER_PROPERTY
    }

    /// The owning service's calls this provider's handler makes: the write that carries the
    /// operation out, and the read it confirms the template with.
    fn handler_calls(&self, operation: &str) -> &'static [&'static str] {
        const CREATE: &[&str] = &["iot:CreateJobTemplate", "iot:DescribeJobTemplate"];
        const REMOVE: &[&str] = &["iot:DeleteJobTemplate"];
        match operation {
            crate::state::OPERATION_CREATE => CREATE,
            crate::state::OPERATION_DELETE => REMOVE,
            _ => &[],
        }
    }

    /// The template's own ARN, as the OWNING service builds it from the Region and the id.
    fn resource_arn(&self, region: &str, identifier: &str) -> Option<String> {
        Some(iot::job_template_arn(region, identifier))
    }

    fn read(&self, region: &str, identifier: &str) -> Option<Value> {
        let _ = region;
        self.state.lock().job_templates.get(identifier).map(model)
    }

    fn list(&self, region: &str, after: Option<&str>, limit: usize) -> Vec<(String, Value)> {
        let _ = region;
        let store = self.state.lock();
        // The owning store's own order over the templates is the id order a Cloud Control
        // listing of this type pages over, so the window below is the page it reports.
        super::window(&store.job_templates, after, limit)
            .map(|(id, template)| (id.clone(), model(template)))
            .collect()
    }

    fn create(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let desired = DesiredModel::read(identifier, properties, None)?;
        // "The job document. Required if you don't specify a value for documentSource" /
        // "required if you don't specify a value for document": a template naming neither
        // deploys nothing, which the owning service refuses in its own words.
        if desired.document.is_none() && desired.document_source.is_none() {
            return Err(NativeRefusal::Rejected(
                "One of document, documentSource or jobArn is required".to_string(),
            ));
        }
        let mut store = self.state.lock();
        // The id is the template's identity, so an id already taken is the conflict that
        // service's own create states — and the resource being there is the verdict the
        // handler reports for it.
        if store.job_templates.contains_key(identifier) {
            return Err(NativeRefusal::AlreadyExists);
        }
        // The quota that service states for the templates one account may hold, in its own
        // words, with the bound read from its own constant.
        if store.job_templates.len() >= iot::MAX_JOB_TEMPLATES {
            return Err(NativeRefusal::AtCapacity(format!(
                "the maximum of {} job templates is already reached",
                iot::MAX_JOB_TEMPLATES
            )));
        }
        let template = iot::RegisteredJobTemplate {
            document: desired.document,
            document_source: desired.document_source,
            destination_package_versions: desired.destination_package_versions,
            tags: desired
                .tags
                .into_iter()
                .map(|(key, value)| (key, Some(value)))
                .collect(),
            ..iot::RegisteredJobTemplate::created(
                identifier.to_string(),
                iot::job_template_arn(region, identifier),
                desired.description,
                at,
            )
        };
        store
            .job_templates
            .insert(identifier.to_string(), template);
        store
            .job_templates
            .get(identifier)
            .map(model)
            .ok_or(NativeRefusal::NotFound)
    }

    /// Every property of this type but its tag set is settled when the template is made — the
    /// owning service publishes no call that changes one — so an update applies the tags and
    /// nothing else.
    ///
    /// This type's provider declares no update handler at all, so nothing reaches here through
    /// this API: an `UpdateResource` of this type is refused as an action the type does not
    /// support, before any handler is asked (`crate::state::type_supports_action`).
    fn update(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let (_, _) = (region, at);
        let mut store = self.state.lock();
        let reported = store
            .job_templates
            .get(identifier)
            .map(model)
            .ok_or(NativeRefusal::NotFound)?;
        let desired = DesiredModel::read(identifier, properties, Some(&reported))?;
        let held = store
            .job_templates
            .get_mut(identifier)
            .ok_or(NativeRefusal::NotFound)?;
        held.tags = desired
            .tags
            .into_iter()
            .map(|(key, value)| (key, Some(value)))
            .collect();
        Ok(model(held))
    }

    fn delete(&self, region: &str, identifier: &str, at: SystemTime) -> Result<(), NativeRefusal> {
        let (_, _) = (region, at);
        self.state
            .lock()
            .job_templates
            .remove(identifier)
            .map(|_| ())
            .ok_or(NativeRefusal::NotFound)
    }
}

/// The resource model one job template renders as — the schema's properties the owning record
/// carries, and only those it HAS.
fn model(template: &iot::RegisteredJobTemplate) -> Value {
    let mut model = Map::new();
    model.insert(
        IDENTIFIER_PROPERTY.to_string(),
        Value::from(template.job_template_id.clone()),
    );
    model.insert(ARN.to_string(), Value::from(template.job_template_arn.clone()));
    model.insert(
        DESCRIPTION.to_string(),
        Value::from(template.description.clone()),
    );
    if let Some(document) = &template.document {
        model.insert(DOCUMENT.to_string(), Value::from(document.clone()));
    }
    if let Some(source) = &template.document_source {
        model.insert(DOCUMENT_SOURCE.to_string(), Value::from(source.clone()));
    }
    if let Some(versions) = &template.destination_package_versions {
        model.insert(
            DESTINATION_PACKAGE_VERSIONS.to_string(),
            Value::Array(versions.iter().map(|v| Value::from(v.clone())).collect()),
        );
    }
    let tags: BTreeMap<String, String> = template
        .tags
        .iter()
        .map(|(key, value)| (key.clone(), value.clone().unwrap_or_default()))
        .collect();
    if !tags.is_empty() {
        model.insert(TAGS.to_string(), super::tag_list(tags.iter()));
    }
    Value::Object(model)
}

/// What a resource model asks a job template to be: the properties this path APPLIES.
struct DesiredModel {
    /// What the job document does, which the owning service's create requires.
    description: String,
    /// The job document the template deploys.
    document: Option<String>,
    /// The S3 link to that document instead.
    document_source: Option<String>,
    /// The package versions a job created from the template deploys.
    destination_package_versions: Option<Vec<String>>,
    /// The tag set it is to carry.
    tags: BTreeMap<String, String>,
}

impl DesiredModel {
    /// Read `properties` as the model of the template `identifier`, or state why the owning
    /// service would not take it.
    ///
    /// `reported` is the model a read of the template reports, where the owning service holds
    /// one: the read-only `Arn` and every property this handler does not apply may be CARRIED
    /// — a read reports them, so a model a client round-trips carries them — but only with the
    /// value the template already answers to.
    fn read(
        identifier: &str,
        properties: &Value,
        reported: Option<&Value>,
    ) -> Result<Self, NativeRefusal> {
        let Some(model) = properties.as_object() else {
            return Err(NativeRefusal::Invalid(format!(
                "{TYPE_NAME} requires a resource model of its properties"
            )));
        };
        let mut desired = Self {
            description: String::new(),
            document: None,
            document_source: None,
            destination_package_versions: None,
            tags: BTreeMap::new(),
        };
        for (property, value) in model {
            match property.as_str() {
                IDENTIFIER_PROPERTY => super::require_value(property, value, identifier)?,
                ARN => super::require_reported(
                    TYPE_NAME,
                    property,
                    value,
                    reported.and_then(|reported| reported.get(property)),
                )?,
                DESCRIPTION => desired.description = text(property, value)?,
                DOCUMENT => desired.document = Some(text(property, value)?),
                DOCUMENT_SOURCE => desired.document_source = Some(text(property, value)?),
                DESTINATION_PACKAGE_VERSIONS => {
                    desired.destination_package_versions = Some(text_list(property, value)?);
                }
                TAGS => desired.tags = super::tag_set(value)?,
                // A configuration structure this handler does not apply: carried unchanged it
                // asks for nothing, and any other value asks for work no handler here performs.
                unapplied if UNAPPLIED_PROPERTIES.contains(&unapplied) => super::require_reported(
                    TYPE_NAME,
                    property,
                    value,
                    reported.and_then(|reported| reported.get(property)),
                )?,
                other => {
                    return Err(NativeRefusal::Invalid(format!(
                        "{other} is not a property of {TYPE_NAME}"
                    )));
                }
            }
        }
        Ok(desired)
    }
}

/// The list of text `value` carries, or why it is not the list `property` takes.
fn text_list(property: &str, value: &Value) -> Result<Vec<String>, NativeRefusal> {
    let Some(entries) = value.as_array() else {
        return Err(NativeRefusal::Invalid(format!(
            "{property} must be a list of strings"
        )));
    };
    entries.iter().map(|entry| text(property, entry)).collect()
}
