// SPDX-License-Identifier: CC0-1.0

//! The SOFTWARE PACKAGE CATALOG's records and sentences: a package, a version of one, the
//! ARNs they are addressed by and the wording each miss and each collision is stated in.
//!
//! Moved here from the state module root so that root stays within the project's file-length
//! limit; the code is unchanged.

use super::*;

/// The ARN of a software package:
/// `arn:aws:iot:<region>:<account>:package/<packageName>`.
///
/// `package/` is the resource type AWS IoT's Software Package Catalog ARNs use — it
/// is what an `iot:GetPackage` policy statement names and what
/// `CreatePackage$packageArn` / `GetPackage$packageArn` report (`PackageArn` is an
/// opaque string in the model, `smithy_query(query="shape",shape="PackageArn")`, so
/// the form comes from the service's documented ARN layout); the namespace and
/// account segments are the ones [`thing_arn`] documents.
pub fn package_arn(region: &str, package_name: &str) -> String {
    ::emulator_server::emulator_arn("iot", region, &format!("package/{package_name}"))
}

/// How this service states that a `packageName` names no software package.
///
/// AWS IoT's package catalog states a missing resource as "not found" and names the
/// resource the request asked for, so every reader of a package refuses one unknown
/// name in one wording.
pub fn missing_package_message(package_name: &str) -> String {
    format!("Package {package_name} not found")
}

/// How this service states that a `packageName` names no software package in a refusal of
/// the request as INVALID rather than as a miss of the resource it addressed.
///
/// An operation addressed INSIDE a package — a version of it — resolves the owning package
/// before it touches version state, and one whose model declares no not-found error can
/// state that unresolved parent only as its `ValidationException` (HTTP 400). That error
/// class is about the request's own members, so the sentence names the MEMBER the
/// unresolved name arrived in and then the name itself; the reader's not-found sentence
/// ([`missing_package_message`]) names the resource alone. Both are fixed text around the
/// `packageName` the request carried.
pub fn missing_package_validation_message(package_name: &str) -> String {
    format!("Package with packageName: {package_name} not found")
}

/// How this service states that a `(packageName, versionName)` pair names no package
/// version.
///
/// A version is identified by the pair, so the refusal names BOTH — the version and
/// the package that would hold it — in the catalog's own "not found" wording
/// ([`missing_package_message`]).
pub fn missing_package_version_message(package_name: &str, version_name: &str) -> String {
    format!("PackageVersion {version_name} for package {package_name} not found")
}

/// How this service refuses the delete of a software package the catalog still holds
/// versions of.
///
/// The package catalog deletes a package only once it holds no versions, and states that
/// precondition by naming the package the request asked for — SINGLE-QUOTED, the way this
/// family states a name it reports back — and the association that holds the delete up.
/// Nothing of the stored record is part of the sentence: how many versions exist is not
/// stated, because what the caller is told is that versions are associated with the
/// package, not how many.
pub fn undeletable_package_message(package_name: &str) -> String {
    format!(
        "Unable to delete package '{package_name}' as there are package versions associated \
         with it"
    )
}

/// How this service states that a `(packageName, versionName)` pair already names a
/// package version, so creating it again is refused.
///
/// The package catalog guards a create of a version against the record already stored
/// under that pair, and states the refusal as a failed conditional check that names the
/// request as a repeat: the package first, then the version, both taken from the
/// request. The model gives `ConflictException` ("The request conflicts with the
/// current state of the resource", HTTP 409) but no message text
/// (`smithy_query(query="shape",shape="ConflictException")`), so the sentence is the
/// service's own and the only variable parts are the two names.
pub fn duplicate_package_version_message(package_name: &str, version_name: &str) -> String {
    format!(
        "Conditional check failure: Received duplicate request for package {package_name} \
         version {version_name}"
    )
}

