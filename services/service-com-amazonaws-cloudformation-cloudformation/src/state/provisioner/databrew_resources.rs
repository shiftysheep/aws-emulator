// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of the AWS Glue DataBrew estate: the dataset an
//! `AWS::DataBrew::Dataset` declares, the recipe an `AWS::DataBrew::Recipe` declares, the
//! ruleset an `AWS::DataBrew::Ruleset` declares, the schedule an `AWS::DataBrew::Schedule`
//! declares, the project an `AWS::DataBrew::Project` declares and the job an
//! `AWS::DataBrew::Job` declares — each created in AWS Glue DataBrew itself, so a client that
//! deployed the stack reads the resource back through that service's own `Describe…` and finds
//! it in its own `List…`.
//!
//! One file of [`super`]'s per-type arms, dispatched to by its `Provisioner::DataBrewResource`
//! variant, which carries which of the six the declaration is ([`Resource`]).
//!
//! ## Why the resources are really created
//!
//! A CloudFormation resource type's handler calls the owning service's control-plane API, so a
//! stack that reported a DataBrew resource created while nothing created it would publish a
//! name resolving to nothing: no job to describe, start or profile, no project to open a
//! session on, and a teardown that cannot be told apart from a create that silently did
//! nothing. Every arm here therefore makes that service's own call, and whatever it answers
//! short of success fails the RESOURCE — which is what rolls the stack back.
//!
//! ## What identifies each of them
//!
//! Every one of the six is addressed by the `Name` its own declaration states and by nothing
//! else: each create takes that name as a required member and mints no identifier of its own,
//! and every later call of that service on one binds the name as its URI label
//! (`smithy_query(query="operation",operation="CreateDataset,CreateRecipe,CreateRuleset,\
//! CreateSchedule,CreateProject,CreateProfileJob,CreateRecipeJob",model_path="services/\
//! service-com-amazonaws-databrew-awsgluedatabrew/smithy-model/\
//! com-amazonaws-databrew-awsgluedatabrew.json")`). So the identity CloudFormation holds for
//! the resource — the name the naming rules compute from the declaration, which is what each
//! type's `Ref` returns — is exactly the name that service stores it under, and no arm here
//! re-points it. None of these types publishes an `Fn::GetAtt` attribute, so a create reports
//! no attribute either.
//!
//! ## How a declaration becomes the request
//!
//! Each type's properties ARE the members of its create, under the same names: a dataset's
//! `Input`, `Format`, `FormatOptions` and `PathOptions`, a project's `DatasetName`,
//! `RecipeName`, `RoleArn` and `Sample`, a job's `OutputLocation`, `JobSample`, `Outputs` and
//! the rest. The two that differ are the job's `ProfileConfiguration`, which that API takes as
//! `Configuration`, and its `Recipe`, which it takes as `RecipeReference`. A property no arm
//! carries onto the owning call is REFUSED rather than dropped silently
//! ([`refuse_unmapped_properties`]), and nothing is sent that the declaration did not state —
//! so a profile job declared with no `OutputLocation` reaches `CreateProfileJob` without one
//! and is refused by that operation's own validation, exactly as a client calling it directly
//! would be.
//!
//! Two of these collections are stated one way and taken the other: a rule's `SubstitutionMap`
//! and a dataset's `PathOptions$Parameters` are MAPS keyed by names of the caller's own on the
//! owning API, while the declaring types state them as LISTS of entries naming the key in one
//! member and carrying the value in another, so each reaches the call as the map that member is
//! ([`ENTRY_LISTS`]).
//!
//! A job's `Type` is the one property that is not a member of any call: it selects WHICH create
//! the declaration maps onto (`CreateProfileJob` for `PROFILE`, `CreateRecipeJob` for `RECIPE`)
//! and therefore which members that call takes.
//!
//! ## What a changed declaration does
//!
//! Each type has an update of its own — `UpdateDataset`, `UpdateRecipe`, `UpdateRuleset`,
//! `UpdateSchedule`, `UpdateProject`, `UpdateProfileJob` and `UpdateRecipeJob` — which takes
//! the resource's own name as its URI label together with the configuration it is to end up
//! with, so a changed declaration is applied to the resource the stack created rather than
//! replacing it (and its `CreateDate` is kept, since the resource is never re-made). A property
//! that update does NOT take is create-only and a declaration restating it replaces the
//! resource ([`super::super::template::replacement_properties`] carries the rows). The `Tags`
//! are not among any update's members: that service holds them through its own
//! `TagResource`/`UntagResource`, which is where the set a carried-forward resource ends up
//! with is reconciled ([`retag_databrew_resource`]).
//!
//! ## What a declaration that service refuses does
//!
//! Nothing here judges a declared value. Every constraint is that service's own — a required
//! member the declaration omits, a name outside the alphabet it publishes, a dataset or recipe
//! the declaration names that the account does not hold, a project whose dataset object cannot
//! be read — and each of those refusals is what fails the resource and rolls the stack back,
//! which is what a client calling that service directly would see.

use super::*;

/// Which of the six AWS Glue DataBrew resources a declaration is, carried by the one
/// `Provisioner` variant these arms are reached through so the six share one set of arms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resource {
    /// `AWS::DataBrew::Dataset`.
    Dataset,
    /// `AWS::DataBrew::Job`.
    Job,
    /// `AWS::DataBrew::Project`.
    Project,
    /// `AWS::DataBrew::Recipe`.
    Recipe,
    /// `AWS::DataBrew::Ruleset`.
    Ruleset,
    /// `AWS::DataBrew::Schedule`.
    Schedule,
}

/// The DATASET: "a collection of rows and columns" a project and a job act upon.
pub(in crate::state) const DATABREW_DATASET: &str = "AWS::DataBrew::Dataset";
/// The JOB: the profile job that analyses a dataset, or the recipe job that transforms one.
pub(in crate::state) const DATABREW_JOB: &str = "AWS::DataBrew::Job";
/// The PROJECT: the interactive session a recipe is developed in, over one dataset.
pub(in crate::state) const DATABREW_PROJECT: &str = "AWS::DataBrew::Project";
/// The RECIPE: the ordered steps a job applies to a dataset.
pub(in crate::state) const DATABREW_RECIPE: &str = "AWS::DataBrew::Recipe";
/// The RULESET: the data-quality rules a validation checks a dataset against.
pub(in crate::state) const DATABREW_RULESET: &str = "AWS::DataBrew::Ruleset";
/// The SCHEDULE: the cron expression a set of jobs runs on.
pub(in crate::state) const DATABREW_SCHEDULE: &str = "AWS::DataBrew::Schedule";

