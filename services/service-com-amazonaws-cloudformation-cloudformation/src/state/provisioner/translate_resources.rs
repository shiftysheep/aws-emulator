// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of AMAZON TRANSLATE's own control plane: the
//! parallel data resource an `AWS::Translate::ParallelData` declares and the custom
//! terminology an `AWS::Translate::Terminology` declares. One file of [`super`]'s per-type
//! arms, dispatched to by its `Provisioner::TranslateResource` variant, which carries which of
//! the two the declaration is ([`Resource`]).
//!
//! ## What identifies each of them
//!
//! Both are addressed by the NAME their own declaration states: `CreateParallelData`,
//! `GetParallelData` and `DeleteParallelData` each take a `Name`, and so do
//! `ImportTerminology`, `GetTerminology` and `DeleteTerminology`
//! (`smithy_query(query="operation",operation="CreateParallelData,GetParallelData,\
//! ImportTerminology,GetTerminology",model_path="services/\
//! service-com-amazonaws-translate-awsshinefrontendservice-20170701/smithy-model/\
//! com-amazonaws-translate-awsshinefrontendservice-20170701.json")`). What each type
//! PUBLISHES, though, is the resource's ARN, which Amazon Translate reports back:
//!
//! * a parallel data resource's is `…:parallel-data/<name>`, which is a function of the
//!   declared name alone, so the naming rules compute it and this arm reports the same
//!   string back;
//! * a custom terminology's carries a REVISION beside the name
//!   (`…:terminology/<name>/<revision>`, derived from the imported file), which no naming
//!   rule could compute — so the type's identity is that service's
//!   ([`super::super::template::identity_is_service_assigned`] names it) and the ARN the
//!   import answered replaces the stand-in the naming rules computed.
//!
//! Every call this module makes therefore addresses the resource by the NAME inside that ARN
//! ([`declared_name`]) rather than by the whole identifier.
//!
//! ## What each lifecycle is held open on
//!
//! A parallel data resource is NOT ready when its create answers: "the status of the parallel
//! data resource. When the parallel data is ready for you to use, the status is `ACTIVE`"
//! (`ParallelDataProperties$Status`), and a create answers `CREATING` — so the resource's
//! creation is held open until that service reports it `ACTIVE`
//! ([`translate_resource_readiness`]) and the values the type publishes are read off it then
//! ([`translate_ready_attributes`]). An import that service could not carry out is `FAILED`,
//! which no wait brings a new resource out of, so the resource's creation fails with that
//! service's own account of it.
//!
//! A custom terminology carries no such state: `ImportTerminology` answers the resource a
//! translation request may name straight away, so it is ready as the call answers.
//!
//! ## What a declaration's input is
//!
//! A parallel data resource is built from an object of the CALLER's own bucket, which the
//! declared `ParallelDataConfig` names: an `S3Uri` the object store serves nothing at is that
//! service's own refusal of the create, which fails the RESOURCE and rolls the stack back
//! rather than publishing an ARN for a resource nothing holds. A custom terminology is built
//! from the file the declaration itself carries, under the only merge strategy that service
//! models ([`MERGE_STRATEGY_OVERWRITE`]), which a declaration states no property for.

use super::*;

/// Which of the two Amazon Translate resources a declaration is, carried by the one
/// `Provisioner` variant these arms are reached through so the two share one set of arms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resource {
    /// `AWS::Translate::ParallelData`.
    ParallelData,
    /// `AWS::Translate::Terminology`.
    Terminology,
}

/// The PARALLEL DATA resource: the examples "that show how you want segments of text to be
/// translated", imported from an input file in Amazon S3.
pub(in crate::state) const TRANSLATE_PARALLEL_DATA: &str = "AWS::Translate::ParallelData";

/// The custom TERMINOLOGY: the list of terms a translation request names so they are rendered
/// the way the account wants them.
pub(in crate::state) const TRANSLATE_TERMINOLOGY: &str = "AWS::Translate::Terminology";

/// Which of the two a resource type is, or `None` for a type that is not one of this family's
/// — the catalogue [`super::provisioner_for`] falls through to.
///
/// The ONE reading of those names, so the registry of recognised types, the return-value
/// catalogue and the provisioning arms cannot disagree about which type is which resource.
pub(in crate::state) fn resource_of(resource_type: &str) -> Option<Resource> {
    match resource_type {
        TRANSLATE_PARALLEL_DATA => Some(Resource::ParallelData),
        TRANSLATE_TERMINOLOGY => Some(Resource::Terminology),
        _ => None,
    }
}

