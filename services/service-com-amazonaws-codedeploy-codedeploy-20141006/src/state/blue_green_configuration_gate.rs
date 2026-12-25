// SPDX-License-Identifier: CC0-1.0

//! The BLUE/GREEN CONFIGURATION a deployment group carries: the one place
//! `blueGreenDeploymentConfiguration` is asked whether the compute platform the
//! group belongs to has a replacement environment for it to configure — and the
//! precondition it does NOT carry, which is its own deployment style.
//!
//! `blueGreenDeploymentConfiguration` is "information about blue/green deployment
//! options for a deployment group"
//! (`smithy_query(query="shape",shape="BlueGreenDeploymentConfiguration")`) and
//! every option it holds reads as an option of a BLUE/GREEN deployment: when newly
//! provisioned instances start receiving traffic (`deploymentReadyOption`), how the
//! replacement environment is provisioned (`greenFleetProvisioningOption`), and what
//! becomes of the original environment once the deployment succeeds
//! (`terminateBlueInstancesOnDeploymentSuccess`). Whether a group runs blue/green
//! deployments is what the OTHER member says — `deploymentStyle`, over
//! `DeploymentType` (IN_PLACE | BLUE_GREEN) and `DeploymentOption`
//! (WITH_TRAFFIC_CONTROL | WITHOUT_TRAFFIC_CONTROL) — so the two members can plainly
//! disagree, and it is tempting to read that disagreement as a request CodeDeploy
//! would refuse with the modelled
//! `InvalidBlueGreenDeploymentConfigurationException` it holds for a blue/green
//! configuration "provided in an invalid format".
//!
//! MEASURED BEHAVIOUR SAYS OTHERWISE, for every option but one. A
//! `CreateDeploymentGroup` is served, and the group created, when it carries a
//! blue/green configuration beside a deployment type of IN_PLACE, beside a
//! deployment option of WITHOUT_TRAFFIC_CONTROL, and when a blue/green group carries
//! no such configuration at all: the configuration is stored as given and read back
//! as given, and the deployment style decides which of those options a deployment of
//! the group acts on. The ONE option the style is judged against is what becomes of
//! the original environment, which only the blue/green type has — the section on the
//! deployment below. What a group's style IS still judged against is its compute
//! platform and its own pair ([`super::deployment_style_gate`]), and its load
//! balancer against what that style requires ([`super::load_balancer_gate`]).
//!
//! # The precondition the configuration DOES carry: its compute platform
//!
//! Every option the struct holds configures a FLEET OF INSTANCES — the original
//! environment's instances are terminated or kept alive, the replacement
//! environment's are discovered or provisioned, and traffic is routed to them once
//! they are ready. A compute platform that has no such fleet to configure therefore
//! has nothing the struct can describe, and `blueGreenDeploymentConfiguration` is
//! scoped BY COMPUTE PLATFORM rather than by deployment style: on the Lambda
//! platform, whose deployments shift an alias's traffic between two function
//! versions, a deployment group that carries the struct AT ALL is refused —
//! `InvalidBlueGreenDeploymentConfigurationException` (HTTP 400),
//! [`LAMBDA_BLUE_GREEN_CONFIGURATION_UNSUPPORTED`] — under every deployment style,
//! including the blue/green, traffic-controlled pair a Lambda group may otherwise
//! run. The instance platforms keep it: a Server group stores and reads it back
//! whatever its style, and an Amazon ECS group's replacement task set is exactly
//! what the options describe.
//!
//! # The precondition the configuration carries about the GROUP: its Auto Scaling group
//!
//! `greenFleetProvisioningOption` says how the replacement environment's instances
//! come about: DISCOVER_EXISTING "uses instances that already exist or will be
//! created manually", while COPY_AUTO_SCALING_GROUP "uses settings from a specified
//! Auto Scaling group to define and create instances in a new Auto Scaling group"
//! (`smithy_query(query="shape",shape="GreenFleetProvisioningAction")`). The
//! settings are copied FROM a group, so the deployment group has to name exactly one
//! Auto Scaling group for them to be copied from — none leaves nothing to copy and
//! several leave no one group to copy — and a configuration asking for the copy
//! while the group names anything else is refused with
//! [`COPY_AUTO_SCALING_GROUP_NEEDS_ONE_GROUP`], ahead of what the configuration says
//! about rerouting, because a replacement environment that cannot be provisioned at
//! all is not one whose readiness means anything.
//!
//! # The precondition the configuration carries about ITSELF: its ready option
//!
//! A configuration that IS carried has to say when the replacement environment
//! starts taking traffic: `deploymentReadyOption` is "information about the action
//! to take when newly provisioned instances are ready to receive traffic"
//! (`smithy_query(query="shape",shape="BlueGreenDeploymentConfiguration")`), and
//! without it the configuration describes a blue/green deployment that could never
//! be rerouted. Such a configuration is refused with the same modelled
//! `InvalidBlueGreenDeploymentConfigurationException` (HTTP 400),
//! [`DEPLOYMENT_READY_OPTION_REQUIRED`] — the member is absent, so the refusal is
//! earned whatever deployment style the group runs by, exactly as the platform scope
//! above is. The platform verdict comes FIRST: a group that may not carry the struct
//! at all is refused for that rather than for what the struct is missing.
//!
//! And the option it states has to be one that can happen. `waitTimeInMinutes` is
//! "the number of minutes to wait before the status of a blue/green deployment is
//! changed to Stopped if rerouting is not started manually", and it "applies only to
//! the STOP_DEPLOYMENT option for actionOnTimeout"
//! (`smithy_query(query="shape",shape="DeploymentReadyOption")`): an option that
//! stops the deployment after NO wait would stop it the instant it was ready to
//! reroute, leaving nobody any time to start that rerouting, so a STOP_DEPLOYMENT
//! action with a wait of zero minutes — the member's modelled default, so an
//! unstated wait is a wait of none — is refused with
//! [`STOP_DEPLOYMENT_NEEDS_A_WAIT`].
//!
//! # The precondition the configuration carries about the DEPLOYMENT it configures
//!
//! The one option the deployment's TYPE decides about is what becomes of the
//! original environment: `terminateBlueInstancesOnDeploymentSuccess` is "information
//! about whether to terminate instances in the original fleet during a blue/green
//! deployment"
//! (`smithy_query(query="shape",shape="BlueGreenDeploymentConfiguration")`), and a
//! deployment that replaces the original environment with a new one always ends by
//! either terminating those instances or keeping them alive. So a group whose
//! `deploymentStyle.deploymentType` is BLUE_GREEN, carrying a configuration that
//! states no such behaviour, describes a blue/green deployment with no end: it is
//! refused with the same modelled `InvalidBlueGreenDeploymentConfigurationException`
//! (HTTP 400), [`TERMINATE_BLUE_INSTANCES_REQUIRED`]
//! ([`blue_green_termination_refusal`]). A group running an in-place deployment acts
//! on no such behaviour — it has one environment, which it deploys to in place — so
//! it keeps a configuration stating none, exactly as it keeps the rest of the struct
//! whatever its style.
//!
//! Judged by [`blue_green_configuration_refusal`] and
//! [`blue_green_termination_refusal`] from every operation that WRITES a
//! deployment group, BEFORE anything is stored and BEFORE the load balancer that
//! group's style requires ([`super::load_balancer_gate`]) — the configuration the
//! call carries is judged for itself, whatever the group's load balancing looks
//! like — so no group of a platform without a fleet ever holds the struct, no
//! stored group holds one that states no ready option, no blue/green group holds
//! one that says nothing about the original environment, and no read of this
//! service's state can report any of them.
//!
//! The behaviour this module records is pinned, over the wire, by
//! `tests/all/blue_green_configuration_precondition.rs`, so a later change cannot
//! reintroduce a refusal CodeDeploy does not give.

