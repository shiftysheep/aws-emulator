// SPDX-License-Identifier: CC0-1.0

//! The PROTECTED RESOURCE a web ACL is put in front of, resolved with the service that
//! owns it.
//!
//! # The rule
//!
//! A protected resource is never WAFv2's own: it is an Application Load Balancer, an
//! Elastic Load Balancing for Envoy proxy, an API Gateway stage, an AppSync GraphQL
//! API, an Amazon Cognito user pool, an App Runner service, a Verified Access
//! instance, an Amplify or Amplify Gen 3 application or a Bedrock AgentCore gateway —
//! the forms `AssociateWebACLRequest$ResourceArn` documents. WAF has to RETRIEVE one
//! before it can act on it, and refuses the call when it cannot: an ARN whose owning
//! service answers that it holds no such resource is refused by the ASSOCIATION
//! (`AssociateWebACL`), which is the call that has to reach the resource itself, as a
//! target it could not RETRIEVE — the propagation-aware "WAF couldn't retrieve a
//! resource that you specified for this operation" (`WAFUnavailableEntityException`).
//! The one answer that is MORE than that is an absence the owning service can state: a
//! form whose ARN addresses the resource INSIDE another resource of the same service —
//! a REST API stage, which is named under its API
//! (`arn:partition:apigateway:region::/restapis/api-id/stages/stage-name`) — is
//! definitely absent when that service holds the resource it is named under and no such
//! member of it, which WAF reports as the terminal "your resource doesn't exist"
//! (`WAFNonexistentItemException`) rather than as something to retry
//! ([`Retrieved::AbsentFromItsParent`]). The reads of a BINDING this
//! service holds (`GetWebACLForResource`, `DisassociateWebACL`) report the binding's
//! own absence as the terminal `WAFNonexistentItemException`, whatever the kind. Either
//! way the
//! resource's existence is the OWNING service's answer and nothing else: a binding
//! written against an ARN nothing holds would report a protection that does not exist.
//!
//! # How the question is asked
//!
//! Each owning service is asked for the resource by its own read — the one operation
//! that resolves that resource kind — over the emulator's own in-process transport,
//! through the operation callback
//! ([`smithy_server_runtime::OperationContext::callback`]): no socket is opened, no
//! name is resolved, nothing leaves this process, and this crate names no other
//! service's crate, which is also why asking cannot form a dependency cycle with the
//! services that ask WAFv2 for a decision ([`crate::service::edge`]). The credentials
//! are the callback's, which sign that in-process hop and never appear in a response.
//!
//! A read whose owning service's generated SDK client crate is in the emulator's binaries
//! for nothing but this one existence read is put together from that service's own model
//! instead ([`crate::service::owning_service_reads`]) — the signing name, the host label and
//! the operation's binding — so the link of the binary that mounts every service of this
//! workspace does not pay for a whole generated surface no request uses. The three reads
//! whose client crate is in that binary for OTHER services of this workspace
//! (Elastic Load Balancing, API Gateway and Amazon EC2) keep driving it: moving them would
//! remove no byte from any binary.
//!
//! The Region asked in is the one the resource's OWN ARN carries, which is where that
//! resource lives, read as a Region LABEL ([`::service_common::arn::region_label`])
//! because it ends up in an endpoint URL's authority.
//!
//! # What an unanswered question means
//!
//! Three outcomes, not two ([`Retrieved`]). A resource is ABSENT only when the service
//! that owns it says it holds none — that is the answer WAF refuses on, however that
//! service words it: a modelled not-found error, a report that comes back without the
//! resource, or a refusal of the read carrying that service's own not-found error code. A hop that is
//! not answered AT ALL says nothing about the resource: an emulator in which the owning
//! service is not mounted has no one to ask, and a form whose owning service this
//! emulator has no read to ask with is the same case, so WAF cannot report a resource
//! missing that nothing was asked about, and the call proceeds as the caller asked.
//! Nothing is invented either way: the only claim this module makes is one an owning
//! service made.

use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;
use ::service_common::arn::region_label;

