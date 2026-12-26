// SPDX-License-Identifier: CC0-1.0

//! Where a configuration profile's configuration LIVES, and the content a deployed
//! version of it has when that location is not AppConfig's own hosted store.
//!
//! A configuration profile's `LocationUri` is "a URI to locate the configuration", and
//! the hosted store is only one of the locations it may name: `hosted` for the AppConfig
//! hosted configuration store, `ssm-parameter://<parameter name>` or a parameter ARN for a
//! Systems Manager Parameter Store parameter, `s3://<bucket>/<objectKey>`,
//! `secretsmanager://<secret name>`, `ssm-document://<document name>` and
//! `codepipeline://<pipeline name>` for the other stores
//! (`smithy_query(query="doc", shape="CreateConfigurationProfileRequest",
//! member="LocationUri")`). A deployment of such a profile names a version of the SOURCE —
//! "the configuration version to deploy. If deploying an AppConfig hosted configuration
//! version, you can specify either the version number or version label. For all other
//! configurations, you must specify the version number"
//! (`smithy_query(query="doc", shape="StartDeploymentRequest",
//! member="ConfigurationVersion")`) — so what a reader of a deployed configuration serves
//! is that version's content AT THE SOURCE, and not something out of the hosted store the
//! profile never used.
//!
//! The content is resolved per READ, out of the source's own store and for the SELECTOR the
//! deployment recorded, which is what pins a deployment to a version the selector names: a
//! later write at the source mints a NEW version and leaves the selected one where it was, so
//! nothing a client is served changes until a deployment names the new version. A selector a
//! source documents as MOVABLE — a Parameter Store label, which "you can move ... from one
//! version of a parameter to another" (`LabelParameterVersion`) — names whichever version
//! holds it at the instant of the read instead, so the read answers with the source's own
//! version of the content it served ([`SourceConfiguration::version`]) beside the bytes: that
//! is what IDENTIFIES the configuration to a reader deciding whether the client already holds
//! it, which a movable selector cannot.
//!
//! One resolver, so every reader of a deployed configuration — this service's own
//! `GetConfiguration` and the `appconfigdata` poll — serves one answer for one deployment.
//! The same resolution decides whether a deployment can be STARTED at all for a source
//! AppConfig reads before it records one ([`source_version_refusal`]).

use super::HOSTED_LOCATION_URI;

/// The `LocationUri` prefix that selects a Systems Manager Parameter Store parameter by
/// name: "specify either the parameter name in the format `ssm-parameter://<parameter
/// name>` or the ARN".
pub const SSM_PARAMETER_LOCATION_PREFIX: &str = "ssm-parameter://";

/// The `LocationUri` prefix that selects an SSM document: "specify either the document
/// name in the format `ssm-document://<document name>` or the Amazon Resource Name (ARN)".
pub const SSM_DOCUMENT_LOCATION_PREFIX: &str = "ssm-document://";

/// The `LocationUri` prefix that selects a Secrets Manager secret: "specify the URI in the
/// following format: `secretsmanager`://<secret name>".
pub const SECRETS_MANAGER_LOCATION_PREFIX: &str = "secretsmanager://";

/// The media type a secret version's value is described by when the secret holds it as TEXT.
///
/// `SecretString` is "the text data to encrypt and store in this new version of the secret. We
/// recommend you use a JSON structure of key/value pairs for your secret value", and the
/// service's own console "stores the information as a JSON structure of key/value pairs"
/// (`smithy_query(query="doc",shape="CreateSecretRequest",member="SecretString")`, Secrets
/// Manager's model) — so the media type describing the bytes of such a version is the one that
/// document is written in.
pub const SECRET_TEXT_CONTENT_TYPE: &str = "application/json";

/// The media type a secret version's value is described by when the secret holds it as BINARY.
///
/// `SecretBinary` is "the binary data to encrypt and store in the new version of the secret"
/// (`smithy_query(query="doc",shape="CreateSecretRequest",member="SecretBinary")`, Secrets
/// Manager's model) — bytes the service says nothing further about — so the standard MIME type
/// describing them is the unspecified byte stream.
pub const SECRET_BINARY_CONTENT_TYPE: &str = "application/octet-stream";

/// The media type a Parameter Store parameter's content is described by.
///
/// A parameter's value is TEXT whatever its `ParameterType` is — `String` and
/// `SecureString` hold one string and `StringList` "a comma-separated list of values"
/// (`smithy_query(query="shape", shape="ParameterType")`, Systems Manager's model) — so the
/// standard MIME type describing the bytes of a deployed parameter version is plain text.
pub const PARAMETER_CONTENT_TYPE: &str = "text/plain";

