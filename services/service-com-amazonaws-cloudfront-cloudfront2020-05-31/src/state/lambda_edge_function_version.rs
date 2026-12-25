// SPDX-License-Identifier: CC0-1.0

//! The FUNCTION VERSION a Lambda@Edge association names, and whether the EDGE can run it at
//! all.
//!
//! A `LambdaFunctionAssociation` names a published function version CloudFront replicates to
//! its edge locations and invokes there on a cache behaviour's event. The edge is not Lambda:
//! it runs a narrower kind of function, so a version outside what it runs is a trigger that
//! could never fire, and the configuration naming it is refused on the way IN —
//! `InvalidLambdaFunctionAssociation`, HTTP 400 — rather than stored.
//!
//! What the edge runs, and so what an association may name:
//!
//! * a function in US East (N. Virginia) ([`EDGE_LAMBDA_REGION`]) — the Region of the
//!   association's own `LambdaFunctionARN` is the contract, so this is decided from the
//!   submitted configuration alone ([`lambda_association_arn_refusal`]), beside the rule that
//!   the ARN name a published VERSION at all
//!   ([`super::lambda_association_without_version`]);
//! * a version built for [`EDGE_LAMBDA_ARCHITECTURE`] — the edge has no other instruction set;
//! * a version carrying NO environment variables — nothing at the edge holds them;
//! * a version whose execution role the edge may assume
//!   ([`super::edge_lambda_role_trust_message`]).
//!
//! The last three are facts about the version Lambda holds, so each is asked of the service
//! that holds it, over the emulator's own in-process transport (the operation callback, which
//! opens no socket and reaches nothing outside this process): ONE
//! `GetFunctionConfiguration` per association reports the architecture
//! (`FunctionConfiguration$Architectures`), the environment
//! (`FunctionConfiguration$Environment`) and the execution role
//! (`FunctionConfiguration$Role`) together, and whether a role admits a principal is IAM's
//! record of its `AssumeRolePolicyDocument`, read through the one shared reading of a stored
//! trust document (`::service_common::iam_role::held_role_is_unassumable`).
//!
//! Only what those services ANSWERED is refused. A configuration is left alone where the ARN
//! rules have something to say about it (they answer first), where the ARN names another
//! account's function, where Lambda holds no such function or version, where it reports the
//! version without the member the rule reads, and where nothing answered the hop — a function
//! is routinely provisioned out of band, so its absence here is evidence about this
//! emulator's stores rather than about the association.
//!
//! ## What ONE request can spend here
//!
//! How many associations a submitted configuration carries is the CALLER's to choose — the
//! default cache behaviour and every ordered one carry a list each — so the reads one request
//! drives are bounded before any of them is made:
//!
//! * the ARNs are DE-DUPLICATED, so a configuration repeating one association pays for it
//!   once, and then TRUNCATED to [`MAX_EDGE_FUNCTIONS_RESOLVED_PER_REQUEST`];
//! * the version each resolved ARN names is read ONCE, whatever the rules below ask of it;
//! * the role each version reports is judged ONCE, so associations sharing an execution role
//!   share its answer;
//! * one Lambda client serves every association of a Region.
//!
//! So one request makes at most [`MAX_EDGE_FUNCTIONS_RESOLVED_PER_REQUEST`] reads of Lambda's
//! records and at most two of IAM's per distinct role, whatever the body carried. The handlers
//! answer every refusal that needs no read of another service FIRST, so a request that was
//! going to be refused anyway pays none of these.

use crate::ops::types::DistributionConfig;

/// The ONE Region a Lambda@Edge function lives in: US East (N. Virginia). CloudFront
/// replicates the function from there to its edge locations, so an association naming a
/// function of any other Region names one the edge has nothing to replicate.
pub const EDGE_LAMBDA_REGION: &str = "us-east-1";

/// The ONE instruction set a Lambda@Edge function is built for. `Architecture` declares the two
/// a Lambda function can be built for
/// (`smithy_query(query="shape",shape="Architecture",model_path="services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/com-amazonaws-lambda-awsgirapiservice.json")`),
/// and the edge runs only this one.
pub const EDGE_LAMBDA_ARCHITECTURE: &str = "x86_64";

