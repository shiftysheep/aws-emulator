// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of AMAZON COMPREHEND's custom DOCUMENT CLASSIFIER: the model
//! an `AWS::Comprehend::DocumentClassifier` declares and that service trains from labelled
//! documents in Amazon S3. One file of [`super`]'s per-type arms, dispatched to by its
//! `Provisioner::ComprehendDocumentClassifier` variant.
//!
//! ## What identifies one
//!
//! "Ref returns the document classifier ARN", and `Fn::GetAtt Arn` reads that same ARN. Amazon
//! Comprehend MINTS no identifier for one: `CreateDocumentClassifier` takes the
//! `DocumentClassifierName` the declaration states — with the optional `VersionName` that names
//! the version being trained — and the ARN is `…:document-classifier/<name>` with
//! `/version/<version name>` appended for a named version
//! (`smithy_query(query="operation",operation="CreateDocumentClassifier",\
//! model_path="services/service-com-amazonaws-comprehend-comprehend-20171127/smithy-model/\
//! com-amazonaws-comprehend-comprehend-20171127.json")` reports that shape as the
//! `DocumentClassifierArn` pattern). So the ARN is built here exactly as that service builds one
//! ([`document_classifier_arn`]), the naming rules compute it from the declaration, and the
//! create reports back the identifier that service really answered.
//!
//! Every call this module makes addresses the classifier by that whole ARN:
//! `DescribeDocumentClassifier` and `DeleteDocumentClassifier` each take a
//! `DocumentClassifierArn`, and the NAME and VERSION the create sends are read back out of it
//! ([`name_and_version`]).
//!
//! ## What the lifecycle is held open on
//!
//! A classifier is NOT usable when its create answers: "if the status is `TRAINED` the classifier
//! is ready to use" (`DocumentClassifierProperties$Status`), and a create answers one still to be
//! trained — so the resource's creation is held open until that service reports it trained
//! ([`comprehend_document_classifier_readiness`]). A training that service could not carry out
//! ends in a terminal status no wait brings a new classifier out of, so the resource's creation
//! fails with that service's own account of it rather than publishing an ARN for a model nothing
//! trained.
//!
//! Its DELETE is asynchronous for the same reason: "this is an asynchronous action that puts the
//! classifier into a DELETING state, and it is then removed by a background job"
//! (`DeleteDocumentClassifier`'s own documentation), so the classifier is still there when the
//! delete answers and the deletion is finished once that service no longer holds it
//! ([`comprehend_document_classifier_removal`]).
//!
//! ## What a declaration's input is
//!
//! The training corpus is read out of the CALLER's own Amazon S3 location, which the declared
//! `InputDataConfig` names: a location that service can train nothing from is its own refusal or
//! its own terminal status, either of which fails the RESOURCE and rolls the stack back rather
//! than reporting a trained model.

use super::*;

/// The custom DOCUMENT CLASSIFIER: the model Amazon Comprehend fits on the labelled documents
/// the declaration points it at, and that a classification request afterwards names.
pub(in crate::state) const COMPREHEND_DOCUMENT_CLASSIFIER: &str =
    "AWS::Comprehend::DocumentClassifier";

/// Amazon Comprehend's signing name and `X-Amz-Target` prefix, from its own model
/// (`sigv4Name: comprehend`, service shape `Comprehend_20171127`, protocol `awsJson1_1`) — the
/// wire these calls are written on, as that service's own suites drive it.
pub(in crate::state) const COMPREHEND_SIGNING_NAME: &str = "comprehend";
const COMPREHEND_TARGET_PREFIX: &str = "Comprehend_20171127";

/// The ARN namespace Amazon Comprehend names its resources under (that model's
/// `awsService.arnNamespace`, which is also its signing name).
const COMPREHEND_ARN_NAMESPACE: &str = "comprehend";

/// The `<type>` segment of a document classifier's ARN, and the segment a NAMED VERSION of one
/// carries after the name, as that service builds them.
const DOCUMENT_CLASSIFIER_ARN_PATH: &str = "document-classifier";
const VERSION_ARN_SEGMENT: &str = "version";

