// SPDX-License-Identifier: CC0-1.0

//! The UPDATE POLICY that hands a Lambda alias's traffic shift to CodeDeploy, and the AppSpec
//! the deployment it asks for is declared with.
//!
//! ## The rule this module implements
//!
//! A template states how an update treats a resource with the `UpdatePolicy` resource
//! attribute, and one of its policies — `CodeDeployLambdaAliasUpdate` — says that an
//! `AWS::Lambda::Alias` is NOT moved by CloudFormation at all: an update of such an alias
//! creates a DEPLOYMENT in the CodeDeploy deployment group the policy names, and that
//! deployment is what moves the alias, shifting traffic the way the group's deployment
//! configuration says and running the validation functions the policy names for the lifecycle
//! events around the shift. The resource's update is therefore finished only when that
//! deployment has SUCCEEDED, and a deployment that fails — a `BeforeAllowTraffic` validation
//! reporting back that the new version is not fit to take traffic — fails the resource's
//! update, which rolls the stack back.
//!
//! EVERY update of such an alias is carried out that way, not only one that moves the version:
//! recorded behaviour, where a second update that changed the alias's DESCRIPTION alone ran a
//! deployment of its own (in the behavioral corpus `simparity-behavioral-aws-v1`, check
//! `cloudformation__codedeploy.deploy-cfn-alias-version-change-runs-codedeploy-deployment`,
//! whose `assert len(fresh) == 1, "the description-only update ran … new deployment(s)"` holds
//! the second update to exactly one new deployment of the policy's group). The deployment such
//! an update creates declares the version the alias already invokes on both sides of the shift,
//! so it moves no traffic — which is what makes it the harmless step it is, and what keeps the
//! alias the resource CodeDeploy deploys for as long as the policy is declared.
//!
//! So an update of such an alias is not one call to AWS Lambda: it is one call to CodeDeploy
//! followed by the window that deployment runs in, which the stack's operation stays
//! `UPDATE_IN_PROGRESS` across. That window is what a client watching the alias sees the shift
//! in — during a canary the alias still invokes the version it is shifting FROM, with the share
//! of its invocations the configuration parks on the new version reported as
//! `RoutingConfig.AdditionalVersionWeights` — and it is what makes a bad version catchable: the
//! alias is never cut over to a version whose pre-traffic validation failed.
//!
//! This module is the MODEL of that: what the policy states ([`AliasUpdatePolicy`]), which of a
//! deployment's resources carry one ([`declared`]), and the AppSpec document the deployment is
//! created with ([`app_spec`]) — the same document a client writes to deploy a Lambda revision.
//! Nothing here calls anybody: creating the deployment and asking CodeDeploy how it ended is
//! [`super::provisioning::codedeploy_alias_deployment`]'s, which is the one place this emulator
//! reaches another service from.

use super::template;

/// The resource attribute the policies of an update live under.
const UPDATE_POLICY: &str = "UpdatePolicy";

/// The policy that hands the alias's traffic shift to CodeDeploy: "use the
/// `CodeDeployLambdaAliasUpdate` policy to perform an CodeDeploy deployment when the version
/// changes on an `AWS::Lambda::Alias` resource".
const CODEDEPLOY_LAMBDA_ALIAS_UPDATE: &str = "CodeDeployLambdaAliasUpdate";

/// The two members that say WHERE the deployment goes, each a required member of the policy:
/// "the name of the CodeDeploy application" and "the name of the CodeDeploy deployment group",
/// which together address one deployment group.
const APPLICATION_NAME: &str = "ApplicationName";
const DEPLOYMENT_GROUP_NAME: &str = "DeploymentGroupName";

/// The two members naming a VALIDATION FUNCTION: "the name of the Lambda function to run
/// before traffic routing starts" and "…after traffic routing completes", which are the
/// functions the deployment invokes for the two lifecycle events of a Lambda deployment.
const BEFORE_ALLOW_TRAFFIC_HOOK: &str = "BeforeAllowTrafficHook";
const AFTER_ALLOW_TRAFFIC_HOOK: &str = "AfterAllowTrafficHook";

/// The lifecycle events those two functions run for, as an AppSpec's `Hooks` section names
/// them for a Lambda deployment.
const BEFORE_ALLOW_TRAFFIC_EVENT: &str = "BeforeAllowTraffic";
const AFTER_ALLOW_TRAFFIC_EVENT: &str = "AfterAllowTraffic";