/// Which of the six a resource type is, or `None` for a type that is not one of this family's
/// — the catalogue [`super::provisioner_for`] falls through to.
///
/// The ONE reading of those names, so the catalogue of recognised types, the replacement rules
/// and the provisioning arms cannot disagree about which type is which resource.
pub(in crate::state) fn resource_of(resource_type: &str) -> Option<Resource> {
    match resource_type {
        DATABREW_DATASET => Some(Resource::Dataset),
        DATABREW_JOB => Some(Resource::Job),
        DATABREW_PROJECT => Some(Resource::Project),
        DATABREW_RECIPE => Some(Resource::Recipe),
        DATABREW_RULESET => Some(Resource::Ruleset),
        DATABREW_SCHEDULE => Some(Resource::Schedule),
        _ => None,
    }
}

/// Every `AWS::DataBrew::*` type a template may declare, in one list: the catalogue of
/// recognised types is checked against it, so a type this file registers is recognised at
/// submit AND provisioned.
#[cfg(test)]
const EVERY_DATABREW_TYPE: &[&str] = &[
    DATABREW_DATASET,
    DATABREW_JOB,
    DATABREW_PROJECT,
    DATABREW_RECIPE,
    DATABREW_RULESET,
    DATABREW_SCHEDULE,
];

/// AWS Glue DataBrew's signing name, from its own model (`sigv4Name: databrew`, which is also
/// its `awsService.arnNamespace` and `endpointPrefix`). It speaks `restJson1`, so its calls
/// ride on [`call_rest_json_named`], each on the URI its own operation's `@http` binding
/// declares, naming the operation so a refusal is reported the way that service's own SDK
/// raises it.
pub(in crate::state) const DATABREW_SIGNING_NAME: &str = "databrew";

/// The collections each resource of this family is created under and addressed beneath, as
/// each operation's own `@http` binding spells them.
const DATASETS_URI: &str = "/datasets";
const RECIPES_URI: &str = "/recipes";
const RULESETS_URI: &str = "/rulesets";
const SCHEDULES_URI: &str = "/schedules";
const PROJECTS_URI: &str = "/projects";
const JOBS_URI: &str = "/jobs";
const PROFILE_JOBS_URI: &str = "/profileJobs";
const RECIPE_JOBS_URI: &str = "/recipeJobs";
const TAGS_URI: &str = "/tags";

/// The segment `DeleteRecipeVersion` addresses one version of a recipe beneath
/// (`DELETE /recipes/{Name}/recipeVersion/{RecipeVersion}`), and the alias that call takes for
/// the recipe's working draft — the one version a `CreateRecipe` makes, so it is the version a
/// stack's own recipe is held at.
const RECIPE_VERSION_SEGMENT: &str = "recipeVersion";
const LATEST_WORKING_VERSION: &str = "LATEST_WORKING";

/// The operations these arms call, as AWS Glue DataBrew's own model names them.
const CREATE_DATASET: &str = "CreateDataset";
const UPDATE_DATASET: &str = "UpdateDataset";
const DESCRIBE_DATASET: &str = "DescribeDataset";
const DELETE_DATASET: &str = "DeleteDataset";
const CREATE_RECIPE: &str = "CreateRecipe";
const UPDATE_RECIPE: &str = "UpdateRecipe";
const DESCRIBE_RECIPE: &str = "DescribeRecipe";
const DELETE_RECIPE_VERSION: &str = "DeleteRecipeVersion";
const CREATE_RULESET: &str = "CreateRuleset";
const UPDATE_RULESET: &str = "UpdateRuleset";
const DESCRIBE_RULESET: &str = "DescribeRuleset";
const DELETE_RULESET: &str = "DeleteRuleset";
const CREATE_SCHEDULE: &str = "CreateSchedule";
const UPDATE_SCHEDULE: &str = "UpdateSchedule";
const DESCRIBE_SCHEDULE: &str = "DescribeSchedule";
const DELETE_SCHEDULE: &str = "DeleteSchedule";
const CREATE_PROJECT: &str = "CreateProject";
const UPDATE_PROJECT: &str = "UpdateProject";
const DESCRIBE_PROJECT: &str = "DescribeProject";
const DELETE_PROJECT: &str = "DeleteProject";
const CREATE_PROFILE_JOB: &str = "CreateProfileJob";
const UPDATE_PROFILE_JOB: &str = "UpdateProfileJob";
const CREATE_RECIPE_JOB: &str = "CreateRecipeJob";
const UPDATE_RECIPE_JOB: &str = "UpdateRecipeJob";
const DESCRIBE_JOB: &str = "DescribeJob";
const DELETE_JOB: &str = "DeleteJob";
const TAG_RESOURCE: &str = "TagResource";
const UNTAG_RESOURCE: &str = "UntagResource";

/// The error code AWS Glue DataBrew answers about a resource it does not hold
/// (`ResourceNotFoundException`, the modelled 404 of every read, delete and tagging call of
/// that service), judged on the CODE and never on a message that carries the request's own
/// values.
const DATABREW_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The member every create takes the resource's own name as, which is also the property every
/// one of these types states it in.
const NAME_MEMBER: &str = "Name";

/// The property that says which KIND of job an `AWS::DataBrew::Job` declares, and the two
/// values it takes (the modelled `JobType`).
const TYPE_PROPERTY: &str = "Type";
const PROFILE_JOB_TYPE: &str = "PROFILE";
const RECIPE_JOB_TYPE: &str = "RECIPE";

/// The property and the member a tag set travels as: a MAP of tag key to value on both sides
/// (every one of these creates takes a `TagMap`), and the member `TagResource` takes and every
/// `Describe…` reports one in.
const TAGS_PROPERTY: &str = "Tags";
const TAGS_MEMBER: &str = "Tags";

/// The member every `Describe…` of this family reports the resource's own ARN in, which is the
/// handle that service's tagging calls address it by.
const RESOURCE_ARN_MEMBER: &str = "ResourceArn";

/// The code a declaration missing a property its resource type REQUIRES is refused under: the
/// request the handler was given is what is at fault, which is the invalid-request class.
const MISSING_PROPERTY_CODE: &str = "InvalidRequest";

/// WHICH call a declaration maps onto: the five types with one create each, plus the two a job
/// declaration is one of. The shape decides the request's members and the URI it is sent on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    Dataset,
    Recipe,
    Ruleset,
    Schedule,
    Project,
    ProfileJob,
    RecipeJob,
}

