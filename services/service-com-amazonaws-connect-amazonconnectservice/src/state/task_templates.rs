// SPDX-License-Identifier: CC0-1.0

//! The task templates of an instance: the record `CreateTaskTemplate` writes, the projections
//! `GetTaskTemplate` and `SearchTaskTemplates` report, the fields and the page a search of them
//! works over, and the rules a template's own fields and constraints are held to.
//!
//! One concern, so one file. The store hangs off the instance the templates belong to, the same
//! way every other resource inside an instance is kept, so an instance's delete drops its task
//! templates with it.
//!
//! A template describes the TASK a client creates from it, so the model documents three rules
//! its fields and constraints have to satisfy together
//! (`smithy_query(query="operation",operation="CreateTaskTemplate")`):
//!
//! * "The request must contain exactly one field of type NAME"
//!   (`CreateTaskTemplateRequest$Fields`);
//! * "The RequiredFields array must contain at least one element, and the field of type NAME
//!   must be included in RequiredFields" (`CreateTaskTemplateRequest$Constraints`);
//! * "the request must contain either a ContactFlowId or a field of type QUICK_CONNECT"
//!   (`CreateTaskTemplateRequest$ContactFlowId`).
//!
//! Each is a property of the request rather than of one member's type, so the model gives them
//! no constraint trait and the operation reports them itself, through the modelled
//! `PropertyValidationException` that names the property path it broke
//! ([`task_template_property_problem`]).

use std::collections::BTreeMap;
use std::time::SystemTime;

use crate::ops::types::{
    PropertyValidationException, PropertyValidationExceptionProperty, StringCondition,
    TagCondition, TaskTemplateAttributeAndCondition, TaskTemplateAttributeFilter,
    TaskTemplateConstraints, TaskTemplateContactHooks, TaskTemplateDefaults, TaskTemplateField,
    TaskTemplateFieldIdentifier, TaskTemplateSearchCriteria, TaskTemplateSearchFilter,
    TaskTemplateSearchSummary,
};

use super::{
    attribute_filter_admits, criteria_admits, tags_out, to_date_time, AttributeAndCondition,
    AttributeFilter, InstanceRecord, SearchCriteria, SearchableFields,
};

/// How many task templates one instance holds before `CreateTaskTemplate` refuses with the
/// modelled `ServiceQuotaExceededException`. The emulator's own bound on the store, for the
/// reason [`super::INSTANCE_QUOTA`] gives; released by deleting a template (or the instance).
pub const TASK_TEMPLATES_PER_INSTANCE_QUOTA: usize = 1_000;

/// The segment a task template's ARN adds to its instance's own: AWS publishes a task template
/// as `arn:…:instance/<InstanceId>/task-template/<TaskTemplateId>`.
pub const TASK_TEMPLATE_SEGMENT: &str = "task-template";

/// `TaskTemplateStatus$ACTIVE` (`smithy_query(query="shape",shape="TaskTemplateStatus")` ->
/// ACTIVE, INACTIVE): the status a template a task may be created from carries, and the status a
/// create that marks none stores — "Tasks can only be created from ACTIVE templates"
/// (`smithy_query(query="doc",shape="CreateTaskTemplateRequest",member="Status")`), so a
/// template created without the member is one a task can be created from.
pub const TASK_TEMPLATE_STATUS_ACTIVE: &str = "ACTIVE";

/// `TaskTemplateStatus$INACTIVE`: the other status of that enum — "If a template is marked as
/// INACTIVE, then a task that refers to this template cannot be created."
pub const TASK_TEMPLATE_STATUS_INACTIVE: &str = "INACTIVE";

/// `TaskTemplateFieldType$NAME` (`smithy_query(query="shape",shape="TaskTemplateFieldType")`):
/// the field type a template carries exactly one of, which is the task's own name.
pub const TASK_TEMPLATE_FIELD_TYPE_NAME: &str = "NAME";

/// `TaskTemplateFieldType$QUICK_CONNECT`: the field type that stands in for the flow a task runs,
/// so a template carrying one needs no `ContactFlowId`.
pub const TASK_TEMPLATE_FIELD_TYPE_QUICK_CONNECT: &str = "QUICK_CONNECT";