use crate::ops::types::{BlueGreenDeploymentConfiguration, DeploymentStyle};

use super::appspec::COMPUTE_PLATFORM_LAMBDA;
use super::DEPLOYMENT_TYPE_BLUE_GREEN;

/// `InvalidBlueGreenDeploymentConfigurationException` (HTTP 400): the sentence a
/// deployment group on the Lambda compute platform that carries a
/// `blueGreenDeploymentConfiguration` is refused with.
///
/// Entirely fixed text: it names the PLATFORM CLASS and the member the request may
/// not carry, so neither the group, the application, the style nor any other name,
/// id or value of the request stands in it.
pub const LAMBDA_BLUE_GREEN_CONFIGURATION_UNSUPPORTED: &str =
    "For Lambda deployment group, blueGreenDeploymentConfiguration can not be specified";

/// `InvalidBlueGreenDeploymentConfigurationException` (HTTP 400): the sentence a
/// blue/green configuration that states no `deploymentReadyOption` is refused with.
///
/// Entirely fixed text: it names the member the configuration is missing and the
/// kind of deployment it configures, so nothing of the request stands in it.
pub const DEPLOYMENT_READY_OPTION_REQUIRED: &str =
    "Deployment ready option cannot be null for blue green deployment";

/// `InvalidBlueGreenDeploymentConfigurationException` (HTTP 400): the sentence a
/// ready option that stops the deployment after no wait at all is refused with.
///
/// Entirely fixed text: it names the action and the wait that cannot stand
/// together, and that wait is the only value the rule is about, so nothing of the
/// request stands in it.
pub const STOP_DEPLOYMENT_NEEDS_A_WAIT: &str =
    "Deployment ready action cannot be set to STOP_DEPLOYMENT when timeout is set to 0 minutes.";