/// The shape a declaration of `resource_kind` is, read off the declared property document.
///
/// Only a JOB needs the document: its `Type` is what says whether `CreateProfileJob` or
/// `CreateRecipeJob` is the call, and a declaration stating neither value describes no job at
/// all, so it is refused here rather than with a request that service would have to reject.
fn shape_of(
    resource_kind: Resource,
    resource_type: &str,
    declared: &Value,
) -> Result<Shape, Refusal> {
    match resource_kind {
        Resource::Dataset => Ok(Shape::Dataset),
        Resource::Recipe => Ok(Shape::Recipe),
        Resource::Ruleset => Ok(Shape::Ruleset),
        Resource::Schedule => Ok(Shape::Schedule),
        Resource::Project => Ok(Shape::Project),
        Resource::Job => match declared.get(TYPE_PROPERTY).and_then(Value::as_str) {
            Some(PROFILE_JOB_TYPE) => Ok(Shape::ProfileJob),
            Some(RECIPE_JOB_TYPE) => Ok(Shape::RecipeJob),
            _ => Err(Refusal {
                code: MISSING_PROPERTY_CODE.to_string(),
                message: format!("{resource_type} declares no {TYPE_PROPERTY}"),
            }),
        },
    }
}

/// Every property a declaration of `shape` may state, which is what a declaration is held to:
/// a property no arm here carries onto the owning call is refused rather than dropped.
///
/// Each list is the type's own published property set, narrowed for a JOB to the half its
/// `Type` selects — the members its create takes — since the other half names nothing that
/// call carries.
fn published_properties(shape: Shape) -> &'static [&'static str] {
    match shape {
        Shape::Dataset => &[
            "Format",
            "FormatOptions",
            "Input",
            NAME_MEMBER,
            "PathOptions",
            TAGS_PROPERTY,
        ],
        Shape::Recipe => &["Description", NAME_MEMBER, "Steps", TAGS_PROPERTY],
        Shape::Ruleset => &[
            "Description",
            NAME_MEMBER,
            "Rules",
            TAGS_PROPERTY,
            "TargetArn",
        ],
        Shape::Schedule => &["CronExpression", "JobNames", NAME_MEMBER, TAGS_PROPERTY],
        Shape::Project => &[
            "DatasetName",
            NAME_MEMBER,
            "RecipeName",
            "RoleArn",
            "Sample",
            TAGS_PROPERTY,
        ],
        Shape::ProfileJob => &[
            "DatasetName",
            "EncryptionKeyArn",
            "EncryptionMode",
            "JobSample",
            "LogSubscription",
            "MaxCapacity",
            "MaxRetries",
            NAME_MEMBER,
            "OutputLocation",
            "ProfileConfiguration",
            "RoleArn",
            TAGS_PROPERTY,
            "Timeout",
            TYPE_PROPERTY,
            "ValidationConfigurations",
        ],
        Shape::RecipeJob => &[
            "DataCatalogOutputs",
            "DatabaseOutputs",
            "DatasetName",
            "EncryptionKeyArn",
            "EncryptionMode",
            "LogSubscription",
            "MaxCapacity",
            "MaxRetries",
            NAME_MEMBER,
            "Outputs",
            "ProjectName",
            "Recipe",
            "RoleArn",
            TAGS_PROPERTY,
            "Timeout",
            TYPE_PROPERTY,
        ],
    }
}

/// The declared properties that are members of the resource's own CREATE, as
/// `(property, member)`.
///
/// Every pair but two is the same name on both sides; the job's `ProfileConfiguration` travels
/// as that call's `Configuration` and its `Recipe` as `RecipeReference`. The NAME is not here
/// — it is sent from the resource's own identity — and neither are the `Tags`, which travel as
/// the map member each create takes them in.
fn create_members(shape: Shape) -> &'static [(&'static str, &'static str)] {
    match shape {
        Shape::Dataset => &[
            ("Format", "Format"),
            ("FormatOptions", "FormatOptions"),
            ("Input", "Input"),
            ("PathOptions", "PathOptions"),
        ],
        Shape::Recipe => &[("Description", "Description"), ("Steps", "Steps")],
        Shape::Ruleset => &[
            ("Description", "Description"),
            ("Rules", "Rules"),
            ("TargetArn", "TargetArn"),
        ],
        Shape::Schedule => &[
            ("CronExpression", "CronExpression"),
            ("JobNames", "JobNames"),
        ],
        Shape::Project => &[
            ("DatasetName", "DatasetName"),
            ("RecipeName", "RecipeName"),
            ("RoleArn", "RoleArn"),
            ("Sample", "Sample"),
        ],
        Shape::ProfileJob => &[
            ("DatasetName", "DatasetName"),
            ("EncryptionKeyArn", "EncryptionKeyArn"),
            ("EncryptionMode", "EncryptionMode"),
            ("JobSample", "JobSample"),
            ("LogSubscription", "LogSubscription"),
            ("MaxCapacity", "MaxCapacity"),
            ("MaxRetries", "MaxRetries"),
            ("OutputLocation", "OutputLocation"),
            ("ProfileConfiguration", "Configuration"),
            ("RoleArn", "RoleArn"),
            ("Timeout", "Timeout"),
            ("ValidationConfigurations", "ValidationConfigurations"),
        ],
        Shape::RecipeJob => &[
            ("DataCatalogOutputs", "DataCatalogOutputs"),
            ("DatabaseOutputs", "DatabaseOutputs"),
            ("DatasetName", "DatasetName"),
            ("EncryptionKeyArn", "EncryptionKeyArn"),
            ("EncryptionMode", "EncryptionMode"),
            ("LogSubscription", "LogSubscription"),
            ("MaxCapacity", "MaxCapacity"),
            ("MaxRetries", "MaxRetries"),
            ("Outputs", "Outputs"),
            ("ProjectName", "ProjectName"),
            ("Recipe", "RecipeReference"),
            ("RoleArn", "RoleArn"),
            ("Timeout", "Timeout"),
        ],
    }
}

