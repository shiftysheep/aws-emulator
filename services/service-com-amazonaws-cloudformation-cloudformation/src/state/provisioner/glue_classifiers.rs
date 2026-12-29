// SPDX-License-Identifier: CC0-1.0

//! The AWS Glue CLASSIFIER arms: the classifier an `AWS::Glue::Classifier` declares, created
//! in the service that OWNS it. One file of [`super`]'s per-type arms, dispatched to by its
//! `Provisioner`.
//!
//! A classifier is what a crawler consults to recognise a data format, so a stack that
//! declares one and creates nothing leaves a deployment whose crawlers have nothing to
//! classify with: `GetClassifier` answers `EntityNotFoundException` and `GetClassifiers`
//! reports an empty list for a resource the stack reported as created. It is created here
//! through that service's own `CreateClassifier`, so everything the declaration states is
//! resolved by AWS Glue exactly as it is for a client's own call — a name already taken and a
//! definition that service will not accept are its refusals, which fail the resource and roll
//! the stack back rather than publishing a classifier nothing holds.
//!
//! The type's properties ARE `CreateClassifier`'s own members: a classifier is of exactly ONE
//! of four kinds, and both sides publish the kind as the member carrying that kind's
//! definition — `GrokClassifier`, `XMLClassifier`, `JsonClassifier` and `CsvClassifier`,
//! whose own members are spelled identically on both sides
//! (`smithy_query(query="shape",shape="CreateGrokClassifierRequest,CreateCsvClassifierRequest,\
//! CreateJsonClassifierRequest,CreateXMLClassifierRequest")`). So the resolved property
//! document IS the request, with the one member CloudFormation decides set on the way out:
//! "Ref returns the classifier name", which is this resource's physical id and the identifier
//! every AWS Glue operation addresses a classifier by.
//!
//! `UpdateClassifier` takes the same four members, each as the `Update<kind>ClassifierRequest`
//! whose members are that kind's `Create` members over again — only `Name` is required there —
//! so a changed declaration reaches the classifier the stack created as the very document the
//! create submitted.

use super::*;

/// `AWS::Glue::Classifier`: "Ref returns the classifier name" — the `Name` the declaration
/// states inside the one classifier definition it carries ([`GLUE_CLASSIFIER_NAME_PATHS`]),
/// which is what `CreateClassifier` creates the classifier under and what `GetClassifier`,
/// `UpdateClassifier` and `DeleteClassifier` each address it by.
pub(in crate::state) const GLUE_CLASSIFIER: &str = "AWS::Glue::Classifier";

/// The four properties a declaration states its ONE classifier's definition in, which are
/// `CreateClassifier`'s and `UpdateClassifier`'s own members of the same names.
pub(in crate::state) const GLUE_CLASSIFIER_KINDS: &[&str] = &[
    "GrokClassifier",
    "XMLClassifier",
    "JsonClassifier",
    "CsvClassifier",
];

/// The nested member paths the classifier's NAME can be stated at — one per kind, each that
/// kind's own `Name` member — read as the resource's physical id
/// ([`crate::state::template::declared_name_paths`]). A declaration states exactly one kind,
/// so at most one of them is carried.
pub(in crate::state) const GLUE_CLASSIFIER_NAME_PATHS: &[&[&str]] = &[
    &["GrokClassifier", "Name"],
    &["XMLClassifier", "Name"],
    &["JsonClassifier", "Name"],
    &["CsvClassifier", "Name"],
];

/// The member every classifier definition carries the classifier's name as, on both sides.
const GLUE_CLASSIFIER_NAME_MEMBER: &str = "Name";

/// The member of `GetClassifier`'s answer that carries the classifier itself, whose own
/// members are the four the type publishes as its properties.
const REPORTED_CLASSIFIER: &str = "Classifier";

/// Create the classifier an `AWS::Glue::Classifier` declares, so a client that deployed the
/// stack and then calls `glue GetClassifiers` — or points a crawler at the classifier by the
/// name the stack publishes — finds it rather than nothing.
///
/// The type publishes no `Tags` property and `CreateClassifier` takes no tags: a classifier is
/// not a resource AWS Glue holds tags on, so nothing is propagated to one and the declared
/// document IS the request.
pub(super) async fn create_glue_classifier(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let request = named_glue_classifier(&resource.properties, &resource.physical_resource_id);
    call_glue(ctx, region, "CreateClassifier", &Value::Object(request)).await?;
    // `CreateClassifier` answers nothing and the type publishes no `Fn::GetAtt` attribute:
    // the identity in force is the name the stack already computed.
    Ok(Created::default())
}

/// Apply a changed `AWS::Glue::Classifier` declaration to the classifier the stack created.
///
/// `UpdateClassifier` "modifies an existing classifier" and takes the kind's definition over
/// again, against the `Name` the classifier is held under — and that name is the one the
/// resource is HELD under rather than one this call could change, a declaration stating a
/// different one computing a different physical id and so a different resource
/// ([`super::provisioning::is_same_resource`]). A declaration that changes the KIND is the
/// same case: the member it states carries the name, so the classifier the kind names is the
/// one the call addresses.
pub(super) async fn update_glue_classifier(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let request = named_glue_classifier(declared, &resource.physical_resource_id);
    call_glue(ctx, region, "UpdateClassifier", &Value::Object(request)).await?;
    Ok(Created::default())
}

/// Delete the classifier a stack created, addressed by its NAME — this resource's physical id.
///
/// A classifier AWS Glue no longer holds (`EntityNotFoundException`, judged on the CODE and
/// never on a message that carries the request's own name) is already in the state the delete
/// asks for.
pub(super) async fn delete_glue_classifier(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let request = serde_json::json!({ GLUE_CLASSIFIER_NAME_MEMBER: physical_resource_id });
    match call_glue(ctx, region, "DeleteClassifier", &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The classifier as AWS Glue reports it, for drift detection: the `Classifier` document its
/// own read answers with, whose four members are spelled exactly as the type's properties are.
/// A name it no longer holds a classifier under (`EntityNotFoundException`) was deleted.
pub(super) async fn describe_glue_classifier(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let request = serde_json::json!({ GLUE_CLASSIFIER_NAME_MEMBER: physical_resource_id });
    match call_glue(ctx, region, "GetClassifier", &request).await {
        Ok(answer) => Ok(Some(reported_member(&answer, REPORTED_CLASSIFIER))),
        Err(refusal) if refusal.code == GLUE_ENTITY_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The ONE classifier definition a declaration states, carried under the member its kind is
/// published as on both sides, with the NAME CloudFormation decided set inside it.
///
/// Only the kind the declaration states travels: `CreateClassifier` takes exactly one of the
/// four, so sending a second (empty) one would ask that service for a classifier of two kinds,
/// which is its own refusal. A declaration that states none at all sends none, which is what
/// AWS Glue's own validation of that request judges.
fn named_glue_classifier(declared: &Value, name: &str) -> Map<String, Value> {
    let mut request = Map::new();
    for kind in GLUE_CLASSIFIER_KINDS {
        let Some(definition) = declared.get(*kind) else {
            continue;
        };
        let mut definition = definition.as_object().cloned().unwrap_or_else(Map::new);
        definition.insert(
            GLUE_CLASSIFIER_NAME_MEMBER.to_string(),
            Value::String(name.to_string()),
        );
        request.insert((*kind).to_string(), Value::Object(definition));
    }
    request
}