/// `InvalidBlueGreenDeploymentConfigurationException` (HTTP 400): the sentence a
/// configuration that has the replacement environment COPIED from an Auto Scaling
/// group, while the deployment group names no such group, is refused with.
///
/// Recorded behaviour, and entirely fixed text: it names the provisioning option
/// and how many Auto Scaling groups it needs, so no name, id or value of the request
/// stands in it.
pub const COPY_AUTO_SCALING_GROUP_NEEDS_ONE_GROUP: &str =
    "Exactly one AutoScaling group must be specified when selecting the \
     COPY_AUTO_SCALING_GROUP green fleet provisioning option.";

/// `InvalidBlueGreenDeploymentConfigurationException` (HTTP 400): the sentence a
/// blue/green deployment group whose configuration says nothing about what becomes
/// of the original environment's instances is refused with.
///
/// Recorded behaviour, and entirely fixed text: it names the behaviour the
/// configuration is missing and the kind of deployment that acts on it, so no name,
/// id or value of the request stands in it.
pub const TERMINATE_BLUE_INSTANCES_REQUIRED: &str =
    "Terminate blue instances on deployment success behaviour cannot be set to null for Blue \
     Green deployments";

/// The `DeploymentReadyAction` value that STOPS a deployment whose rerouting was
/// not started manually in time
/// (`smithy_query(query="shape",shape="DeploymentReadyAction")`:
/// CONTINUE_DEPLOYMENT | STOP_DEPLOYMENT).
const STOP_DEPLOYMENT: &str = "STOP_DEPLOYMENT";

/// The `GreenFleetProvisioningAction` value that provisions the replacement
/// environment by COPYING the deployment group's Auto Scaling group
/// (`smithy_query(query="shape",shape="GreenFleetProvisioningAction")`:
/// DISCOVER_EXISTING | COPY_AUTO_SCALING_GROUP).
const COPY_AUTO_SCALING_GROUP: &str = "COPY_AUTO_SCALING_GROUP";

/// How many Auto Scaling groups the copying provisioning option needs: the group it
/// copies, and no second one to choose between.
const GROUPS_COPY_PROVISIONING_NEEDS: usize = 1;