/// The declared properties the resource's own UPDATE carries, which is every create member
/// that call also takes.
///
/// `UpdateProject` takes a project's `Sample` and `RoleArn` alone, `UpdateRuleset` no
/// `TargetArn`, `UpdateProfileJob` no `DatasetName`, and `UpdateRecipeJob` neither the dataset
/// nor the project nor the recipe reference — so a declaration restating one of those asks for
/// a different resource and replaces this one
/// ([`super::super::template::replacement_properties`]).
fn update_members(shape: Shape) -> &'static [(&'static str, &'static str)] {
    match shape {
        Shape::Project => &[("RoleArn", "RoleArn"), ("Sample", "Sample")],
        Shape::Ruleset => &[("Description", "Description"), ("Rules", "Rules")],
        Shape::ProfileJob => &[
            ("EncryptionKeyArn", "EncryptionKeyArn"),
            ("EncryptionMode", "EncryptionMode"),
            ("JobSample", "JobSample"),
            ("LogSubscription", "LogSubscription"),
            ("MaxCapacity", "MaxCapacity"),
            ("MaxRetries", "MaxRetries"),
            ("OutputLocation", "OutputLocation"),
            ("ProfileConfiguration", "Configuration"),
            ("RoleArn", "RoleArn"),
            ("Timeout", "Timeout"),
            ("ValidationConfigurations", "ValidationConfigurations"),
        ],
        Shape::RecipeJob => &[
            ("DataCatalogOutputs", "DataCatalogOutputs"),
            ("DatabaseOutputs", "DatabaseOutputs"),
            ("EncryptionKeyArn", "EncryptionKeyArn"),
            ("EncryptionMode", "EncryptionMode"),
            ("LogSubscription", "LogSubscription"),
            ("MaxCapacity", "MaxCapacity"),
            ("MaxRetries", "MaxRetries"),
            ("Outputs", "Outputs"),
            ("RoleArn", "RoleArn"),
            ("Timeout", "Timeout"),
        ],
        other => create_members(other),
    }
}

/// The create operation and the collection it is bound to, for one declaration's shape.
fn create_binding(shape: Shape) -> (&'static str, &'static str) {
    match shape {
        Shape::Dataset => (CREATE_DATASET, DATASETS_URI),
        Shape::Recipe => (CREATE_RECIPE, RECIPES_URI),
        Shape::Ruleset => (CREATE_RULESET, RULESETS_URI),
        Shape::Schedule => (CREATE_SCHEDULE, SCHEDULES_URI),
        Shape::Project => (CREATE_PROJECT, PROJECTS_URI),
        Shape::ProfileJob => (CREATE_PROFILE_JOB, PROFILE_JOBS_URI),
        Shape::RecipeJob => (CREATE_RECIPE_JOB, RECIPE_JOBS_URI),
    }
}

/// The update operation and the collection ONE resource is addressed beneath for it. A job's
/// update is bound under the collection of its own KIND, where its read and its delete are
/// bound under the one job collection.
fn update_binding(shape: Shape) -> (&'static str, &'static str) {
    match shape {
        Shape::Dataset => (UPDATE_DATASET, DATASETS_URI),
        Shape::Recipe => (UPDATE_RECIPE, RECIPES_URI),
        Shape::Ruleset => (UPDATE_RULESET, RULESETS_URI),
        Shape::Schedule => (UPDATE_SCHEDULE, SCHEDULES_URI),
        Shape::Project => (UPDATE_PROJECT, PROJECTS_URI),
        Shape::ProfileJob => (UPDATE_PROFILE_JOB, PROFILE_JOBS_URI),
        Shape::RecipeJob => (UPDATE_RECIPE_JOB, RECIPE_JOBS_URI),
    }
}

/// The read operation and the collection one resource of `resource_kind` is read beneath —
/// which needs no job kind, every job being read at `GET /jobs/{Name}` whichever type it is.
fn read_binding(resource_kind: Resource) -> (&'static str, &'static str) {
    match resource_kind {
        Resource::Dataset => (DESCRIBE_DATASET, DATASETS_URI),
        Resource::Recipe => (DESCRIBE_RECIPE, RECIPES_URI),
        Resource::Ruleset => (DESCRIBE_RULESET, RULESETS_URI),
        Resource::Schedule => (DESCRIBE_SCHEDULE, SCHEDULES_URI),
        Resource::Project => (DESCRIBE_PROJECT, PROJECTS_URI),
        Resource::Job => (DESCRIBE_JOB, JOBS_URI),
    }
}

/// The members a `Describe…` reports under the properties the declaring type states them as,
/// for drift detection.
///
/// The SCALAR properties alone: a property that is a structure or a list on the wire (a
/// dataset's `Input`, a recipe's `Steps`, a ruleset's `Rules`, a job's `Outputs`) is left out,
/// which is the position every arm whose property is not a scalar is in, and the `Tags` are
/// reconciled by [`retag_databrew_resource`] instead.
fn reported_properties(resource_kind: Resource) -> &'static [(&'static str, &'static str)] {
    match resource_kind {
        Resource::Dataset => &[("Format", "Format")],
        Resource::Recipe => &[("Description", "Description")],
        Resource::Ruleset => &[("Description", "Description"), ("TargetArn", "TargetArn")],
        Resource::Schedule => &[("CronExpression", "CronExpression")],
        Resource::Project => &[
            ("DatasetName", "DatasetName"),
            ("RecipeName", "RecipeName"),
            ("RoleArn", "RoleArn"),
        ],
        Resource::Job => &[
            ("DatasetName", "DatasetName"),
            ("EncryptionKeyArn", "EncryptionKeyArn"),
            ("EncryptionMode", "EncryptionMode"),
            ("LogSubscription", "LogSubscription"),
            ("MaxCapacity", "MaxCapacity"),
            ("MaxRetries", "MaxRetries"),
            ("ProjectName", "ProjectName"),
            ("RoleArn", "RoleArn"),
            ("Timeout", "Timeout"),
            (TYPE_PROPERTY, TYPE_PROPERTY),
        ],
    }
}

/// What AWS Glue DataBrew's own model types one member as, where that is not TEXT.
///
/// A template states every scalar as text unless it wrote a JSON literal, so the members this
/// API models as numbers or booleans are read as those ([`modelled_declaration`]) rather than
/// sent as the text a template happened to spell them with. The two members keyed by names of
/// the CALLER's own — a tag set and a recipe step's `Parameters`, both `map<String, String>` —
/// are text throughout, so a value that merely looks like a number stays the text that member
/// takes.
fn modelled_as(member: &str) -> ModelledScalar {
    match member {
        // `MaxCapacity`, `MaxRetries` and `Timeout` on every job write, `Size` on a
        // `JobSample` and on a project's `Sample`, and `MaxFiles` on a dataset's `FilesLimit`.
        "MaxCapacity" | "MaxRetries" | "Timeout" | "Size" | "MaxFiles" => ModelledScalar::Number,
        // `HeaderRow` on `CsvOptions`, `MultiLine` on `JsonOptions`, `Disabled` on a `Rule`,
        // `CreateColumn` on a `DatasetParameter`.
        "HeaderRow" | "MultiLine" | "Disabled" | "CreateColumn" => ModelledScalar::Boolean,
        TAGS_MEMBER | "Parameters" | "SubstitutionMap" => ModelledScalar::TextThroughout,
        _ => ModelledScalar::AsWritten,
    }
}