/// The operations these arms call, as Amazon Comprehend's own model names them.
const CREATE_DOCUMENT_CLASSIFIER: &str = "CreateDocumentClassifier";
const DESCRIBE_DOCUMENT_CLASSIFIER: &str = "DescribeDocumentClassifier";
const DELETE_DOCUMENT_CLASSIFIER: &str = "DeleteDocumentClassifier";

/// The error code Amazon Comprehend answers for a resource it does not hold
/// (`ResourceNotFoundException`, the modelled 404 of its read and its delete).
const COMPREHEND_NOT_FOUND: &str = "ResourceNotFoundException";

/// The member `DescribeDocumentClassifier` reports the classifier under, and the members of that
/// document these arms read.
const CLASSIFIER_PROPERTIES_MEMBER: &str = "DocumentClassifierProperties";
const CLASSIFIER_ARN_MEMBER: &str = "DocumentClassifierArn";
const STATUS_MEMBER: &str = "Status";
const MESSAGE_MEMBER: &str = "Message";

/// The properties the create sends from the resource's own IDENTITY rather than copying out of
/// the declaration: the classifier's name and the version name, both of which the ARN carries.
const NAME_PROPERTY: &str = "DocumentClassifierName";
const VERSION_NAME_PROPERTY: &str = "VersionName";

/// The member the create takes its tag set as: the `[{Key, Value}]` list that model's own `Tag`
/// shape spells ([`tags_as_list`] with [`UPPER_CASED_TAG`]).
const TAGS_PROPERTY: &str = "Tags";

/// The `@idempotencyToken` `CreateDocumentClassifier` carries, and how many characters the token
/// this provisioner sends holds.
///
/// Derived from what this create ASKS FOR ([`crate::state::create_idempotency_token`]), so a
/// retry of the same create asks for the same classifier rather than a second one. DERIVED rather
/// than sent as the resource's own id: the member is `^[a-zA-Z0-9-]+$` with at most 64
/// characters, while this resource's id is an ARN, which carries neither.
const CLIENT_TOKEN_MEMBER: &str = "ClientRequestToken";
const CLIENT_TOKEN_CHARS: usize = 32;

/// The one attribute this type publishes: the ARN of the classifier, which is also what its `Ref`
/// returns.
pub(in crate::state) const CLASSIFIER_ARN_ATTRIBUTE: &str = "Arn";

/// [`CLASSIFIER_ARN_ATTRIBUTE`] as the type's whole published set, in the sorted order a
/// resource's own attribute map holds them
/// ([`crate::state::template::published_attribute_names`] is held to exactly that).
pub(in crate::state) const DOCUMENT_CLASSIFIER_ATTRIBUTES: &[&str] = &[CLASSIFIER_ARN_ATTRIBUTE];

/// The `ModelStatus` values this family reads: the two a trained classifier is ready in, the two
/// it is still being trained in, and the one its delete puts it in.
///
/// "If the status is `TRAINED` the classifier is ready to use. If the status is
/// `TRAINED_WITH_WARNINGS` the classifier training succeeded, but you should review the warnings"
/// (`DocumentClassifierProperties$Status`) — both are models a classification request may name,
/// so both are ready. Every other terminal value is a classifier nothing trained.
const STATUS_TRAINED: &str = "TRAINED";
const STATUS_TRAINED_WITH_WARNING: &str = "TRAINED_WITH_WARNING";
const STATUS_SUBMITTED: &str = "SUBMITTED";
const STATUS_TRAINING: &str = "TRAINING";
const STATUS_DELETING: &str = "DELETING";

/// Every property this type publishes, which this layer applies: a property no arm maps onto
/// `CreateDocumentClassifier`'s request is refused rather than dropped silently
/// ([`refuse_unmapped_properties`]).
const DOCUMENT_CLASSIFIER_PROPERTIES: &[&str] = &[
    "DataAccessRoleArn",
    "InputDataConfig",
    "LanguageCode",
    "Mode",
    "ModelKmsKeyId",
    "ModelPolicy",
    NAME_PROPERTY,
    "OutputDataConfig",
    TAGS_PROPERTY,
    VERSION_NAME_PROPERTY,
    "VolumeKmsKeyId",
    "VpcConfig",
];