/// What a configuration profile's `LocationUri` names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigurationSource<'a> {
    /// AppConfig's own hosted configuration store, whose versions this service holds
    /// itself ([`super::ConfigurationProfile::hosted_versions`]).
    Hosted,
    /// A Systems Manager Parameter Store parameter, carrying the identifier the location
    /// named it by: a bare parameter name for the `ssm-parameter://` form, and the whole
    /// ARN for the ARN form, which is how Parameter Store itself takes "the name or Amazon
    /// Resource Name (ARN) of the parameter".
    SsmParameter(&'a str),
    /// An Amazon S3 object, carrying the bucket and the object key the location named —
    /// "for an Amazon S3 object, specify the URI in the following format:
    /// `s3://<bucket>/<objectKey>`". The version a deployment of such a profile names is
    /// that object's `VersionId`.
    S3Object(S3ObjectLocation),
    /// A Secrets Manager secret, carrying the identifier the location named it by: "for an
    /// Secrets Manager secret, specify the URI in the following format:
    /// `secretsmanager`://<secret name>". The version a deployment of such a profile names is
    /// that secret's `VersionId`.
    SecretsManagerSecret(&'a str),
    /// A Systems Manager document, carrying the identifier the location named it by: a bare
    /// document name for the `ssm-document://` form, and the whole ARN for the ARN form,
    /// which is how Systems Manager itself takes "the name of the … document. The name can
    /// be an Amazon Resource Name (ARN)". The version a deployment of such a profile names
    /// is that document's version number.
    SsmDocument(&'a str),
    /// One of the other documented external stores, carrying the whole location: the
    /// deployment names a version of it, and this emulator holds no reader that resolves
    /// that store's versions, so nothing is served for it.
    Elsewhere(&'a str),
}

/// The object an `s3://<bucket>/<objectKey>` location addresses, in the two parts Amazon S3
/// itself addresses an object by.
///
/// Read by the tree's ONE reading of such a URI
/// ([`::service_common::s3_uri::object_address`]), so a location this service resolves and
/// one another service resolves name the same object — and a URI Amazon S3 holds no bucket
/// under names no object here either.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct S3ObjectLocation {
    /// The bucket the object lives in.
    pub bucket: String,
    /// The object key inside that bucket.
    pub key: String,
}

/// What `location_uri` names ([`ConfigurationSource`]).
///
/// The ARN form is recognised by the resource an `ssm` ARN addresses, so a parameter ARN
/// resolves as a parameter and a document ARN as a document. An `s3://` location is read by
/// the shared reader of that URI, so one naming no object — a bucket alone, or an authority
/// Amazon S3 holds no bucket under — addresses nothing a read could resolve and is no S3
/// object location. What follows the `secretsmanager://` prefix is handed on whole: Secrets
/// Manager resolves "the ARN or name of the secret" itself, so both spellings reach the same
/// secret.
pub fn source_of(location_uri: &str) -> ConfigurationSource<'_> {
    if location_uri == HOSTED_LOCATION_URI {
        return ConfigurationSource::Hosted;
    }
    if let Some(name) = location_uri.strip_prefix(SSM_PARAMETER_LOCATION_PREFIX) {
        return ConfigurationSource::SsmParameter(name);
    }
    if let Some(name) = location_uri.strip_prefix(SSM_DOCUMENT_LOCATION_PREFIX) {
        return ConfigurationSource::SsmDocument(name);
    }
    if let Some(secret) = location_uri.strip_prefix(SECRETS_MANAGER_LOCATION_PREFIX) {
        return ConfigurationSource::SecretsManagerSecret(secret);
    }
    if let Some((bucket, key)) = ::service_common::s3_uri::object_address(location_uri) {
        return ConfigurationSource::S3Object(S3ObjectLocation { bucket, key });
    }
    if let Some(arn) = ::service_common::arn::parse_of(location_uri, SSM_VENDOR) {
        if arn.resource_type() == PARAMETER_ARN_RESOURCE_TYPE {
            return ConfigurationSource::SsmParameter(location_uri);
        }
        if arn.resource_type() == DOCUMENT_ARN_RESOURCE_TYPE {
            return ConfigurationSource::SsmDocument(location_uri);
        }
    }
    ConfigurationSource::Elsewhere(location_uri)
}

/// The `ssm` ARN namespace, as the `LocationUri` of a parameter-backed profile spells it.
const SSM_VENDOR: &str = "ssm";

/// The resource type a Parameter Store parameter's ARN carries
/// (`arn:aws:ssm:<region>:<account>:parameter/<name>`).
const PARAMETER_ARN_RESOURCE_TYPE: &str = "parameter";

/// The resource type an SSM document's ARN carries
/// (`arn:aws:ssm:<region>:<account>:document/<name>`).
const DOCUMENT_ARN_RESOURCE_TYPE: &str = "document";

/// The media type an SSM document version's content is described by, per the format that
/// version is written in.
///
/// A document's content is "a valid JSON or YAML string" or free text, and which of the three
/// a version is written in is that version's own `DocumentFormat` (`JSON`, `YAML` or `TEXT`,
/// `smithy_query(query="shape",shape="DocumentFormat")`, Systems Manager's model) — so the
/// standard MIME type describing the bytes of a deployed document version follows that
/// format, the way a hosted version's content type describes its own bytes.
fn document_content_type(document_format: &str) -> &'static str {
    use ::service_com_amazonaws_ssm_amazonssm::state as document_store;

    match document_format {
        document_store::DOCUMENT_FORMAT_YAML => DOCUMENT_YAML_CONTENT_TYPE,
        document_store::DOCUMENT_FORMAT_TEXT => DOCUMENT_TEXT_CONTENT_TYPE,
        _ => DOCUMENT_JSON_CONTENT_TYPE,
    }
}