/// One member the owning API takes as a MAP keyed by names of the CALLER's own, which the
/// declaring type publishes as a LIST of entries naming that key in one member and carrying its
/// value in another.
struct EntryList {
    /// The member's name, which is the same on both sides.
    member: &'static str,
    /// The entry member naming the map's KEY.
    key: &'static str,
    /// The entry member carrying the map's VALUE.
    value: &'static str,
    /// Whether that value is TEXT: the value of one of these maps is either a string the entry
    /// states as a scalar or the structure the entry nests under [`EntryList::value`].
    value_is_text: bool,
}

/// Every member of this family stated one way and taken the other
/// (`smithy_query(query="shape",shape="Rule,ValuesMap,PathOptions,PathParametersMap",\
/// model_path="services/service-com-amazonaws-databrew-awsgluedatabrew/smithy-model/\
/// com-amazonaws-databrew-awsgluedatabrew.json")`):
///
/// * a rule's `SubstitutionMap` is `map<ValueReference, ConditionValue>`, which
///   `AWS::DataBrew::Ruleset` states as entries naming the reference and the value it stands
///   for;
/// * a dataset's `PathOptions$Parameters` is `map<PathParameterName, DatasetParameter>`, which
///   `AWS::DataBrew::Dataset` states as entries naming the parameter and nesting its
///   definition.
const ENTRY_LISTS: &[EntryList] = &[
    EntryList {
        member: "SubstitutionMap",
        key: "ValueReference",
        value: "Value",
        value_is_text: true,
    },
    EntryList {
        member: "Parameters",
        key: "PathParameterName",
        value: "DatasetParameter",
        value_is_text: false,
    },
];

/// The entry list `member` is stated as, or `None` for a member stated as what it is taken as.
fn entry_list_of(member: &str) -> Option<&'static EntryList> {
    ENTRY_LISTS.iter().find(|held| held.member == member)
}

/// How deep [`modelled_member`] walks a declared document — the bound the scalar reading keeps
/// for the same reason: the nesting is the REQUESTER's, and a walk bounded only by its input
/// exhausts the native stack. These declarations nest a handful of levels at most.
const MAX_DECLARED_NESTING: usize = 32;

/// One declared value as the member `member` of the owning call: every collection the type
/// states as a LIST of entries where that API takes a MAP read as that map, at whatever depth it
/// stands, and every scalar read as the type the API models it as
/// ([`modelled_declaration`]).
fn modelled_member(member: &str, value: &Value, depth: usize) -> Value {
    if depth >= MAX_DECLARED_NESTING {
        return value.clone();
    }
    // The LIST spelling of a map member. A declaration that already states that member as the
    // map it is travels through the reading below instead, so either spelling reaches the call
    // in the one shape the member has.
    if let (Some(entry_list), Some(entries)) = (entry_list_of(member), value.as_array()) {
        return Value::Object(entries_as_map(entry_list, entries, depth));
    }
    match (modelled_as(member), value) {
        // A member the API types as a collection keyed by names of the caller's own is read as
        // the whole subtree it is: nothing inside it is a member name, so none of it is one of
        // these lists either.
        (ModelledScalar::TextThroughout | ModelledScalar::NumberThroughout, _) => {
            modelled_declaration(member, value, &modelled_as)
        }
        (_, Value::Object(members)) => Value::Object(
            members
                .iter()
                .map(|(name, held)| (name.clone(), modelled_member(name, held, depth + 1)))
                .collect(),
        ),
        // A list's entries are values of the member the list belongs to, so each is read under
        // that same member name.
        (_, Value::Array(entries)) => Value::Array(
            entries
                .iter()
                .map(|entry| modelled_member(member, entry, depth + 1))
                .collect(),
        ),
        (_, scalar) => modelled_declaration(member, scalar, &modelled_as),
    }
}

/// The entries of one such list as the MAP member they are taken as: one key per entry, named
/// by the entry's own key member and valued by what it carries.
///
/// An entry naming no key names no key of that map and contributes nothing — nothing here judges
/// a declared value, so the result is what the owning operation's own validation is given to
/// judge (a rule whose check expression then references a value nothing provides is refused by
/// that service, in its own words). A key stated twice is ONE key, the member being a map, and
/// keeps the later value.
fn entries_as_map(entry_list: &EntryList, entries: &[Value], depth: usize) -> Map<String, Value> {
    let mut mapped = Map::new();
    for entry in entries {
        let Some(key) = entry.get(entry_list.key).and_then(scalar_text) else {
            continue;
        };
        if key.is_empty() {
            continue;
        }
        let Some(value) = entry.get(entry_list.value) else {
            continue;
        };
        let value = if entry_list.value_is_text {
            Value::String(attribute_text(value))
        } else {
            modelled_member(entry_list.value, value, depth + 1)
        };
        mapped.insert(key, value);
    }
    mapped
}

/// The members `pairs` names, read out of a declared property document as the owning API types
/// them, under the member name each pair gives.
///
/// Nothing is sent for a property the declaration leaves out: the request carries what the
/// declaration said and nothing invented, which is what lets that operation's own validation
/// refuse a required member the template omitted.
fn request_members(declared: &Value, pairs: &[(&str, &str)]) -> Map<String, Value> {
    let mut request = Map::new();
    let Some(properties) = declared.as_object() else {
        return request;
    };
    for (property, member) in pairs {
        if let Some(value) = properties.get(*property) {
            request.insert((*member).to_string(), modelled_member(member, value, 0));
        }
    }
    request
}

/// Create the resource one of these types declares, in AWS Glue DataBrew itself — so a client
/// that deployed the stack reads it back through that service's own `DescribeDataset`,
/// `DescribeRecipe`, `DescribeRuleset`, `DescribeSchedule`, `DescribeProject` or `DescribeJob`,
/// finds it in the matching `List…`, and can run, start or open it.
///
/// The declaration IS the request ([`create_members`]): the resource's own name travels from
/// its identity, every other property is that create's own member, and the tags CloudFormation
/// gives the resource travel beside the declaration's own as the tag MAP that call takes.
pub(super) async fn create_databrew_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let shape = shape_of(resource_kind, &resource.resource_type, &resource.properties)?;
    refuse_unmapped_properties(resource, published_properties(shape))?;
    let mut request = request_members(&resource.properties, create_members(shape));
    request.insert(
        NAME_MEMBER.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    let tags = tags_of(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags_as_map(&tags)));
    }
    let (operation, collection) = create_binding(shape);
    call_databrew(
        ctx,
        region,
        operation,
        "POST",
        collection,
        Some(&Value::Object(request)),
    )
    .await?;
    // None of these types publishes an `Fn::GetAtt` attribute, and none of these creates mints
    // an identifier of its own: the resource keeps the name the naming rules computed, which is
    // the name it was created under.
    Ok(Created::default())
}

