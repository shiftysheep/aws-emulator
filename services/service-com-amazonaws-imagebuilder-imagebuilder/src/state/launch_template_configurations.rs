// SPDX-License-Identifier: CC0-1.0

//! The Amazon EC2 launch templates a distribution configuration points at: which account one
//! applies to, whether the template it names exists, and how a configuration naming a template
//! that does not is refused.
//!
//! `Distribution.launchTemplateConfigurations` is "a group of launchTemplateConfiguration
//! settings that apply to image distribution for specified accounts", and one entry of it
//! "identifies an Amazon EC2 launch template to use for a specific account"
//! (`smithy_query(query="shape",shape="LaunchTemplateConfiguration")`). Two things follow from
//! that, and both are read here:
//!
//! * `accountId` is "the account ID that this configuration applies to" — an optional member
//!   the service RESOLVES, since every launch template version an image distribution creates is
//!   created in some account: a request that names none applies the configuration to the
//!   calling account, so the stored entry carries that account and every later read reports it
//!   ([`with_launch_template_accounts`]);
//! * `launchTemplateId` "identifies the Amazon EC2 launch template to use", which is a resource
//!   of Amazon EC2 rather than of this service, so the id is resolved against EC2 before
//!   anything is stored ([`launch_template_resolved`]): an id EC2 reports no launch template
//!   for names no template to distribute through, and the configuration is refused with nothing
//!   written ([`missing_launch_template`]).
//!
//! EC2 is reached the way any emulated service reaches another: the AWS SDK driven over the
//! in-process operation callback ([`super::ec2_client`], this crate's one client for EC2's
//! resources), so this crate names no other service crate and nothing leaves the process.
//! Nothing is cached: a template created a moment ago resolves at once, and one that was
//! deleted stops resolving at once.
//!
//! What grounds a refusal is what EC2 ANSWERED. The outcomes are different claims
//! ([`LaunchTemplateLookup`]):
//!
//! * EC2 reported the template, so the configuration has a template to distribute through;
//! * EC2 reported that the id names no launch template of this account
//!   ([`LAUNCH_TEMPLATE_ID_REFUSAL_PREFIX`]) — a fact about the value the request carried, so
//!   the call is refused and nothing is stored;
//! * nothing answered the lookup at all — this emulator was assembled with no EC2 to ask, the
//!   target Region is no Region label to address one in, or the configuration applies to
//!   ANOTHER account, whose templates this account cannot read — so nothing about the template
//!   is established and the call proceeds rather than refusing a value no answer placed.

use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

use crate::ops::types::Distribution;

/// The wire error code a launch template id naming no launch template is refused under: Amazon
/// EC2's own, which is what a client reads off this refusal.
///
/// Image Builder resolves the template in EC2 on the caller's behalf, so what a caller is told
/// about an id EC2 could not resolve is EC2's own class rather than one of this service's
/// modelled shapes — a code this service's model does not declare, answered through
/// [`crate::scaffolded::Scaffolded::unmodeled`] the way every other recorded-only class of this
/// service is ([`super::TAGGING_NOT_FOUND_CODE`]).
pub const LAUNCH_TEMPLATE_NOT_FOUND_CODE: &str = "InvalidLaunchTemplateId.NotFound";

/// The HTTP status that refusal carries: the request named a launch template that is not there,
/// so it is a client error.
pub const LAUNCH_TEMPLATE_NOT_FOUND_STATUS: u16 = 400;

/// The prefix of every EC2 error code that says a value names no launch template of the
/// account: `InvalidLaunchTemplateId.NotFound` for a well-formed id no template carries, and
/// `InvalidLaunchTemplateId.Malformed` for a value EC2 cannot read as a launch template id at
/// all. Both say the same thing about a configuration's template.
const LAUNCH_TEMPLATE_ID_REFUSAL_PREFIX: &str = "InvalidLaunchTemplateId.";

/// Why a configuration naming a launch template that does not exist is refused.
///
/// The sentence is the one Amazon EC2 words for the ONE launch template id it was asked about,
/// and its only variable part is that id, which is the one the request named. The modelled
/// member admits `^lt-[a-z0-9-_]{17}$` only, so the value the sentence repeats back has already
/// been bounded by the validating walk.
#[must_use]
pub fn missing_launch_template_message(launch_template_id: &str) -> String {
    format!("The specified launch template, with template ID {launch_template_id}, does not exist.")
}

/// What a lookup of a launch template a configuration named established.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchTemplateLookup {
    /// EC2 reported the launch template the id names.
    Held,
    /// EC2 answered that the id names no launch template of this account.
    Absent,
    /// Nothing established whether the template exists: no EC2 answered the lookup.
    Unestablished,
}