/// The media type a `JSON` document version's content is described by.
pub const DOCUMENT_JSON_CONTENT_TYPE: &str = "application/json";

/// The media type a `YAML` document version's content is described by.
pub const DOCUMENT_YAML_CONTENT_TYPE: &str = "application/x-yaml";

/// The media type a `TEXT` document version's content is described by: free text, which the
/// standard MIME type for text describes.
pub const DOCUMENT_TEXT_CONTENT_TYPE: &str = "text/plain";

/// The content one version of an external configuration source holds.
#[derive(Debug, Clone)]
pub struct SourceConfiguration {
    /// The source version's bytes, as the source holds them.
    pub content: Vec<u8>,
    /// The standard MIME type describing those bytes.
    pub content_type: String,
    /// WHICH version of the source these bytes are: the identity that source's own store
    /// gives the version the deployment's selector resolved to — a Parameter Store version
    /// number, an Amazon S3 `VersionId` — and not the selector itself, which a source may
    /// let a caller move between versions.
    ///
    /// A version of a source is immutable once written, so this value changes exactly when
    /// the content a reader serves for the deployment changes. That is what a reader
    /// compares to decide whether the client already holds the configuration in force, and
    /// what it reports as that configuration's version.
    pub version: String,
}

/// Why the source `location_uri` names has no content for the version a deployment
/// recorded. Carries the source's own answer to the read, which the reader states after its
/// own sentence about what it could not retrieve.
#[derive(Debug, Clone)]
pub struct SourceUnavailable {
    /// What the SOURCE's own store answered, stated after the reader's sentence; `None`
    /// where the read answered nothing further than that there is no such version to
    /// retrieve, which is the whole of what the reader says.
    pub reason: Option<String>,
}

impl SourceUnavailable {
    /// This refusal with no further reason than the reader's own sentence
    /// ([`SourceUnavailable::reason`]).
    fn unexplained() -> Self {
        Self { reason: None }
    }

    /// This refusal carrying `reason`, the source's own answer to the read.
    fn because(reason: String) -> Self {
        Self {
            reason: Some(reason),
        }
    }

    /// `Message` for a configuration version a deployment names and the EXTERNAL source the
    /// profile points at has no content for.
    ///
    /// Derived from the request, the profile's own location and what the source's store
    /// answered — never from the hosted store, which a profile pointing elsewhere does not
    /// use. Shared by every reader of a configuration version, so one unretrievable source
    /// version is reported one way.
    ///
    /// The reader's own sentence is stated ONCE: the source's answer, where it said anything
    /// beyond having no such version, follows it after a colon, and where it said nothing
    /// further the sentence simply ends.
    pub fn refusal_message(
        &self,
        configuration_profile_identifier: &str,
        configuration_version: &str,
        location_uri: &str,
    ) -> String {
        let sentence = format!(
            "Configuration version '{configuration_version}' of configuration profile \
             '{configuration_profile_identifier}' could not be retrieved from {location_uri}"
        );
        match &self.reason {
            Some(reason) => format!("{sentence}: {reason}"),
            None => format!("{sentence}."),
        }
    }
}

