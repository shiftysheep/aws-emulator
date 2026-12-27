// SPDX-License-Identifier: CC0-1.0

//! The AWS Support Authorization row — the support permit an
//! `AWS::SupportAuthZ::SupportPermit` declares — carried in a file of its own so [`super`] stays
//! inside the line bound this project holds a file to.

use super::*;

/// What `Ref` returns for the support permit an `AWS::SupportAuthZ::SupportPermit` declares, and
/// what `Fn::GetAtt` reads off it.
///
/// "Ref returns the support permit ARN" (the type's primary identifier), and `Fn::GetAtt` reads
/// that same `Arn` beside the `PermitId` inside it. A permit is stored under the `Name` the
/// declaration states — `CreateSupportPermit` takes that name and no identifier of its own, and
/// `GetSupportPermit` addresses one "by its ARN or name" — so the whole identity is a function
/// of the declaration and both values are computed here, exactly as
/// [`crate::state::provisioner::supportauthz_support_permits`] reads them off that service's own
/// answer.
///
/// The `Status` the permit is in and the `CreatedAt` of that service's clock are NOT computed
/// here: each reaches the resource off AWS Support Authorization's own report of the permit the
/// create made.
pub(super) fn support_permit_return_values(
    name: &str,
    region: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let arn = ::emulator_server::emulator_arn(
        SUPPORTAUTHZ_ARN_NAMESPACE,
        region,
        &format!("{SUPPORTAUTHZ_SUPPORT_PERMIT_PATH}/{name}"),
    );
    attributes.insert(
        SUPPORTAUTHZ_SUPPORT_PERMIT_ARN_ATTRIBUTE.to_string(),
        arn.clone(),
    );
    attributes.insert(
        SUPPORTAUTHZ_SUPPORT_PERMIT_ID_ATTRIBUTE.to_string(),
        name.to_string(),
    );
    (arn, attributes)
}