/// How many software packages this emulator keeps for the account.
///
/// AWS publishes a service quota on an account's packages; the exact figure is not in
/// the model, so this is the emulator's own ceiling on a store a caller can grow —
/// the same reason [`MAX_AUTHORIZERS`] exists — and `CreatePackage` past it refuses
/// with the modelled `ServiceQuotaExceededException` ("Service quota has been
/// exceeded", HTTP 402) rather than growing without bound.
pub const MAX_PACKAGES: usize = 500;

/// One software package in the package catalog, as this service persists it.
///
/// A package is a NAME plus the description of what it contains and which of its
/// versions is the default: the name is its identity — the model binds it as the
/// `@httpLabel` of `/packages/{packageName}` on every single-package operation — and
/// the rest is what `GetPackage` reports member for member, so a reader clones this
/// record and the writer and the reader cannot drift.
///
/// Its VERSIONS live on the record because a version is identified by the pair
/// `(packageName, versionName)`: there is no version without the package that holds it.
///
/// `description` and `default_version_name` stay `Option` because ABSENT is
/// distinguishable from a value: a package created without a summary has no
/// description, and a package with no version promoted yet has no default version
/// (`CreatePackage` names none at all — `UpdatePackage$defaultVersionName` is what
/// sets one).
#[derive(Debug, Clone)]
pub struct RegisteredPackage {
    /// The name the package was created under; also its key in the catalog.
    pub package_name: String,
    /// `arn:aws:iot:<region>:<account>:package/<packageName>`, minted on create.
    pub package_arn: String,
    /// "A summary of the package being created", when the create carried one.
    pub description: Option<String>,
    /// "The name of the default package version", once one is promoted. A create
    /// promotes none.
    pub default_version_name: Option<String>,
    /// "Metadata that can be used to manage the package", keyed by tag key —
    /// `TagMap` is a map, so the key is the identity and a `BTreeMap` keeps one
    /// stable order for every reader.
    pub tags: BTreeMap<String, String>,
    /// The `clientToken` the create carried, when it carried one.
    ///
    /// `CreatePackage$clientToken` is "A unique case-sensitive identifier that you
    /// can provide to ensure the idempotency of the request. Don't reuse this client
    /// token if a new idempotent request is required", so a repeat of the create that
    /// minted this record — same name, same token — is that one request arriving
    /// twice and answers from the record instead of conflicting with it.
    pub client_token: Option<String>,
    /// "The date that the package was created" (`PackageSummary$creationDate`).
    pub creation_date: SystemTime,
    /// "The date that the package was last updated"
    /// (`PackageSummary$lastModifiedDate`). A package nobody has updated was last
    /// modified when it was created.
    pub last_modified_date: SystemTime,
    /// Every version of this package that exists, keyed by `versionName`.
    ///
    /// The version name is the version's identity within its package — the model binds
    /// it as the second `@httpLabel` of `/packages/{packageName}/versions/{versionName}`
    /// on every single-version operation — so a `BTreeMap` keyed by name is the version
    /// set itself. `BTreeMap` (not `HashMap`) because `ListPackageVersions` is
    /// `@paginated` and a page boundary is only meaningful over a stable order.
    ///
    /// A caller grows this set, so it is bounded: [`MAX_PACKAGE_VERSIONS`] is the
    /// ceiling `CreatePackageVersion` refuses past.
    pub versions: BTreeMap<String, RegisteredPackageVersion>,
}

impl RegisteredPackage {
    /// Record a package created now: the name and ARN are its identity, the
    /// description and tags are what the create supplied, no version is default yet,
    /// and both dates are the instant of the create.
    pub fn new(
        package_name: String,
        package_arn: String,
        description: Option<String>,
        tags: BTreeMap<String, String>,
        client_token: Option<String>,
        created_at: SystemTime,
    ) -> Self {
        Self {
            package_name,
            package_arn,
            description,
            default_version_name: None,
            tags,
            client_token,
            creation_date: created_at,
            last_modified_date: created_at,
            versions: BTreeMap::new(),
        }
    }
}