/// The content the version `configuration_version` names at the external source
/// `location_uri`, with the identity that source gives the version it resolved to
/// ([`SourceConfiguration::version`]).
///
/// `configuration_version` is read as the SOURCE's own selector of a version, so what it
/// resolves to is decided by that source — and a source that lets a selector be moved
/// between versions resolves it afresh on every read.
///
/// `region` is the Region the reading request was signed for, which is the endpoint the
/// source is resolved through: a configuration profile and the source it points at live at
/// the same endpoint, and a source ARN naming another Region names nothing reachable here.
///
/// A guard-free read of the source's own store: it takes that store's lock, holds no other
/// while it does and hands back owned values, so it is called with no guard of AppConfig's
/// own store held. Nothing is written — what a client is served is a read.
///
/// `location_uri` must not be the hosted store ([`ConfigurationSource::Hosted`]), whose
/// versions this service holds itself; a caller that passes it is told so rather than
/// served the hosted version behind this resolver's back.
pub fn source_configuration<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    location_uri: &str,
    configuration_version: &str,
) -> Result<SourceConfiguration, SourceUnavailable> {
    match source_of(location_uri) {
        ConfigurationSource::Hosted => Err(SourceUnavailable::because(format!(
            "Configuration version '{configuration_version}' is held in the AppConfig hosted \
             configuration store, not at an external source."
        ))),
        ConfigurationSource::SsmParameter(identifier) => {
            parameter_version(engine, region, identifier, configuration_version)
        }
        ConfigurationSource::SsmDocument(identifier) => {
            document_version(engine, region, identifier, configuration_version)
        }
        ConfigurationSource::SecretsManagerSecret(secret_id) => {
            secret_version(engine, region, secret_id, configuration_version)
        }
        ConfigurationSource::S3Object(object) => {
            s3_object_version(engine, &object, configuration_version)
        }
        ConfigurationSource::Elsewhere(_) => Err(SourceUnavailable::unexplained()),
    }
}

/// The content of the Parameter Store version `configuration_version` names of the
/// parameter `identifier` names.
///
/// The identifier is read exactly as Parameter Store reads "the name or Amazon Resource
/// Name (ARN) of the parameter", through that service's own parse of it, and the version is
/// its own selector — "either the version number or the label used to retrieve the
/// parameter value" — so one spelling cannot resolve two ways between the two services.
fn parameter_version<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    identifier: &str,
    configuration_version: &str,
) -> Result<SourceConfiguration, SourceUnavailable> {
    use ::service_com_amazonaws_ssm_amazonssm::state as parameter_store;

    let unavailable = SourceUnavailable::because;
    let Some(query) = parameter_store::parse_parameter_query(identifier) else {
        return Err(unavailable(format!(
            "{identifier} does not name a Systems Manager parameter."
        )));
    };
    // A parameter is reached through the endpoint it is asked for, so an identifier naming
    // another account or another Region than this read was signed for names nothing
    // reachable here — the same rule Parameter Store itself resolves a name or ARN by.
    if !query.names_this_endpoint(region) {
        return Err(unavailable(format!(
            "{} does not name a Systems Manager parameter in {region}.",
            query.path
        )));
    }
    let Some(state) = parameter_store::service_state(engine) else {
        return Err(unavailable(
            "no Systems Manager service is mounted beside AppConfig, so a parameter-backed \
             configuration cannot be retrieved"
                .to_string(),
        ));
    };
    let store = state.lock();
    let Some(record) = store.parameter(region, query.name) else {
        return Err(unavailable(
            parameter_store::parameter_not_found_message(query.path),
        ));
    };
    let Some(version) = record.select(Some(configuration_version)) else {
        return Err(unavailable(parameter_store::selector_not_found_message(
            query.path,
            configuration_version,
        )));
    };
    // A `SecureString` version's value is held as the ciphertext it was sealed into, and
    // AppConfig reads such a parameter decrypted through the profile's own retrieval role:
    // the ciphertext is not the configuration, so nothing is served for it rather than the
    // sealed bytes being passed off as the content.
    if version.type_ == parameter_store::TYPE_SECURE_STRING {
        return Err(unavailable(format!(
            "The value of {} is encrypted, so it cannot be retrieved as a configuration.",
            query.path
        )));
    }
    Ok(SourceConfiguration {
        content: version.value.clone().into_bytes(),
        content_type: PARAMETER_CONTENT_TYPE.to_string(),
        // WHICH version of the parameter answered: the number Parameter Store holds it
        // under, which is the version the selector resolved to and not the selector — a
        // label selector names whichever version carries the label now.
        version: version.version.to_string(),
    })
}

