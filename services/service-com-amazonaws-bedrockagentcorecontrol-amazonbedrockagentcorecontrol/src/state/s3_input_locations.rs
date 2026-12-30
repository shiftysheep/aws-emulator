// SPDX-License-Identifier: CC0-1.0

//! The Amazon S3 locations a create of this control plane is CONFIGURED WITH, resolved
//! against the object store that owns them before anything is persisted.
//!
//! Several members of this service carry an Amazon S3 address the service itself has to
//! READ to make the resource work at all: the enterprise-policy files a browser installs
//! ("the location of the enterprise policy file", `smithy_query
//! shape=BrowserEnterprisePolicy`), the API schema or tool schema a gateway target exposes
//! its tools from ("the Amazon S3 location of the tool schema. This location contains the
//! schema definition file", `smithy_query shape=ApiSchemaConfiguration,ToolSchema,
//! McpToolSchemaConfiguration,HttpApiSchemaConfiguration`), and the private CA certificate
//! a target's TLS verification stands on ("a reference to a PEM-encoded private CA
//! certificate stored as an Amazon S3 object", `smithy_query
//! shape=S3CertificateConfiguration`). One member carries an address the service WRITES
//! into instead: the destination browser recordings are stored at ("the Amazon S3 location
//! where browser recordings are stored", `smithy_query shape=RecordingConfig`).
//!
//! THE RULE, one level above any one member: an Amazon S3 location a create is configured
//! with is resolved while the call is served, and a request whose location the object store
//! cannot serve is refused with the operation's modelled `ValidationException` and persists
//! nothing. Which QUESTION settles it follows what the service does with the location:
//!
//! * a location it READS has to HOLD the object, so the store is asked for that object;
//! * a location it WRITES into has to be WRITABLE, so the service writes into it — the
//!   destination's own access check ([`store_recording_access_check`]), decided against the
//!   permissions in force on the resource's execution role — because the objects a
//!   destination will hold are not there yet and a bucket that merely exists is not one the
//!   service may deliver into.
//!
//! Each refusal is worded as this service words that member's own refusal, around the
//! values the request carried, and names the member in the `fieldList` the error shape
//! declares for exactly that. It is the same resolution the agent runtime's code artifact
//! already gets ([`super::code_object_is_absent`]), so this service cannot accept an
//! unusable location in one member and refuse it in another.
//!
//! Only what the object store ANSWERED refuses a request. An emulator assembled with no
//! object storage to ask, an answer that is about something other than the caller's address,
//! and a transport that answered nothing all establish NOTHING, so the create is served and
//! the location is stored as it stands — a refusal is grounded in what the owning service
//! said, never assumed from silence, which is the rule every cross-service pre-condition of
//! this tree follows.
//!
//! Nothing here reaches the network: every question goes over the in-process hop every
//! emulated service reaches another through, so no socket is opened and no address a
//! request body names is contacted.
//!
//! Re-exported from [`crate::state`], so a handler names `crate::state::…` for these
//! exactly as it does for the records they are about.

use ::aws_smithy_schema_server::constraints::path;

use super::VALIDATION_REASON_FIELD_VALIDATION_FAILED;
use crate::ops::types::{
    ApiSchemaConfiguration, BrowserEnterprisePolicy, CertificateConfiguration,
    HttpTargetConfiguration, McpTargetConfiguration, McpToolSchemaConfiguration, RecordingConfig,
    ResourceLocation, S3Location, TargetConfiguration, ToolSchema, ValidationException,
    ValidationExceptionField,
};

/// The member path `CreateBrowser` carries the enterprise policy files in, up to the list
/// itself; the element's position and the step into it are appended per entry, in the
/// spelling the framework's own refusals use ([`path::element`]).
const ENTERPRISE_POLICIES_MEMBER: &str = "enterprisePolicies";

/// The member path the location of ONE enterprise policy stands at under its list element:
/// the `s3` variant of the `ResourceLocation` union the member targets.
const POLICY_LOCATION_MEMBER: &str = "location.s3";

/// The member path `CreateBrowser` carries the recording destination in.
const RECORDING_LOCATION_MEMBER: &str = "recording.s3Location";