/// How many Lambda@Edge function versions ONE request resolves.
///
/// An EMULATOR ceiling, not an AWS quota: each association resolved costs one read of Lambda's
/// records and up to two of IAM's, and a submitted configuration may state a list of
/// associations on the default cache behaviour and on each of its up to
/// [`super::MAX_CACHE_BEHAVIORS`] ordered ones — a count a caller chooses, and one the quantity
/// agreements do not bound — so the work one call performs is bounded here, in the place that
/// performs it, rather than by each factor separately (the same shape bounds the destinations
/// Amazon S3 resolves for one write).
///
/// It is the number of distinct functions a configuration can LEGALLY associate, so no
/// configuration this service stores goes unjudged: CloudFront runs at most one function per
/// cache behaviour per EVENT, and `EventType` declares four events
/// (`smithy_query(query="shape",shape="EventType",model_path="services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json")`),
/// so the most that can ever fire is four per behaviour over the default behaviour and the
/// [`super::MAX_CACHE_BEHAVIORS`] ordered ones — and a configuration carrying more ordered
/// behaviours than that is refused before this is reached
/// ([`super::config_refusal_without_state`]). Past the ceiling the remaining associations are
/// not resolved, exactly as a read nothing answered is not: nothing is refused on evidence this
/// emulator did not gather.
pub const MAX_EDGE_FUNCTIONS_RESOLVED_PER_REQUEST: usize = 4 * (super::MAX_CACHE_BEHAVIORS + 1);

/// The sentence `InvalidLambdaFunctionAssociation` carries for an association whose function
/// lives outside the one Region a Lambda@Edge function lives in: the fixed text naming that
/// Region, and then the `LambdaFunctionARN` the request supplied.
///
/// The ARN is the only variable part, and it is the REQUEST's own string, for the reason
/// [`super::invalid_lambda_function_association_message`] gives: a configuration may carry an
/// association on the default cache behaviour and on every ordered one, so the ARN named at the
/// end is the only thing in the response that says which entry was refused.
pub fn edge_lambda_region_message(lambda_function_arn: &str) -> String {
    naming(
        &format!("The function must be in region '{EDGE_LAMBDA_REGION}'."),
        lambda_function_arn,
    )
}

/// The sentence `InvalidLambdaFunctionAssociation` carries for an association whose function
/// version is built for an instruction set the edge does not run: the fixed text stating that
/// the edge supports no such function, and then the ARCHITECTURE that version is built for.
///
/// The architecture is the only variable part of this one, and it comes from LAMBDA's record of
/// the version the request named (`FunctionConfiguration$Architectures`) rather than from the
/// request, because what the sentence reports is what the function IS — the caller named an
/// association, not an architecture. Recorded behaviour.
pub fn edge_lambda_architecture_message(architecture: &str) -> String {
    format!("Lambda@Edge does not support functions with an architecture of {architecture}")
}

/// The sentence `InvalidLambdaFunctionAssociation` carries for an association whose function
/// version carries environment variables, which nothing at the edge holds: the fixed text
/// stating the restriction, and then the `LambdaFunctionARN` the request supplied, after the
/// " Function: " separator the recorded service words this one with
/// ([`edge_lambda_region_message`] records why that value, and only that value, is variable).
pub fn edge_lambda_environment_message(lambda_function_arn: &str) -> String {
    format!(
        "The function cannot have environment variables. Function: {lambda_function_arn}"
    )
}

/// `rule`, and then the `LambdaFunctionARN` the refused association named.
///
/// The shaping the recorded service gives the refusals that name the association by its ARN —
/// the rule, then " ARN: " and the request's value, which is what
/// [`super::INVALID_LAMBDA_FUNCTION_ASSOCIATION_PREFIX`] ends with.
fn naming(rule: &str, lambda_function_arn: &str) -> String {
    format!("{rule} ARN: {lambda_function_arn}")
}