/// The ARN of one version of a software package:
/// `arn:aws:iot:<region>:<account>:package/<packageName>/version/<versionName>`.
///
/// A package version's ARN extends its package's ARN with the `version/<versionName>`
/// segment, which is what an `iot:GetPackageVersion` policy statement names and what
/// `CreatePackageVersion$packageVersionArn` / `GetPackageVersion$packageVersionArn`
/// report (`PackageVersionArn` is an opaque string in the model,
/// `smithy_query(query="shape",shape="PackageVersionArn")`, so the form comes from the
/// service's documented ARN layout); the namespace and account segments are the ones
/// [`thing_arn`] documents.
pub fn package_version_arn(region: &str, package_name: &str, version_name: &str) -> String {
    ::emulator_server::emulator_arn(
        "iot",
        region,
        &format!("package/{package_name}/version/{version_name}"),
    )
}

/// How many versions of ONE software package this emulator keeps.
///
/// AWS publishes a service quota on the versions a package may hold; the exact figure
/// is not in the model, so this is the emulator's own ceiling on a set a caller can
/// grow — the same reason [`MAX_PACKAGES`] exists — and `CreatePackageVersion` past it
/// refuses with the modelled `ServiceQuotaExceededException` ("Service quota has been
/// exceeded", HTTP 402) rather than growing without bound.
pub const MAX_PACKAGE_VERSIONS: usize = 100;

/// The status a freshly created package version carries.
///
/// `PackageVersionStatus` is `DRAFT | PUBLISHED | DEPRECATED`
/// ([`crate::ops::types::PACKAGE_VERSION_STATUS_VALUES`]) and the lifecycle the status
/// documents is entered at `DRAFT`: `UpdatePackageVersion$action` (`PUBLISH` /
/// `DEPRECATE`) is what moves a version on from there, so a create records `DRAFT` and
/// nothing else does.
pub const NEW_PACKAGE_VERSION_STATUS: &str = "DRAFT";

/// The status an `UpdatePackageVersion$action` assigns a package version, or `None`
/// for a value that names no action.
///
/// `action` is "The status that the package version should be assigned"
/// (`smithy_query(query="doc",shape="UpdatePackageVersionRequest",member="action")`),
/// so each value of `PackageVersionAction`
/// ([`crate::ops::types::PACKAGE_VERSION_ACTION_VALUES`]) names one of the statuses in
/// [`crate::ops::types::PACKAGE_VERSION_STATUS_VALUES`]: publishing a version assigns
/// `PUBLISHED` and deprecating it assigns `DEPRECATED`. No action assigns
/// [`NEW_PACKAGE_VERSION_STATUS`] — a version enters the lifecycle there on create and
/// an action is what moves it on.
pub fn package_version_status_for_action(action: &str) -> Option<&'static str> {
    match action {
        "PUBLISH" => Some("PUBLISHED"),
        "DEPRECATE" => Some("DEPRECATED"),
        _ => None,
    }
}

/// The validation status an SBOM holds while the validation its association started is
/// still running.
///
/// `SbomValidationStatus` is `IN_PROGRESS | FAILED | SUCCEEDED`
/// ([`crate::ops::types::SBOM_VALIDATION_STATUS_VALUES`]) and
/// `AssociateSbomWithPackageVersionResponse$sbomValidationStatus` is "the status of the
/// INITIAL validation", so an association is answered here — the non-terminal status —
/// and the clock is what moves it on.
pub const SBOM_VALIDATION_IN_PROGRESS: &str = "IN_PROGRESS";

/// The validation status an SBOM holds once the validation its association started has
/// completed.
pub const SBOM_VALIDATION_SUCCEEDED: &str = "SUCCEEDED";

/// How long after `AssociateSbomWithPackageVersion` the validation it started completes.
///
/// The association is answered in a NON-TERMINAL status
/// ([`SBOM_VALIDATION_IN_PROGRESS`]), so the clock owes its move to
/// [`SBOM_VALIDATION_SUCCEEDED`]; the span is the emulator's own — the same reason
/// [`INDEX_BUILD_SPAN`] exists — chosen so a caller reading straight back still observes
/// the transient status, and the due instant is recorded rather than slept for.
pub const SBOM_VALIDATION_SPAN: Duration = Duration::from_secs(3);