/// What one `CodeDeployLambdaAliasUpdate` states: the deployment group the shift is carried
/// out in, and the validation functions it runs around that shift.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AliasUpdatePolicy {
    /// `ApplicationName`: the CodeDeploy application the deployment is created under.
    pub application_name: String,
    /// `DeploymentGroupName`: the group inside that application the deployment goes to, whose
    /// own deployment configuration decides how the traffic moves.
    pub deployment_group_name: String,
    /// `BeforeAllowTrafficHook`: the function the deployment invokes before any traffic
    /// reaches the new version, whose answer decides whether the shift happens at all.
    pub before_allow_traffic_hook: Option<String>,
    /// `AfterAllowTrafficHook`: the function it invokes once the shift is complete.
    pub after_allow_traffic_hook: Option<String>,
}

impl AliasUpdatePolicy {
    /// The policy the declaration of `declared` states, or `None` where it states none.
    ///
    /// Read off the resource ATTRIBUTE, which is where the policies of an update live, and only
    /// for the type that policy governs — a Lambda alias. A policy that names no deployment
    /// group describes no deployment that could be created, so it is not one: the two names
    /// are the policy's required members, and an alias whose policy states neither is moved
    /// the way an alias with no policy at all is.
    ///
    /// The attribute is EVALUATED before it is read: a resource attribute may be written as an
    /// intrinsic function — `ApplicationName: !Ref Application` is how a template names the
    /// application the same stack declares — and what the policy names is the value that
    /// function resolves to in this deployment's own scope ([`template::resolve`]), never the
    /// expression's text. A value the scope cannot resolve, and a caller with no scope to
    /// evaluate in, leave the attribute as written, which states no name at all.
    pub fn declared(
        declared: &template::DeclaredResource,
        scope: Option<&template::Scope<'_>>,
        budget: &mut template::Budget,
    ) -> Option<Self> {
        if declared.resource_type != template::LAMBDA_ALIAS {
            return None;
        }
        let declared_policy = declared
            .declaration
            .get(UPDATE_POLICY)?
            .get(CODEDEPLOY_LAMBDA_ALIAS_UPDATE)?;
        let evaluated = scope.and_then(|scope| template::resolve(declared_policy, scope, budget));
        let policy = evaluated.as_ref().unwrap_or(declared_policy);
        Some(Self {
            application_name: stated(policy, APPLICATION_NAME)?,
            deployment_group_name: stated(policy, DEPLOYMENT_GROUP_NAME)?,
            before_allow_traffic_hook: stated(policy, BEFORE_ALLOW_TRAFFIC_HOOK),
            after_allow_traffic_hook: stated(policy, AFTER_ALLOW_TRAFFIC_HOOK),
        })
    }

    /// The lifecycle event hooks this policy asks the deployment to run, in the order a
    /// Lambda deployment reaches them.
    fn hooks(&self) -> Vec<(&'static str, &str)> {
        [
            (
                BEFORE_ALLOW_TRAFFIC_EVENT,
                self.before_allow_traffic_hook.as_deref(),
            ),
            (
                AFTER_ALLOW_TRAFFIC_EVENT,
                self.after_allow_traffic_hook.as_deref(),
            ),
        ]
        .into_iter()
        .filter_map(|(event, function)| function.map(|function| (event, function)))
        .collect()
    }
}

/// One member of the policy as the declaration states it, where it states a non-empty text.
///
/// A member whose value is a list or an object names nothing, and neither does an empty one.
/// The value is read as the template EVALUATED it: a policy is written with the same intrinsic
/// functions a property is, and the declaration this is read from has them resolved
/// ([`declared`] records which document that is).
fn stated(policy: &::serde_json::Value, member: &str) -> Option<String> {
    let stated = match policy.get(member)? {
        ::serde_json::Value::String(text) => text.clone(),
        ::serde_json::Value::Number(number) => number.to_string(),
        _ => return None,
    };
    (!stated.is_empty()).then_some(stated)
}

/// One resource of the template being deployed whose declaration carries the policy: the
/// logical id it is declared under and what the policy states.
///
/// Computed where the template is READ ([`super::StoredStack::deploy_template`]), outside the
/// store lock, exactly as the rolling updates beside it are
/// ([`super::rolling_update::declared`]); which of them an update really creates a deployment
/// for is decided by the walk, from the version the declaration now names
/// ([`super::provisioning::codedeploy_alias_deployment`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredAliasUpdate {
    pub logical_id: String,
    pub policy: AliasUpdatePolicy,
}