/// The refusal a deployment group that carries this configuration earns, or `None`
/// when its compute platform has a fleet the configuration's options describe and
/// the configuration says, in a way that can happen, when that fleet starts taking
/// traffic.
///
/// `compute_platform` is the platform of the application the group belongs to,
/// `blue_green_deployment_configuration` the configuration the group would CARRY and
/// `auto_scaling_groups` the Auto Scaling groups it would deploy to.
/// Neither verdict consults the group's deployment style: the platform scope is the
/// platform's, so a Lambda group is refused under every style and an instance
/// platform keeps the struct under every style, and a configuration stating no
/// ready option states none under every style.
///
/// Call it from every operation that writes a deployment group, BEFORE anything is
/// stored.
#[must_use]
pub fn blue_green_configuration_refusal(
    compute_platform: &str,
    blue_green_deployment_configuration: Option<&BlueGreenDeploymentConfiguration>,
    auto_scaling_groups: &[String],
) -> Option<&'static str> {
    let configuration = blue_green_deployment_configuration?;
    if compute_platform == COMPUTE_PLATFORM_LAMBDA {
        return Some(LAMBDA_BLUE_GREEN_CONFIGURATION_UNSUPPORTED);
    }
    // The replacement environment is COPIED from an Auto Scaling group, so the
    // group it is copied from has to be there to copy: judged ahead of what the
    // configuration says about rerouting, because a configuration naming nothing
    // to provision from describes no replacement environment at all.
    if configuration
        .green_fleet_provisioning_option
        .as_ref()
        .and_then(|option| option.action.as_deref())
        .map(str::trim)
        == Some(COPY_AUTO_SCALING_GROUP)
        && named_groups(auto_scaling_groups) != GROUPS_COPY_PROVISIONING_NEEDS
    {
        return Some(COPY_AUTO_SCALING_GROUP_NEEDS_ONE_GROUP);
    }
    let Some(ready) = configuration.deployment_ready_option.as_ref() else {
        return Some(DEPLOYMENT_READY_OPTION_REQUIRED);
    };
    if ready.action_on_timeout.as_deref() == Some(STOP_DEPLOYMENT)
        && ready.wait_time_in_minutes <= 0
    {
        return Some(STOP_DEPLOYMENT_NEEDS_A_WAIT);
    }
    None
}

/// The refusal a deployment group that carries this configuration earns for saying
/// nothing about what becomes of the ORIGINAL environment's instances, or `None`
/// when it says so — or when the group runs no deployment that ends in a decision
/// about them.
///
/// `deployment_style` is the style the group would HAVE (materialised by
/// [`super::effective_deployment_style`], so the server-side default decides for a
/// request that named neither member) and `blue_green_deployment_configuration` the
/// configuration the call WRITES: a call that writes none leaves the group's
/// configuration where it was and is judged for nothing, exactly as
/// [`blue_green_configuration_refusal`] reads it.
///
/// Read off the `deploymentType` alone — "whether to run an in-place deployment or a
/// blue/green deployment" — because the behaviour is what the REPLACEMENT of one
/// environment by another ends with, and an in-place deployment replaces no
/// environment whatever its traffic option.
#[must_use]
pub fn blue_green_termination_refusal(
    deployment_style: Option<&DeploymentStyle>,
    blue_green_deployment_configuration: Option<&BlueGreenDeploymentConfiguration>,
) -> Option<&'static str> {
    let configuration = blue_green_deployment_configuration?;
    if !replaces_the_original_environment(deployment_style) {
        return None;
    }
    configuration
        .terminate_blue_instances_on_deployment_success
        .is_none()
        .then_some(TERMINATE_BLUE_INSTANCES_REQUIRED)
}

/// Whether a group of this style runs the deployment that REPLACES its original
/// environment with a new one, which is the `DeploymentType` member's question
/// (`smithy_query(query="shape",shape="DeploymentType")`: IN_PLACE | BLUE_GREEN).
fn replaces_the_original_environment(deployment_style: Option<&DeploymentStyle>) -> bool {
    deployment_style
        .and_then(|style| style.deployment_type.as_deref())
        .map(str::trim)
        == Some(DEPLOYMENT_TYPE_BLUE_GREEN)
}

/// How many Auto Scaling groups `named` actually names: each distinct name the
/// request stated, with the surrounding space a request may have sent trimmed off
/// and a blank entry naming nothing.
fn named_groups(named: &[String]) -> usize {
    let mut distinct: ::std::collections::BTreeSet<&str> = ::std::collections::BTreeSet::new();
    for name in named {
        let name = name.trim();
        if !name.is_empty() {
            distinct.insert(name);
        }
    }
    distinct.len()
}