/// The page size `SearchTaskTemplates` reports when the caller sends no `MaxResults`: its
/// page-size member documents no default
/// (`smithy_query(query="doc",shape="SearchTaskTemplatesRequest",member="MaxResults")` -> "The
/// maximum number of results to return per page."), so the modelled maximum of the shape it
/// targets (`MaxResult100`, range 1..100) stands in, for the reason
/// [`super::LIST_INSTANCES_DEFAULT_PAGE_SIZE`] gives: an unpaginated caller sees as much as one
/// page can legally hold.
pub const SEARCH_TASK_TEMPLATES_DEFAULT_PAGE_SIZE: usize = 100;

/// The `FieldName` values a task-template search condition is compared against, from the model's
/// own note on the criteria
/// (`smithy_query(query="doc",shape="SearchTaskTemplatesRequest",member="SearchCriteria")` ->
/// "The `name` and `description` fields support \"contains\" queries…"), paired here with the
/// record member each one reads ([`TaskTemplateRecord::searchable_fields`]).
pub const TASK_TEMPLATE_SEARCH_FIELDS: [&str; 2] = ["name", "description"];

/// The property path the NAME-field rules are reported under: the request member they are rules
/// about (`CreateTaskTemplateRequest$Fields`).
pub const TASK_TEMPLATE_FIELDS_PROPERTY: &str = "Fields";

/// The property path the required-fields rule is reported under
/// (`CreateTaskTemplateRequest$Constraints`, whose `RequiredFields` array the rule is about).
pub const TASK_TEMPLATE_REQUIRED_FIELDS_PROPERTY: &str = "Constraints.RequiredFields";

/// The property path the flow rule is reported under: the member a template that carries no
/// `QUICK_CONNECT` field has to name (`CreateTaskTemplateRequest$ContactFlowId`).
pub const TASK_TEMPLATE_CONTACT_FLOW_PROPERTY: &str = "ContactFlowId";

/// `PropertyValidationExceptionReason$REQUIRED_PROPERTY_MISSING`
/// (`smithy_query(query="shape",shape="PropertyValidationExceptionReason")`): the reason a
/// property the request had to carry and does not is reported with.
pub const REQUIRED_PROPERTY_MISSING: &str = "REQUIRED_PROPERTY_MISSING";

/// `PropertyValidationExceptionReason$UNIQUE_CONSTRAINT_VIOLATED`: the reason a property the
/// request may carry only once and carries twice is reported with.
pub const UNIQUE_CONSTRAINT_VIOLATED: &str = "UNIQUE_CONSTRAINT_VIOLATED";

/// One stored task template, inside its instance.
#[derive(Debug, Clone)]
pub struct TaskTemplateRecord {
    /// `TaskTemplateId`: this template's identifier, and this record's key in the instance.
    pub id: String,
    /// `TaskTemplateArn`: the instance's own ARN plus the task-template segment and this
    /// identifier.
    pub arn: String,
    pub name: String,
    pub description: Option<String>,
    /// The flow a task created from this template runs by default, where the template names one.
    pub contact_flow_id: Option<String>,
    /// The flow a self-assigned task created from this template runs, where it names one.
    pub self_assign_flow_id: Option<String>,
    pub contact_hooks: Option<TaskTemplateContactHooks>,
    pub constraints: Option<TaskTemplateConstraints>,
    pub defaults: Option<TaskTemplateDefaults>,
    /// The fields that are part of the template, as created.
    pub fields: Vec<TaskTemplateField>,
    /// `TaskTemplateStatus`: whether a task may be created from this template
    /// ([`TASK_TEMPLATE_STATUS_ACTIVE`], [`TASK_TEMPLATE_STATUS_INACTIVE`]).
    pub status: String,
    pub tags: BTreeMap<String, String>,
    pub created_time: SystemTime,
    pub last_modified_time: SystemTime,
    /// The `ClientToken` the create carried, where it carried one: the idempotency token that
    /// names this template on a retry of that same create.
    pub client_token: Option<String>,
}

