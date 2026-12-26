// SPDX-License-Identifier: CC0-1.0

//! What has to be in place before an experiment run can deliver anything.
//!
//! An experiment definition names the configuration profile it experiments on and the
//! environment its experiments run in, and a run of it splits the traffic of that
//! environment between the treatments of ONE flag of that configuration. So the
//! configuration has to be deployed into that environment for a run to reach any client at
//! all: a run started over a configuration profile nothing ever deployed there — including
//! one deployed only into a SIBLING environment of the same application — would report
//! treatments being delivered to an audience no client of that environment belongs to.
//!
//! The precondition lives here, beside the gate that asks whether the environment will take
//! a deployment right now ([`super::deployment_admission`]), because both are read by every
//! call that starts or moves a run.

use super::{Application, ExperimentDefinition};

/// Why an experiment run of `definition` cannot be delivered, or `None` when the
/// configuration the definition experiments on is deployed into the environment it is
/// scoped to.
///
/// Whether that configuration HAS been deployed there is the question — not which of its
/// deployments is in force: an environment that took a deployment of the profile has the
/// configuration the experiment varies, whatever has happened to that deployment since
/// ([`super::Environment::latest_deployment_of`]). An environment the application no longer
/// holds has taken none, so a definition scoped to it cannot deliver either.
///
/// The sentence is AppConfig's own for this rule, and it is a BAD REQUEST rather than a
/// conflict: no work has to finish for this start to be served — a deployment the caller has
/// yet to make does — so there is nothing for a retry of the same request to wait for. Its
/// one variable part is the ENVIRONMENT the definition targets; the configuration-profile
/// slot of the sentence is the fixed token AppConfig words it with, which names no profile.
pub fn undelivered_configuration(
    application: &Application,
    definition: &ExperimentDefinition,
) -> Option<String> {
    let deployed = application
        .environments
        .get(&definition.environment_id)
        .and_then(|environment| {
            environment.latest_deployment_of(&definition.configuration_profile_id)
        })
        .is_some();
    (!deployed).then(|| {
        format!(
            "There must be an existing deployment for configuration profile null in environment \
             {} in order to create an experiment run.",
            definition.environment_id
        )
    })
}