/// The declared properties that are members of `CreateDocumentClassifier` under the SAME name —
/// every published property but the two the resource's own identity carries (the name and the
/// version name) and the tags, which travel as the list that call's `Tags` member takes.
const DOCUMENT_CLASSIFIER_CREATE_MEMBERS: &[(&str, &str)] = &[
    ("DataAccessRoleArn", "DataAccessRoleArn"),
    ("InputDataConfig", "InputDataConfig"),
    ("LanguageCode", "LanguageCode"),
    ("Mode", "Mode"),
    ("ModelKmsKeyId", "ModelKmsKeyId"),
    ("ModelPolicy", "ModelPolicy"),
    ("OutputDataConfig", "OutputDataConfig"),
    ("VolumeKmsKeyId", "VolumeKmsKeyId"),
    ("VpcConfig", "VpcConfig"),
];

/// The properties a declaration restating asks for a DIFFERENT classifier, which CloudFormation
/// REPLACES: Amazon Comprehend publishes no update of a trained classifier at all — the calls on
/// one after its create are its read, its delete, the resource-policy calls and the tagging calls
/// — so every member its training was fitted from is in that position. (Its own name and its
/// version name are there through [`crate::state::template::name_is_create_only`] and the
/// identity those two build, and its `Tags` are the one property no replacement is needed for.)
pub(in crate::state) const DOCUMENT_CLASSIFIER_REPLACEMENT_PROPERTIES: &[&str] = &[
    "DataAccessRoleArn",
    "InputDataConfig",
    "LanguageCode",
    "Mode",
    "ModelKmsKeyId",
    "ModelPolicy",
    "OutputDataConfig",
    "VolumeKmsKeyId",
    "VpcConfig",
];

/// The ARN Amazon Comprehend names a document classifier by, built around the declared name — and
/// around the version name as well for a declaration that states one, which is the shape that
/// service's own `DocumentClassifierArn` has for a named version.
///
/// Here, beside the arms that address a classifier by that identifier, so the identity the naming
/// rules publish for a resource and the one these calls use cannot be built differently.
pub(in crate::state) fn document_classifier_arn(
    region: &str,
    name: &str,
    version_name: Option<&str>,
) -> String {
    let path = match version_name.filter(|version| !version.is_empty()) {
        Some(version) => {
            format!("{DOCUMENT_CLASSIFIER_ARN_PATH}/{name}/{VERSION_ARN_SEGMENT}/{version}")
        }
        None => format!("{DOCUMENT_CLASSIFIER_ARN_PATH}/{name}"),
    };
    ::emulator_server::emulator_arn(COMPREHEND_ARN_NAMESPACE, region, &path)
}

/// The NAME and the VERSION NAME the create sends, read back off the identifier that is this
/// resource's physical id: the segments of that ARN's resource path after the `<type>` segment.
///
/// The ONE reading of that direction here, so the create and the identity the naming rules
/// computed cannot disagree about which classifier is meant. A `ComprehendArnName` admits no `/`
/// at all (`^[a-zA-Z0-9](-*[a-zA-Z0-9])*$`), so the first segment IS the name and the segment
/// after the `version` marker IS the version name; an identifier carrying no path at all is
/// passed through as it came, which the owning operation's own validation of its name member is
/// what refuses.
fn name_and_version(physical_resource_id: &str) -> (String, Option<String>) {
    let path = physical_resource_id
        .rsplit(':')
        .next()
        .unwrap_or(physical_resource_id);
    let Some((_, rest)) = path.split_once('/') else {
        return (path.to_string(), None);
    };
    let mut segments = rest.split('/');
    let name = segments.next().unwrap_or(rest).to_string();
    let version = match segments.next() {
        Some(VERSION_ARN_SEGMENT) => segments.next().map(ToString::to_string),
        _ => None,
    };
    (name, version)
}