#[cfg(test)]
mod tests {
    use super::{
        blue_green_configuration_refusal, blue_green_termination_refusal,
        COPY_AUTO_SCALING_GROUP_NEEDS_ONE_GROUP, DEPLOYMENT_READY_OPTION_REQUIRED,
        LAMBDA_BLUE_GREEN_CONFIGURATION_UNSUPPORTED, STOP_DEPLOYMENT_NEEDS_A_WAIT,
        TERMINATE_BLUE_INSTANCES_REQUIRED,
    };
    use crate::ops::types::{
        BlueGreenDeploymentConfiguration, BlueInstanceTerminationOption, DeploymentReadyOption,
        DeploymentStyle, GreenFleetProvisioningOption,
    };

    /// A configuration naming what becomes of the original environment and nothing
    /// else — so it states no ready option.
    fn terminating() -> BlueGreenDeploymentConfiguration {
        BlueGreenDeploymentConfiguration {
            terminate_blue_instances_on_deployment_success: Some(BlueInstanceTerminationOption {
                action: Some("TERMINATE".to_string()),
                termination_wait_time_in_minutes: 5,
            }),
            ..empty()
        }
    }

    /// A configuration naming when the replacement environment takes traffic and how
    /// it is provisioned.
    fn provisioning() -> BlueGreenDeploymentConfiguration {
        BlueGreenDeploymentConfiguration {
            deployment_ready_option: Some(ready_option()),
            green_fleet_provisioning_option: Some(GreenFleetProvisioningOption {
                action: Some("DISCOVER_EXISTING".to_string()),
            }),
            ..empty()
        }
    }

    /// A configuration stating every option the struct holds.
    fn complete() -> BlueGreenDeploymentConfiguration {
        BlueGreenDeploymentConfiguration {
            deployment_ready_option: Some(ready_option()),
            ..terminating()
        }
    }

    /// When the replacement environment starts taking traffic.
    fn ready_option() -> DeploymentReadyOption {
        DeploymentReadyOption {
            action_on_timeout: Some("CONTINUE_DEPLOYMENT".to_string()),
            wait_time_in_minutes: 0,
        }
    }

    /// A configuration whose ready option takes `action` after `minutes` of
    /// waiting.
    fn ready_after(action: &str, minutes: i32) -> BlueGreenDeploymentConfiguration {
        BlueGreenDeploymentConfiguration {
            deployment_ready_option: Some(DeploymentReadyOption {
                action_on_timeout: Some(action.to_string()),
                wait_time_in_minutes: minutes,
            }),
            ..empty()
        }
    }

    /// The struct with none of its three options filled in: present, all the same.
    fn empty() -> BlueGreenDeploymentConfiguration {
        BlueGreenDeploymentConfiguration::default()
    }