impl TaskTemplateRecord {
    /// The modelled `TaskTemplateSearchSummary` a search of the templates reports: the stored
    /// template, beside the instance that holds it.
    #[must_use]
    pub fn to_search_summary(&self, instance_id: &str) -> TaskTemplateSearchSummary {
        TaskTemplateSearchSummary {
            id: self.id.clone(),
            arn: self.arn.clone(),
            instance_id: Some(instance_id.to_string()),
            name: self.name.clone(),
            description: self.description.clone(),
            status: Some(self.status.clone()),
            contact_flow_id: self.contact_flow_id.clone(),
            self_assign_flow_id: self.self_assign_flow_id.clone(),
            fields: Some(self.fields.clone()),
            tags: tags_out(&self.tags),
            last_modified_time: Some(to_date_time(self.last_modified_time)),
            created_time: Some(to_date_time(self.created_time)),
        }
    }

    /// The fields a search condition names this template by ([`TASK_TEMPLATE_SEARCH_FIELDS`]),
    /// each paired with the value this record holds for it: its name, and its description where
    /// it has one.
    #[must_use]
    pub fn searchable_fields(&self) -> [(&str, Option<&str>); 2] {
        [
            (TASK_TEMPLATE_SEARCH_FIELDS[0], Some(self.name.as_str())),
            (TASK_TEMPLATE_SEARCH_FIELDS[1], self.description.as_deref()),
        ]
    }
}

/// The name a field identifier carries, where it carries one.
fn field_name(id: &TaskTemplateFieldIdentifier) -> Option<&str> {
    id.name.as_deref()
}