/// Every `AWS::Translate::*` type a template may declare, in one list: the catalogue of
/// recognised types ([`crate::state::resource_types`]) and the catalogue of the types this
/// emulator publishes return values for
/// ([`crate::state::template::IMPLEMENTED_RESOURCE_TYPES`]) are each checked against it, so a
/// type this file registers is recognised at submit AND provisioned.
#[cfg(test)]
const EVERY_TRANSLATE_TYPE: &[&str] = &[TRANSLATE_PARALLEL_DATA, TRANSLATE_TERMINOLOGY];

/// Amazon Translate's signing name and `X-Amz-Target` prefix, from its own model
/// (`sigv4Name: translate`, service shape `AWSShineFrontendService_20170701`, protocol
/// `awsJson1_1`) — the wire these calls are written on, as that service's own suites drive it.
pub(in crate::state) const TRANSLATE_SIGNING_NAME: &str = "translate";
const TRANSLATE_TARGET_PREFIX: &str = "AWSShineFrontendService_20170701";

/// The ARN namespace Amazon Translate names its resources under (that model's
/// `awsService.arnNamespace`, which is also its signing name).
const TRANSLATE_ARN_NAMESPACE: &str = "translate";

/// The `<type>` segment of each resource's ARN, as that service builds one.
const PARALLEL_DATA_ARN_PATH: &str = "parallel-data";
const TERMINOLOGY_ARN_PATH: &str = "terminology";

/// How many hexadecimal characters the REVISION segment of a custom terminology's ARN carries,
/// which that service derives from the imported file rather than from the declaration — so the
/// value the naming rules compute for it is a STAND-IN of that form, which the import's own
/// answer replaces.
pub(in crate::state) const TERMINOLOGY_REVISION_DIGITS: usize = 16;

/// The operations these arms call, as Amazon Translate's own model names them.
const CREATE_PARALLEL_DATA: &str = "CreateParallelData";
const GET_PARALLEL_DATA: &str = "GetParallelData";
const DELETE_PARALLEL_DATA: &str = "DeleteParallelData";
const IMPORT_TERMINOLOGY: &str = "ImportTerminology";
const GET_TERMINOLOGY: &str = "GetTerminology";
const DELETE_TERMINOLOGY: &str = "DeleteTerminology";

/// The error code Amazon Translate answers for a resource it does not hold
/// (`ResourceNotFoundException`, the modelled 404 of every one of its reads and deletes).
const TRANSLATE_NOT_FOUND: &str = "ResourceNotFoundException";

// The error code Amazon Translate answers for a name of either family the account already holds
// (`ConflictException`, the modelled 409 of `CreateParallelData`) is passed on as that service
// worded it: this type's provider words no sentence of its own for a collision, so the class it
// is reported under is the one that code falls in
// (`crate::state::provisioning::handler_error_code`).

/// The member each read reports the resource under, and the members of that document this
/// family publishes.
const PARALLEL_DATA_PROPERTIES_MEMBER: &str = "ParallelDataProperties";
const TERMINOLOGY_PROPERTIES_MEMBER: &str = "TerminologyProperties";

/// The member both reads report the resource's own ARN in, which is what each type's `Ref`
/// returns.
const ARN_MEMBER: &str = "Arn";

/// The members a read reports the values these types publish in, under the names the declaring
/// types publish them as.
const STATUS_MEMBER: &str = "Status";
const SOURCE_LANGUAGE_CODE_MEMBER: &str = "SourceLanguageCode";
const TARGET_LANGUAGE_CODES_MEMBER: &str = "TargetLanguageCodes";
const FORMAT_MEMBER: &str = "Format";

/// The member a parallel data resource whose import FAILED carries that service's account of
/// the failure in, which is the sentence such a resource's failure is reported with.
const MESSAGE_MEMBER: &str = "Message";