/// The member path the gateway-target operations carry the private CA certificates in, up
/// to the list itself, read the way [`ENTERPRISE_POLICIES_MEMBER`] is.
const CERTIFICATE_CONFIGURATIONS_MEMBER: &str = "certificateConfigurations";

/// The member path the `s3` variant of ONE certificate configuration stands at under its
/// list element.
const CERTIFICATE_S3_MEMBER: &str = "s3";

/// The member path the gateway-target operations carry the target configuration in, which
/// every schema address below hangs off.
const TARGET_CONFIGURATION_MEMBER: &str = "targetConfiguration";

/// The member name the `s3` variant of every schema union carries, so the paths below spell
/// it once.
const S3_VARIANT: &str = "s3";

/// Amazon S3's own write of one object: the call a delivery into a destination makes, and so
/// the action a destination's access check is decided for.
const DESTINATION_WRITE_ACTION: &str = "s3:PutObject";

/// The name of the object this service stores under a recording destination to establish
/// that it can deliver recordings there.
///
/// AWS publishes no name for it, so this one is the emulator's own; WHERE it stands — under
/// the prefix the destination names — is the configuration's, which is how an operator sees
/// in a listing that the service reached the destination at all.
pub const RECORDING_ACCESS_CHECK_OBJECT: &str = "access-check";

/// The partition an Amazon S3 ARN of a destination carries when the resource's execution
/// role names none this emulator can read.
const DEFAULT_PARTITION: &str = "aws";

/// Why a request naming an Amazon S3 OBJECT this account's object storage does not hold is
/// refused, for a member that names the object by its bucket and key: fixed text around the
/// two values the request carried.
///
/// The sentence this service's RECORDED refusal of such a member carries. It is not the one
/// the agent runtime's code artifact is refused in ([`super::CODE_OBJECT_ABSENT_MESSAGE`],
/// "S3 object not found in bucket"), which is that member's own recorded wording and stays
/// as it is: the two members are refused by different paths of the real service, and each
/// one's sentence is the one its own recording carries rather than a wording this crate
/// chose for both.
#[must_use]
pub fn s3_object_not_found_message(bucket: &str, key: &str) -> String {
    format!("S3 object not found - bucket: {bucket}, key: {key}")
}

/// The same for a member that names the object by an `s3://` URI, which the real service
/// refuses in its own sentence: fixed text around the URI the request carried, exactly as it
/// spelled it.
#[must_use]
pub fn s3_uri_not_found_message(uri: &str) -> String {
    format!("The provided S3 URI {uri} does not exist")
}

/// Why a request naming an Amazon S3 location this service's own read could not reach is
/// refused: the destination as an `s3://` URI of the bucket and prefix the request carried.
///
/// The sentence the recorded refusal of an unreachable recording destination carries. It
/// lumps "not there" with "in another Region" because from the service's side those are one
/// fact about a destination it could not reach.
#[must_use]
pub fn s3_location_absent_message(bucket: &str, prefix: &str) -> String {
    format!(
        "S3 location '{}' does not exist or is in a different region",
        destination_uri(bucket, prefix)
    )
}

/// Why a request naming a destination the resource's execution role may not WRITE into is
/// refused: which role was refused, and the destination it was refused for.
///
/// The sentence the recorded refusal of such a destination carries, and told apart from
/// [`s3_location_absent_message`] because the two are different facts about the destination
/// which a caller fixes differently — one by creating the bucket, the other by granting the
/// role the write.
#[must_use]
pub fn s3_location_withheld_message(role_arn: &str, bucket: &str, prefix: &str) -> String {
    format!(
        "The execution role '{role_arn}' does not have permission to write to S3 location \
         '{}'",
        destination_uri(bucket, prefix)
    )
}

/// The destination `bucket`/`prefix` as the `s3://` URI a refusal names it by.
///
/// A destination is a PLACE objects are written under rather than one object, so the URI
/// ends at the key separator whether or not the prefix the request carried did: the same
/// place is written both ways, and the one spelling is what a client reconciles against its
/// own grant.
fn destination_uri(bucket: &str, prefix: &str) -> String {
    if prefix.is_empty() || prefix.ends_with(KEY_SEPARATOR) {
        return format!("s3://{bucket}/{prefix}");
    }
    format!("s3://{bucket}/{prefix}{KEY_SEPARATOR}")
}