use crate::service::owning_service_reads::{
    label, read as owning_service_read, Answer, Bound, Read, AWS_JSON_1_0, AWS_JSON_1_1,
};
/// What the service that owns a protected resource answered about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Retrieved {
    /// The owning service answered with the resource, so WAF can act on it.
    Held,
    /// The owning service answered that it holds no such resource, and nothing further:
    /// WAF asked for the resource and did not get it.
    Absent,
    /// The owning service answered that it holds no such resource AND that it holds the
    /// resource this one is addressed INSIDE — the API a REST API stage is named under —
    /// so the target's absence is one that service stated rather than one WAF merely
    /// could not resolve.
    AbsentFromItsParent,
    /// Nothing answered about the resource: the owning service is not part of this
    /// emulator, the ARN carries no Region to ask in, or the hop failed.
    Unknown,
}

impl Retrieved {
    /// `true` when WAF must refuse the call because the resource is not there.
    ///
    /// Both absences — the one an owning service stated about a resource it holds the
    /// parent of and the one it merely reported — are the resource not being there; what
    /// they differ in is [`Self::absence_is_stated`].
    pub fn is_absent(self) -> bool {
        matches!(self, Self::Absent | Self::AbsentFromItsParent)
    }

    /// `true` when the owning service did not just fail to hand the resource over but
    /// STATED its absence, because it holds the resource this one is addressed inside.
    pub fn absence_is_stated(self) -> bool {
        self == Self::AbsentFromItsParent
    }
}

/// An AWS SDK client for one owning service, over the in-process callback into this
/// same emulator.
///
/// `$sdk` is that service's generated client crate, `$host` the endpoint prefix its
/// endpoints are addressed by. The endpoint URL is only the address the callback's
/// transport routes on IN PROCESS. The transport being in process is also why there is
/// nothing to retry, time out or watch for a stalled stream — and each of those would
/// need a sleep implementation this client is not given. The same goes for caching the
/// identity: the credentials the callback hands over are used directly.
macro_rules! in_process_client {
    ($sdk:ident, $host:expr, $ctx:expr, $region:expr) => {{
        let config = ::$sdk::Config::builder()
            .behavior_version(::$sdk::config::BehaviorVersion::latest())
            .http_client($ctx.callback().http_client())
            .credentials_provider($ctx.callback().aws_credentials_provider())
            .region(::$sdk::config::Region::new($region.to_string()))
            .endpoint_url(format!("https://{}.{}.amazonaws.com", $host, $region))
            .retry_config(::$sdk::config::retry::RetryConfig::disabled())
            .timeout_config(::$sdk::config::timeout::TimeoutConfig::disabled())
            .identity_cache(::$sdk::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                ::$sdk::config::StalledStreamProtectionConfig::disabled(),
            )
            .build();
        ::$sdk::Client::from_conf(config)
    }};
}

/// What the service that owns the resource `resource_arn` names answers about it.
///
/// [`Retrieved::Unknown`] for an ARN that names no protected resource form at all —
/// such a value is the malformed-ARN parameter refusal every association operation
/// makes about it BEFORE it asks anyone (`crate::state::protected_resource_type`), so
/// there is nothing to retrieve.
///
/// Call it with NO state guard held: it awaits.
pub async fn retrieved(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    resource_arn: &str,
) -> Retrieved {
    let Some(kind) = crate::state::protected_resource_type(resource_arn) else {
        return Retrieved::Unknown;
    };
    let Some((region, segments)) = addressed(resource_arn) else {
        ::tracing::debug!(
            resource_type = kind,
            "the protected resource's ARN names no Region to ask its owner in"
        );
        return Retrieved::Unknown;
    };
    // One arm per resource form, each asking the ONE read of the service that owns that
    // form. The segment layout each arm reads is the one
    // `crate::state::PROTECTED_RESOURCE_FORMS` matched, so an arm only ever sees the
    // segments its own form has.
    let retrieved = match (kind, segments.as_slice()) {
        ("APPLICATION_LOAD_BALANCER", _) => load_balancer(ctx, region, resource_arn).await,
        ("API_GATEWAY", [_, rest_api_id, _, stage_name]) => {
            api_gateway_stage(ctx, region, rest_api_id, stage_name).await
        }
        ("APPSYNC", [_, api_id]) => graphql_api(ctx, region, api_id).await,
        ("COGNITO_USER_POOL", [_, user_pool_id]) => user_pool(ctx, region, user_pool_id).await,
        ("APP_RUNNER_SERVICE", _) => app_runner_service(ctx, region, resource_arn).await,
        ("VERIFIED_ACCESS_INSTANCE", [_, instance_id]) => {
            verified_access_instance(ctx, region, instance_id).await
        }
        ("AMPLIFY", [_, app_id]) => amplify_app(ctx, region, app_id).await,
        ("AGENTCORE_GATEWAY", [_, gateway_id]) => agentcore_gateway(ctx, region, gateway_id).await,
        // A form the table matched but no arm above reads: nothing was asked, so
        // nothing is known.
        _ => Retrieved::Unknown,
    };
    ::tracing::debug!(
        resource_type = kind,
        retrieved = ?retrieved,
        "the service that owns the protected resource was asked about it"
    );
    retrieved
}