/// The content of the Systems Manager document version `configuration_version` names of the
/// document `identifier` names.
///
/// What a deployment of a document-backed profile names is the document's own selector of a
/// version — "for all other configurations, you must specify the version number"
/// (`smithy_query(query="doc",shape="StartDeploymentRequest",member="ConfigurationVersion")`),
/// and the version number of an SSM document is the number that document minted the version
/// under — so the bytes served are the ones that version holds: a later `UpdateDocument`
/// appends a NEW version and leaves this one where it was. The identifier is read exactly as
/// Systems Manager reads "the name of the … document. The name can be an Amazon Resource Name
/// (ARN)", through that service's own parse of it, and the version is its own selector, so one
/// spelling cannot resolve two ways between the two services.
///
/// A document this endpoint holds NO version of under that selector is reported with Systems
/// Manager's own sentence about the selector — the one a read of that document answers an
/// out-of-range version with — the way a parameter source reports Parameter Store's own
/// sentence: AppConfig retrieves the configuration by reading the source, so what it relays is
/// the answer that read got. A name no document of this endpoint answers for is reported with
/// the reader's OWN sentence and nothing further ([`SourceUnavailable::unexplained`]), the way
/// an Amazon S3 object version the store does not hold is.
fn document_version<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    identifier: &str,
    configuration_version: &str,
) -> Result<SourceConfiguration, SourceUnavailable> {
    use ::service_com_amazonaws_ssm_amazonssm::state as document_store;

    // A document is reached through the endpoint it is asked for, so an identifier that names
    // no document at all, or one naming another account or another Region than this read was
    // signed for, names nothing reachable here — the same rule Systems Manager itself resolves
    // a name or ARN by.
    let Some(query) =
        document_store::parse_document_query(identifier).filter(|query| {
            query.names_this_endpoint(region)
        })
    else {
        return Err(SourceUnavailable::unexplained());
    };
    let Some(state) = document_store::service_state(engine) else {
        return Err(SourceUnavailable::because(
            "no Systems Manager service is mounted beside AppConfig, so a document-backed \
             configuration cannot be retrieved"
                .to_string(),
        ));
    };
    let store = state.lock();
    let Some(record) = store.resolve_document(region, query.name) else {
        return Err(SourceUnavailable::unexplained());
    };
    let Some(version) = record.select(configuration_version) else {
        return Err(SourceUnavailable::because(
            document_store::invalid_document_version_message(
                configuration_version,
                record.latest_version(),
            ),
        ));
    };
    Ok(SourceConfiguration {
        content: version.content.clone().into_bytes(),
        // The media type describing the bytes of THIS version, which is the format the
        // version was written in ([`document_content_type`]): a document's format is per
        // version.
        content_type: document_content_type(&version.document_format).to_string(),
        // WHICH version of the document answered: the number Systems Manager holds it under,
        // which is the version the selector resolved to and not the selector — `$LATEST` and
        // `$DEFAULT` each name whichever version the document holds in that role.
        version: version.version.to_string(),
    })
}

/// The content of the Amazon S3 object version `configuration_version` names of the object
/// `object` addresses.
///
/// The version is the object's own selector — an S3 `VersionId` — so the bytes served are
/// the ones that stored version holds, whatever is currently at the key: a later write at
/// the key mints a NEW version and leaves this one where it was. The object is read out of
/// S3's own store, through that service's own addressing of a bucket and of one version of
/// a key, so one spelling cannot resolve two ways between the two services.
fn s3_object_version<Eng: Send + Sync + 'static>(
    engine: &Eng,
    object: &S3ObjectLocation,
    configuration_version: &str,
) -> Result<SourceConfiguration, SourceUnavailable> {
    use ::service_com_amazonaws_s3_amazons3::state as object_store;

    let Some(state) = object_store::service_state(engine) else {
        return Err(SourceUnavailable::because(
            "no Amazon S3 service is mounted beside AppConfig, so an S3-backed \
             configuration cannot be retrieved"
                .to_string(),
        ));
    };
    let store = state.lock();
    let stored = store
        .bucket(&object.bucket)
        .and_then(|bucket| bucket.object_version(&object.key, configuration_version));
    let Some(stored) = stored else {
        return Err(SourceUnavailable::unexplained());
    };
    // Taken as one buffer, which the object store bounds the size of as well: an object it
    // will not hold as one is no configuration this resolver can serve either.
    let Some(content) = stored.body.read_whole() else {
        return Err(SourceUnavailable::unexplained());
    };
    Ok(SourceConfiguration {
        content,
        // The media type the OBJECT is described by, which is what S3 answers a read of it
        // with; a write that named none stored S3's own default, so there is always one.
        content_type: stored
            .content_type
            .clone()
            .unwrap_or_else(|| object_store::DEFAULT_CONTENT_TYPE.to_string()),
        // WHICH version of the object answered: an S3 `VersionId` names one stored version
        // of a key for as long as that version is held, so the selector a deployment of an
        // object names IS that version's own identity.
        version: configuration_version.to_string(),
    })
}

