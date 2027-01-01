// SPDX-License-Identifier: CC0-1.0

//! The IAM ROLES a request hands to this service, which the authorization gate decides
//! `iam:PassRole` on beside the action the request named.
//!
//! "To pass a role (and its permissions) to an AWS service, a user must have permissions to
//! pass the role to the service" (IAM, *Granting a user permissions to pass a role to an AWS
//! service*): an EC2 request that gives an instance an IAM INSTANCE PROFILE gives it the role
//! that profile carries, so the caller has to hold `iam:PassRole` on THAT role — the canonical
//! guardrail between "may launch instances" and "may act as any role of the account".
//!
//! Which requests pass a role is a fact of the PARAMETERS rather than of the operation: an
//! instance profile is spelled on a launch, on a Spot launch specification, on a launch
//! template's data and on the two calls that attach one to a running instance, always as the
//! `Name` or the `Arn` of an `IamInstanceProfileSpecification`
//! (`smithy_query(query="shape",shape="IamInstanceProfileSpecification")`). So the reading here
//! is keyed on that member pair wherever the parameter list spells it
//! ([`INSTANCE_PROFILE_NAME_MEMBER`], [`INSTANCE_PROFILE_ARN_MEMBER`]) and not on a catalog of
//! operations.
//!
//! WHICH role a profile carries is the identity service's own record — "an instance profile
//! can contain only one role" (`AddRoleToInstanceProfile`) — read through that service's own
//! reader of a profile, the way the gate beside this one reads the documents in force on the
//! caller, so this service keeps no second copy of it. A profile this account's IAM records
//! hold nothing for passes no role this gate can name, and the request is then decided on the
//! action it named alone: the refusal for a profile that does not exist is the one the
//! operation's own parameter reading answers ([`crate::state::unheld_iam_instance_profile`]).

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;

use super::request_parameters::{path_spelling_member, request_parameters, MAX_PARAMETERS_READ};

/// The member naming an instance profile BY NAME, whichever shape of the request carries the
/// specification (`IamInstanceProfileSpecification$Name`).
const INSTANCE_PROFILE_NAME_MEMBER: &str = "IamInstanceProfile.Name";

/// The same for the ARN spelling of one (`IamInstanceProfileSpecification$Arn`), whose last
/// segment is the profile's name.
const INSTANCE_PROFILE_ARN_MEMBER: &str = "IamInstanceProfile.Arn";

/// The ARNs of the roles `request` hands to this service, in the order its parameters name the
/// profiles carrying them and with each role named once.
///
/// Empty for a request that passes no role: one that names no instance profile, and one whose
/// profile this account's IAM records hold nothing for or hold without a role.
#[must_use]
pub fn passed_role_arns<Eng: Send + Sync + 'static>(
    engine: &Eng,
    request: &RtRequest,
) -> Vec<String> {
    let mut arns: Vec<String> = Vec::new();
    for name in passed_profile_names(request) {
        let Some(role) = profile_role_arn(engine, &name) else {
            continue;
        };
        if !arns.contains(&role) {
            arns.push(role);
        }
    }
    arns
}

/// The NAMES of the instance profiles `request` names, read off the parameter list: the value
/// of a `Name` spelling, and the last segment of an `Arn` one.
fn passed_profile_names(request: &RtRequest) -> Vec<String> {
    let mut named: Vec<String> = Vec::new();
    for (parameter, value) in request_parameters(request, MAX_PARAMETERS_READ) {
        let spelled_by_name =
            path_spelling_member(&parameter, INSTANCE_PROFILE_NAME_MEMBER).is_some();
        let spelled_by_arn =
            path_spelling_member(&parameter, INSTANCE_PROFILE_ARN_MEMBER).is_some();
        if !spelled_by_name && !spelled_by_arn {
            continue;
        }
        let name = match spelled_by_arn {
            true => ::service_common::iam_role::instance_profile_name(&value).unwrap_or_default(),
            false => value.as_ref(),
        };
        if !name.is_empty() && !named.iter().any(|held| held == name) {
            named.push(name.to_string());
        }
    }
    named
}