/// One version of a software package, as this service persists it.
///
/// A version is the pair `(packageName, versionName)` — its identity, bound as the two
/// `@httpLabel`s of `/packages/{packageName}/versions/{versionName}` — plus the
/// artifact, attributes, recipe and description that describe what it contains and the
/// status it holds in the package version lifecycle. The rest is what
/// `GetPackageVersion` reports member for member, so a reader clones this record and
/// the writer and the reader cannot drift.
///
/// `sbom` and `sbom_validation_status` stay `Option` because a version created without
/// a software bill of materials HAS none: `AssociateSbomWithPackageVersion` is what
/// attaches one, so a create records neither.
#[derive(Debug, Clone)]
pub struct RegisteredPackageVersion {
    /// The name of the package this version belongs to.
    pub package_name: String,
    /// The name the version was created under; also its key in its package's version
    /// set.
    pub version_name: String,
    /// `arn:aws:iot:<region>:<account>:package/<packageName>/version/<versionName>`,
    /// minted on create.
    pub package_version_arn: String,
    /// "A summary of the package version being created", when the create carried one.
    pub description: Option<String>,
    /// "Metadata that can be used to define a package version's configuration", keyed
    /// by attribute key — `ResourceAttributes` is a map, so the key is the identity and
    /// a `BTreeMap` keeps one stable order for every reader.
    pub attributes: BTreeMap<String, String>,
    /// "The various build components created during the build process", when the create
    /// carried them.
    pub artifact: Option<PackageVersionArtifact>,
    /// "The inline job document associated with a software package version used for a
    /// quick job deployment", when the create carried one.
    pub recipe: Option<String>,
    /// "Metadata that can be used to manage the package version", keyed by tag key.
    pub tags: BTreeMap<String, String>,
    /// The `clientToken` the create carried, when it carried one.
    ///
    /// `CreatePackageVersion$clientToken` is "A unique case-sensitive identifier that
    /// you can provide to ensure the idempotency of the request", so a repeat of the
    /// create that minted this record — same package, same version, same token — is
    /// that one request arriving twice and answers from the record instead of
    /// conflicting with it.
    pub client_token: Option<String>,
    /// Where this version stands in the package version lifecycle: one of
    /// [`crate::ops::types::PACKAGE_VERSION_STATUS_VALUES`].
    pub status: String,
    /// "Error reason for a package version failure during creation or update" — absent
    /// on a version that did not fail.
    pub error_reason: Option<String>,
    /// "The software bill of materials for a software package version", once one is
    /// associated.
    pub sbom: Option<Sbom>,
    /// "The status of the validation for a new software bill of materials added to a
    /// software package version", once one is associated: one of
    /// [`crate::ops::types::SBOM_VALIDATION_STATUS_VALUES`].
    pub sbom_validation_status: Option<String>,
    /// When the validation the association was answered in the middle of completes —
    /// the transition the clock already owes, whether or not anybody calls. `None` once
    /// it has been materialised, and on a version carrying no SBOM at all.
    pub sbom_validation_due_at: Option<SystemTime>,
    /// The `clientToken` the association that attached [`Self::sbom`] carried, when it
    /// carried one.
    ///
    /// `AssociateSbomWithPackageVersion$clientToken` is "A unique case-sensitive
    /// identifier that you can provide to ensure the idempotency of the request", so an
    /// association repeating the token that attached this bill of materials is that one
    /// request arriving twice and answers from the record instead of conflicting with
    /// it.
    pub sbom_client_token: Option<String>,
    /// "The date when the package version was created"
    /// (`GetPackageVersion$creationDate`).
    pub creation_date: SystemTime,
    /// "The date when the package version was last updated"
    /// (`GetPackageVersion$lastModifiedDate`). A version nobody has updated was last
    /// modified when it was created.
    pub last_modified_date: SystemTime,
}