/// `ParallelDataStatus`'s values this family reads: the one the resource is ready in, the ones
/// it is still coming up in, and the terminal one no wait brings it out of.
const PARALLEL_DATA_ACTIVE: &str = "ACTIVE";
const PARALLEL_DATA_CREATING: &str = "CREATING";
const PARALLEL_DATA_UPDATING: &str = "UPDATING";
const PARALLEL_DATA_FAILED: &str = "FAILED";

/// The only `MergeStrategy` `ImportTerminology` models ("Currently, only the OVERWRITE merge
/// strategy is supported"), which that call REQUIRES and no property of the declaring type
/// states — so the handler sends it.
const MERGE_STRATEGY_OVERWRITE: &str = "OVERWRITE";
const MERGE_STRATEGY_MEMBER: &str = "MergeStrategy";

/// The member both creates take their tag set as: the `[{Key, Value}]` list that model's own
/// `Tag` shape spells ([`tags_as_list`] with [`UPPER_CASED_TAG`]).
const TAGS_MEMBER: &str = "Tags";

/// The member each call addresses its resource by.
const NAME_MEMBER: &str = "Name";

/// The `@idempotencyToken` `CreateParallelData` requires, and how many characters the token
/// this provisioner sends carries.
///
/// Derived from the resource's own computed physical id, so the same declaration of the same
/// stack asks for the same resource rather than a second one. DERIVED rather than sent as that
/// id: the member is `^[a-zA-Z0-9-]+$` with at most 64 characters, while a computed id is an
/// ARN, which carries neither.
const CLIENT_TOKEN_MEMBER: &str = "ClientToken";
const CLIENT_TOKEN_CHARS: usize = 32;

/// The attribute names a parallel data resource publishes: the status Amazon Translate reports
/// the import in and the languages it read off the input file, each read off that service's own
/// report of the resource.
///
/// In the SORTED order a resource's own attribute map holds them, so the names
/// [`published_attributes`] reports are the keys a resource really answers
/// ([`crate::state::template::published_attribute_names`] is held to exactly that).
const PARALLEL_DATA_ATTRIBUTES: &[&str] = &[
    SOURCE_LANGUAGE_CODE_MEMBER,
    STATUS_MEMBER,
    TARGET_LANGUAGE_CODES_MEMBER,
];

/// The attribute names a custom terminology publishes: the format the imported file was in and
/// the languages Amazon Translate read off it.
const TERMINOLOGY_ATTRIBUTES: &[&str] = &[
    FORMAT_MEMBER,
    SOURCE_LANGUAGE_CODE_MEMBER,
    TARGET_LANGUAGE_CODES_MEMBER,
];

/// The attribute names a resource of `resource` publishes.
pub(in crate::state) fn published_attributes(resource: Resource) -> &'static [&'static str] {
    match resource {
        Resource::ParallelData => PARALLEL_DATA_ATTRIBUTES,
        Resource::Terminology => TERMINOLOGY_ATTRIBUTES,
    }
}

/// [`published_attributes`] keyed by the resource TYPE, for the catalogue of what each
/// published type's schema declares ([`crate::state::template::published_attribute_names`]):
/// `None` for a type that is not one of this family's, which is the answer that catalogue falls
/// through on.
pub(in crate::state) fn translate_attribute_names(
    resource_type: &str,
) -> Option<&'static [&'static str]> {
    resource_of(resource_type).map(published_attributes)
}

/// Those of a type's attributes that are LIST-valued, carried as the ONE value holding the
/// whole list ([`crate::state::template::published_list_attribute_names`]).
///
/// `TargetLanguageCodes` is one for both types: "the language codes for the target languages
/// available in the parallel data file. All possible target languages are returned as an array"
/// (`ParallelDataProperties$TargetLanguageCodes`, and `TerminologyProperties`'s member of the
/// same name), so a template that wants one of them reads the entries with `Fn::Select`.
const TRANSLATE_LIST_ATTRIBUTES: &[&str] = &[TARGET_LANGUAGE_CODES_MEMBER];

/// [`TRANSLATE_LIST_ATTRIBUTES`] for a type of this family, or nothing for any other type.
pub(in crate::state) fn translate_list_attributes(resource_type: &str) -> &'static [&'static str] {
    match resource_of(resource_type) {
        Some(_) => TRANSLATE_LIST_ATTRIBUTES,
        None => &[],
    }
}

