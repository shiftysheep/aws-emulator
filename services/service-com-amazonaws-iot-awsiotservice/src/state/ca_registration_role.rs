// SPDX-License-Identifier: CC0-1.0

//! Whether the ROLE a CA certificate's `registrationConfig` names is one AWS IoT could ever
//! assume FOR THAT CA, asked before the configuration lands on the record.
//!
//! A `registrationConfig` is what just-in-time provisioning runs under: "Information about
//! the registration configuration" (`RegisterCACertificate$registrationConfig`,
//! `UpdateCACertificate$registrationConfig`) carries the provisioning template and
//! `RegistrationConfig$roleArn`, "The ARN of the role"
//! (`smithy_query(query="shape",shape="RegistrationConfig")`) — the role AWS IoT TAKES ON to
//! provision a thing when a device presents a certificate signed by that CA. A role whose
//! trust policy does not let this service assume it for this CA is therefore a configuration
//! that could never provision anything, and AWS refuses it at configuration time rather than
//! at device-registration time.
//!
//! The assume this service would make is an assume FOR ONE RESOURCE — the CA certificate
//! whose registrations the role would be assumed for — so it carries that work's
//! confused-deputy keys ([`SOURCE_ARN_CONDITION_KEY`] naming the CA certificate and
//! [`SOURCE_ACCOUNT_CONDITION_KEY`] naming the account it belongs to) and a trust statement's
//! `Condition` is part of its grant: a role whose trust is narrowed to one CA is a role this
//! service cannot assume for another, and naming it on that other CA is refused. That is the
//! whole point of scoping a provisioning role by `aws:SourceArn`.
//!
//! The question is the tree's one reading of a role's trust relationship for one assume
//! (`service_common::iam_role::held_role_assume_is_unauthorized`), the same reading the rule
//! engine's action roles and a provisioning template's own role go through
//! ([`super::rule_action_role`], `ops::create_provisioning_template`). It is the HELD
//! reading: a role this account's IAM holds nothing under is no evidence about the role the
//! caller named — a provisioning role is routinely created out of band — so only a stored
//! trust document that itself withholds the assume is refused.

use crate::ops::types::RegistrationConfig;

/// The condition key naming the RESOURCE a cross-service assume is made for: the CA
/// certificate whose device registrations the role would be assumed to provision.
pub const SOURCE_ARN_CONDITION_KEY: &str = "aws:SourceArn";

/// The condition key naming the ACCOUNT that CA certificate belongs to.
pub const SOURCE_ACCOUNT_CONDITION_KEY: &str = "aws:SourceAccount";

/// How AWS IoT refuses a `registrationConfig` whose role it could not assume for this CA.
///
/// The fixed text opens by naming the role and closes by stating the two conditions that
/// make a role unusable here — it does not exist, or it cannot be assumed by AWS IoT — so
/// one sentence covers both, and the only variable part is the role ARN the request carried.
pub fn unassumable_registration_role_message(role_arn: &str) -> String {
    format!(
        "The role {role_arn} included in the RegistrationConfig does not exist or cannot be \
         assumed by AWS IoT."
    )
}

/// The condition keys the assume of a registration role FOR the CA certificate
/// `certificate_arn` carries.
///
/// A key the CA's own ARN does not state is left out rather than guessed at: a clause over a
/// key the assume carries no value for is a clause that cannot be shown to hold, which is the
/// fail-closed reading the shared evaluation takes of it.
#[must_use]
pub fn assume_context(certificate_arn: &str) -> Vec<(String, String)> {
    let mut context = vec![(
        SOURCE_ARN_CONDITION_KEY.to_string(),
        certificate_arn.to_string(),
    )];
    if let Some(account) = ::service_common::arn::parse(certificate_arn)
        .map(|arn| arn.account)
        .filter(|account| !account.is_empty())
    {
        context.push((
            SOURCE_ACCOUNT_CONDITION_KEY.to_string(),
            account.to_string(),
        ));
    }
    context
}

/// The sentence a write that would store `registration_config` on the CA certificate
/// `certificate_arn` is refused with, or `None` when the configuration names a role this
/// service could assume for that CA — including a configuration that names no role at all,
/// which asks for no assume.
///
/// Call it with NO store guard held: it asks IAM over the in-process callback.
pub async fn unassumable_registration_role_refusal(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    certificate_arn: &str,
    registration_config: Option<&RegistrationConfig>,
) -> Option<String> {
    let role_arn = registration_config?.role_arn.as_deref()?;
    ::service_common::iam_role::held_role_assume_is_unauthorized(
        ctx,
        region,
        role_arn,
        super::SERVICE_PRINCIPAL,
        &assume_context(certificate_arn),
    )
    .await
    .then(|| unassumable_registration_role_message(role_arn))
}

/// The ARN the CA certificate `ca_certificate` material is registered under in `region`,
/// before any record of it exists: the id is the certificate's own fingerprint
/// ([`super::certificate_id`]), so the resource an assume for it names is known from the
/// material alone.
///
/// `None` for material this service cannot read as a certificate, which the registration
/// itself refuses ([`super::ComAmazonawsIotAwsiotserviceState::register_ca_certificate`]).
#[must_use]
pub fn registered_ca_certificate_arn(region: &str, ca_certificate: &str) -> Option<String> {
    let certificate = super::read_certificate_material(ca_certificate)?;
    let der = ::x509_cert::der::Encode::to_der(&certificate).ok()?;
    Some(super::ca_certificate_arn(
        region,
        &super::certificate_id(&der),
    ))
}