/// The content of the Secrets Manager version `configuration_version` names of the secret
/// `secret_id` names.
///
/// What a deployment of a secret-backed profile names is the secret's own selector of a
/// version — "for all other configurations, you must specify the version number"
/// (`smithy_query(query="doc",shape="StartDeploymentRequest",member="ConfigurationVersion")`),
/// and the version number of a secret is its `VersionId` — so the bytes served are the ones
/// that version holds: a later write to the secret mints a NEW version and leaves this one
/// where it was. The identifier is read exactly as Secrets Manager reads "the ARN or name of
/// the secret", through that service's own resolution of it, so one spelling cannot resolve
/// two ways between the two services.
///
/// A secret SCHEDULED FOR DELETION holds nothing a read can reach — "if a secret is scheduled
/// for deletion, then its details, including the encrypted secret value, is not accessible" —
/// so it is reported with that service's own sentence, as a secret that is not there at all
/// is.
fn secret_version<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    secret_id: &str,
    configuration_version: &str,
) -> Result<SourceConfiguration, SourceUnavailable> {
    use ::service_com_amazonaws_secretsmanager_secretsmanager::state as secret_store;

    let Some(state) = secret_store::service_state(engine) else {
        return Err(SourceUnavailable::because(
            "no Secrets Manager service is mounted beside AppConfig, so a secret-backed \
             configuration cannot be retrieved"
                .to_string(),
        ));
    };
    let store = state.lock();
    // A secret is reached through the endpoint it is asked for, so an identifier naming
    // another Region than this read was signed for names nothing reachable here — the same
    // rule Secrets Manager itself resolves a name or ARN by.
    let Some(view) = store.view(region, secret_id) else {
        return Err(SourceUnavailable::because(
            secret_store::SECRET_NOT_FOUND_MESSAGE.to_string(),
        ));
    };
    if view.secret.scheduled_for_deletion() {
        return Err(SourceUnavailable::because(
            secret_store::MARKED_FOR_DELETION_MESSAGE.to_string(),
        ));
    }
    // The versions are the CONTENT of the secret, which for a replica is the primary's: a
    // replica serves the primary's values under its own identity.
    let Some(version) = view.content.version(configuration_version) else {
        return Err(SourceUnavailable::because(
            secret_store::value_version_not_found_message(configuration_version),
        ));
    };
    // A value a CUSTOMER MANAGED key sealed is opened only by a read that holds the authority
    // on that key, which a store read is not
    // (`…secretsmanager…::state::envelope::StoredValue::in_the_clear`): the sealed bytes are
    // not the configuration, so nothing is served for such a version rather than the
    // ciphertext being passed off as the content.
    let Some(value) = version.value.in_the_clear() else {
        return Err(SourceUnavailable::because(format!(
            "The value of version {configuration_version} is encrypted with a customer managed \
             key, so it cannot be retrieved as a configuration."
        )));
    };
    // WHICH member the value travels in is what describes the bytes: a text value is the
    // secret's `SecretString` and a binary one its `SecretBinary`.
    let (text, binary) = value.into_members();
    let (content, content_type) = match (text, binary) {
        (Some(text), _) => (text.into_bytes(), SECRET_TEXT_CONTENT_TYPE),
        (None, Some(binary)) => (binary, SECRET_BINARY_CONTENT_TYPE),
        // A secret can be created with no value at all, and a version of one holds no bytes
        // for a reader to serve.
        (None, None) => {
            return Err(SourceUnavailable::because(
                secret_store::value_version_not_found_message(configuration_version),
            ))
        }
    };
    Ok(SourceConfiguration {
        content,
        content_type: content_type.to_string(),
        // WHICH version of the secret answered: a `VersionId` names one stored version of a
        // secret for as long as that version is held, so the selector a deployment of a
        // secret names IS that version's own identity.
        version: configuration_version.to_string(),
    })
}

/// What the source answered the read of the version a deployment names, where that answer
/// refuses the deployment ([`source_version_refusal`]).
///
/// WHICH class AppConfig reports is the class of the answer it relayed: a store that said it
/// holds no such version reports a resource that was not found, and one that refused the read
/// itself reports the failure of that call.
#[derive(Debug, Clone)]
pub enum SourceVersionRefusal {
    /// The source answered that it holds no version under that identifier, carrying the
    /// source's own sentence about the value it could not find.
    NoSuchVersion(String),
    /// The source refused the READ, carrying the answer it refused with — which says nothing
    /// about whether the version is there.
    ReadRefused(String),
}