/// What the launch template `launch_template_id` names, asked of Amazon EC2 at the endpoint of
/// `region`.
///
/// A launch template is a resource of ONE Region, so the question is put to the Region the
/// configuration applies in rather than to the one the request was signed for.
pub async fn launch_template_resolved(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    launch_template_id: &str,
) -> LaunchTemplateLookup {
    // No Region label, so no endpoint to ask EC2 at: the same answer an unreachable EC2 gives,
    // which grounds no refusal.
    let Some(client) = super::ec2_client(ctx, region) else {
        return LaunchTemplateLookup::Unestablished;
    };
    let answer = client
        .describe_launch_templates()
        .launch_template_ids(launch_template_id)
        .send()
        .await;
    let error = match answer {
        // "Describes one or more launch templates": EC2 reports one template per id it
        // resolved, so an answer carrying the template is the template existing, and one
        // carrying none says the same thing the refusal below does.
        Ok(output) => {
            return if output.launch_templates().is_empty() {
                LaunchTemplateLookup::Absent
            } else {
                LaunchTemplateLookup::Held
            }
        }
        Err(error) => error,
    };
    let code = error
        .as_service_error()
        .and_then(ProvideErrorMetadata::code)
        .unwrap_or_default();
    if code.starts_with(LAUNCH_TEMPLATE_ID_REFUSAL_PREFIX) {
        return LaunchTemplateLookup::Absent;
    }
    // At `warn`: a deployment where this hop fails is one where this resolution does not run at
    // all, which is worth seeing, and it IS why a launch template was not resolved. The
    // caller's own value is rendered in its escaped `Debug` form, so an identifier carrying a
    // newline cannot forge a log line.
    ::tracing::warn!(
        launch_template_id = ?launch_template_id,
        error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
        "a launch template configuration could not be resolved against the emulator's EC2"
    );
    LaunchTemplateLookup::Unestablished
}

/// How many launch template reads ONE call spends resolving the configurations it carries.
///
/// `distributions` carries no maximum of its own, so the number of launch template
/// configurations a request can name is the request's to choose — and the work one call spends
/// on cross-service reads is held to a constant whatever it chooses, exactly as the Parameter
/// Store outputs of the same request are ([`super::refused_ssm_parameter_outputs`]). One
/// template is read once however many configurations name it, and a template past the bound is
/// not read at all: nothing about it is established, so nothing is refused for it.
const MAX_RESOLVED_LAUNCH_TEMPLATES: usize = 64;

/// The launch template id of `distributions` that Amazon EC2 resolves no launch template for,
/// or `None` when every configuration names a template EC2 reported.
///
/// The entries are read in the order the request wrote them, and the configurations of one
/// entry in the order it wrote them, so the refusal names the FIRST template a request would
/// fail on. A create and an update read their lists through this one reading, so one wording
/// rule and one refusal class are applied on every path — and both read it BEFORE anything is
/// written, so a refused request leaves the store exactly as it was.
pub async fn missing_launch_template(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    distributions: &[Distribution],
) -> Option<String> {
    // What each template this call has already asked about turned out to be, keyed by the
    // Region it was asked for in: one read per template per Region, and the bound on how many
    // reads one call makes ([`MAX_RESOLVED_LAUNCH_TEMPLATES`]).
    let mut answered: ::std::collections::BTreeMap<(&str, &str), LaunchTemplateLookup> =
        ::std::collections::BTreeMap::new();
    for distribution in distributions {
        let configurations = distribution
            .launch_template_configurations
            .as_deref()
            .unwrap_or_default();
        for configuration in configurations {
            // "Identifies an Amazon EC2 launch template to use for a specific account": a
            // configuration applying to ANOTHER account names a template this emulator's own
            // account cannot read, so nothing about it is established and nothing is refused.
            // A configuration naming no account applies to the calling account
            // ([`with_launch_template_accounts`]).
            if configuration
                .account_id
                .as_deref()
                .is_some_and(|account| account != ::engine::EMULATOR_ACCOUNT_ID)
            {
                continue;
            }
            let region = distribution.region.as_str();
            let key = (region, configuration.launch_template_id.as_str());
            let held = match answered.get(&key) {
                Some(held) => *held,
                None if answered.len() >= MAX_RESOLVED_LAUNCH_TEMPLATES => {
                    LaunchTemplateLookup::Unestablished
                }
                None => {
                    let held = launch_template_resolved(ctx, region, key.1).await;
                    answered.insert(key, held);
                    held
                }
            };
            if held == LaunchTemplateLookup::Absent {
                return Some(configuration.launch_template_id.clone());
            }
        }
    }
    None
}

