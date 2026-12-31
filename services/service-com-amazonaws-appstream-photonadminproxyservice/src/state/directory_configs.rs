// SPDX-License-Identifier: CC0-1.0

//! The Directory Config objects fleets and image builders are joined to Microsoft Active
//! Directory domains through: the record `CreateDirectoryConfig` writes,
//! `UpdateDirectoryConfig` changes in place, `DescribeDirectoryConfigs` renders back and
//! `DeleteDirectoryConfig` removes.
//!
//! A directory config has no ARN and no identifier of its own: every call that names one
//! takes its `DirectoryName` — "the fully qualified name of the directory (for example,
//! corp.example.com)" — so the store is keyed by that name and a second create of it is a
//! name already taken. Everything about the record lives here, so a create, an update and a
//! read can never disagree about any of it.
//!
//! A fleet or an image builder joins a domain by naming the directory in its
//! `DomainJoinInfo`, which is what makes a directory config IN USE: removing one a streaming
//! resource still joins through would leave that resource unable to join the domain, so such
//! a delete is refused ([`super::ComAmazonawsAppstreamPhotonadminproxyserviceState::directory_config_is_in_use`]).

use crate::ops::types::{
    CertificateBasedAuthProperties, DirectoryConfig, ReportedServiceAccountCredentials,
    ServiceAccountCredentials,
};

/// The words AWS's refusal sentences use for a Directory Config object, the `<kind>` slot of
/// [`super::resource_not_found_message`] and [`super::resource_already_exists_message`].
pub const DIRECTORY_CONFIG_KIND: &str = "directory config";

/// How many directory configs one `DescribeDirectoryConfigs` page carries.
///
/// The model declares `MaxResults` and `NextToken` on that read but publishes no page limit,
/// so this ceiling is the emulator's own; what matters on the wire is that a caller who
/// follows `NextToken` sees every directory config exactly once, in a stable order.
pub const DIRECTORY_CONFIG_PAGE_SIZE: usize = 25;

/// AWS's `ResourceInUseException` sentence for a directory config a fleet or an image builder
/// still joins its domain through: it states that the object is in use and names it, and names
/// nothing that holds it — the same form this service refuses an app block still in use with
/// ([`super::app_block_in_use_message`]). The only variable part is the directory name the
/// request asked for.
pub fn directory_config_in_use_message(directory_name: &str) -> String {
    format!("The {DIRECTORY_CONFIG_KIND} {directory_name} is currently in use.")
}

/// AWS's `ResourceNotFoundException` sentence for a directory name the account holds no
/// Directory Config object under: `Directory config with directory name <directory name> was
/// not found.`
///
/// A Directory Config object is addressed by its directory name alone — it carries no ARN and
/// no account-scoped identifier — so the sentence AWS words for this resource kind names the
/// member the request supplied the name in and nothing else: no account id, and the
/// "was not found" verb rather than the "does not exist" of the account-shaped template
/// ([`super::resource_not_found_message`]) the ARN-bearing resources of this service use. The
/// only variable part is the directory name the request asked about, taken verbatim from the
/// call.
pub fn directory_config_not_found_message(directory_name: &str) -> String {
    format!("Directory config with directory name {directory_name} was not found.")
}

/// A persisted AppStream Directory Config object: the directory a streaming resource joins,
/// the organizational units computer accounts are created in, and the credentials used to
/// join.
#[derive(Clone)]
pub struct DirectoryConfigRecord {
    pub directory_name: String,
    /// "The distinguished names of the organizational units for computer accounts", as the
    /// request supplied them — a create takes the member as required, so a stored record
    /// always carries the list, possibly empty.
    pub organizational_unit_distinguished_names: Vec<String>,
    pub service_account_credentials: Option<ServiceAccountCredentials>,
    pub certificate_based_auth_properties: Option<CertificateBasedAuthProperties>,
    pub created_time: ::aws_smithy_types::DateTime,
}

/// `Debug` is written out rather than derived so that the service account's PASSWORD is not in
/// it: the modelled `AccountPassword` is `@sensitive`, and a derived `Debug` would carry it
/// into anything that formats this record or the store that holds it. The account NAME is
/// reported, so a record is still recognisable.
impl ::std::fmt::Debug for DirectoryConfigRecord {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("DirectoryConfigRecord")
            .field("directory_name", &self.directory_name)
            .field(
                "organizational_unit_distinguished_names",
                &self.organizational_unit_distinguished_names,
            )
            .field(
                "service_account_name",
                &self
                    .service_account_credentials
                    .as_ref()
                    .map(|credentials| &credentials.account_name),
            )
            .field(
                "certificate_based_auth_properties",
                &self.certificate_based_auth_properties,
            )
            .field("created_time", &self.created_time)
            .finish()
    }
}

impl DirectoryConfigRecord {
    /// Render the stored record as the modelled `DirectoryConfig` every reader returns.
    ///
    /// The service account travels as the account NAME alone: the password a write states is
    /// a credential this service is GIVEN, and no read of the object hands it back — the
    /// member is absent from the answer rather than present and empty or masked
    /// ([`crate::ops::types::ReportedServiceAccountCredentials`]).
    pub fn to_directory_config(&self) -> DirectoryConfig {
        DirectoryConfig {
            directory_name: self.directory_name.clone(),
            organizational_unit_distinguished_names: Some(
                self.organizational_unit_distinguished_names.clone(),
            ),
            service_account_credentials: self
                .service_account_credentials
                .as_ref()
                .map(ReportedServiceAccountCredentials::of),
            created_time: Some(self.created_time),
            certificate_based_auth_properties: self.certificate_based_auth_properties.clone(),
        }
    }
}

impl super::ComAmazonawsAppstreamPhotonadminproxyserviceState {
    /// Whether any fleet or image builder still joins its domain through the named directory.
    ///
    /// A predicate, not a list: the in-use refusal states that the object is in use without
    /// naming what holds it, so nothing needs the names materialised.
    pub fn directory_config_is_in_use(&self, directory_name: &str) -> bool {
        let joins = |info: Option<&crate::ops::types::DomainJoinInfo>| {
            info.and_then(|info| info.directory_name.as_deref()) == Some(directory_name)
        };
        self.fleets
            .values()
            .any(|fleet| joins(fleet.domain_join_info.as_ref()))
            || self
                .image_builders
                .values()
                .any(|builder| joins(builder.domain_join_info.as_ref()))
    }
}