/// What separates one Amazon S3 key component from the next, which is what makes a prefix
/// name a place rather than one object.
const KEY_SEPARATOR: &str = "/";

/// What the `fieldList` entry of an absent-object refusal says is wrong with the member's
/// value.
const S3_OBJECT_ABSENT: &str = super::CODE_OBJECT_ABSENT;

/// What the `fieldList` entry of an absent-destination refusal says.
const S3_DESTINATION_ABSENT: &str =
    "names an Amazon S3 location this account's object storage does not hold";

/// What the `fieldList` entry of a withheld-destination refusal says.
const S3_DESTINATION_WITHHELD: &str =
    "names an Amazon S3 location this resource's execution role may not write into";

/// The modelled validation error for a member whose Amazon S3 object the store holds nothing
/// at, addressed by its bucket and key.
///
/// The member that failed is reported in the `fieldList` the shape declares for exactly
/// that, and `reason` says a field failed validation.
#[must_use]
pub fn s3_object_not_found(member: &str, bucket: &str, key: &str) -> ValidationException {
    absent_s3_address(
        &s3_object_not_found_message(bucket, key),
        member,
        S3_OBJECT_ABSENT,
    )
}

/// The same, for a member that addresses the object by an `s3://` URI.
#[must_use]
pub fn s3_uri_not_found(member: &str, uri: &str) -> ValidationException {
    absent_s3_address(&s3_uri_not_found_message(uri), member, S3_OBJECT_ABSENT)
}

/// The modelled validation error for a destination this service's own read could not reach.
#[must_use]
pub fn s3_location_absent(member: &str, bucket: &str, prefix: &str) -> ValidationException {
    absent_s3_address(
        &s3_location_absent_message(bucket, prefix),
        member,
        S3_DESTINATION_ABSENT,
    )
}

/// The modelled validation error for a destination the resource's execution role may not
/// write into.
#[must_use]
pub fn s3_location_withheld(
    member: &str,
    role_arn: &str,
    bucket: &str,
    prefix: &str,
) -> ValidationException {
    absent_s3_address(
        &s3_location_withheld_message(role_arn, bucket, prefix),
        member,
        S3_DESTINATION_WITHHELD,
    )
}

/// The one shape every refusal above takes, so they cannot drift apart.
fn absent_s3_address(message: &str, member: &str, why: &str) -> ValidationException {
    ValidationException {
        message: message.to_string(),
        reason: VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string(),
        field_list: Some(vec![ValidationExceptionField {
            name: member.to_string(),
            message: why.to_string(),
        }]),
    }
}

/// The refusal the Amazon S3 locations a `CreateBrowser` body configures earn, or `None`
/// when the object store served every one of them — and also when the body names none, or
/// there is no object storage to ask.
///
/// The POLICIES are resolved first and the recording destination after: a browser installs
/// its policy files to run at all, while the recording is where its sessions are delivered,
/// so a body whose policy object is not there is answered about that rather than about the
/// destination beside it.
///
/// `execution_role_arn` is the role the browser accesses other services as, which is the
/// principal the destination's access check is decided for.
///
/// Call it with NO store guard held — it awaits.
pub async fn unresolved_browser_s3_inputs(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    enterprise_policies: Option<&[BrowserEnterprisePolicy]>,
    recording: Option<&RecordingConfig>,
    execution_role_arn: Option<&str>,
) -> Option<ValidationException> {
    for (index, policy) in enterprise_policies.unwrap_or_default().iter().enumerate() {
        let ResourceLocation::S3(location) = &policy.location;
        if super::object_storage_holds_nothing_at(ctx, region, location).await {
            // The element's 1-based position, in the spelling every refusal of this
            // framework names a collection position by.
            let element = path::element(index + 1);
            return Some(s3_object_not_found(
                &format!("{ENTERPRISE_POLICIES_MEMBER}.{element}.{POLICY_LOCATION_MEMBER}"),
                &location.bucket,
                &location.prefix,
            ));
        }
    }
    let destination = recording?.s3_location.as_ref()?;
    unreachable_recording_destination(ctx, region, destination, execution_role_arn).await
}