/// The declared properties this layer applies, per type: a property no arm maps onto the
/// owning create's request is refused rather than dropped silently
/// ([`refuse_unmapped_properties`]).
fn published_properties(resource: Resource) -> &'static [&'static str] {
    match resource {
        Resource::ParallelData => &[
            NAME_MEMBER,
            "Description",
            "ParallelDataConfig",
            "EncryptionKey",
            TAGS_MEMBER,
        ],
        Resource::Terminology => &[
            NAME_MEMBER,
            "Description",
            "TerminologyData",
            "EncryptionKey",
            TAGS_MEMBER,
        ],
    }
}

/// The declared properties that are members of the resource's own CREATE under the same name —
/// every published property but the name, which is sent from the resource's own identity, and
/// the tags, which travel as the list that call's `Tags` member takes.
fn create_members(resource: Resource) -> &'static [(&'static str, &'static str)] {
    match resource {
        Resource::ParallelData => &[
            ("Description", "Description"),
            ("ParallelDataConfig", "ParallelDataConfig"),
            ("EncryptionKey", "EncryptionKey"),
        ],
        Resource::Terminology => &[
            ("Description", "Description"),
            ("TerminologyData", "TerminologyData"),
            ("EncryptionKey", "EncryptionKey"),
        ],
    }
}

/// The ARN Amazon Translate names a PARALLEL DATA resource by, built around the declared name
/// exactly as that service builds one.
///
/// Here, beside the arms that address a resource by the name INSIDE that ARN, so the identity
/// the naming rules publish for a resource and the one these calls use cannot be built
/// differently.
pub(in crate::state) fn parallel_data_arn(region: &str, name: &str) -> String {
    ::emulator_server::emulator_arn(
        TRANSLATE_ARN_NAMESPACE,
        region,
        &format!("{PARALLEL_DATA_ARN_PATH}/{name}"),
    )
}

/// The STAND-IN a custom terminology's identity carries before the import has answered: the
/// form that service's own ARN has, with the revision segment stood in for by digits derived
/// from the declaration ([`revision`] is the caller's), since the real one is a function of the
/// imported file.
pub(in crate::state) fn terminology_arn(region: &str, name: &str, revision: &str) -> String {
    ::emulator_server::emulator_arn(
        TRANSLATE_ARN_NAMESPACE,
        region,
        &format!("{TERMINOLOGY_ARN_PATH}/{name}/{revision}"),
    )
}

/// The NAME a resource of this family is held under, read off the identifier that is its
/// physical id: the first segment of that ARN's resource path after the `<type>` segment.
///
/// The ONE reading of that direction here, so the create, the delete and the drift read all
/// address the same resource. A `ResourceName` admits no `/` at all (`^([A-Za-z0-9-]_?)+$`), so
/// that segment IS the name; an identifier carrying no path is passed through as it came, which
/// the owning operation's own validation of its name member is what refuses.
fn declared_name(physical_resource_id: &str) -> &str {
    let path = physical_resource_id
        .rsplit(':')
        .next()
        .unwrap_or(physical_resource_id);
    match path.split_once('/') {
        Some((_, rest)) => rest.split('/').next().unwrap_or(rest),
        None => path,
    }
}

/// The operation that creates one resource of this family.
fn create_operation(resource: Resource) -> &'static str {
    match resource {
        Resource::ParallelData => CREATE_PARALLEL_DATA,
        Resource::Terminology => IMPORT_TERMINOLOGY,
    }
}

/// The operation that reads one resource of this family back.
fn read_operation(resource: Resource) -> &'static str {
    match resource {
        Resource::ParallelData => GET_PARALLEL_DATA,
        Resource::Terminology => GET_TERMINOLOGY,
    }
}

/// The operation that removes one resource of this family.
fn delete_operation(resource: Resource) -> &'static str {
    match resource {
        Resource::ParallelData => DELETE_PARALLEL_DATA,
        Resource::Terminology => DELETE_TERMINOLOGY,
    }
}

/// The member the read answers the resource's own properties under.
fn properties_member(resource: Resource) -> &'static str {
    match resource {
        Resource::ParallelData => PARALLEL_DATA_PROPERTIES_MEMBER,
        Resource::Terminology => TERMINOLOGY_PROPERTIES_MEMBER,
    }
}