impl RegisteredPackageVersion {
    /// Record a package version created now: the package name, version name and ARN are
    /// its identity, the description, attributes, artifact, recipe and tags are what the
    /// create supplied, it enters the lifecycle at [`NEW_PACKAGE_VERSION_STATUS`] with
    /// no failure and no bill of materials, and both dates are the instant of the
    /// create.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        package_name: String,
        version_name: String,
        package_version_arn: String,
        description: Option<String>,
        attributes: BTreeMap<String, String>,
        artifact: Option<PackageVersionArtifact>,
        recipe: Option<String>,
        tags: BTreeMap<String, String>,
        client_token: Option<String>,
        created_at: SystemTime,
    ) -> Self {
        Self {
            package_name,
            version_name,
            package_version_arn,
            description,
            attributes,
            artifact,
            recipe,
            tags,
            client_token,
            status: NEW_PACKAGE_VERSION_STATUS.to_string(),
            error_reason: None,
            sbom: None,
            sbom_validation_status: None,
            sbom_validation_due_at: None,
            sbom_client_token: None,
            creation_date: created_at,
            last_modified_date: created_at,
        }
    }

    /// Whether this version already carries `sbom`: whether the bill of materials it
    /// holds names the same object as the one offered.
    ///
    /// `Sbom` is one optional `s3Location`, and an `S3Location` is the `bucket`, `key`
    /// and bucket `version` that name an object
    /// (`smithy_query(query="shape",shape="Sbom,S3Location")`), so those three members
    /// are what one bill of materials being the same as another amounts to.
    pub fn carries_sbom(&self, sbom: &Sbom) -> bool {
        let Some(held) = self.sbom.as_ref() else {
            return false;
        };
        match (held.s3_location.as_ref(), sbom.s3_location.as_ref()) {
            (None, None) => true,
            (Some(held), Some(offered)) => {
                held.bucket == offered.bucket
                    && held.key == offered.key
                    && held.version == offered.version
            }
            _ => false,
        }
    }

    /// Attach `sbom` to this version at `now`, with the validation the association
    /// starts due [`SBOM_VALIDATION_SPAN`] later.
    ///
    /// The association is the version's own change, so its `lastModifiedDate` moves to
    /// the instant of the call while its creation date stays where the create put it.
    /// The validation enters at [`SBOM_VALIDATION_IN_PROGRESS`] — the status the
    /// association reports — and [`Self::settle_sbom_validation`] is what moves it on.
    /// A bill of materials the version was already holding is REPLACED, validation and
    /// all: the version carries one at a time, and this call is what says which.
    pub fn associate_sbom(&mut self, sbom: Sbom, client_token: Option<String>, now: SystemTime) {
        self.sbom = Some(sbom);
        self.sbom_validation_status = Some(SBOM_VALIDATION_IN_PROGRESS.to_string());
        self.sbom_validation_due_at = Some(now + SBOM_VALIDATION_SPAN);
        self.sbom_client_token = client_token;
        self.last_modified_date = now;
    }

    /// Materialise the SBOM validation completion the clock already owes at `now`, and
    /// answer whether anything changed.
    ///
    /// The association was answered [`SBOM_VALIDATION_IN_PROGRESS`] with the
    /// validation's completion due at a recorded instant, so by `now` the validation has
    /// finished whether or not anybody called, and a reader states that. The version's
    /// own contents did not change with it, so the record's `lastModifiedDate` stays
    /// where the association put it.
    pub fn settle_sbom_validation(&mut self, now: SystemTime) -> bool {
        if self.sbom_validation_due_at.is_none_or(|due| now < due) {
            return false;
        }
        self.sbom_validation_status = Some(SBOM_VALIDATION_SUCCEEDED.to_string());
        self.sbom_validation_due_at = None;
        true
    }
}