/// Why a deployment of the configuration version `configuration_version` of the profile at
/// `location_uri` is refused by the READ AppConfig makes at the source before it records
/// one — and `None` when nothing about that read refuses it, which is every deployment that
/// is accepted.
///
/// AppConfig resolves the version a deployment names at the source as the deployment is
/// started, so a version the source does not hold is refused there and then rather than
/// recorded and found missing when a client polls for it. Each store answers that read in its
/// own words, and in its own class ([`SourceVersionRefusal`]): Amazon S3's read is the
/// metadata read of the object version, and S3 answers a read of a version of a bucket it
/// holds that the caller cannot read — one the object does not have among them — `403
/// Forbidden`, which AppConfig surfaces as the failure of that call
/// ([`s3_metadata_read_forbidden`]) because such an answer does not say the version is absent;
/// Secrets Manager's read is the read of the secret value that `VersionId` names, which answers
/// that there is no such secret value — reported as AppConfig's own sentence for a secret source
/// it could not resolve ([`super::source_retrieval::secret::secret_not_found_message`]).
///
/// Confined to exactly those answers, which is why the bucket, and the secret, has to be one
/// the store HOLDS: a read addressed at a resource that does not exist is answered something
/// else, and a refusal worded here for it would report an answer the store never gave — such a
/// deployment is left to the reader of the configuration, which reports what it could not
/// retrieve. A store with no reader here is asked nothing at all: a deployment of it is
/// recorded, and its reader answers in its own words.
///
/// `region` is the Region the request was signed for, which is the endpoint the source is
/// resolved through — the same endpoint the reader of the configuration resolves it at
/// ([`source_configuration`]).
pub fn source_version_refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    location_uri: &str,
    configuration_version: &str,
) -> Option<SourceVersionRefusal> {
    match source_of(location_uri) {
        ConfigurationSource::S3Object(object) => {
            // The existence of the version, and nothing else: the gate reads no bytes, so the
            // configuration is not copied out of the object store to decide a refusal.
            let state = ::service_com_amazonaws_s3_amazons3::state::service_state(engine)?;
            let store = state.lock();
            let bucket = store.bucket(&object.bucket)?;
            bucket
                .object_version(&object.key, configuration_version)
                .is_none()
                .then(|| SourceVersionRefusal::ReadRefused(s3_metadata_read_forbidden()))
        }
        ConfigurationSource::SecretsManagerSecret(_) => {
            // The read AppConfig makes at a secret is that service's own retrieval of the value
            // the `VersionId` names, so the version is resolved — and the refusal worded — where
            // every other reading of a `secretsmanager://` source is made
            // (`super::source_retrieval::secret`): one sentence for a secret source AppConfig
            // could not resolve, whether the create resolved the secret or the deployment
            // resolved the version.
            super::source_retrieval::secret::deployed_version_refusal(
                engine,
                region,
                location_uri,
                configuration_version,
            )
            .map(|refusal| match refusal {
                super::source_retrieval::secret::SecretSourceRefusal::NotFound(message) => {
                    SourceVersionRefusal::NoSuchVersion(message)
                }
                super::source_retrieval::secret::SecretSourceRefusal::ReadRefused(message) => {
                    SourceVersionRefusal::ReadRefused(message)
                }
            })
        }

        _ => None,
    }
}