/// Create the resource one of these types declares, in Amazon Translate itself — so a client
/// that deployed the stack finds it in that service's own `ListParallelData` or
/// `ListTerminologies`, reads it back through its own `Get…`, and can name it in a translation
/// request.
///
/// The declaration IS the request ([`create_members`]): the resource's own name travels from
/// its identity, the content it is built from is that create's own member under the same name,
/// and the tags CloudFormation gives the resource travel beside the declaration's own as the
/// list that call's `Tags` member takes. Amazon Translate's own validation is what judges them
/// — an input file it cannot read, a name the account already holds and content past its
/// published limits are all that service's refusals, which fail the RESOURCE and roll the stack
/// back rather than publishing an ARN for a resource nothing holds.
///
/// What the resource publishes is read off that service's own report of the resource the create
/// just made ([`reported_attributes`]), and so is its ARN: a parallel data resource's is the
/// one the naming rules already computed, and a custom terminology's carries the revision only
/// the import could derive.
pub(super) async fn create_translate_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, published_properties(resource_kind))?;
    let name = declared_name(&resource.physical_resource_id).to_string();
    let mut request = Map::new();
    request.insert(NAME_MEMBER.to_string(), Value::String(name.clone()));
    if let Some(properties) = resource.properties.as_object() {
        copy_members(properties, create_members(resource_kind), &mut request);
    }
    match resource_kind {
        Resource::ParallelData => {
            request.insert(
                CLIENT_TOKEN_MEMBER.to_string(),
                Value::String(crate::state::stable_identifier_digits(
                    &resource.physical_resource_id,
                    CLIENT_TOKEN_CHARS,
                )),
            );
        }
        Resource::Terminology => {
            request.insert(
                MERGE_STRATEGY_MEMBER.to_string(),
                Value::String(MERGE_STRATEGY_OVERWRITE.to_string()),
            );
        }
    }
    let tags = tags_of(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert(
            TAGS_MEMBER.to_string(),
            tags_as_list(&tags, UPPER_CASED_TAG),
        );
    }
    let answered = call_translate(
        ctx,
        region,
        create_operation(resource_kind),
        &Value::Object(request),
    )
    .await?;

    // A custom terminology's own import ANSWERS its properties, so the ARN and the values the
    // type publishes are read off that answer; a parallel data resource's create answers only
    // its name and status, so the resource is read back through that service's own read.
    let reported = match answered.get(properties_member(resource_kind)) {
        Some(properties) => properties.clone(),
        None => match read_translate_resource(ctx, region, resource_kind, &name).await? {
            Some(read) => read,
            // The create answered 2xx and the read that follows holds nothing: nothing
            // addresses a resource this emulator cannot read back, so this is reported as a
            // failure rather than recorded as a resource with an identity this module invented.
            None => {
                return Err(Refusal {
                    code: UNIDENTIFIED_FAILURE.to_string(),
                    message: format!(
                        "{} answered no {}",
                        create_operation(resource_kind),
                        properties_member(resource_kind)
                    ),
                })
            }
        },
    };

    let arn = reported_text(&reported, ARN_MEMBER).unwrap_or_else(|| match resource_kind {
        Resource::ParallelData => parallel_data_arn(region, &name),
        Resource::Terminology => resource.physical_resource_id.clone(),
    });
    Ok(Created {
        physical_resource_id: Some(arn),
        attributes: reported_attributes(resource_kind, &reported),
    })
}