/// The `InvalidLambdaFunctionAssociation` message for the first Lambda@Edge association of
/// `config` whose `LambdaFunctionARN` names no function version the edge could run, judged from
/// the ARN ALONE, or `None` when every association it carries names one.
///
/// The two rules the ARN answers by itself, in the order one association is read for them: it
/// names a published function VERSION ([`super::lambda_association_without_version`]), and that
/// version lives in the Region a Lambda@Edge function lives in ([`EDGE_LAMBDA_REGION`]). The
/// associations are read in the order the configuration states them — the default cache
/// behaviour, then each ordered one — so a configuration carrying several of them is refused
/// for the first one the edge could not run, and the message names that entry's own ARN.
///
/// Checked on the way IN, on every path that stores a `DistributionConfig`, so no stored
/// distribution ever carries an edge association the edge could not invoke: both conditions are
/// properties of the submitted configuration alone, which is why they are read here rather than
/// against the services that hold the function ([`edge_association_refusal`] resolves what the
/// ARN cannot say).
pub fn lambda_association_arn_refusal(config: &DistributionConfig) -> Option<String> {
    stated_association_arns(config).find_map(association_arn_refusal)
}

/// The refusal ONE `LambdaFunctionARN` earns from the rules that read the ARN alone, or `None`
/// when it names a version the edge could run.
fn association_arn_refusal(lambda_function_arn: &str) -> Option<String> {
    if !super::names_lambda_function_version(lambda_function_arn) {
        return Some(super::invalid_lambda_function_association_message(
            lambda_function_arn,
        ));
    }
    if lambda_region_of(lambda_function_arn).is_some_and(|region| region != EDGE_LAMBDA_REGION) {
        return Some(edge_lambda_region_message(lambda_function_arn));
    }
    None
}

/// Every `LambdaFunctionARN` `config` states, in the order it states them: the default cache
/// behaviour's associations first, then each ordered behaviour's.
fn stated_association_arns(config: &DistributionConfig) -> impl Iterator<Item = &str> {
    super::behavior_views(config)
        .into_iter()
        .filter_map(|behavior| behavior.lambda_function_associations)
        .flat_map(|associations| associations.items.as_deref().unwrap_or_default())
        .map(|association| association.lambda_function_arn.as_str())
}

/// The refusal the FIRST Lambda@Edge association of `config` earns that only the service
/// holding the function can answer, or `None` when no association of it earns one.
///
/// What is asked of the version each association names, in the order one version is judged: the
/// instruction set it was built for ([`EDGE_LAMBDA_ARCHITECTURE`]), the environment variables it
/// carries, and then the trust policy of the execution role it runs as — which is the only one
/// of the three that costs a read of IAM's records, so it is asked last.
///
/// A configuration that breaks an ARN rule is left to those rules: they are checked on every
/// path that stores a configuration, and an association that names no published version of this
/// Region has no function configuration to resolve.
///
/// Asked BEFORE this service's store is locked, and it writes nothing: it is reads of other
/// services' records, bounded as the module docs state.
pub async fn edge_association_refusal(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    config: &DistributionConfig,
) -> Option<String> {
    if lambda_association_arn_refusal(config).is_some() {
        return None;
    }
    // One Lambda client per Region, held across the associations that name it: the ARNs are
    // read in configuration order, and a configuration's associations are overwhelmingly of
    // one Region, so this builds one client — and at most one per entry of a bounded list in
    // any case.
    let mut lambda: Option<(&str, ::aws_sdk_lambda::Client)> = None;
    // The verdict on each role already judged, so associations sharing an execution role
    // share the IAM reads that judged it.
    let mut judged: Vec<(String, bool)> = Vec::new();
    for function_arn in edge_association_arns(config) {
        let Some(region) = lambda_region_of(function_arn) else {
            continue;
        };
        if lambda.as_ref().is_none_or(|(held, _)| *held != region) {
            lambda = Some((region, lambda_client(ctx, region)));
        }
        let Some((_, client)) = lambda.as_ref() else {
            continue;
        };
        let Some(version) = version_configuration(client, function_arn).await else {
            continue;
        };
        if let Some(message) = unrunnable_version(&version, function_arn) {
            return Some(message);
        }
        let Some(role_arn) = reported_execution_role(&version) else {
            continue;
        };
        let withholds = match judged.iter().find(|(held, _)| *held == role_arn) {
            Some((_, withholds)) => *withholds,
            None => {
                let withholds =
                    super::role_withholds_edge_invocation(ctx, region, &role_arn).await;
                judged.push((role_arn.clone(), withholds));
                withholds
            }
        };
        if withholds {
            return Some(super::edge_lambda_role_trust_message(&role_arn));
        }
    }
    None
}