/// The refusal the recording destination `destination` earns, or `None` when this service
/// established that it can deliver there — and also when nothing was established at all.
///
/// A DESTINATION is not resolved by asking whether its bucket exists: the recordings are
/// written under the prefix once sessions run, so the service WRITES into it
/// ([`store_recording_access_check`]) and the object that write leaves behind is an ordinary
/// object of the bucket, which is how an operator sees that the destination was reached. The
/// write is decided first against the permissions in force on the browser's execution role,
/// so a prefix outside that role's write grant is never written and the create is refused.
async fn unreachable_recording_destination(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    destination: &S3Location,
    execution_role_arn: Option<&str>,
) -> Option<ValidationException> {
    let key = ::service_common::s3_access_check::check_object_key(
        &destination.prefix,
        RECORDING_ACCESS_CHECK_OBJECT,
    );
    if let Some(role_arn) = execution_role_arn {
        if destination_write_is_withheld(ctx, region, destination, role_arn, &key).await {
            return Some(s3_location_withheld(
                RECORDING_LOCATION_MEMBER,
                role_arn,
                &destination.bucket,
                &destination.prefix,
            ));
        }
    }
    let checked = store_recording_access_check(ctx, region, &destination.bucket, &key).await;
    // Only the store ANSWERING that it cannot take the write refuses the create: an emulator
    // with no object storage mounted, and any answer that is about something other than this
    // location, establish nothing (see the module docs).
    matches!(
        checked,
        ::service_common::s3_access_check::CheckedLocation::BucketAbsent
            | ::service_common::s3_access_check::CheckedLocation::Denied
    )
    .then(|| {
        s3_location_absent(
            RECORDING_LOCATION_MEMBER,
            &destination.bucket,
            &destination.prefix,
        )
    })
}

/// Store the object that establishes this service can deliver recordings under `key` of
/// `bucket`, and report what that write established.
///
/// Both halves are the workspace's own — where the object stands under a destination's path
/// and the write itself, with the trace an object store that would not take it earns
/// ([`::service_common::s3_access_check`]) — over the one in-process hop every emulated
/// service reaches Amazon S3 through, so nothing here opens a socket or resolves a name.
/// What this service states is the object's NAME ([`RECORDING_ACCESS_CHECK_OBJECT`]).
///
/// Call it with NO store guard held — it awaits.
pub async fn store_recording_access_check(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bucket: &str,
    key: &str,
) -> ::service_common::s3_access_check::CheckedLocation {
    let client = ::service_common::s3_client::s3_client(ctx.callback(), region);
    // No checksum algorithm is asked for: this service's own delivery declares none, so the
    // object store records its default for an object stored without one.
    ::service_common::s3_access_check::store_check_object(&client, bucket, key, None).await
}

/// Whether the permissions in force on `role_arn` WITHHOLD the write of `key` into
/// `destination`.
///
/// The question is the tree's ONE reading of an Amazon S3 call made under a caller-supplied
/// role ([`::service_common::s3_object_authorization`]): the role's own documents are decided
/// by the service that HOLDS them, the bucket's policy by that crate's one evaluation of a
/// policy document, and the two are weighed the way IAM weighs them within one account. Only
/// what was ANSWERED withholds the write; a role this emulator's IAM holds nothing under, and
/// an emulator with no IAM to ask, establish nothing.
async fn destination_write_is_withheld(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    destination: &S3Location,
    role_arn: &str,
    key: &str,
) -> bool {
    let document = ::service_common::s3_object_authorization::bucket_policy_document(
        ctx.callback(),
        region,
        &destination.bucket,
    )
    .await;
    ::service_common::s3_object_authorization::call_decision(
        ctx.callback(),
        region,
        role_arn,
        // The spelling a bucket policy written to open a bucket to the SERVICE names the
        // writer by, beside the role's own ARN.
        &[super::SERVICE_PRINCIPAL.to_string()],
        document.as_deref(),
        DESTINATION_WRITE_ACTION,
        &destination_object_arn(role_arn, &destination.bucket, key),
    )
    .await
    .is_some_and(|said| said != ::service_common::iam_authorization::Decision::Allowed)
}

/// The ARN of the object a destination's write addresses, in the partition the resource's
/// execution role carries — the resource a statement about that write names.
fn destination_object_arn(role_arn: &str, bucket: &str, key: &str) -> String {
    let partition = ::service_common::arn::parse(role_arn)
        .map_or(DEFAULT_PARTITION, |parsed| parsed.partition);
    format!("arn:{partition}:s3:::{bucket}/{key}")
}