/// The Region `resource_arn` lives in and the slash-separated segments of its resource
/// part, or `None` when it is no well-formed ARN or carries no Region label to ask an
/// endpoint in.
///
/// The fields come from the ONE parse this tree shares
/// ([`::service_common::arn::parse`]); the leading slash an API Gateway stage's resource
/// part opens with is dropped, so the segments line up with the forms
/// `crate::state::PROTECTED_RESOURCE_FORMS` matches.
fn addressed(resource_arn: &str) -> Option<(&str, Vec<&str>)> {
    let arn = ::service_common::arn::parse(resource_arn)?;
    let region = region_label(arn.region)?;
    Some((
        region,
        arn.resource.trim_start_matches('/').split('/').collect(),
    ))
}

/// Whether Elastic Load Balancing holds the load balancer `load_balancer_arn`.
///
/// `DescribeLoadBalancers` takes the ARN itself and answers
/// `LoadBalancerNotFoundException` for one it holds none of — "the specified load
/// balancer does not exist" — which is the ABSENT answer; a selection that comes back
/// empty says the same thing.
async fn load_balancer(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    load_balancer_arn: &str,
) -> Retrieved {
    let client = in_process_client!(
        aws_sdk_elasticloadbalancingv2,
        "elasticloadbalancing",
        ctx,
        region
    );
    match client
        .describe_load_balancers()
        .load_balancer_arns(load_balancer_arn)
        .send()
        .await
    {
        Ok(described) => reported(!described.load_balancers().is_empty()),
        Err(error) => match error.as_service_error() {
            Some(::aws_sdk_elasticloadbalancingv2::operation::describe_load_balancers::DescribeLoadBalancersError::LoadBalancerNotFoundException(_)) => Retrieved::Absent,
            _ => unanswered(&error),
        },
    }
}

/// Whether API Gateway holds the stage `stage_name` of the REST API `rest_api_id`.
///
/// `GetStage` answers `NotFoundException` for a stage it holds none of, which is the
/// ABSENT answer — and it answers the same for every stage name of an api-id that
/// service holds nothing for, so WHICH of the two absences this is comes from asking it
/// for the API the stage is named under: an API it holds and no such stage of it is an
/// absence that service STATED ([`Retrieved::AbsentFromItsParent`]), while an API it
/// holds nothing for leaves the stage a resource nothing could be retrieved about.
async fn api_gateway_stage(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    rest_api_id: &str,
    stage_name: &str,
) -> Retrieved {
    let client = in_process_client!(aws_sdk_apigateway, "apigateway", ctx, region);
    match client
        .get_stage()
        .rest_api_id(rest_api_id)
        .stage_name(stage_name)
        .send()
        .await
    {
        Ok(_) => Retrieved::Held,
        Err(error) => match error.as_service_error() {
            Some(::aws_sdk_apigateway::operation::get_stage::GetStageError::NotFoundException(
                _,
            )) => match client.get_rest_api().rest_api_id(rest_api_id).send().await {
                Ok(_) => Retrieved::AbsentFromItsParent,
                // The API itself is not there, or nothing answered about it. The stage's
                // absence is not in doubt either way — `GetStage` is what stated it — so
                // what this read decides is only WHICH absence it is, and an answer that
                // decides nothing leaves the weaker of the two: a target nothing could be
                // retrieved about, never a target that looks present.
                Err(error) => {
                    ::tracing::debug!(
                        error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                        "the API the absent stage is named under is not one its owner handed over"
                    );
                    Retrieved::Absent
                }
            },
            _ => unanswered(&error),
        },
    }
}

