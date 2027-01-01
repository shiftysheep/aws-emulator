// SPDX-License-Identifier: CC0-1.0

//! What `Ref` returns for one of the three AWS License Manager types and what `Fn::GetAtt` reads
//! off it — one concern of [`super`], carried here so that family's rows live together and that
//! file stays inside the line bound this project holds a file to.
//!
//! Each type's `Ref` returns the ARN that service minted for the resource, and `Fn::GetAtt`
//! reads that same ARN back under the member the create answers it in — a
//! `LicenseConfigurationArn`, a `LicenseArn` or a `GrantArn`. All three are that service's own:
//! none of `CreateLicenseConfiguration`, `CreateLicense` and `CreateGrant` takes an identifier,
//! and each answers the ARN and the identifier it drew — so the values here are STAND-INS of
//! those forms, which the deployment re-points at what the create really answered
//! ([`crate::state::provisioner::license_manager`]).
//!
//! The VERSION a license and a grant publish is read-only and that service's alone — it is the
//! version it holds the record at, which only a create or a new version of the record decides —
//! so it carries the EMPTY stand-in a declaration has before anything is created, which the
//! create's own answer fills in.

use super::*;

use crate::state::provisioner::license_manager::{self, Resource};

/// What `Ref` returns for a resource of one of the three types, and what `Fn::GetAtt` reads off
/// it.
///
/// `attributes` is the map the caller is building for the resource, so a row here adds to the
/// one map every row of the table adds to.
pub(super) fn license_manager_return_values(
    resource_type: &str,
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let Some(resource) = license_manager::resource_of(resource_type) else {
        return (name.to_string(), attributes);
    };
    let identifier = derived_digits(
        resource_type,
        name,
        license_manager::LICENSE_MANAGER_ID_DIGITS,
        Alphabet::Lower,
    );
    let (identity_member, identity) = match resource {
        Resource::LicenseConfiguration => (
            "LicenseConfigurationArn",
            license_manager::license_configuration_arn(region, &identifier),
        ),
        Resource::License => (
            "LicenseArn",
            license_manager::license_manager_license_arn(&identifier),
        ),
        Resource::Grant => (
            "GrantArn",
            license_manager::license_manager_grant_arn(&identifier),
        ),
    };
    for published in license_manager::published_attributes(resource) {
        let value = if *published == identity_member {
            identity.clone()
        } else {
            // The version that service holds the record at is not a value a naming rule could
            // compute, so it stands empty until the create answers one.
            String::new()
        };
        attributes.insert((*published).to_string(), value);
    }
    (identity, attributes)
}