/// Apply a CHANGED declaration to the resource the stack created, through that resource's own
/// update — the one call that service publishes which changes one that exists, addressed by the
/// name the resource was created under.
///
/// The resource is KEPT rather than re-made, so everything that service records about it from
/// its creation — its `CreateDate` and the principal that created it — goes on reading as it
/// did.
pub(super) async fn update_databrew_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let shape = shape_of(resource_kind, &resource.resource_type, declared)?;
    refuse_unmapped_properties_of(&resource.resource_type, declared, published_properties(shape))?;
    let request = request_members(declared, update_members(shape));
    let (operation, collection) = update_binding(shape);
    call_databrew(
        ctx,
        region,
        operation,
        "PUT",
        &one_resource_uri(collection, &resource.physical_resource_id),
        Some(&Value::Object(request)),
    )
    .await?;
    Ok(Created::default())
}

/// Bring the tags of the resource a record names to the ones this deployment gives it, through
/// that service's own `TagResource` and `UntagResource`.
///
/// The set is the declaration's own `Tags` beside the ones CloudFormation propagates
/// ([`tags_of`]) — the same set the CREATE applied — so a key outside it is one this deployment
/// no longer gives the resource and is removed, and one in it with another value is re-valued.
/// Where the two already agree nothing is called at all, which is what makes this safe to ask on
/// every deployment; a resource that service no longer holds has no tags to reconcile.
///
/// The tagging calls address the resource by the ARN that service reports for it, read off its
/// own `Describe…` rather than composed here.
pub(super) async fn retag_databrew_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    let Some(read) =
        read_databrew_resource(ctx, region, resource_kind, &resource.physical_resource_id).await?
    else {
        return Ok(());
    };
    let Some(resource_arn) = reported_text(&read, RESOURCE_ARN_MEMBER) else {
        return Ok(());
    };
    let held = reported_tag_map(&read, TAGS_MEMBER);
    let (added, removed) = tag_delta(&held, &tags_of(declared, propagated));
    let uri = one_resource_uri(TAGS_URI, &resource_arn);
    if !added.is_empty() {
        call_databrew(
            ctx,
            region,
            TAG_RESOURCE,
            "POST",
            &uri,
            Some(&Value::Object(
                [(TAGS_MEMBER.to_string(), Value::Object(tags_as_map(&added)))]
                    .into_iter()
                    .collect(),
            )),
        )
        .await?;
    }
    if !removed.is_empty() {
        // `TagKeys` is an `@httpQuery` LIST, which travels as the parameter repeated once per
        // key rather than as one joined value.
        let keys = removed
            .iter()
            .map(|key| format!("tagKeys={}", percent_encoded(key)))
            .collect::<Vec<String>>()
            .join("&");
        call_databrew(
            ctx,
            region,
            UNTAG_RESOURCE,
            "DELETE",
            &format!("{uri}?{keys}"),
            None,
        )
        .await?;
    }
    Ok(())
}

/// Delete the resource a stack created, by the name it was created under — the one handle every
/// one of these deletes takes.
///
/// A RECIPE is the one of the six that service publishes no `Delete…` of: a recipe IS its
/// versions, and `CreateRecipe` makes exactly one of them, the working draft — so the delete is
/// that version's ([`LATEST_WORKING_VERSION`]), which takes the recipe away with it when it is
/// the only version the recipe holds.
///
/// A resource that service no longer holds (its modelled `ResourceNotFoundException`) is already
/// in the state the delete asks for.
pub(super) async fn delete_databrew_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let (operation, uri) = match resource_kind {
        Resource::Dataset => (DELETE_DATASET, one_resource_uri(DATASETS_URI, physical_resource_id)),
        Resource::Recipe => (
            DELETE_RECIPE_VERSION,
            format!(
                "{}/{RECIPE_VERSION_SEGMENT}/{}",
                one_resource_uri(RECIPES_URI, physical_resource_id),
                percent_encoded(LATEST_WORKING_VERSION),
            ),
        ),
        Resource::Ruleset => (DELETE_RULESET, one_resource_uri(RULESETS_URI, physical_resource_id)),
        Resource::Schedule => (
            DELETE_SCHEDULE,
            one_resource_uri(SCHEDULES_URI, physical_resource_id),
        ),
        Resource::Project => (DELETE_PROJECT, one_resource_uri(PROJECTS_URI, physical_resource_id)),
        Resource::Job => (DELETE_JOB, one_resource_uri(JOBS_URI, physical_resource_id)),
    };
    match call_databrew(ctx, region, operation, "DELETE", &uri, None).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == DATABREW_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The resource's configuration as AWS Glue DataBrew reports it, for drift detection: the
/// declared properties its own read carries back ([`reported_properties`]). A resource that read
/// no longer holds was deleted, which is what `None` reports.
pub(super) async fn describe_databrew_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let Some(read) =
        read_databrew_resource(ctx, region, resource_kind, physical_resource_id).await?
    else {
        return Ok(None);
    };
    Ok(Some(reported_as_properties(
        &read,
        reported_properties(resource_kind),
    )))
}