/// Whether AppSync holds the GraphQL API `api_id`. `GetGraphqlApi` is bound to
/// `GET /v1/apis/{apiId}` and answers `NotFoundException` for one it holds none of.
async fn graphql_api(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    api_id: &str,
) -> Retrieved {
    absent_when(
        owning_service_read(ctx, &graphql_api_read(region, api_id)).await,
        NOT_FOUND_EXCEPTION,
    )
}

/// `GetGraphqlApi` as AppSync's model binds it
/// (`smithy_query(query="operation",operation="GetGraphqlApi")` over
/// `services/service-com-amazonaws-appsync-awsdeepdishcontrolplaneservice/smithy-model/`).
fn graphql_api_read<'a>(region: &'a str, api_id: &str) -> Read<'a> {
    Read {
        signing_name: "appsync",
        endpoint_prefix: "appsync",
        region,
        bound: Bound::Rest {
            method: "GET",
            path: format!("/v1/apis/{}", label(api_id)),
        },
    }
}

/// Whether Amazon Cognito holds the user pool `user_pool_id`. `DescribeUserPool` is an
/// `awsJson1_1` read of the `AWSCognitoIdentityProviderService` target and answers
/// `ResourceNotFoundException` for one it holds none of.
async fn user_pool(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    user_pool_id: &str,
) -> Retrieved {
    absent_when(
        owning_service_read(ctx, &user_pool_read(region, user_pool_id)).await,
        RESOURCE_NOT_FOUND_EXCEPTION,
    )
}

/// `DescribeUserPool` as Amazon Cognito's model binds it: an `awsJson1_1` operation of the
/// `AWSCognitoIdentityProviderService` shape, whose input member is `UserPoolId`
/// (`smithy_query(query="operation",operation="DescribeUserPool")` over
/// `services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/smithy-model/`).
fn user_pool_read<'a>(region: &'a str, user_pool_id: &str) -> Read<'a> {
    Read {
        signing_name: "cognito-idp",
        endpoint_prefix: "cognito-idp",
        region,
        bound: Bound::Rpc {
            target: "AWSCognitoIdentityProviderService.DescribeUserPool",
            body: ::serde_json::json!({ "UserPoolId": user_pool_id }).to_string(),
            media_type: AWS_JSON_1_1,
        },
    }
}

/// Whether App Runner holds the service `service_arn`. `DescribeService` is an
/// `awsJson1_0` read that takes the ARN itself and answers `ResourceNotFoundException`
/// for one it holds none of.
async fn app_runner_service(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    service_arn: &str,
) -> Retrieved {
    absent_when(
        owning_service_read(ctx, &app_runner_service_read(region, service_arn)).await,
        RESOURCE_NOT_FOUND_EXCEPTION,
    )
}

/// `DescribeService` as App Runner's model binds it: an `awsJson1_0` operation of the
/// `AppRunner` shape, whose input member is `ServiceArn`
/// (`smithy_query(query="operation",operation="DescribeService")` over
/// `services/service-com-amazonaws-apprunner-apprunner/smithy-model/`).
fn app_runner_service_read<'a>(region: &'a str, service_arn: &str) -> Read<'a> {
    Read {
        signing_name: "apprunner",
        endpoint_prefix: "apprunner",
        region,
        bound: Bound::Rpc {
            target: "AppRunner.DescribeService",
            body: ::serde_json::json!({ "ServiceArn": service_arn }).to_string(),
            media_type: AWS_JSON_1_0,
        },
    }
}