/// The refusal the function version `version` earns for what the edge cannot run it with, or
/// `None` when what Lambda reported of it is runnable at the edge.
///
/// Read off the ONE record Lambda answered with, so a version is refused only on what that
/// service reports: a version reported without any architecture, and one whose environment
/// reports variables it could not report (the `Environment$Error` of a failed decrypt), say
/// nothing about the rule and are left alone. The architecture refusal names the architecture
/// the version IS built for, which is the one the record reports beside none the edge runs.
fn unrunnable_version(
    version: &::aws_sdk_lambda::operation::get_function_configuration::GetFunctionConfigurationOutput,
    function_arn: &str,
) -> Option<String> {
    let architectures = version.architectures();
    if let Some(built_for) = architectures
        .first()
        .filter(|_| {
            !architectures
                .iter()
                .any(|architecture| architecture.as_str() == EDGE_LAMBDA_ARCHITECTURE)
        })
        .map(::aws_sdk_lambda::types::Architecture::as_str)
    {
        return Some(edge_lambda_architecture_message(built_for));
    }
    let carries_variables = version.environment().is_some_and(|environment| {
        environment
            .variables()
            .is_some_and(|variables| !variables.is_empty())
    });
    if carries_variables {
        return Some(edge_lambda_environment_message(function_arn));
    }
    None
}

/// The execution role LAMBDA reports for a function version, or `None` when it reported none:
/// the role whose trust policy decides whether the edge may invoke the function at all.
fn reported_execution_role(
    version: &::aws_sdk_lambda::operation::get_function_configuration::GetFunctionConfigurationOutput,
) -> Option<String> {
    version
        .role()
        .map(::std::string::ToString::to_string)
        .filter(|role| !role.is_empty())
}

/// The `LambdaFunctionARN`s of `config` a function version is resolved for: the ones the cache
/// behaviours associate that name a published function version of THIS account, in the order
/// the configuration states them, each once, and at most
/// [`MAX_EDGE_FUNCTIONS_RESOLVED_PER_REQUEST`] of them.
///
/// This emulator holds one account's resources, and Lambda keys its functions by Region and
/// name, so an ARN naming another account's function names nothing this emulator can ask
/// about: it is skipped rather than resolved against a like-named function of this account.
///
/// The de-duplication and the ceiling are what keep the reads one request drives bounded
/// however many associations its body states (see the module docs).
fn edge_association_arns(config: &DistributionConfig) -> Vec<&str> {
    let mut arns: Vec<&str> = Vec::new();
    let stated = stated_association_arns(config).filter(|arn| names_this_accounts_function_version(arn));
    for arn in stated {
        if arns.len() >= MAX_EDGE_FUNCTIONS_RESOLVED_PER_REQUEST {
            break;
        }
        if !arns.contains(&arn) {
            arns.push(arn);
        }
    }
    arns
}

/// Whether `arn` names a published version of a function of THIS account.
fn names_this_accounts_function_version(arn: &str) -> bool {
    super::names_lambda_function_version(arn)
        && ::service_common::arn::parse_of(arn, LAMBDA_ARN_NAMESPACE).is_some_and(|arn| {
            arn.account.is_empty() || arn.account == ::engine::emulator_account_id()
        })
}

/// The vendor field of a Lambda ARN, which is what says the association names a Lambda
/// resource at all.
const LAMBDA_ARN_NAMESPACE: &str = "lambda";