    /// RULE: `blueGreenDeploymentConfiguration` is scoped by COMPUTE PLATFORM — the
    /// Lambda platform has no fleet its options can describe, so a Lambda group
    /// carrying the struct is refused however much of it is filled in — and a
    /// configuration an instance platform DOES keep has to state a
    /// `deploymentReadyOption` that can happen: present, and not one that stops the
    /// deployment after no wait at all.
    ///
    /// The platforms are `ComputePlatform`'s own values
    /// (`smithy_query(query="shape",shape="ComputePlatform")`: Server | Lambda |
    /// ECS) and the configurations each group of members
    /// `BlueGreenDeploymentConfiguration` declares
    /// (`terminateBlueInstancesOnDeploymentSuccess`, `deploymentReadyOption`,
    /// `greenFleetProvisioningOption`), plus the complete struct, the all-empty one
    /// and no struct at all.
    #[test]
    fn only_a_platform_with_a_fleet_may_carry_a_blue_green_configuration() {
        // (case, compute platform, the configuration the group would carry, the
        // sentence it is refused with)
        let rows: Vec<(
            &str,
            &str,
            Option<BlueGreenDeploymentConfiguration>,
            Option<&str>,
        )> = vec![
            (
                "a Lambda group carrying the termination option",
                "Lambda",
                Some(terminating()),
                Some(LAMBDA_BLUE_GREEN_CONFIGURATION_UNSUPPORTED),
            ),
            (
                "a Lambda group carrying the provisioning options",
                "Lambda",
                Some(provisioning()),
                Some(LAMBDA_BLUE_GREEN_CONFIGURATION_UNSUPPORTED),
            ),
            (
                // The platform is answered first, so a Lambda group is refused
                // for the member rather than for what the member is missing.
                "a Lambda group carrying an all-empty configuration",
                "Lambda",
                Some(empty()),
                Some(LAMBDA_BLUE_GREEN_CONFIGURATION_UNSUPPORTED),
            ),
            ("a Lambda group carrying none", "Lambda", None, None),
            (
                "a Server group carrying the termination option alone",
                "Server",
                Some(terminating()),
                Some(DEPLOYMENT_READY_OPTION_REQUIRED),
            ),
            (
                "a Server group carrying an all-empty configuration",
                "Server",
                Some(empty()),
                Some(DEPLOYMENT_READY_OPTION_REQUIRED),
            ),
            (
                "a Server group carrying the provisioning options",
                "Server",
                Some(provisioning()),
                None,
            ),
            (
                "a Server group carrying every option",
                "Server",
                Some(complete()),
                None,
            ),
            ("a Server group carrying none", "Server", None, None),
            (
                "an ECS group carrying the termination option alone",
                "ECS",
                Some(terminating()),
                Some(DEPLOYMENT_READY_OPTION_REQUIRED),
            ),
            (
                "an ECS group carrying the provisioning options",
                "ECS",
                Some(provisioning()),
                None,
            ),
            (
                "an ECS group carrying every option",
                "ECS",
                Some(complete()),
                None,
            ),
            ("an ECS group carrying none", "ECS", None, None),
            (
                "a ready option stopping the deployment after no wait",
                "Server",
                Some(ready_after("STOP_DEPLOYMENT", 0)),
                Some(STOP_DEPLOYMENT_NEEDS_A_WAIT),
            ),
            (
                "a ready option stopping the deployment after a negative wait",
                "Server",
                Some(ready_after("STOP_DEPLOYMENT", -5)),
                Some(STOP_DEPLOYMENT_NEEDS_A_WAIT),
            ),
            (
                "a ready option stopping the deployment after one minute",
                "Server",
                Some(ready_after("STOP_DEPLOYMENT", 1)),
                None,
            ),
            (
                "a ready option stopping the deployment after two days",
                "ECS",
                Some(ready_after("STOP_DEPLOYMENT", 2_880)),
                None,
            ),
            (
                // The wait bounds the STOP_DEPLOYMENT action alone, so
                // continuing after no wait is what rerouting straight away IS.
                "a ready option continuing the deployment after no wait",
                "Server",
                Some(ready_after("CONTINUE_DEPLOYMENT", 0)),
                None,
            ),
            (
                "a Lambda group carrying a ready option that could not happen",
                "Lambda",
                Some(ready_after("STOP_DEPLOYMENT", 0)),
                Some(LAMBDA_BLUE_GREEN_CONFIGURATION_UNSUPPORTED),
            ),
        ];

        for (case, compute_platform, configuration, expected) in rows {
            // Every row of this table names no Auto Scaling group: what the
            // provisioning option needs from that list is its own table below.
            let answered =
                blue_green_configuration_refusal(compute_platform, configuration.as_ref(), &[]);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }

    /// A configuration that provisions the replacement environment with `action`,
    /// stating a ready option that can happen so only the provisioning option is
    /// under test.
    fn provisioned_by(action: &str) -> BlueGreenDeploymentConfiguration {
        BlueGreenDeploymentConfiguration {
            deployment_ready_option: Some(ready_option()),
            green_fleet_provisioning_option: Some(GreenFleetProvisioningOption {
                action: Some(action.to_string()),
            }),
            ..empty()
        }
    }

    /// `named` as the stored list of Auto Scaling group names.
    fn groups(named: &[&str]) -> Vec<String> {
        named.iter().map(|name| (*name).to_string()).collect()
    }

    /// One row of the provisioning table: the case, the provisioning action the
    /// configuration asks for, the group's Auto Scaling groups, and the sentence it
    /// is refused with.
    type ProvisioningRow = (
        &'static str,
        Option<&'static str>,
        Vec<String>,
        Option<&'static str>,
    );

    /// RULE: a replacement environment COPIED from an Auto Scaling group needs
    /// exactly one group to copy from, so a configuration asking for that
    /// provisioning option beside anything else — no group, or more than one — is
    /// refused, while every other provisioning option is indifferent to the list.
    ///
    /// Rows differ along the provisioning option
    /// (`smithy_query(query="shape",shape="GreenFleetProvisioningAction")`:
    /// DISCOVER_EXISTING | COPY_AUTO_SCALING_GROUP, and none stated) and along what
    /// the group's `autoScalingGroups` names: none, one, one stated twice, a blank
    /// entry, and two.
    #[test]
    fn a_copied_replacement_environment_needs_exactly_one_auto_scaling_group() {
        // (case, the provisioning action, the group's Auto Scaling groups, the
        // sentence it is refused with)
        let rows: Vec<ProvisioningRow> = vec![
            (
                "a copy with no Auto Scaling group",
                Some("COPY_AUTO_SCALING_GROUP"),
                groups(&[]),
                Some(COPY_AUTO_SCALING_GROUP_NEEDS_ONE_GROUP),
            ),
            (
                "a copy with a blank entry for its only group",
                Some("COPY_AUTO_SCALING_GROUP"),
                groups(&["   "]),
                Some(COPY_AUTO_SCALING_GROUP_NEEDS_ONE_GROUP),
            ),
            (
                "a copy with two Auto Scaling groups",
                Some("COPY_AUTO_SCALING_GROUP"),
                groups(&["asg-web", "asg-api"]),
                Some(COPY_AUTO_SCALING_GROUP_NEEDS_ONE_GROUP),
            ),
            (
                "a copy with one Auto Scaling group",
                Some("COPY_AUTO_SCALING_GROUP"),
                groups(&["asg-web"]),
                None,
            ),
            (
                // One group stated twice is one group to copy from.
                "a copy naming one group twice, padded",
                Some("COPY_AUTO_SCALING_GROUP"),
                groups(&["asg-web", " asg-web "]),
                None,
            ),
            (
                "discovering existing instances with no group",
                Some("DISCOVER_EXISTING"),
                groups(&[]),
                None,
            ),
            (
                "discovering existing instances with two groups",
                Some("DISCOVER_EXISTING"),
                groups(&["asg-web", "asg-api"]),
                None,
            ),
            (
                "a configuration stating no provisioning option, with no group",
                None,
                groups(&[]),
                None,
            ),
        ];

        for (case, action, named, expected) in rows {
            let configuration = match action {
                Some(action) => provisioned_by(action),
                None => complete(),
            };
            let answered =
                blue_green_configuration_refusal("Server", Some(&configuration), &named);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }

    /// The style a request's two members materialise to, which is what the
    /// termination gate judges.
    fn style(
        deployment_type: Option<&str>,
        deployment_option: Option<&str>,
    ) -> Option<DeploymentStyle> {
        crate::state::effective_deployment_style(Some(DeploymentStyle {
            deployment_type: deployment_type.map(str::to_string),
            deployment_option: deployment_option.map(str::to_string),
        }))
    }

    /// One row of the termination table: the case, the style the group would have,
    /// the configuration the call writes, and the sentence it is refused with.
    type TerminationRow = (
        &'static str,
        Option<DeploymentStyle>,
        Option<BlueGreenDeploymentConfiguration>,
        Option<&'static str>,
    );

    /// RULE: a group running a BLUE_GREEN deployment, where the call writes a
    /// blue/green configuration, has a configuration that says what becomes of the
    /// original environment's instances — so one that states no
    /// `terminateBlueInstancesOnDeploymentSuccess` is refused, while a group running
    /// an in-place deployment keeps a configuration stating none.
    ///
    /// Rows differ along the deployment type
    /// (`smithy_query(query="shape",shape="DeploymentType")`: IN_PLACE | BLUE_GREEN,
    /// the half-stated form the server-side default completes, and no style at all),
    /// along the traffic option (`DeploymentOption`: WITH_TRAFFIC_CONTROL |
    /// WITHOUT_TRAFFIC_CONTROL), and along which of the configuration's options are
    /// filled in (`BlueGreenDeploymentConfiguration`'s three members, the complete
    /// struct, the all-empty one, and no configuration at all).
    #[test]
    fn a_blue_green_group_says_what_becomes_of_its_original_instances() {
        // (case, the style the group would have, the configuration the call writes,
        // the sentence it is refused with)
        let rows: Vec<TerminationRow> = vec![
            (
                "a blue/green group whose configuration states only the ready option",
                style(Some("BLUE_GREEN"), Some("WITH_TRAFFIC_CONTROL")),
                Some(ready_after("CONTINUE_DEPLOYMENT", 0)),
                Some(TERMINATE_BLUE_INSTANCES_REQUIRED),
            ),
            (
                "a blue/green group whose configuration states the provisioning options",
                style(Some("BLUE_GREEN"), Some("WITH_TRAFFIC_CONTROL")),
                Some(provisioning()),
                Some(TERMINATE_BLUE_INSTANCES_REQUIRED),
            ),
            (
                "a blue/green group carrying an all-empty configuration",
                style(Some("BLUE_GREEN"), Some("WITH_TRAFFIC_CONTROL")),
                Some(empty()),
                Some(TERMINATE_BLUE_INSTANCES_REQUIRED),
            ),
            (
                // The option the pair states is not what the behaviour belongs to:
                // the TYPE is.
                "a blue/green group routing no traffic behind a load balancer",
                style(Some("BLUE_GREEN"), Some("WITHOUT_TRAFFIC_CONTROL")),
                Some(provisioning()),
                Some(TERMINATE_BLUE_INSTANCES_REQUIRED),
            ),
            (
                "a blue/green group stating only its type",
                style(Some("BLUE_GREEN"), None),
                Some(provisioning()),
                Some(TERMINATE_BLUE_INSTANCES_REQUIRED),
            ),
            (
                "a blue/green group whose configuration states the termination option",
                style(Some("BLUE_GREEN"), Some("WITH_TRAFFIC_CONTROL")),
                Some(terminating()),
                None,
            ),
            (
                "a blue/green group whose configuration states every option",
                style(Some("BLUE_GREEN"), Some("WITH_TRAFFIC_CONTROL")),
                Some(complete()),
                None,
            ),
            (
                // A call that writes no configuration leaves the group's where it
                // was, so there is nothing for this gate to read.
                "a blue/green group the call writes no configuration for",
                style(Some("BLUE_GREEN"), Some("WITH_TRAFFIC_CONTROL")),
                None,
                None,
            ),
            (
                "an in-place group whose configuration states only the ready option",
                style(Some("IN_PLACE"), Some("WITHOUT_TRAFFIC_CONTROL")),
                Some(ready_after("CONTINUE_DEPLOYMENT", 0)),
                None,
            ),
            (
                "an in-place group routing traffic behind a load balancer",
                style(Some("IN_PLACE"), Some("WITH_TRAFFIC_CONTROL")),
                Some(provisioning()),
                None,
            ),
            (
                // Nothing stated is the server-side default's in-place type.
                "a group stating only the traffic-controlled option",
                style(None, Some("WITH_TRAFFIC_CONTROL")),
                Some(provisioning()),
                None,
            ),
            (
                "a group stating no style at all",
                None,
                Some(provisioning()),
                None,
            ),
        ];

        for (case, deployment_style, configuration, expected) in rows {
            let answered =
                blue_green_termination_refusal(deployment_style.as_ref(), configuration.as_ref());
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }
}