/// The refusal the Amazon S3 objects a gateway target's configuration names earn, or `None`
/// when the object store resolved every one of them — and also when the configuration names
/// none, or there is no object storage to ask.
///
/// Both operations that STORE a target configuration ask this — `CreateGatewayTarget` and
/// `UpdateGatewayTarget` — because each one writes the whole configuration, so a target
/// whose schema cannot be read is refused rather than stored as a target exposing tools
/// nothing could ever serve.
///
/// Call it with NO store guard held — it awaits.
pub async fn unresolved_target_s3_objects(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    configuration: &TargetConfiguration,
    certificate_configurations: Option<&[CertificateConfiguration]>,
) -> Option<ValidationException> {
    if let Some((member, uri)) = target_schema_object(configuration) {
        if object_is_absent(ctx, region, uri).await {
            return Some(s3_uri_not_found(
                &format!("{TARGET_CONFIGURATION_MEMBER}.{member}"),
                uri,
            ));
        }
    }
    for (index, certificate) in certificate_configurations
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        let CertificateConfiguration::S3(stored) = certificate else {
            continue;
        };
        if object_is_absent(ctx, region, &stored.uri).await {
            let element = path::element(index + 1);
            return Some(s3_uri_not_found(
                &format!("{CERTIFICATE_CONFIGURATIONS_MEMBER}.{element}.{CERTIFICATE_S3_MEMBER}"),
                &stored.uri,
            ));
        }
    }
    None
}

/// The Amazon S3 URI a target configuration's SCHEMA stands at, with the member path through
/// the configuration to it — and `None` for a configuration whose schema is carried inline,
/// or that names no schema at all.
///
/// Every variant of the union is named rather than caught by a wildcard, so a variant the
/// model grows has to be placed here deliberately.
fn target_schema_object(configuration: &TargetConfiguration) -> Option<(String, &str)> {
    match configuration {
        TargetConfiguration::Mcp(McpTargetConfiguration::openApiSchema(schema)) => {
            schema_uri(schema).map(|uri| (format!("mcp.openApiSchema.{S3_VARIANT}"), uri))
        }
        TargetConfiguration::Mcp(McpTargetConfiguration::smithyModel(schema)) => {
            schema_uri(schema).map(|uri| (format!("mcp.smithyModel.{S3_VARIANT}"), uri))
        }
        TargetConfiguration::Mcp(McpTargetConfiguration::Lambda(lambda)) => {
            match &lambda.tool_schema {
                ToolSchema::S3(stored) => stored
                    .uri
                    .as_deref()
                    .map(|uri| (format!("mcp.lambda.toolSchema.{S3_VARIANT}"), uri)),
                ToolSchema::inlinePayload(_) => None,
            }
        }
        TargetConfiguration::Mcp(McpTargetConfiguration::mcpServer(server)) => {
            match server.mcp_tool_schema.as_ref()? {
                McpToolSchemaConfiguration::S3(stored) => stored
                    .uri
                    .as_deref()
                    .map(|uri| (format!("mcp.mcpServer.mcpToolSchema.{S3_VARIANT}"), uri)),
                McpToolSchemaConfiguration::inlinePayload(_) => None,
            }
        }
        TargetConfiguration::Http(HttpTargetConfiguration::agentcoreRuntime(runtime)) => {
            schema_uri(&runtime.schema.as_ref()?.source).map(|uri| {
                (
                    format!("http.agentcoreRuntime.schema.source.{S3_VARIANT}"),
                    uri,
                )
            })
        }
        TargetConfiguration::Http(HttpTargetConfiguration::Passthrough(passthrough)) => {
            schema_uri(&passthrough.schema.as_ref()?.source)
                .map(|uri| (format!("http.passthrough.schema.source.{S3_VARIANT}"), uri))
        }
        // A connector-backed target takes its tools from the connector this emulator
        // provides, an API Gateway target from the stage's own methods, and an inference
        // target from the provider — none of them names an object to read.
        TargetConfiguration::Mcp(
            McpTargetConfiguration::apiGateway(_) | McpTargetConfiguration::Connector(_),
        )
        | TargetConfiguration::Http(HttpTargetConfiguration::Connector(_))
        | TargetConfiguration::Inference(_) => None,
    }
}