/// How AppConfig reports an Amazon S3 metadata read of a configuration object that was
/// answered `403 Forbidden`.
///
/// The envelope is the AWS SDK's own rendering of a service error — the operation that was
/// called, the status and error code S3 answered with, and the pair of correlation ids that
/// one call is named by — so the only parts that differ between two calls are those ids,
/// which are minted by S3's own mint ([`::service_com_amazonaws_s3_amazons3::state::request_ids`]).
///
/// Public to this crate's other reading of that same answer: a read of the version the
/// retrieval role may not read is answered `403 Forbidden` too, and a caller that may not read
/// the version cannot be told apart from a version the object does not have
/// ([`super::source_retrieval::version_read_refusal`]).
pub fn s3_metadata_read_forbidden() -> String {
    let correlation =
        ::service_com_amazonaws_s3_amazons3::state::request_ids::RequestCorrelation::mint();
    format!(
        "An error occurred when calling the S3 GetObjectMetadata operation: Forbidden \
         (Service: Amazon S3; Status Code: 403; Error Code: 403 Forbidden; Request ID: {}; \
         S3 Extended Request ID: {}; Proxy: null)",
        correlation.request_id, correlation.extended_request_id
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a `LocationUri` names the store the configuration lives in, and only `hosted`
    /// names AppConfig's own one.
    ///
    /// The rows are the documented forms of the member
    /// (`smithy_query(query="doc", shape="CreateConfigurationProfileRequest",
    /// member="LocationUri")`), each with what it names — and, for the `s3://` form, the
    /// authorities Amazon S3 holds no bucket under, which name no object to read.
    #[test]
    fn a_location_uri_names_the_store_its_configuration_lives_in() {
        /// The object an `s3://` row names.
        fn object(bucket: &str, key: &str) -> ConfigurationSource<'static> {
            ConfigurationSource::S3Object(S3ObjectLocation {
                bucket: bucket.to_string(),
                key: key.to_string(),
            })
        }

        let rows: &[(&str, ConfigurationSource<'_>)] = &[
            ("hosted", ConfigurationSource::Hosted),
            (
                "ssm-parameter://my-config",
                ConfigurationSource::SsmParameter("my-config"),
            ),
            (
                "ssm-parameter:///fleet/eu/my-config",
                ConfigurationSource::SsmParameter("/fleet/eu/my-config"),
            ),
            (
                "arn:aws:ssm:eu-west-2:123456789012:parameter/my-config",
                ConfigurationSource::SsmParameter(
                    "arn:aws:ssm:eu-west-2:123456789012:parameter/my-config",
                ),
            ),
            (
                "s3://fleet-config-objects/my-app/us-east-1/my-config.json",
                object(
                    "fleet-config-objects",
                    "my-app/us-east-1/my-config.json",
                ),
            ),
            (
                "s3://fleet-config-objects/config.json",
                object("fleet-config-objects", "config.json"),
            ),
            // An `s3://` location naming no object addresses nothing a read can resolve, so
            // it is not one of them — a bucket alone, and an authority Amazon S3 holds no
            // bucket under (an upper-case name, one carrying a port, one under the published
            // length floor, and the documentation's own placeholder, whose prefix is
            // reserved).
            (
                "s3://fleet-config-objects",
                ConfigurationSource::Elsewhere("s3://fleet-config-objects"),
            ),
            (
                "s3://fleet-config-objects/",
                ConfigurationSource::Elsewhere("s3://fleet-config-objects/"),
            ),
            (
                "s3://Fleet-Config-Objects/config.json",
                ConfigurationSource::Elsewhere("s3://Fleet-Config-Objects/config.json"),
            ),
            (
                "s3://fleet-config-objects:443/config.json",
                ConfigurationSource::Elsewhere("s3://fleet-config-objects:443/config.json"),
            ),
            (
                "s3://ab/config.json",
                ConfigurationSource::Elsewhere("s3://ab/config.json"),
            ),
            (
                "s3://amzn-s3-demo-bucket/my-config.json",
                ConfigurationSource::Elsewhere("s3://amzn-s3-demo-bucket/my-config.json"),
            ),
            (
                "secretsmanager://my-secret",
                ConfigurationSource::SecretsManagerSecret("my-secret"),
            ),
            (
                "secretsmanager://arn:aws:secretsmanager:eu-west-2:123456789012:secret:my-secret-AbCdEf",
                ConfigurationSource::SecretsManagerSecret(
                    "arn:aws:secretsmanager:eu-west-2:123456789012:secret:my-secret-AbCdEf",
                ),
            ),
            (
                "ssm-document://my-document",
                ConfigurationSource::SsmDocument("my-document"),
            ),
            (
                "codepipeline://my-pipeline",
                ConfigurationSource::Elsewhere("codepipeline://my-pipeline"),
            ),
            (
                "arn:aws:ssm:eu-west-2:123456789012:document/my-document",
                ConfigurationSource::SsmDocument(
                    "arn:aws:ssm:eu-west-2:123456789012:document/my-document",
                ),
            ),
        ];
        for (location_uri, expected) in rows {
            let actual = source_of(location_uri);
            assert_eq!(
                actual, *expected,
                "case {location_uri:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a reader that could not retrieve a configuration version from an external source
    /// states its own sentence ONCE — the version, the profile and the location — and follows
    /// it with the source's own answer only where the source said something beyond having no
    /// such version.
    ///
    /// The rows differ along what the source answered: nothing beyond the absence (the form a
    /// store with no reader here, and an object version the store does not hold, answer with),
    /// and each of the sentences a source states in its own words.
    #[test]
    fn a_reader_states_its_own_sentence_once() {
        let profile = "abc1234";
        let version = "7";
        let location = "secretsmanager://fleet-config";
        let opening =
            format!("Configuration version '{version}' of configuration profile '{profile}' ");
        let rows: &[(&str, SourceUnavailable, String)] = &[
            (
                "the source said nothing beyond having no such version",
                SourceUnavailable::unexplained(),
                format!("{opening}could not be retrieved from {location}."),
            ),
            (
                "the source named the resource it could not find",
                SourceUnavailable::because("Secrets Manager can't find it.".to_string()),
                format!(
                    "{opening}could not be retrieved from {location}: Secrets Manager can't \
                     find it."
                ),
            ),
            (
                "the source refused the read",
                SourceUnavailable::because("Access Denied".to_string()),
                format!("{opening}could not be retrieved from {location}: Access Denied"),
            ),
        ];
        for (case, unavailable, expected) in rows {
            let actual = unavailable.refusal_message(profile, version, location);
            assert_eq!(
                &actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            assert_eq!(
                actual.matches("could not be retrieved from").count(),
                1,
                "case {case:?}: the reader's own sentence must be stated once, got {actual:?}"
            );
        }
    }
}