/// Delete the resource a stack created, by the name it was created under — the one handle each
/// of those deletes takes, which this resource's identifier carries.
///
/// One Amazon Translate no longer holds (its modelled 404, judged on the CODE and never on a
/// message carrying the request's own values) is already in the state the delete asks for.
pub(super) async fn delete_translate_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let mut request = Map::new();
    request.insert(
        NAME_MEMBER.to_string(),
        Value::String(declared_name(physical_resource_id).to_string()),
    );
    match call_translate(
        ctx,
        region,
        delete_operation(resource_kind),
        &Value::Object(request),
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == TRANSLATE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// Whether Amazon Translate has finished importing the resource a stack declared.
///
/// Only a parallel data resource has an import to wait on: "when the parallel data is ready for
/// you to use, the status is `ACTIVE`", and a create answers [`PARALLEL_DATA_CREATING`]. Every
/// other state is one no wait brings a NEW resource out of — [`PARALLEL_DATA_FAILED`] is the
/// modelled end of an import that produced nothing — so the resource's creation failed with
/// that service's own account of it rather than waiting the window out. A resource that service
/// no longer holds is in the same position, nothing being left to import it.
///
/// A custom terminology reports no such state and is ready as its import answers, so nothing is
/// asked of that service for one.
pub(super) async fn translate_resource_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    if resource_kind != Resource::ParallelData {
        return Ok(Readiness::Ready);
    }
    let name = declared_name(physical_resource_id);
    let Some(read) = read_translate_resource(ctx, region, resource_kind, name).await? else {
        return Ok(Readiness::Failed(format!(
            "Amazon Translate holds no parallel data resource under the name {name}"
        )));
    };
    let status = reported_text(&read, STATUS_MEMBER).unwrap_or_default();
    if status == PARALLEL_DATA_ACTIVE {
        return Ok(Readiness::Ready);
    }
    if status == PARALLEL_DATA_CREATING || status == PARALLEL_DATA_UPDATING {
        return Ok(Readiness::Pending(status));
    }
    Ok(Readiness::Failed(
        reported_text(&read, MESSAGE_MEMBER).unwrap_or_else(|| {
            format!(
                "Amazon Translate reports {name} with {STATUS_MEMBER} {}",
                if status.is_empty() {
                    PARALLEL_DATA_FAILED.to_string()
                } else {
                    status
                }
            )
        }),
    ))
}

/// The attributes Amazon Translate publishes for the resource NOW THAT IT IS UP: the read-only
/// values its own read reports, which a create answering a resource `CREATING` could not carry.
/// The ARN is not among them — it is this resource's physical id, recorded by the create — so
/// the value the create reported stands.
pub(super) async fn translate_ready_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    Ok(
        read_translate_resource(ctx, region, resource_kind, declared_name(physical_resource_id))
            .await?
            .map(|read| reported_attributes(resource_kind, &read))
            .unwrap_or_default(),
    )
}

/// The resource's configuration as Amazon Translate reports it, for drift detection: the
/// declared properties its own read carries back. A resource that read no longer holds was
/// deleted, which is what `None` reports.
///
/// A parallel data resource's read reports the configuration it was imported from, so a
/// declaration whose `ParallelDataConfig` no longer matches is read as drift; a custom
/// terminology's read reports neither the file it was built from nor the format of a
/// declaration's own `TerminologyData`, so a property the actual read does not carry is not
/// evidence of anything ([`super::drift`]).
pub(super) async fn describe_translate_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let Some(read) =
        read_translate_resource(ctx, region, resource_kind, declared_name(physical_resource_id))
            .await?
    else {
        return Ok(None);
    };
    let reported: &[(&str, &str)] = match resource_kind {
        Resource::ParallelData => &[("ParallelDataConfig", "ParallelDataConfig")],
        Resource::Terminology => &[("Description", "Description")],
    };
    Ok(Some(reported_as_properties(&read, reported)))
}

/// What Amazon Translate reports for ONE resource of this family, by the name it was created
/// under, or `None` for one it no longer holds.
///
/// Both reads answer the resource inside their own properties member, so the document this
/// returns is the resource itself either way.
async fn read_translate_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    name: &str,
) -> Result<Option<Value>, Refusal> {
    let mut request = Map::new();
    request.insert(NAME_MEMBER.to_string(), Value::String(name.to_string()));
    let answered = match call_translate(
        ctx,
        region,
        read_operation(resource_kind),
        &Value::Object(request),
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == TRANSLATE_NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    Ok(answered.get(properties_member(resource_kind)).cloned())
}

/// The attributes one READ of a resource of this family gives it: the values that service
/// reports for it, each under the name the declaring type publishes it as.
///
/// A value the read does not carry contributes no attribute, so a resource keeps the EMPTY
/// stand-in the naming rules computed for it until that service reports one — which is what
/// makes a parallel data resource's `Status` the one that service really answered.
///
/// `TargetLanguageCodes` is LIST-valued ([`TRANSLATE_LIST_ATTRIBUTES`]), so it is carried as
/// the one value holding the whole list, which is also what lets a resource with no target
/// language publish the empty list rather than no attribute at all.
fn reported_attributes(resource: Resource, read: &Value) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    for member in published_attributes(resource) {
        if *member == TARGET_LANGUAGE_CODES_MEMBER {
            if let Some(codes) = read.get(*member).and_then(Value::as_array) {
                let joined: Vec<String> = codes
                    .iter()
                    .filter_map(|code| code.as_str().map(ToString::to_string))
                    .collect();
                attributes.insert((*member).to_string(), joined.join(","));
            }
            continue;
        }
        if let Some(text) = reported_text(read, member).filter(|text| !text.is_empty()) {
            attributes.insert((*member).to_string(), text);
        }
    }
    attributes
}