/// Every resource of `template` whose declaration carries a `CodeDeployLambdaAliasUpdate`,
/// each policy evaluated in the deployment's own scope ([`AliasUpdatePolicy::declared`]).
pub fn declared(
    template: &template::Template,
    scope: Option<&template::Scope<'_>>,
    budget: &mut template::Budget,
) -> Vec<DeclaredAliasUpdate> {
    template
        .resources
        .iter()
        .filter_map(|declared| {
            AliasUpdatePolicy::declared(declared, scope, budget).map(|policy| DeclaredAliasUpdate {
                logical_id: declared.logical_id.clone(),
                policy,
            })
        })
        .collect()
}

/// The AppSpec document the deployment is created with: the Lambda function whose alias moves,
/// the alias itself, the version it invokes now and the version it is to invoke, beside the
/// validation functions the policy names for the lifecycle events around the shift.
///
/// It is the document a client writes to deploy a Lambda revision — "for an Lambda deployment,
/// the content includes a Lambda function name, the alias for its original version, and the
/// alias for its replacement version" — so the deployment CloudFormation creates is the
/// deployment a client would have created by hand, and CodeDeploy reads it exactly as it reads
/// one a client supplied.
///
/// Written as JSON, which is the AppSpec format YAML 1.2 is a superset of, so the one document
/// satisfies both readings.
pub fn app_spec(
    policy: &AliasUpdatePolicy,
    function_name: &str,
    alias_name: &str,
    current_version: &str,
    target_version: &str,
) -> String {
    let hooks: Vec<::serde_json::Value> = policy
        .hooks()
        .into_iter()
        .map(|(event, function)| ::serde_json::json!({ event: function }))
        .collect();
    let mut document = ::serde_json::json!({
        "version": "0.0",
        "Resources": [{
            alias_name: {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "Name": function_name,
                    "Alias": alias_name,
                    "CurrentVersion": current_version,
                    "TargetVersion": target_version,
                },
            },
        }],
    });
    if !hooks.is_empty() {
        if let Some(object) = document.as_object_mut() {
            object.insert("Hooks".to_string(), ::serde_json::Value::Array(hooks));
        }
    }
    document.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the policy is read off the `UpdatePolicy` attribute of a Lambda alias and states
    /// the deployment group the shift is carried out in; one naming no group, one on another
    /// type and a declaration carrying no such policy state none.
    #[test]
    fn the_policy_names_the_deployment_group_the_shift_runs_in() {
        let declared = |resource_type: &str, declaration: ::serde_json::Value| {
            template::DeclaredResource {
                logical_id: "Alias".to_string(),
                resource_type: resource_type.to_string(),
                properties: declaration
                    .get("Properties")
                    .cloned()
                    .unwrap_or(::serde_json::Value::Null),
                condition: None,
                declaration,
            }
        };
        let policy = |application: &str, group: &str| {
            ::serde_json::json!({
                "Properties": {"FunctionName": "orders", "Name": "live"},
                "UpdatePolicy": {"CodeDeployLambdaAliasUpdate": {
                    "ApplicationName": application,
                    "DeploymentGroupName": group,
                    "BeforeAllowTrafficHook": "gate",
                }},
            })
        };
        /// One row: the type the declaration is of, the declaration itself, and the pair the
        /// policy it carries addresses — or `None` where it carries none.
        struct Row {
            case: &'static str,
            resource_type: &'static str,
            declaration: ::serde_json::Value,
            addressed: Option<(&'static str, &'static str)>,
        }
        let rows = [
            Row {
                case: "an alias carrying the policy",
                resource_type: template::LAMBDA_ALIAS,
                declaration: policy("orders-app", "orders-group"),
                addressed: Some(("orders-app", "orders-group")),
            },
            Row {
                case: "the same policy on another type",
                resource_type: "AWS::Lambda::Version",
                declaration: policy("orders-app", "orders-group"),
                addressed: None,
            },
            Row {
                case: "an alias carrying no update policy at all",
                resource_type: template::LAMBDA_ALIAS,
                declaration: ::serde_json::json!({"Properties": {"FunctionName": "orders"}}),
                addressed: None,
            },
            Row {
                case: "a policy that names no deployment group",
                resource_type: template::LAMBDA_ALIAS,
                declaration: ::serde_json::json!({"UpdatePolicy": {
                    "CodeDeployLambdaAliasUpdate": {"ApplicationName": "orders-app"},
                }}),
                addressed: None,
            },
            Row {
                case: "a policy whose group name is empty",
                resource_type: template::LAMBDA_ALIAS,
                declaration: policy("orders-app", ""),
                addressed: None,
            },
            Row {
                case: "another update policy entirely",
                resource_type: template::LAMBDA_ALIAS,
                declaration: ::serde_json::json!({"UpdatePolicy": {
                    "AutoScalingRollingUpdate": {"MaxBatchSize": 1},
                }}),
                addressed: None,
            },
        ];
        for row in rows {
            let case = row.case;
            let read = AliasUpdatePolicy::declared(
                &declared(row.resource_type, row.declaration),
                None,
                &mut template::Budget::new(),
            );
            let addressed = read.as_ref().map(|policy| {
                (
                    policy.application_name.clone(),
                    policy.deployment_group_name.clone(),
                )
            });
            let expected = row
                .addressed
                .map(|(application, group)| (application.to_string(), group.to_string()));
            assert_eq!(
                addressed, expected,
                "case {case:?}: expected {expected:?}, got {addressed:?}"
            );
        }
    }

    /// RULE: the AppSpec the deployment is created with declares the function, the alias and
    /// the two versions the shift moves between, and names a validation function for each
    /// lifecycle event the policy states one for — and for no other event.
    ///
    /// The rows span what the rule generalises over: which of the two hooks the policy names
    /// (both, one, neither).
    #[test]
    fn the_app_spec_declares_the_shift_and_the_hooks_the_policy_names() {
        let policy = |before: Option<&str>, after: Option<&str>| AliasUpdatePolicy {
            application_name: "orders-app".to_string(),
            deployment_group_name: "orders-group".to_string(),
            before_allow_traffic_hook: before.map(str::to_string),
            after_allow_traffic_hook: after.map(str::to_string),
        };
        /// One row: the hooks the policy names, and the hooks the AppSpec must then declare.
        struct Row {
            case: &'static str,
            policy: AliasUpdatePolicy,
            hooks: Vec<(&'static str, &'static str)>,
        }
        let rows = [
            Row {
                case: "both validation functions",
                policy: policy(Some("pre"), Some("post")),
                hooks: vec![("BeforeAllowTraffic", "pre"), ("AfterAllowTraffic", "post")],
            },
            Row {
                case: "the pre-traffic function alone",
                policy: policy(Some("pre"), None),
                hooks: vec![("BeforeAllowTraffic", "pre")],
            },
            Row {
                case: "the post-traffic function alone",
                policy: policy(None, Some("post")),
                hooks: vec![("AfterAllowTraffic", "post")],
            },
            Row {
                case: "no validation function at all",
                policy: policy(None, None),
                hooks: Vec::new(),
            },
        ];
        for row in rows {
            let (case, policy, expected_hooks) = (row.case, &row.policy, &row.hooks);
            let content = app_spec(policy, "orders", "live", "1", "2");
            let document: ::serde_json::Value = ::serde_json::from_str(&content)
                .unwrap_or_else(|error| panic!("case {case:?}: the AppSpec is a document: {error}"));
            let properties = document
                .pointer("/Resources/0/live/Properties")
                .cloned()
                .unwrap_or(::serde_json::Value::Null);
            assert_eq!(
                properties,
                ::serde_json::json!({
                    "Name": "orders",
                    "Alias": "live",
                    "CurrentVersion": "1",
                    "TargetVersion": "2",
                }),
                "case {case:?}: expected the declared shift, got {properties:?}"
            );
            let hooks: Vec<(String, String)> = document
                .get("Hooks")
                .and_then(::serde_json::Value::as_array)
                .map(|entries| {
                    entries
                        .iter()
                        .filter_map(|entry| {
                            let (event, function) = entry.as_object()?.iter().next()?;
                            Some((event.clone(), function.as_str()?.to_string()))
                        })
                        .collect()
                })
                .unwrap_or_default();
            let expected: Vec<(String, String)> = expected_hooks
                .iter()
                .map(|(event, function)| ((*event).to_string(), (*function).to_string()))
                .collect();
            assert_eq!(
                hooks, expected,
                "case {case:?}: expected the hooks {expected:?}, got {hooks:?}"
            );
        }
    }
}