/// `distributions` with every launch template configuration's `accountId` resolved: the account
/// the request named, else the calling account.
///
/// "The account ID that this configuration applies to" is what the stored configuration applies
/// to, and an image distribution creates its launch template version in some account whether or
/// not the request spelled one out — so the member is resolved ONCE, where a create and an
/// update write their lists, and every later read of the configuration reports the account it
/// applies to rather than nothing.
#[must_use]
pub fn with_launch_template_accounts(mut distributions: Vec<Distribution>) -> Vec<Distribution> {
    for distribution in &mut distributions {
        let Some(configurations) = distribution.launch_template_configurations.as_mut() else {
            continue;
        };
        for configuration in configurations {
            if configuration
                .account_id
                .as_deref()
                .is_none_or(str::is_empty)
            {
                configuration.account_id = Some(::engine::EMULATOR_ACCOUNT_ID.to_string());
            }
        }
    }
    distributions
}

#[cfg(test)]
mod tests {
    //! The account a configuration applies to and the sentence an absent template is refused
    //! in. The wire behaviour — that the distribution create and update resolve the id against
    //! the emulator's own EC2 — is asserted through the router in
    //! `tests/all/launch_template_configurations.rs`.

    use super::*;
    use crate::ops::types::LaunchTemplateConfiguration;

    /// One row of the account table below: the case, the configurations as (id, the account the
    /// request names) and the account each one applies to once the list is stored.
    type Row<'row> = (
        &'row str,
        &'row [(&'row str, Option<&'row str>)],
        &'row [Option<String>],
    );

    /// One distribution entry for `region`, carrying one launch template configuration per
    /// `(id, account)` pair.
    fn entry(region: &str, configurations: &[(&str, Option<&str>)]) -> Distribution {
        Distribution {
            region: region.to_owned(),
            launch_template_configurations: Some(
                configurations
                    .iter()
                    .map(|(id, account)| LaunchTemplateConfiguration {
                        launch_template_id: (*id).to_owned(),
                        account_id: account.map(str::to_owned),
                        ..LaunchTemplateConfiguration::default()
                    })
                    .collect(),
            ),
            ..Distribution::default()
        }
    }

    /// The accounts the launch template configurations of `distributions` apply to, in order.
    fn accounts(distributions: &[Distribution]) -> Vec<Option<String>> {
        distributions
            .iter()
            .flat_map(|distribution| {
                distribution
                    .launch_template_configurations
                    .as_deref()
                    .unwrap_or_default()
                    .iter()
                    .map(|configuration| configuration.account_id.clone())
            })
            .collect()
    }

    /// RULE: a stored launch template configuration applies to the account the request named,
    /// and to the calling account when the request named none.
    #[test]
    fn a_configuration_without_an_account_applies_to_the_calling_account() {
        let caller = ::engine::EMULATOR_ACCOUNT_ID.to_string();
        // (case, the entries, the account each configuration applies to)
        let rows: &[Row<'_>] = &[
            (
                "a configuration naming no account",
                &[("lt-0123456789abcdef0", None)],
                &[Some(caller.clone())],
            ),
            (
                "a configuration naming the calling account",
                &[("lt-0123456789abcdef0", Some("000000000000"))],
                &[Some("000000000000".to_owned())],
            ),
            (
                "a configuration naming another account",
                &[("lt-0123456789abcdef0", Some("123456789012"))],
                &[Some("123456789012".to_owned())],
            ),
            (
                "a configuration naming an empty account",
                &[("lt-0123456789abcdef0", Some(""))],
                &[Some(caller.clone())],
            ),
            (
                "several configurations, only some of them naming an account",
                &[
                    ("lt-0123456789abcdef0", None),
                    ("lt-00000000000000001", Some("123456789012")),
                    ("lt-00000000000000002", None),
                ],
                &[
                    Some(caller.clone()),
                    Some("123456789012".to_owned()),
                    Some(caller.clone()),
                ],
            ),
        ];
        for (case, configurations, expected) in rows {
            let resolved =
                with_launch_template_accounts(vec![entry("us-west-2", configurations)]);
            let actual = accounts(&resolved);
            assert_eq!(
                actual,
                expected.to_vec(),
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
        // An entry carrying no launch template configurations at all is left exactly as it was.
        let untouched = with_launch_template_accounts(vec![Distribution {
            region: "us-west-2".to_owned(),
            ..Distribution::default()
        }]);
        assert!(
            untouched[0].launch_template_configurations.is_none(),
            "case \"an entry with no launch template configurations\": expected the member to \
             stay absent, got {:?}",
            untouched[0].launch_template_configurations
        );
    }

    /// RULE: the refusal names the launch template id the request carried, in the sentence EC2
    /// words for the one id it was asked about.
    #[test]
    fn the_absent_launch_template_sentence_names_the_id() {
        // (case, the id, the sentence)
        let rows: &[(&str, &str)] = &[
            ("lt-0123456789abcdef0", "The specified launch template, with template ID lt-0123456789abcdef0, does not exist."),
            ("lt-00000000000000001", "The specified launch template, with template ID lt-00000000000000001, does not exist."),
        ];
        for (id, expected) in rows {
            let actual = missing_launch_template_message(id);
            assert_eq!(
                actual, *expected,
                "case {id:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