/// Call one Amazon Translate operation in process, on the awsJson wire that service publishes.
///
/// NAMED, because that service's SDK words the refused OPERATION into the diagnostic it appends
/// to an exception's message ([`crate::state::provisioning::sdk_diagnostics`]).
async fn call_translate(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    request: &Value,
) -> Result<Value, Refusal> {
    call_json_rpc_named(
        ctx,
        TRANSLATE_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{TRANSLATE_TARGET_PREFIX}.{operation}"),
        operation,
        request,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every type this file registers is BOTH recognised at submit and provisioned, so a
    /// template declaring one is admitted and the stack really creates it.
    #[test]
    fn every_registered_type_is_recognised_and_provisioned() {
        for resource_type in EVERY_TRANSLATE_TYPE {
            assert!(
                crate::state::resource_types::is_recognized(resource_type),
                "case {resource_type:?}: expected the catalogue of recognised types to publish \
                 it, got a type a template may not declare"
            );
            assert!(
                crate::state::template::IMPLEMENTED_RESOURCE_TYPES.contains(resource_type),
                "case {resource_type:?}: expected the catalogue of provisioned types to carry \
                 it, got a declared-only type"
            );
            assert!(
                resource_of(resource_type).is_some(),
                "case {resource_type:?}: expected this file to resolve it to a resource, got none"
            );
        }
    }

    /// The name every call addresses a resource by is the one INSIDE the identifier, whichever
    /// of the two ARN shapes that identifier has.
    #[test]
    fn the_name_is_read_out_of_the_identifier() {
        for (case, identifier, expected) in [
            (
                "a parallel data ARN",
                "arn:aws:translate:us-east-1:000000000000:parallel-data/examples",
                "examples",
            ),
            (
                "a terminology ARN, whose path carries a revision",
                "arn:aws:translate:eu-west-3:000000000000:terminology/glossary/0123456789abcdef",
                "glossary",
            ),
            ("an identifier carrying no resource path", "bare-name", "bare-name"),
        ] {
            let actual = declared_name(identifier);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// The names a type publishes are exactly the members this family reads off that service's
    /// own report, in the sorted order a resource's attribute map holds them — so the catalogue
    /// the registry serves and the attributes a resource really answers cannot drift apart.
    #[test]
    fn published_attributes_are_sorted() {
        for resource in [Resource::ParallelData, Resource::Terminology] {
            let published = published_attributes(resource);
            let mut sorted = published.to_vec();
            sorted.sort_unstable();
            assert_eq!(
                published, sorted,
                "case {resource:?}: expected the sorted order a resource's attribute map holds \
                 them in, got {published:?}"
            );
        }
    }

    /// A list-valued attribute is carried as ONE value holding the whole list, and the entries
    /// are read back off it with the separator a list of values is written with.
    #[test]
    fn the_target_languages_are_carried_as_one_value() {
        for (case, reported, expected) in [
            ("one target language", vec!["es"], "es"),
            ("two target languages", vec!["es", "fr"], "es,fr"),
            ("no target language at all", Vec::new(), ""),
        ] {
            let read = ::serde_json::json!({
                TARGET_LANGUAGE_CODES_MEMBER: reported,
                SOURCE_LANGUAGE_CODE_MEMBER: "en",
                STATUS_MEMBER: PARALLEL_DATA_ACTIVE,
            });
            let attributes = reported_attributes(Resource::ParallelData, &read);
            let actual = attributes
                .get(TARGET_LANGUAGE_CODES_MEMBER)
                .cloned()
                .unwrap_or_default();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