/// Create the classifier an `AWS::Comprehend::DocumentClassifier` declares, in Amazon Comprehend
/// itself — so a client that deployed the stack finds it in that service's own
/// `ListDocumentClassifiers`, reads it back through `DescribeDocumentClassifier`, and can name it
/// in a classification request.
///
/// The declaration IS the request ([`DOCUMENT_CLASSIFIER_CREATE_MEMBERS`]): the classifier's own
/// name and version name travel from its identity, every other member is that create's own under
/// the same name, and the tags CloudFormation gives the resource travel beside the declaration's
/// own as the list that call's `Tags` member takes. Amazon Comprehend's own validation is what
/// judges them — a training location it can read nothing at, a name the account already holds and
/// a language it does not support are all that service's refusals, which fail the RESOURCE and
/// roll the stack back rather than publishing an ARN for a model nothing trained.
///
/// What the resource publishes is the ARN that create ANSWERED, which is both its physical id and
/// its one attribute: the type publishes nothing a read would have to report, so there is nothing
/// left for the readiness wait to fill in.
pub(super) async fn create_comprehend_document_classifier(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, DOCUMENT_CLASSIFIER_PROPERTIES)?;
    let (name, version) = name_and_version(&resource.physical_resource_id);
    let mut request = Map::new();
    request.insert(NAME_PROPERTY.to_string(), Value::String(name));
    if let Some(version) = version {
        request.insert(VERSION_NAME_PROPERTY.to_string(), Value::String(version));
    }
    if let Some(properties) = resource.properties.as_object() {
        copy_members(properties, DOCUMENT_CLASSIFIER_CREATE_MEMBERS, &mut request);
    }
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(crate::state::create_idempotency_token(
            resource,
            CLIENT_TOKEN_CHARS,
        )),
    );
    let tags = tags_of(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert(
            TAGS_PROPERTY.to_string(),
            tags_as_list(&tags, UPPER_CASED_TAG),
        );
    }
    let answered = call_comprehend(
        ctx,
        region,
        CREATE_DOCUMENT_CLASSIFIER,
        &Value::Object(request),
    )
    .await?;
    // The create answered 2xx and carried no identifier: nothing addresses a classifier this
    // emulator cannot name, so that is reported as a failure rather than recorded as a resource
    // with an identity this module invented.
    let arn = reported_text(&answered, CLASSIFIER_ARN_MEMBER)
        .filter(|arn| !arn.is_empty())
        .ok_or_else(|| Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!("{CREATE_DOCUMENT_CLASSIFIER} answered no {CLASSIFIER_ARN_MEMBER}"),
        })?;
    Ok(Created {
        physical_resource_id: Some(arn.clone()),
        attributes: BTreeMap::from([(CLASSIFIER_ARN_ATTRIBUTE.to_string(), arn)]),
    })
}