/// Whether Amazon EC2 holds the Verified Access instance `instance_id`.
///
/// `DescribeVerifiedAccessInstances` reports the instances of a selection, so an empty
/// answer is the ABSENT one: the account holds no instance of that identifier. Amazon EC2
/// also says it holds none by REFUSING a report that names an identifier it holds nothing
/// for, with the not-found error code for that resource family
/// ([`EC2_VERIFIED_ACCESS_INSTANCE_NOT_FOUND`]) — a refusal that is still the owning
/// service's answer about the resource, so it is read as ABSENT rather than as a hop that
/// said nothing.
async fn verified_access_instance(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    instance_id: &str,
) -> Retrieved {
    let client = in_process_client!(aws_sdk_ec2, "ec2", ctx, region);
    match client
        .describe_verified_access_instances()
        .verified_access_instance_ids(instance_id)
        .send()
        .await
    {
        Ok(described) => reported(!described.verified_access_instances().is_empty()),
        Err(error) => match error.code() {
            Some(EC2_VERIFIED_ACCESS_INSTANCE_NOT_FOUND) => Retrieved::Absent,
            _ => unanswered(&error),
        },
    }
}

/// The error code Amazon EC2 refuses a request naming a Verified Access instance identifier
/// it holds no instance for with: `Invalid<resource>Id.NotFound`, the code form EC2 reports
/// an identifier of a resource it does not hold by.
///
/// Read off the ERROR rather than off a modelled exception variant because an ec2Query
/// refusal carries its code and no modelled error shape, which is why the SDK surfaces it
/// here as an error code.
const EC2_VERIFIED_ACCESS_INSTANCE_NOT_FOUND: &str = "InvalidVerifiedAccessInstanceId.NotFound";

/// Whether Amplify holds the application `app_id`. `GetApp` is bound to
/// `GET /apps/{appId}` and answers `NotFoundException` for one it holds none of.
async fn amplify_app(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    app_id: &str,
) -> Retrieved {
    absent_when(
        owning_service_read(ctx, &amplify_app_read(region, app_id)).await,
        NOT_FOUND_EXCEPTION,
    )
}

/// `GetApp` as Amplify's model binds it
/// (`smithy_query(query="operation",operation="GetApp")` over
/// `services/service-com-amazonaws-amplify-amplify/smithy-model/`).
fn amplify_app_read<'a>(region: &'a str, app_id: &str) -> Read<'a> {
    Read {
        signing_name: "amplify",
        endpoint_prefix: "amplify",
        region,
        bound: Bound::Rest {
            method: "GET",
            path: format!("/apps/{}", label(app_id)),
        },
    }
}

/// Whether Bedrock AgentCore holds the gateway `gateway_id`. `GetGateway` is bound to
/// `GET /gateways/{gatewayIdentifier}/` and answers `ResourceNotFoundException` for one it
/// holds none of.
async fn agentcore_gateway(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    gateway_id: &str,
) -> Retrieved {
    absent_when(
        owning_service_read(ctx, &agentcore_gateway_read(region, gateway_id)).await,
        RESOURCE_NOT_FOUND_EXCEPTION,
    )
}

/// `GetGateway` as Bedrock AgentCore Control's model binds it
/// (`smithy_query(query="operation",operation="GetGateway")` and
/// `smithy_query(query="service_info")` over
/// `services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/`).
///
/// The host label its endpoints are addressed by (`endpointPrefix`,
/// `bedrock-agentcore-control`) is not the signing name it authenticates under
/// (`sigv4Name`, `bedrock-agentcore`), so the read states both.
fn agentcore_gateway_read<'a>(region: &'a str, gateway_id: &str) -> Read<'a> {
    Read {
        signing_name: "bedrock-agentcore",
        endpoint_prefix: "bedrock-agentcore-control",
        region,
        bound: Bound::Rest {
            method: "GET",
            path: format!("/gateways/{}/", label(gateway_id)),
        },
    }
}

/// The error shape a `restJson1` owning service of this family names when it holds no such
/// resource.
const NOT_FOUND_EXCEPTION: &str = "NotFoundException";

/// The error shape the other owning services of this family name for the same thing.
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";