/// What LAMBDA holds for the function version `function_arn` names, or `None` when nothing was
/// learned: Lambda holds no such function or version, or no Lambda answered the hop at all.
///
/// `client` is addressed to the Region the association's own ARN names, which is the Region the
/// function lives in; the version qualifier travels in the ARN, so the record read is the one
/// the association invokes. ONE read per association, which every rule about the version it
/// names is then answered from.
async fn version_configuration(
    client: &::aws_sdk_lambda::Client,
    function_arn: &str,
) -> Option<::aws_sdk_lambda::operation::get_function_configuration::GetFunctionConfigurationOutput>
{
    match client
        .get_function_configuration()
        .function_name(function_arn)
        .send()
        .await
    {
        Ok(answered) => Some(answered),
        Err(error) => {
            ::tracing::debug!(
                function = %function_arn,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "nothing was learned about the version a Lambda@Edge association names"
            );
            None
        }
    }
}

/// The Region a Lambda function ARN names, through the crate's one ARN parse.
///
/// `pub(crate)` because the data plane addresses its own invocation of an associated function
/// to the same Region ([`crate::service::edge::lambda_edge`]): one reading of which Region an
/// association's ARN names.
pub(crate) fn lambda_region_of(function_arn: &str) -> Option<&str> {
    ::service_common::arn::parse_of(function_arn, LAMBDA_ARN_NAMESPACE)
        .map(|arn| arn.region)
        .filter(|region| !region.is_empty())
}