/// What AWS Glue DataBrew reports for ONE resource of this family, by the name it was created
/// under, or `None` for one it no longer holds.
async fn read_databrew_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let (operation, collection) = read_binding(resource_kind);
    match call_databrew(
        ctx,
        region,
        operation,
        "GET",
        &one_resource_uri(collection, physical_resource_id),
        None,
    )
    .await
    {
        Ok(answered) => Ok(Some(answered)),
        Err(refusal) if refusal.code == DATABREW_RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The URI ONE resource is addressed at: the collection, then the `@httpLabel` escaped as a
/// single path segment ([`percent_encoded`]) — a DataBrew name may carry a space and a period,
/// and an ARN its own `:` and `/`, so each addresses one resource rather than another path.
fn one_resource_uri(collection: &str, label: &str) -> String {
    format!("{collection}/{}", percent_encoded(label))
}

/// Call one AWS Glue DataBrew operation in process, on the `restJson1` wire that service
/// publishes, naming the operation so a refusal is reported the way its own SDK raises it.
async fn call_databrew(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    method: &'static str,
    uri: &str,
    body: Option<&Value>,
) -> Result<Value, Refusal> {
    call_rest_json_named(
        ctx,
        DATABREW_SIGNING_NAME,
        region,
        operation,
        method,
        uri,
        body,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A type this family registers is a type a template may DECLARE: a registered type the
    /// catalogue of recognised types does not carry would be refused at submit with
    /// "Unrecognized resource types", so no stack could ever reach the arms that provision it.
    #[test]
    fn every_registered_type_is_recognized() {
        for resource_type in EVERY_DATABREW_TYPE {
            assert!(
                crate::state::resource_types::is_recognized(resource_type),
                "case {resource_type:?}: expected the catalogue of recognised types to carry \
                 it, it does not"
            );
        }
    }

    /// And it is a type something PROVISIONS: a recognised type with no provisioner would
    /// deploy as declared-only, and a client that deployed it would read nothing back from AWS
    /// Glue DataBrew.
    #[test]
    fn every_registered_type_has_a_provisioner() {
        for resource_type in EVERY_DATABREW_TYPE {
            assert!(
                crate::state::provisioner::provisioner_for(resource_type).is_some(),
                "case {resource_type:?}: expected a provisioner, got none"
            );
        }
    }

    /// RULE: a declaration reaches the owning create as that call's own members — the same
    /// names on both sides but for the job's `ProfileConfiguration`/`Configuration` and
    /// `Recipe`/`RecipeReference` — with every member the API models as a number or a boolean
    /// read as that type, the two caller-keyed maps left as text, every collection the type
    /// states as a LIST of entries where the API takes a MAP read as that map, and NOTHING sent
    /// for a property the declaration leaves out.
    ///
    /// The rows differ along what the rule generalises over: which of the six resources the
    /// declaration is, which optional properties it states, whether a numeric member is
    /// written as a JSON number or as the text a template spells it with, and whether a map
    /// member is stated as the entry list the type publishes or as the map itself.
    #[test]
    fn a_declaration_reaches_the_create_as_its_own_members() {
        // (the case, the shape, the declared properties, the member document it travels as)
        let rows: &[(&str, Shape, Value, Value)] = &[
            (
                "a dataset over an S3 object, with its format options",
                Shape::Dataset,
                ::serde_json::json!({
                    "Name": "turbines",
                    "Format": "CSV",
                    "FormatOptions": { "Csv": { "Delimiter": ",", "HeaderRow": "true" } },
                    "Input": { "S3InputDefinition": { "Bucket": "b", "Key": "drops/t.csv" } },
                    "Tags": { "team": "data", "revision": "7" },
                }),
                ::serde_json::json!({
                    "Format": "CSV",
                    "FormatOptions": { "Csv": { "Delimiter": ",", "HeaderRow": true } },
                    "Input": { "S3InputDefinition": { "Bucket": "b", "Key": "drops/t.csv" } },
                }),
            ),
            (
                "a recipe with one step and no description",
                Shape::Recipe,
                ::serde_json::json!({
                    "Name": "lower",
                    "Steps": [{
                        "Action": {
                            "Operation": "LOWER_CASE",
                            "Parameters": { "sourceColumn": "turbine" },
                        },
                    }],
                }),
                ::serde_json::json!({
                    "Steps": [{
                        "Action": {
                            "Operation": "LOWER_CASE",
                            "Parameters": { "sourceColumn": "turbine" },
                        },
                    }],
                }),
            ),
            (
                "a project whose sample size is written as text",
                Shape::Project,
                ::serde_json::json!({
                    "Name": "p",
                    "DatasetName": "turbines",
                    "RecipeName": "lower",
                    "RoleArn": "arn:aws:iam::000000000000:role/brew",
                    "Sample": { "Type": "FIRST_N", "Size": "500" },
                }),
                ::serde_json::json!({
                    "DatasetName": "turbines",
                    "RecipeName": "lower",
                    "RoleArn": "arn:aws:iam::000000000000:role/brew",
                    "Sample": { "Type": "FIRST_N", "Size": 500 },
                }),
            ),
            (
                "a profile job with an output location and a sample",
                Shape::ProfileJob,
                ::serde_json::json!({
                    "Name": "profile",
                    "Type": "PROFILE",
                    "DatasetName": "turbines",
                    "RoleArn": "arn:aws:iam::000000000000:role/brew",
                    "OutputLocation": { "Bucket": "b", "Key": "profiles/" },
                    "JobSample": { "Mode": "CUSTOM_ROWS", "Size": 3 },
                    "Timeout": 30,
                    "MaxCapacity": "2",
                    "ProfileConfiguration": { "ProfileColumns": [{ "Name": "turbine" }] },
                }),
                ::serde_json::json!({
                    "Configuration": { "ProfileColumns": [{ "Name": "turbine" }] },
                    "DatasetName": "turbines",
                    "JobSample": { "Mode": "CUSTOM_ROWS", "Size": 3 },
                    "MaxCapacity": 2,
                    "OutputLocation": { "Bucket": "b", "Key": "profiles/" },
                    "RoleArn": "arn:aws:iam::000000000000:role/brew",
                    "Timeout": 30,
                }),
            ),
            (
                "a profile job declared with NO output location, which travels without one",
                Shape::ProfileJob,
                ::serde_json::json!({
                    "Name": "profile",
                    "Type": "PROFILE",
                    "DatasetName": "turbines",
                    "RoleArn": "arn:aws:iam::000000000000:role/brew",
                    "LogSubscription": "DISABLE",
                }),
                ::serde_json::json!({
                    "DatasetName": "turbines",
                    "LogSubscription": "DISABLE",
                    "RoleArn": "arn:aws:iam::000000000000:role/brew",
                }),
            ),
            (
                "a recipe job whose recipe reference travels under that member",
                Shape::RecipeJob,
                ::serde_json::json!({
                    "Name": "transform",
                    "Type": "RECIPE",
                    "DatasetName": "turbines",
                    "RoleArn": "arn:aws:iam::000000000000:role/brew",
                    "Recipe": { "Name": "lower", "Version": "1.0" },
                    "Outputs": [{ "Location": { "Bucket": "b", "Key": "out/" } }],
                    "MaxRetries": "0",
                }),
                ::serde_json::json!({
                    "DatasetName": "turbines",
                    "MaxRetries": 0,
                    "Outputs": [{ "Location": { "Bucket": "b", "Key": "out/" } }],
                    "RecipeReference": { "Name": "lower", "Version": "1.0" },
                    "RoleArn": "arn:aws:iam::000000000000:role/brew",
                }),
            ),
            (
                "a ruleset over a dataset ARN",
                Shape::Ruleset,
                ::serde_json::json!({
                    "Name": "checks",
                    "TargetArn": "arn:aws:databrew:us-east-1:000000000000:dataset/turbines",
                    "Rules": [{
                        "Name": "not null",
                        "CheckExpression": "AGG(MISSING_VALUES_PERCENTAGE) == 0",
                        "Disabled": "false",
                    }],
                }),
                ::serde_json::json!({
                    "Rules": [{
                        "Name": "not null",
                        "CheckExpression": "AGG(MISSING_VALUES_PERCENTAGE) == 0",
                        "Disabled": false,
                    }],
                    "TargetArn": "arn:aws:databrew:us-east-1:000000000000:dataset/turbines",
                }),
            ),
            (
                "a rule whose substitution values are stated as entries",
                Shape::Ruleset,
                ::serde_json::json!({
                    "Name": "checks",
                    "TargetArn": "arn:aws:databrew:us-east-1:000000000000:dataset/turbines",
                    "Rules": [{
                        "Name": "few duplicates",
                        "CheckExpression": "AGG(DUPLICATE_ROWS_COUNT) < :val",
                        "SubstitutionMap": [
                            { "ValueReference": ":val", "Value": "100" },
                            { "ValueReference": ":col", "Value": "`turbine`" },
                            // An entry naming no reference names no key of that map.
                            { "Value": "9" },
                        ],
                    }],
                }),
                ::serde_json::json!({
                    "Rules": [{
                        "Name": "few duplicates",
                        "CheckExpression": "AGG(DUPLICATE_ROWS_COUNT) < :val",
                        "SubstitutionMap": { ":val": "100", ":col": "`turbine`" },
                    }],
                    "TargetArn": "arn:aws:databrew:us-east-1:000000000000:dataset/turbines",
                }),
            ),
            (
                "a rule already stating its substitution values as that map",
                Shape::Ruleset,
                ::serde_json::json!({
                    "Name": "checks",
                    "TargetArn": "arn:aws:databrew:us-east-1:000000000000:dataset/turbines",
                    "Rules": [{
                        "Name": "few duplicates",
                        "CheckExpression": "AGG(DUPLICATE_ROWS_COUNT) < :val",
                        "SubstitutionMap": { ":val": 100 },
                    }],
                }),
                ::serde_json::json!({
                    "Rules": [{
                        "Name": "few duplicates",
                        "CheckExpression": "AGG(DUPLICATE_ROWS_COUNT) < :val",
                        "SubstitutionMap": { ":val": "100" },
                    }],
                    "TargetArn": "arn:aws:databrew:us-east-1:000000000000:dataset/turbines",
                }),
            ),
            (
                "a dataset whose path parameters are stated as entries",
                Shape::Dataset,
                ::serde_json::json!({
                    "Name": "turbines",
                    "Input": { "S3InputDefinition": { "Bucket": "b", "Key": "drops/" } },
                    "PathOptions": {
                        "FilesLimit": { "MaxFiles": "3" },
                        "Parameters": [{
                            "PathParameterName": "day",
                            "DatasetParameter": {
                                "Name": "day",
                                "Type": "Datetime",
                                "CreateColumn": "true",
                                "DatetimeOptions": { "Format": "yyyy-MM-dd" },
                            },
                        }],
                    },
                }),
                ::serde_json::json!({
                    "Input": { "S3InputDefinition": { "Bucket": "b", "Key": "drops/" } },
                    "PathOptions": {
                        "FilesLimit": { "MaxFiles": 3 },
                        "Parameters": {
                            "day": {
                                "Name": "day",
                                "Type": "Datetime",
                                "CreateColumn": true,
                                "DatetimeOptions": { "Format": "yyyy-MM-dd" },
                            },
                        },
                    },
                }),
            ),
            (
                "a schedule naming the jobs it runs",
                Shape::Schedule,
                ::serde_json::json!({
                    "Name": "nightly",
                    "CronExpression": "cron(0 2 * * ? *)",
                    "JobNames": ["profile"],
                }),
                ::serde_json::json!({
                    "CronExpression": "cron(0 2 * * ? *)",
                    "JobNames": ["profile"],
                }),
            ),
        ];
        for (case, shape, declared, expected) in rows {
            let actual = Value::Object(request_members(declared, create_members(*shape)));
            assert_eq!(
                &actual, expected,
                "case {case:?}: expected the member document {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a job declaration's `Type` is what selects the call it maps onto, and one stating
    /// neither published value describes no job at all and is refused rather than sent.
    #[test]
    fn a_jobs_type_selects_the_call_it_maps_onto() {
        // (the case, the declared `Type`, the shape it selects)
        let selected: &[(&str, Value, Shape)] = &[
            (
                "a profile job",
                ::serde_json::json!({ "Type": "PROFILE" }),
                Shape::ProfileJob,
            ),
            (
                "a recipe job",
                ::serde_json::json!({ "Type": "RECIPE" }),
                Shape::RecipeJob,
            ),
        ];
        for (case, declared, expected) in selected {
            let actual = shape_of(Resource::Job, DATABREW_JOB, declared)
                .expect("a declared job type selects a call");
            assert_eq!(
                &actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
        // (the case, the declaration that names no job)
        let refused: &[(&str, Value)] = &[
            ("no Type at all", ::serde_json::json!({ "Name": "j" })),
            (
                "a Type outside the published set",
                ::serde_json::json!({ "Type": "SOMETHING" }),
            ),
            (
                "a Type that is not text",
                ::serde_json::json!({ "Type": 7 }),
            ),
            ("no properties at all", Value::Null),
        ];
        for (case, declared) in refused {
            let refusal = shape_of(Resource::Job, DATABREW_JOB, declared)
                .expect_err("a declaration naming no job type is refused");
            assert_eq!(
                refusal.message,
                format!("{DATABREW_JOB} declares no {TYPE_PROPERTY}"),
                "case {case:?}: expected the missing-property refusal, got {refusal:?}"
            );
        }
    }

    /// RULE: every property a declaration of one of these types may state is one an arm carries
    /// onto the owning call — so a declaration of the published set is never refused for a
    /// property this emulator drops.
    #[test]
    fn every_published_property_reaches_the_create_or_the_identity() {
        let shapes = [
            Shape::Dataset,
            Shape::Recipe,
            Shape::Ruleset,
            Shape::Schedule,
            Shape::Project,
            Shape::ProfileJob,
            Shape::RecipeJob,
        ];
        for shape in shapes {
            let carried: Vec<&str> = create_members(shape)
                .iter()
                .map(|(property, _)| *property)
                .chain([NAME_MEMBER, TAGS_PROPERTY, TYPE_PROPERTY])
                .collect();
            for property in published_properties(shape) {
                assert!(
                    carried.contains(property),
                    "case {shape:?}/{property:?}: expected the property to reach the create or \
                     the resource's identity, it reaches neither"
                );
            }
            // ...and every member the UPDATE carries is one the create carries too, since an
            // update applies the same declaration to the resource that exists.
            for (property, member) in update_members(shape) {
                assert!(
                    create_members(shape).contains(&(*property, *member)),
                    "case {shape:?}/{property:?}: expected the update's member to be one the \
                     create takes, it is not"
                );
            }
        }
    }
}