/// The Amazon S3 URI an API schema configuration names, and `None` for one carrying the
/// schema inline.
fn schema_uri(schema: &ApiSchemaConfiguration) -> Option<&str> {
    match schema {
        ApiSchemaConfiguration::S3(stored) => stored.uri.as_deref(),
        ApiSchemaConfiguration::inlinePayload(_) => None,
    }
}

/// Whether the object store ANSWERED that it holds nothing at the `s3://` URI `uri` — the
/// tree's one reading of such an address and of the store's answer about it
/// ([`::service_common::s3_uri::object_is_absent`]), so this service resolves a URI-spelled
/// address exactly as every other one does.
async fn object_is_absent(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    uri: &str,
) -> bool {
    ::service_common::s3_uri::object_is_absent(ctx.callback(), region, uri).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        HttpApiSchemaConfiguration, McpLambdaTargetConfiguration, McpServerTargetConfiguration,
        PassthroughTargetConfiguration, RuntimeTargetConfiguration, S3Configuration,
    };

    /// An `S3Configuration` naming `uri`.
    fn at(uri: &str) -> S3Configuration {
        S3Configuration {
            uri: Some(uri.to_string()),
            bucket_owner_account_id: None,
        }
    }

    /// One row of the schema table: the case, the configuration under test, and the member
    /// path and `s3://` URI its schema object is named at (`None` for a configuration that
    /// names no object).
    type SchemaRow = (&'static str, TargetConfiguration, Option<(&'static str, &'static str)>);

    /// RULE: the schema object a target configuration names is the `s3` address of whichever
    /// schema member that configuration shape carries, reported at the member path through
    /// the configuration to it — and a configuration carrying its schema inline, or naming no
    /// schema, names no object.
    ///
    /// The rows span what the rule generalises over: every union variant of
    /// `TargetConfiguration` that can name a schema, each of the schema members
    /// (`openApiSchema`, `smithyModel`, `toolSchema`, `mcpToolSchema` and the HTTP targets'
    /// `schema.source`), the inline spelling of each, and the variants that name no object at
    /// all.
    #[test]
    fn a_target_configurations_schema_object_is_the_member_it_names_it_in() {
        let rows: Vec<SchemaRow> = vec![
            (
                "an OpenAPI schema stored as an object",
                TargetConfiguration::Mcp(McpTargetConfiguration::openApiSchema(
                    ApiSchemaConfiguration::S3(at("s3://schemas/catalog.json")),
                )),
                Some(("mcp.openApiSchema.s3", "s3://schemas/catalog.json")),
            ),
            (
                "an OpenAPI schema carried inline",
                TargetConfiguration::Mcp(McpTargetConfiguration::openApiSchema(
                    ApiSchemaConfiguration::inlinePayload("{\"openapi\":\"3.0.0\"}".to_string()),
                )),
                None,
            ),
            (
                "a Smithy model stored as an object",
                TargetConfiguration::Mcp(McpTargetConfiguration::smithyModel(
                    ApiSchemaConfiguration::S3(at("s3://schemas/model.json")),
                )),
                Some(("mcp.smithyModel.s3", "s3://schemas/model.json")),
            ),
            (
                "a Lambda target whose tool schema is stored as an object",
                TargetConfiguration::Mcp(McpTargetConfiguration::Lambda(
                    McpLambdaTargetConfiguration {
                        lambda_arn: "arn:aws:lambda:us-west-2:000000000000:function:tools"
                            .to_string(),
                        tool_schema: ToolSchema::S3(at("s3://schemas/tools.json")),
                        propagated_headers_encoding: None,
                    },
                )),
                Some(("mcp.lambda.toolSchema.s3", "s3://schemas/tools.json")),
            ),
            (
                "a Lambda target whose tool schema is declared inline",
                TargetConfiguration::Mcp(McpTargetConfiguration::Lambda(
                    McpLambdaTargetConfiguration {
                        lambda_arn: "arn:aws:lambda:us-west-2:000000000000:function:tools"
                            .to_string(),
                        tool_schema: ToolSchema::inlinePayload(Vec::new()),
                        propagated_headers_encoding: None,
                    },
                )),
                None,
            ),
            (
                "an MCP server pinned to a tool schema stored as an object",
                TargetConfiguration::Mcp(McpTargetConfiguration::mcpServer(
                    McpServerTargetConfiguration {
                        endpoint: "https://tools.example".to_string(),
                        mcp_tool_schema: Some(McpToolSchemaConfiguration::S3(at(
                            "s3://schemas/mcp-tools.json",
                        ))),
                        ..McpServerTargetConfiguration::default()
                    },
                )),
                Some((
                    "mcp.mcpServer.mcpToolSchema.s3",
                    "s3://schemas/mcp-tools.json",
                )),
            ),
            (
                "an MCP server that discovers its tools, pinned to no schema",
                TargetConfiguration::Mcp(McpTargetConfiguration::mcpServer(
                    McpServerTargetConfiguration {
                        endpoint: "https://tools.example".to_string(),
                        ..McpServerTargetConfiguration::default()
                    },
                )),
                None,
            ),
            (
                "an agent runtime target whose schema is stored as an object",
                TargetConfiguration::Http(HttpTargetConfiguration::agentcoreRuntime(
                    RuntimeTargetConfiguration {
                        arn: "arn:aws:bedrock-agentcore:us-west-2:000000000000:runtime/demo"
                            .to_string(),
                        qualifier: None,
                        schema: Some(HttpApiSchemaConfiguration {
                            source: ApiSchemaConfiguration::S3(at("s3://schemas/runtime.json")),
                        }),
                    },
                )),
                Some((
                    "http.agentcoreRuntime.schema.source.s3",
                    "s3://schemas/runtime.json",
                )),
            ),
            (
                "a passthrough target whose schema is stored as an object",
                TargetConfiguration::Http(HttpTargetConfiguration::Passthrough(
                    PassthroughTargetConfiguration {
                        endpoint: "https://api.example".to_string(),
                        protocol_type: "HTTP".to_string(),
                        schema: Some(HttpApiSchemaConfiguration {
                            source: ApiSchemaConfiguration::S3(at("s3://schemas/api.json")),
                        }),
                        ..PassthroughTargetConfiguration::default()
                    },
                )),
                Some(("http.passthrough.schema.source.s3", "s3://schemas/api.json")),
            ),
            (
                "a passthrough target naming no schema",
                TargetConfiguration::Http(HttpTargetConfiguration::Passthrough(
                    PassthroughTargetConfiguration {
                        endpoint: "https://api.example".to_string(),
                        protocol_type: "HTTP".to_string(),
                        ..PassthroughTargetConfiguration::default()
                    },
                )),
                None,
            ),
        ];
        for (case, configuration, expected) in rows {
            let named = target_schema_object(&configuration);
            let actual = named.as_ref().map(|(member, uri)| (member.as_str(), *uri));
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: each refusal is fixed text around the values the request carried, character for
    /// character. The expected sentences are spelled out here rather than built from the
    /// formatters under test, so a changed template fails this test.
    ///
    /// The rows span the three forms a location is named in — bucket and key, an `s3://` URI,
    /// and a destination — and, within each, the shape of the value (a flat key, a nested
    /// key, a prefix with and without a trailing separator, and a bucket root).
    #[test]
    fn a_refusal_names_the_location_the_request_carried() {
        for (case, actual, expected) in [
            (
                "an object named by bucket and a flat key",
                s3_object_not_found_message("policy-bucket", "managed.json"),
                "S3 object not found - bucket: policy-bucket, key: managed.json",
            ),
            (
                "an object named by bucket and a nested key",
                s3_object_not_found_message("policy-bucket", "policies/managed.json"),
                "S3 object not found - bucket: policy-bucket, key: policies/managed.json",
            ),
            (
                "an object named by an s3 URI",
                s3_uri_not_found_message("s3://schema-bucket/schemas/catalog.json"),
                "The provided S3 URI s3://schema-bucket/schemas/catalog.json does not exist",
            ),
            (
                "a destination whose prefix ends at a separator",
                s3_location_absent_message("recordings", "sessions/"),
                "S3 location 's3://recordings/sessions/' does not exist or is in a different \
                 region",
            ),
            (
                "a destination whose prefix does not, which names the same place",
                s3_location_absent_message("recordings", "sessions"),
                "S3 location 's3://recordings/sessions/' does not exist or is in a different \
                 region",
            ),
            (
                "a destination at the bucket root",
                s3_location_absent_message("recordings", ""),
                "S3 location 's3://recordings/' does not exist or is in a different region",
            ),
            (
                "a destination the execution role may not write into",
                s3_location_withheld_message(
                    "arn:aws:iam::000000000000:role/BrowserRole",
                    "recordings",
                    "withheld/",
                ),
                "The execution role 'arn:aws:iam::000000000000:role/BrowserRole' does not have \
                 permission to write to S3 location 's3://recordings/withheld/'",
            ),
            (
                "the same, for a prefix written without the separator",
                s3_location_withheld_message(
                    "arn:aws:iam::000000000000:role/BrowserRole",
                    "recordings",
                    "withheld",
                ),
                "The execution role 'arn:aws:iam::000000000000:role/BrowserRole' does not have \
                 permission to write to S3 location 's3://recordings/withheld/'",
            ),
        ] {
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: an absent or withheld location is refused in ONE shape whichever member named
    /// it — `FieldValidationFailed` with the member path in the `fieldList` the error shape
    /// declares for exactly that.
    #[test]
    fn every_refusal_names_the_member_that_failed() {
        let rows: [(&str, ValidationException, &str, &str); 4] = [
            (
                "a browser policy object",
                s3_object_not_found(
                    "enterprisePolicies.1.member.location.s3",
                    "policies",
                    "managed.json",
                ),
                "enterprisePolicies.1.member.location.s3",
                S3_OBJECT_ABSENT,
            ),
            (
                "a gateway target schema object",
                s3_uri_not_found(
                    "targetConfiguration.mcp.openApiSchema.s3",
                    "s3://schemas/catalog.json",
                ),
                "targetConfiguration.mcp.openApiSchema.s3",
                S3_OBJECT_ABSENT,
            ),
            (
                "a browser recording destination that is not there",
                s3_location_absent("recording.s3Location", "recordings", "granted/"),
                "recording.s3Location",
                S3_DESTINATION_ABSENT,
            ),
            (
                "a browser recording destination the execution role may not write into",
                s3_location_withheld(
                    "recording.s3Location",
                    "arn:aws:iam::000000000000:role/BrowserRole",
                    "recordings",
                    "withheld/",
                ),
                "recording.s3Location",
                S3_DESTINATION_WITHHELD,
            ),
        ];
        for (case, refusal, member, why) in rows {
            assert_eq!(
                refusal.reason, VALIDATION_REASON_FIELD_VALIDATION_FAILED,
                "case {case:?}: a member of the request failed validation, got {:?}",
                refusal.reason
            );
            let field = refusal
                .field_list
                .as_ref()
                .and_then(|entries| entries.first())
                .expect("the refusal names the member that failed");
            assert_eq!(
                field.name, member,
                "case {case:?}: expected the member {member:?}, got {:?}",
                field.name
            );
            assert_eq!(
                field.message, why,
                "case {case:?}: expected the field entry {why:?}, got {:?}",
                field.message
            );
        }
    }

    /// RULE: the object a destination's access check writes is named in the partition the
    /// execution role carries, under the bucket and the key the check addresses.
    #[test]
    fn a_destination_objects_arn_is_the_bucket_and_key_in_the_roles_partition() {
        for (role_arn, bucket, key, expected) in [
            (
                "arn:aws:iam::000000000000:role/BrowserRole",
                "recordings",
                "granted/access-check",
                "arn:aws:s3:::recordings/granted/access-check",
            ),
            (
                "arn:aws-us-gov:iam::210987654321:role/service-role/BrowserRole",
                "recordings",
                "access-check",
                "arn:aws-us-gov:s3:::recordings/access-check",
            ),
            (
                "not-an-arn",
                "recordings",
                "granted/access-check",
                "arn:aws:s3:::recordings/granted/access-check",
            ),
        ] {
            let built = destination_object_arn(role_arn, bucket, key);
            assert_eq!(
                built, expected,
                "case {role_arn:?}/{key:?}: expected {expected:?}, got {built:?}"
            );
        }
    }
}