/// The Lambda client this module's reads are made with.
///
/// `pub(crate)` because the data plane invokes an associated function over the same transport
/// ([`crate::service::edge::lambda_edge`]): one reading of how this service reaches Lambda.
///
/// The transport is the emulator's own, in process, so the call is served by the Lambda this
/// emulator mounts and no connection is opened; the credentials are the ones the callback
/// hands over, which sign this call and are never reported or logged. There is nothing to
/// retry, time out or watch for a stalled stream on that transport, and each of those would
/// need a sleep implementation this client is not given.
pub(crate) fn lambda_client(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> ::aws_sdk_lambda::Client {
    let config = ::aws_sdk_lambda::Config::builder()
        .behavior_version(::aws_sdk_lambda::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_lambda::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://lambda.{region}.amazonaws.com"))
        .retry_config(::aws_sdk_lambda::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_lambda::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_lambda::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_lambda::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_lambda::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ARN of a function version in `region`, as a request states one.
    fn version_arn(region: &str) -> String {
        format!(
            "arn:aws:lambda:{region}:{}:function:edge-greeter:1",
            ::engine::emulator_account_id()
        )
    }

    /// Each refusal states its own restriction and then its ONE variable part: the
    /// architecture the version is built for, or the association's own ARN.
    #[test]
    fn each_refusal_states_its_restriction_and_names_its_one_variable_part() {
        // The architectures a Lambda function is built for, from the `Architecture` enum of
        // Lambda's own model (`arm64` and `x86_64`), plus a value outside it, since the
        // sentence reports whatever that record carries.
        for architecture in ["arm64", "x86_64", "riscv64"] {
            let message = edge_lambda_architecture_message(architecture);
            assert_eq!(
                message,
                format!(
                    "Lambda@Edge does not support functions with an architecture of \
                     {architecture}"
                ),
                "case {architecture:?}: the refusal names the architecture the version is \
                 built for, got {message:?}"
            );
        }
        // The rows differ along what the ARN-naming refusals generalise over: the Region, the
        // account, the function name and the version number the association states.
        for arn in [
            version_arn(EDGE_LAMBDA_REGION),
            version_arn("eu-west-1"),
            "arn:aws:lambda:us-east-1:210987654321:function:edge.greeter_2:1042".to_string(),
        ] {
            let environment = edge_lambda_environment_message(&arn);
            assert_eq!(
                environment,
                format!("The function cannot have environment variables. Function: {arn}"),
                "case {arn:?}: the refusal states the restriction and names the association, \
                 got {environment:?}"
            );
            let region = edge_lambda_region_message(&arn);
            assert_eq!(
                region,
                format!("The function must be in region 'us-east-1'. ARN: {arn}"),
                "case {arn:?}: the refusal states the Region requirement and names the \
                 association, got {region:?}"
            );
        }
    }

    /// The configuration stating `arns` on its default cache behaviour.
    fn config(arns: &[String]) -> DistributionConfig {
        DistributionConfig {
            caller_reference: "ref".to_string(),
            comment: "a configuration".to_string(),
            enabled: true,
            origins: crate::ops::types::Origins {
                quantity: 1,
                items: vec![crate::ops::types::Origin {
                    id: "primary".to_string(),
                    domain_name: "origin.example.com".to_string(),
                    ..crate::ops::types::Origin::default()
                }],
            },
            default_cache_behavior: crate::ops::types::DefaultCacheBehavior {
                target_origin_id: "primary".to_string(),
                viewer_protocol_policy: "allow-all".to_string(),
                lambda_function_associations: Some(
                    crate::ops::types::LambdaFunctionAssociations {
                        quantity: i32::try_from(arns.len()).unwrap_or(i32::MAX),
                        items: Some(
                            arns.iter()
                                .map(|arn| crate::ops::types::LambdaFunctionAssociation {
                                    lambda_function_arn: arn.clone(),
                                    event_type: "viewer-request".to_string(),
                                    include_body: Some(false),
                                })
                                .collect(),
                        ),
                    },
                ),
                ..crate::ops::types::DefaultCacheBehavior::default()
            },
            ..DistributionConfig::default()
        }
    }

    /// RULE: an association may name a function version only in the ONE Region a Lambda@Edge
    /// function lives in, and the refusal names the entry's own ARN.
    #[test]
    fn an_association_outside_the_edge_region_is_refused_naming_its_own_arn() {
        // The rows differ along what the rule generalises over: the Region the ARN names,
        // including Regions of another continent and another partition's own spelling.
        let rows: [(&str, &str, bool); 6] = [
            ("the edge Region", EDGE_LAMBDA_REGION, true),
            ("another Region of the same continent", "us-west-2", false),
            ("a Region of another continent", "eu-central-1", false),
            ("another Region spelled with a digit", "ap-southeast-4", false),
            ("a Region of the China partition", "cn-north-1", false),
            ("a Region of the GovCloud partition", "us-gov-west-1", false),
        ];
        for (case, region, accepted) in rows {
            let arn = version_arn(region);
            let refusal =
                lambda_association_arn_refusal(&config(::std::slice::from_ref(&arn)));
            if accepted {
                assert!(
                    refusal.is_none(),
                    "case {case:?}: expected {arn} to be accepted, got {refusal:?}"
                );
                continue;
            }
            let expected = format!("The function must be in region 'us-east-1'. ARN: {arn}");
            assert_eq!(
                refusal.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected the refusal to state the Region requirement and name \
                 {arn}, got {refusal:?}"
            );
        }
    }

    /// RULE: the ARN rules are read per association in the order the configuration states
    /// them, and the one that is refused is the FIRST entry the edge could not run.
    #[test]
    fn the_first_association_the_edge_cannot_run_is_the_one_refused() {
        let in_region = version_arn(EDGE_LAMBDA_REGION);
        let elsewhere = version_arn("eu-west-1");
        let unqualified = format!(
            "arn:aws:lambda:us-east-1:{}:function:edge-greeter",
            ::engine::emulator_account_id()
        );
        // The rows differ along which entry breaks which of the two ARN rules, and in which
        // order the configuration states them.
        let rows: [(&str, Vec<String>, Option<String>); 4] = [
            (
                "every association runnable",
                vec![in_region.clone(), in_region.clone()],
                None,
            ),
            (
                "the second association is outside the edge Region",
                vec![in_region.clone(), elsewhere.clone()],
                Some(edge_lambda_region_message(&elsewhere)),
            ),
            (
                "an out-of-Region association before an unqualified one",
                vec![elsewhere.clone(), unqualified.clone()],
                Some(edge_lambda_region_message(&elsewhere)),
            ),
            (
                "an unqualified association before an out-of-Region one",
                vec![unqualified.clone(), elsewhere.clone()],
                Some(super::super::invalid_lambda_function_association_message(
                    &unqualified,
                )),
            ),
        ];
        for (case, arns, expected) in rows {
            let refusal = lambda_association_arn_refusal(&config(&arns));
            assert_eq!(
                refusal, expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
        }
    }

    /// RULE: however many associations a submitted configuration states, the ARNs a function
    /// version is resolved for are each read ONCE and never more than
    /// [`MAX_EDGE_FUNCTIONS_RESOLVED_PER_REQUEST`] of them — the bound on what one request can
    /// make this emulator read of Lambda's and IAM's records.
    #[test]
    fn one_request_resolves_each_arn_once_and_at_most_the_ceiling() {
        /// The version ARN of the function `index`, in the edge Region.
        fn indexed(index: usize) -> String {
            format!(
                "arn:aws:lambda:{EDGE_LAMBDA_REGION}:{}:function:edge-{index}:1",
                ::engine::emulator_account_id()
            )
        }

        // The rows differ along what the bound generalises over: how many associations the
        // configuration states, and how many of them name the same function.
        let few: Vec<String> = (0..3).map(indexed).collect();
        let repeated: Vec<String> = (0..MAX_EDGE_FUNCTIONS_RESOLVED_PER_REQUEST + 8)
            .map(|_| indexed(0))
            .collect();
        let distinct: Vec<String> = (0..MAX_EDGE_FUNCTIONS_RESOLVED_PER_REQUEST + 8)
            .map(indexed)
            .collect();
        let rows: [(&str, &[String], usize); 3] = [
            ("three distinct associations", &few, 3),
            (
                "more repeats of one association than the ceiling",
                &repeated,
                1,
            ),
            (
                "more distinct associations than the ceiling",
                &distinct,
                MAX_EDGE_FUNCTIONS_RESOLVED_PER_REQUEST,
            ),
        ];
        for (case, arns, expected) in rows {
            let submitted = config(arns);
            let resolved = edge_association_arns(&submitted);
            assert_eq!(
                resolved.len(),
                expected,
                "case {case:?}: expected {expected} ARNs to be resolved, got {resolved:?}"
            );
            let mut seen: Vec<&str> = Vec::new();
            for arn in &resolved {
                assert!(
                    !seen.contains(arn),
                    "case {case:?}: {arn} is resolved twice in {resolved:?}"
                );
                seen.push(arn);
            }
        }
    }

    /// Only an association that names a published function version of THIS account has a
    /// function configuration to resolve: everything else is another rule's, or another
    /// account's.
    #[test]
    fn only_this_accounts_published_versions_are_resolved() {
        // The rows differ along what the filter generalises over: the qualifier, the
        // account field, the vendor and the form of the value.
        let rows: [(&str, &str, bool); 7] = [
            (
                "a published version of this account",
                "arn:aws:lambda:us-east-1:000000000000:function:edge-greeter:1",
                true,
            ),
            (
                "a many-digit version of this account",
                "arn:aws:lambda:us-east-1:000000000000:function:edge-greeter:1042",
                true,
            ),
            (
                "the unqualified function ARN",
                "arn:aws:lambda:us-east-1:000000000000:function:edge-greeter",
                false,
            ),
            (
                "the unpublished version",
                "arn:aws:lambda:us-east-1:000000000000:function:edge-greeter:$LATEST",
                false,
            ),
            (
                "an alias",
                "arn:aws:lambda:us-east-1:000000000000:function:edge-greeter:live",
                false,
            ),
            (
                "another account's published version",
                "arn:aws:lambda:us-east-1:210987654321:function:edge-greeter:1",
                false,
            ),
            (
                "another service's versioned ARN",
                "arn:aws:states:us-east-1:000000000000:stateMachine:edge-greeter:1",
                false,
            ),
        ];
        for (case, arn, expected) in rows {
            let resolved = names_this_accounts_function_version(arn);
            assert_eq!(
                resolved, expected,
                "case {case:?}: expected {expected}, got {resolved} for {arn}"
            );
        }
    }
}