/// [`Retrieved`] for what one owning-service read answered: ABSENT only where that service
/// named `absent_shape`, which is its own "I hold no such resource".
///
/// Every other answer is a hop that said nothing about the resource — a refusal of the read
/// under some other shape (the service is mounted but refused for another reason, or no
/// service answered to the name at all) and a hop that was not answered alike — so WAF
/// cannot report a resource missing that nothing was asked about.
fn absent_when(answered: Answer, absent_shape: &str) -> Retrieved {
    match answered {
        Answer::Held => Retrieved::Held,
        Answer::Named(shape) if shape == absent_shape => Retrieved::Absent,
        Answer::Named(shape) => {
            ::tracing::debug!(
                error_shape = %shape,
                "the service that owns the protected resource refused the read under another \
                 shape"
            );
            Retrieved::Unknown
        }
        Answer::Unanswered(why) => {
            ::tracing::debug!(
                error = %why,
                "the service that owns the protected resource did not answer about it"
            );
            Retrieved::Unknown
        }
    }
}

/// The outcome for a read that REPORTS the resources of a selection: `held` says
/// whether the selection came back with any.
fn reported(held: bool) -> Retrieved {
    if held {
        Retrieved::Held
    } else {
        Retrieved::Absent
    }
}

/// [`Retrieved::Unknown`] for a hop that was not answered, with the reason traced.
///
/// At `debug`: an emulator that does not mount the owning service answers every such
/// hop this way, which is a property of the deployment rather than of the request.
fn unanswered(error: &impl ::std::error::Error) -> Retrieved {
    ::tracing::debug!(
        error = %::aws_smithy_types::error::display::DisplayErrorContext(error),
        "the service that owns the protected resource did not answer about it"
    );
    Retrieved::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::owning_service_reads::request_for;

    /// One row: the read a resource form is retrieved by, and what the owning service's own
    /// model says that read is.
    struct Row {
        /// Which resource form is being retrieved.
        case: &'static str,
        /// The read this service puts for it.
        read: Read<'static>,
        /// The method that service's model binds the read to.
        method: &'static str,
        /// The URI it is addressed at, host label and path both.
        uri: &'static str,
        /// `(name, value)` of every header the read carries beyond `host`.
        headers: &'static [(&'static str, &'static str)],
        /// The document it carries, empty for a read that sends none.
        body: &'static str,
    }

    /// RULE: each protected-resource form is retrieved by the ONE read the owning service's
    /// model binds — its method and path, or its `X-Amz-Target` and request document — at a
    /// host whose first label is that service's `endpointPrefix`.
    ///
    /// The rows are every form this service puts together itself, which spans both wire
    /// protocols they are bound on (`restJson1` and the two `awsJson` versions), a path with
    /// a trailing slash and one without, and a service whose host label differs from its
    /// signing name.
    #[test]
    fn each_form_is_read_the_way_its_owning_services_model_binds_it() {
        let rows = &[
            Row {
                case: "an AppSync GraphQL API",
                read: graphql_api_read("us-east-1", "abcdefghijklmnopqrstuvwxyz"),
                method: "GET",
                uri: "https://appsync.us-east-1.amazonaws.com/v1/apis/abcdefghijklmnopqrstuvwxyz",
                headers: &[("accept", "application/json")],
                body: "",
            },
            Row {
                case: "an Amplify application",
                read: amplify_app_read("eu-west-2", "d1abcdefghij"),
                method: "GET",
                uri: "https://amplify.eu-west-2.amazonaws.com/apps/d1abcdefghij",
                headers: &[("accept", "application/json")],
                body: "",
            },
            Row {
                case: "a Bedrock AgentCore gateway",
                read: agentcore_gateway_read("ap-southeast-2", "my-gateway-0123456789"),
                method: "GET",
                uri: "https://bedrock-agentcore-control.ap-southeast-2.amazonaws.com\
                      /gateways/my-gateway-0123456789/",
                headers: &[("accept", "application/json")],
                body: "",
            },
            Row {
                case: "an Amazon Cognito user pool",
                read: user_pool_read("us-west-2", "us-west-2_AbCdEf123"),
                method: "POST",
                uri: "https://cognito-idp.us-west-2.amazonaws.com/",
                headers: &[
                    ("content-type", "application/x-amz-json-1.1"),
                    (
                        "x-amz-target",
                        "AWSCognitoIdentityProviderService.DescribeUserPool",
                    ),
                ],
                body: r#"{"UserPoolId":"us-west-2_AbCdEf123"}"#,
            },
            Row {
                case: "an App Runner service",
                read: app_runner_service_read(
                    "us-east-2",
                    "arn:aws:apprunner:us-east-2:123456789012:service/web/0123456789abcdef",
                ),
                method: "POST",
                uri: "https://apprunner.us-east-2.amazonaws.com/",
                headers: &[
                    ("content-type", "application/x-amz-json-1.0"),
                    ("x-amz-target", "AppRunner.DescribeService"),
                ],
                body: concat!(
                    r#"{"ServiceArn":"arn:aws:apprunner:us-east-2:123456789012:service"#,
                    r#"/web/0123456789abcdef"}"#
                ),
            },
        ];
        for row in rows {
            let case = row.case;
            let request = request_for(&row.read)
                .unwrap_or_else(|error| panic!("case {case:?}: the read must build: {error}"));
            let actual = request.method().as_str();
            assert_eq!(
                actual, row.method,
                "case {case:?}: expected the method {:?}, got {actual:?}",
                row.method
            );
            let actual = request.uri().to_string();
            assert_eq!(
                actual, row.uri,
                "case {case:?}: expected the URI {:?}, got {actual:?}",
                row.uri
            );
            // The authority is named in the `host` header as well, which is what the
            // signature is computed over.
            let authority = request
                .uri()
                .authority()
                .map(ToString::to_string)
                .unwrap_or_default();
            let actual = request
                .headers()
                .get("host")
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default();
            assert_eq!(
                actual, authority,
                "case {case:?}: expected the host header to name {authority:?}, got {actual:?}"
            );
            for (name, expected) in row.headers {
                let actual = request
                    .headers()
                    .get(*name)
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or_default();
                assert_eq!(
                    &actual, expected,
                    "case {case:?}: expected the {name} header {expected:?}, got {actual:?}"
                );
            }
            let actual = String::from_utf8_lossy(request.body()).into_owned();
            assert_eq!(
                actual, row.body,
                "case {case:?}: expected the document {:?}, got {actual:?}",
                row.body
            );
        }
    }

    /// RULE: a read is ABSENT only where the owning service named ITS OWN "I hold no such
    /// resource" shape; every other answer — a refusal under another shape, an answer naming
    /// no shape at all, a hop nothing answered — says nothing about the resource.
    #[test]
    fn only_the_owning_services_own_not_found_shape_is_absent() {
        // The rows differ along what came back: the awaited shape, a sibling service's
        // spelling of the same idea, a refusal of another class, an answer naming no shape,
        // a success, and a hop that was not answered.
        let rows: &[(&str, Answer, &str, Retrieved)] = &[
            (
                "the shape the service names for a resource it holds none of",
                Answer::Named("NotFoundException".to_string()),
                NOT_FOUND_EXCEPTION,
                Retrieved::Absent,
            ),
            (
                "the other spelling of that shape, for the services that use it",
                Answer::Named("ResourceNotFoundException".to_string()),
                RESOURCE_NOT_FOUND_EXCEPTION,
                Retrieved::Absent,
            ),
            (
                "a sibling service's spelling, which is not this service's",
                Answer::Named("ResourceNotFoundException".to_string()),
                NOT_FOUND_EXCEPTION,
                Retrieved::Unknown,
            ),
            (
                "a refusal of another class",
                Answer::Named("AccessDeniedException".to_string()),
                NOT_FOUND_EXCEPTION,
                Retrieved::Unknown,
            ),
            (
                "no service answered to the name",
                Answer::Named("UnknownService".to_string()),
                RESOURCE_NOT_FOUND_EXCEPTION,
                Retrieved::Unknown,
            ),
            (
                "an answer naming no shape at all",
                Answer::Unanswered("the owning service answered 500 naming no error shape".to_string()),
                NOT_FOUND_EXCEPTION,
                Retrieved::Unknown,
            ),
            (
                "the service answered with the resource",
                Answer::Held,
                NOT_FOUND_EXCEPTION,
                Retrieved::Held,
            ),
            (
                "the hop was not answered",
                Answer::Unanswered("the transport did not answer".to_string()),
                RESOURCE_NOT_FOUND_EXCEPTION,
                Retrieved::Unknown,
            ),
        ];
        for (case, answered, absent_shape, expected) in rows {
            let actual = absent_when(answered.clone(), absent_shape);
            assert_eq!(
                &actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