/// The rule `fields`, `constraints` and `contact_flow_id` break together, as the modelled
/// `PropertyValidationException` that names the property path it is about, or `None` when the
/// three satisfy every rule this file's note lists.
///
/// The rules are checked in the order the member list declares them, so a request breaking more
/// than one is reported by the first: the fields themselves, then the constraints over them,
/// then the flow a task created from the template runs.
#[must_use]
pub fn task_template_property_problem(
    fields: &[TaskTemplateField],
    constraints: Option<&TaskTemplateConstraints>,
    contact_flow_id: Option<&str>,
) -> Option<PropertyValidationException> {
    let named: Vec<&TaskTemplateField> = fields
        .iter()
        .filter(|field| field.r#type.as_deref() == Some(TASK_TEMPLATE_FIELD_TYPE_NAME))
        .collect();
    let name_field = match named.as_slice() {
        [] => {
            return Some(property_problem(
                TASK_TEMPLATE_FIELDS_PROPERTY,
                REQUIRED_PROPERTY_MISSING,
                "The request must contain exactly one field of type NAME",
            ))
        }
        [only] => *only,
        _ => {
            return Some(property_problem(
                TASK_TEMPLATE_FIELDS_PROPERTY,
                UNIQUE_CONSTRAINT_VIOLATED,
                "The request must contain exactly one field of type NAME",
            ))
        }
    };

    let required = constraints
        .and_then(|constraints| constraints.required_fields.as_deref())
        .unwrap_or_default();
    if required.is_empty() {
        return Some(property_problem(
            TASK_TEMPLATE_REQUIRED_FIELDS_PROPERTY,
            REQUIRED_PROPERTY_MISSING,
            "The RequiredFields array must contain at least one element",
        ));
    }
    let name_is_required = required.iter().any(|entry| {
        entry
            .id
            .as_ref()
            .and_then(field_name)
            .is_some_and(|required_name| Some(required_name) == field_name(&name_field.id))
    });
    if !name_is_required {
        return Some(property_problem(
            TASK_TEMPLATE_REQUIRED_FIELDS_PROPERTY,
            REQUIRED_PROPERTY_MISSING,
            "The field of type NAME must be included in RequiredFields",
        ));
    }

    let has_quick_connect_field = fields
        .iter()
        .any(|field| field.r#type.as_deref() == Some(TASK_TEMPLATE_FIELD_TYPE_QUICK_CONNECT));
    if !has_quick_connect_field && contact_flow_id.is_none_or(str::is_empty) {
        return Some(property_problem(
            TASK_TEMPLATE_CONTACT_FLOW_PROPERTY,
            REQUIRED_PROPERTY_MISSING,
            "The request must contain either a ContactFlowId or a field of type QUICK_CONNECT",
        ));
    }
    None
}

/// The modelled `PropertyValidationException` for one broken rule: the property path it is
/// about, the reason the model's own enum names for it, and the sentence that states the rule.
fn property_problem(path: &str, reason: &str, message: &str) -> PropertyValidationException {
    PropertyValidationException {
        message: message.to_string(),
        property_list: Some(vec![PropertyValidationExceptionProperty {
            property_path: path.to_string(),
            reason: reason.to_string(),
            message: message.to_string(),
        }]),
    }
}

/// The criteria `SearchTaskTemplates` narrows by, read as [`super::resource_search`] reads every
/// control-plane search criteria of this service.
impl SearchCriteria for TaskTemplateSearchCriteria {
    fn and_conditions(&self) -> &[Self] {
        self.and_conditions.as_deref().unwrap_or_default()
    }

    fn or_conditions(&self) -> &[Self] {
        self.or_conditions.as_deref().unwrap_or_default()
    }

    fn string_condition(&self) -> Option<&StringCondition> {
        self.string_condition.as_ref()
    }
}

impl AttributeAndCondition for TaskTemplateAttributeAndCondition {
    fn tag_conditions(&self) -> &[TagCondition] {
        self.tag_conditions.as_deref().unwrap_or_default()
    }
}

impl AttributeFilter for TaskTemplateAttributeFilter {
    type And = TaskTemplateAttributeAndCondition;

    fn or_conditions(&self) -> &[Self::And] {
        self.or_conditions.as_deref().unwrap_or_default()
    }

    fn and_condition(&self) -> Option<&Self::And> {
        self.and_condition.as_ref()
    }

    fn tag_condition(&self) -> Option<&TagCondition> {
        self.tag_condition.as_ref()
    }
}

impl InstanceRecord {
    /// The ARN a task template of this instance carries: the instance's own ARN plus the
    /// task-template segment and the template's identifier.
    #[must_use]
    pub fn task_template_arn(&self, task_template_id: &str) -> String {
        format!("{}/{TASK_TEMPLATE_SEGMENT}/{task_template_id}", self.arn)
    }

    /// The id of the task template this instance already created under the idempotency token
    /// `client_token`, if it holds one. The companion of the token stored on the record: a
    /// retried create names the template it already made rather than a second copy of it.
    #[must_use]
    pub fn task_template_id_for_token(&self, client_token: &str) -> Option<&str> {
        self.task_templates
            .values()
            .find(|template| template.client_token.as_deref() == Some(client_token))
            .map(|template| template.id.as_str())
    }

    /// Every task template of this instance the search `criteria` and `filter` admit, each
    /// paired with the identifier a page of them is cut on and projected as the modelled summary
    /// a search reports.
    ///
    /// A pure read of the store: the page a search answers with is cut out of this by
    /// [`super::paginate`] once the guard is released, and the count it reports is how many
    /// entries this hands back. Criteria the request leaves out narrow nothing, so a search
    /// carrying neither reports every template the instance holds — in ascending identifier
    /// order, the order the records are kept in and the key a page cursor names.
    ///
    /// The filter carries TWO sets of tag conditions — the attribute filter every searchable
    /// plane of this service shares and the one this plane declares for itself
    /// (`smithy_query(query="shape",shape="TaskTemplateSearchFilter")`) — and a template has to
    /// satisfy each one the request carries, the way a node satisfies every part it carries.
    #[must_use]
    pub fn searched_task_templates(
        &self,
        criteria: Option<&TaskTemplateSearchCriteria>,
        filter: Option<&TaskTemplateSearchFilter>,
    ) -> Vec<(String, TaskTemplateSearchSummary)> {
        let attribute_filter = filter.and_then(|filter| filter.attribute_filter.as_ref());
        let template_filter = filter.and_then(|filter| filter.task_template_attribute_filter.as_ref());
        self.task_templates
            .values()
            .filter(|record| {
                let fields = record.searchable_fields();
                let fields: SearchableFields<'_> = &fields;
                criteria.is_none_or(|criteria| criteria_admits(criteria, fields))
                    && attribute_filter
                        .is_none_or(|filter| attribute_filter_admits(filter, &record.tags))
                    && template_filter
                        .is_none_or(|filter| attribute_filter_admits(filter, &record.tags))
            })
            .map(|record| (record.id.clone(), record.to_search_summary(&self.id)))
            .collect()
    }
}