/// Delete the classifier a stack created, by the ARN it is held under — the one handle
/// `DeleteDocumentClassifier` takes, which this resource's identifier IS.
///
/// One Amazon Comprehend no longer holds (its modelled 404, judged on the CODE and never on a
/// message carrying the request's own values) is already in the state the delete asks for.
pub(super) async fn delete_comprehend_document_classifier(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let mut request = Map::new();
    request.insert(
        CLASSIFIER_ARN_MEMBER.to_string(),
        Value::String(physical_resource_id.to_string()),
    );
    match call_comprehend(
        ctx,
        region,
        DELETE_DOCUMENT_CLASSIFIER,
        &Value::Object(request),
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == COMPREHEND_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// Whether Amazon Comprehend has finished TRAINING the classifier a stack declared.
///
/// "If the status is `TRAINED` the classifier is ready to use" and a `TRAINED_WITH_WARNINGS`
/// classifier "training succeeded" (`DocumentClassifierProperties$Status`), so either status is a
/// model a classification request may name and the resource's creation is finished. The statuses
/// a create answers and passes through on its way there are the ones still being trained, which is
/// what the wait is for. Every other status is one no wait brings a NEW classifier out of — a
/// training that produced no model — so the resource's creation failed with that service's own
/// account of it ("if the status is `FAILED` you can see additional information about why the
/// classifier wasn't trained in the `Message` field") rather than waiting the window out. A
/// classifier that service no longer holds is in the same position, nothing being left to train
/// it.
pub(super) async fn comprehend_document_classifier_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    let Some(read) = read_document_classifier(ctx, region, physical_resource_id).await? else {
        return Ok(Readiness::Failed(format!(
            "Amazon Comprehend holds no document classifier under {physical_resource_id}"
        )));
    };
    let status = reported_text(&read, STATUS_MEMBER).unwrap_or_default();
    if status == STATUS_TRAINED || status == STATUS_TRAINED_WITH_WARNING {
        return Ok(Readiness::Ready);
    }
    if status == STATUS_SUBMITTED || status == STATUS_TRAINING {
        return Ok(Readiness::Pending(status));
    }
    Ok(Readiness::Failed(
        reported_text(&read, MESSAGE_MEMBER)
            .filter(|message| !message.is_empty())
            .unwrap_or_else(|| {
                format!(
                    "Amazon Comprehend reports {physical_resource_id} with {STATUS_MEMBER} {}",
                    if status.is_empty() {
                        "no status at all".to_string()
                    } else {
                        status
                    }
                )
            }),
    ))
}

/// Whether Amazon Comprehend has finished REMOVING the classifier a stack deleted.
///
/// "This is an asynchronous action that puts the classifier into a DELETING state, and it is then
/// removed by a background job" (`DeleteDocumentClassifier`'s own documentation), so the
/// classifier is still there when the delete answers and the deletion is finished once that
/// service no longer holds it — which is what keeps a stack from reporting the classifier deleted
/// while a client reading the ARN it published still gets one.
pub(super) async fn comprehend_document_classifier_removal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Removal, Refusal> {
    let Some(read) = read_document_classifier(ctx, region, physical_resource_id).await? else {
        return Ok(Removal::Gone);
    };
    Ok(Removal::Pending(
        reported_text(&read, STATUS_MEMBER)
            .filter(|status| !status.is_empty())
            .unwrap_or_else(|| STATUS_DELETING.to_string()),
    ))
}

/// The classifier's configuration as Amazon Comprehend reports it, for drift detection: the
/// declared properties its own read carries back. A classifier that read no longer holds was
/// deleted, which is what `None` reports.
///
/// A property the actual read does not carry is not evidence of anything ([`super::drift`]), so
/// only the members `DocumentClassifierProperties` really reports are compared.
pub(super) async fn describe_comprehend_document_classifier(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let Some(read) = read_document_classifier(ctx, region, physical_resource_id).await? else {
        return Ok(None);
    };
    Ok(Some(reported_as_properties(
        &read,
        &[
            ("DataAccessRoleArn", "DataAccessRoleArn"),
            ("InputDataConfig", "InputDataConfig"),
            ("LanguageCode", "LanguageCode"),
            ("Mode", "Mode"),
            ("ModelKmsKeyId", "ModelKmsKeyId"),
            ("OutputDataConfig", "OutputDataConfig"),
            (VERSION_NAME_PROPERTY, VERSION_NAME_PROPERTY),
            ("VolumeKmsKeyId", "VolumeKmsKeyId"),
            ("VpcConfig", "VpcConfig"),
        ],
    )))
}

/// What Amazon Comprehend reports for ONE classifier, by the ARN it is held under, or `None` for
/// one it no longer holds.
///
/// The read answers the classifier inside its own properties member, so the document this returns
/// is the classifier itself.
async fn read_document_classifier(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let mut request = Map::new();
    request.insert(
        CLASSIFIER_ARN_MEMBER.to_string(),
        Value::String(physical_resource_id.to_string()),
    );
    let answered = match call_comprehend(
        ctx,
        region,
        DESCRIBE_DOCUMENT_CLASSIFIER,
        &Value::Object(request),
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == COMPREHEND_NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    Ok(answered.get(CLASSIFIER_PROPERTIES_MEMBER).cloned())
}

/// Call one Amazon Comprehend operation in process, on the awsJson wire that service publishes.
///
/// NAMED, because that service's SDK words the refused OPERATION into the diagnostic it appends
/// to an exception's message ([`crate::state::provisioning::sdk_diagnostics`]).
async fn call_comprehend(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    request: &Value,
) -> Result<Value, Refusal> {
    call_json_rpc_named(
        ctx,
        COMPREHEND_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{COMPREHEND_TARGET_PREFIX}.{operation}"),
        operation,
        request,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The type this file registers is BOTH recognised at submit and provisioned, so a template
    /// declaring it is admitted and the stack really creates the classifier.
    #[test]
    fn the_registered_type_is_recognised_and_provisioned() {
        assert!(
            crate::state::resource_types::is_recognized(COMPREHEND_DOCUMENT_CLASSIFIER),
            "case {COMPREHEND_DOCUMENT_CLASSIFIER:?}: expected the catalogue of recognised types \
             to publish it, got a type a template may not declare"
        );
        assert!(
            crate::state::template::IMPLEMENTED_RESOURCE_TYPES
                .contains(&COMPREHEND_DOCUMENT_CLASSIFIER),
            "case {COMPREHEND_DOCUMENT_CLASSIFIER:?}: expected the catalogue of provisioned types \
             to carry it, got a declared-only type"
        );
        assert!(
            crate::state::provisioner::provisioner_for(COMPREHEND_DOCUMENT_CLASSIFIER).is_some(),
            "case {COMPREHEND_DOCUMENT_CLASSIFIER:?}: expected a provisioner to own it, got none"
        );
    }

    /// RULE: the identifier a stack publishes for one of these resources is the ARN Amazon
    /// Comprehend names the classifier by, and the name and version the create sends are the ones
    /// INSIDE that identifier — so the two directions round-trip. The rows differ along what the
    /// ARN generalises over: whether the declaration names a version, and the Region the
    /// classifier lives in.
    #[test]
    fn the_name_and_version_round_trip_through_the_identifier() {
        for (case, region, name, version) in [
            ("an unversioned classifier", "us-west-2", "support-tickets", None),
            ("a named version of one", "us-east-1", "support-tickets", Some("v2")),
            ("another Region's classifier", "eu-central-1", "intake", Some("2024-06")),
            ("a one-character name", "ap-south-1", "c", None),
        ] {
            let arn = document_classifier_arn(region, name, version);
            let expected_path = match version {
                Some(version) => format!("document-classifier/{name}/version/{version}"),
                None => format!("document-classifier/{name}"),
            };
            assert!(
                arn.ends_with(&expected_path),
                "case {case:?}: expected an ARN ending in {expected_path:?}, got {arn:?}"
            );
            assert!(
                arn.contains(&format!(":comprehend:{region}:")),
                "case {case:?}: expected the ARN to name the Region {region:?}, got {arn:?}"
            );
            let (read_name, read_version) = name_and_version(&arn);
            assert_eq!(
                read_name, name,
                "case {case:?}: expected the name {name:?}, got {read_name:?}"
            );
            assert_eq!(
                read_version.as_deref(),
                version,
                "case {case:?}: expected the version {version:?}, got {read_version:?}"
            );
        }
    }

    /// An identifier carrying no resource path at all is passed through as it came, so a request
    /// built from it still names what the declaration asked for.
    #[test]
    fn an_identifier_with_no_path_is_passed_through() {
        let (name, version) = name_and_version("bare-name");
        assert_eq!(name, "bare-name", "case \"a bare name\": got {name:?}");
        assert_eq!(
            version, None,
            "case \"a bare name\": expected no version, got {version:?}"
        );
    }

    /// Every member the create copies out of the declaration is a property the type publishes,
    /// and the three it does not copy are the ones that travel another way: the name and the
    /// version name from the resource's identity, and the tags as the create's own `Tags` list.
    #[test]
    fn every_copied_member_is_a_published_property() {
        for (property, _) in DOCUMENT_CLASSIFIER_CREATE_MEMBERS {
            assert!(
                DOCUMENT_CLASSIFIER_PROPERTIES.contains(property),
                "case {property:?}: expected a published property of the type, got one the type \
                 does not declare"
            );
        }
        let copied: Vec<&str> = DOCUMENT_CLASSIFIER_CREATE_MEMBERS
            .iter()
            .map(|(property, _)| *property)
            .collect();
        for property in [NAME_PROPERTY, VERSION_NAME_PROPERTY, TAGS_PROPERTY] {
            assert!(
                !copied.contains(&property),
                "case {property:?}: expected the create to send it from elsewhere, found it \
                 copied: {copied:?}"
            );
        }
    }

    /// The names this type publishes are in the sorted order a resource's attribute map holds
    /// them, so the catalogue the registry serves and the attributes a resource really answers
    /// cannot drift apart.
    #[test]
    fn the_published_attributes_are_sorted() {
        let mut sorted = DOCUMENT_CLASSIFIER_ATTRIBUTES.to_vec();
        sorted.sort_unstable();
        assert_eq!(
            DOCUMENT_CLASSIFIER_ATTRIBUTES, sorted,
            "case \"the published attributes\": expected the sorted order a resource's attribute \
             map holds them in, got {DOCUMENT_CLASSIFIER_ATTRIBUTES:?}"
        );
    }
}