/// The ARN of the role the instance profile `name` carries, as this account's IAM records hold
/// it — `None` for a profile those records hold nothing for, and for one holding no role.
fn profile_role_arn<Eng: Send + Sync + 'static>(engine: &Eng, name: &str) -> Option<String> {
    let iam = iam_store::service_state(engine)?;
    let held = iam
        .lock()
        .instance_profile_report(&iam_store::name_key(name))?;
    held.roles.first().map(|role| role.arn.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A request carrying `parameters` as the `application/x-www-form-urlencoded` body an
    /// ec2Query client posts.
    fn posted(parameters: &[(&str, &str)]) -> RtRequest {
        let body: String = ::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(parameters.iter().copied())
            .finish();
        let mut request = RtRequest::new(::aws_smithy_types::body::SdkBody::from(body));
        request
            .set_uri("https://ec2.us-west-2.amazonaws.com/")
            .expect("a well-formed URI");
        request
    }

    /// One row of the table below: the case, the parameters posted, and the profile names they
    /// pass.
    type ProfileRow = (
        &'static str,
        &'static [(&'static str, &'static str)],
        &'static [&'static str],
    );

    /// RULE: the profiles a request passes are the ones its parameter list names, whichever
    /// member of whichever shape spells them and whichever of the two spellings it took.
    ///
    /// The rows span what the rule generalises over: the member the specification sits on (a
    /// launch's own, a Spot launch specification's, a launch template's data, the attach
    /// calls'), the spelling (name, ARN, an ARN carrying a path), the parameter's ASCII case,
    /// the same profile named twice, and a request naming none.
    #[test]
    fn the_profiles_passed_are_the_ones_the_parameters_name() {
        // (case, the parameters posted, the profile names they pass)
        let rows: &[ProfileRow] = &[
            (
                "a launch naming the profile by name",
                &[("ImageId", "ami-0123456789abcdef0"), ("IamInstanceProfile.Name", "runner")],
                &["runner"],
            ),
            (
                "a launch naming it by ARN",
                &[(
                    "IamInstanceProfile.Arn",
                    "arn:aws:iam::000000000000:instance-profile/runner",
                )],
                &["runner"],
            ),
            (
                "an ARN carrying a path, whose last segment is the name",
                &[(
                    "IamInstanceProfile.Arn",
                    "arn:aws:iam::000000000000:instance-profile/team/runner",
                )],
                &["runner"],
            ),
            (
                "a Spot launch specification naming one",
                &[("LaunchSpecification.IamInstanceProfile.Name", "spotter")],
                &["spotter"],
            ),
            (
                "a launch template's data naming one",
                &[("LaunchTemplateData.IamInstanceProfile.Name", "templated")],
                &["templated"],
            ),
            (
                "the attach call's own member, in another ASCII case",
                &[("iaminstanceprofile.name", "attached")],
                &["attached"],
            ),
            (
                "the same profile named on two members",
                &[
                    ("IamInstanceProfile.Name", "runner"),
                    ("NetworkInterface.1.IamInstanceProfile.Name", "runner"),
                ],
                &["runner"],
            ),
            (
                "a request naming no profile at all",
                &[("ImageId", "ami-0123456789abcdef0"), ("MinCount", "1")],
                &[],
            ),
            (
                "an empty value, which names no profile",
                &[("IamInstanceProfile.Name", "")],
                &[],
            ),
        ];
        for (case, parameters, expected) in rows {
            let named = passed_profile_names(&posted(parameters));
            let expected: Vec<String> = expected.iter().map(|name| (*name).to_string()).collect();
            assert_eq!(
                named, expected,
                "case {case:?}: expected {expected:?}, got {named:?}"
            );
        }
    }
}
