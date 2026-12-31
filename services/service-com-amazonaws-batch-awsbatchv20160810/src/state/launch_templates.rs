// SPDX-License-Identifier: CC0-1.0

//! The LAUNCH TEMPLATE a compute environment's compute resources reference, resolved against
//! the service that holds it.
//!
//! `ComputeResource$launchTemplate` is "the launch template to use for your compute resources"
//! and `LaunchTemplateSpecification` names it by `launchTemplateId` or `launchTemplateName` —
//! an Amazon EC2 resource, not one Batch holds. So a create RESOLVES it there before it stores
//! anything, with the same `DescribeLaunchTemplateVersions` call the launch of a machine reads
//! the template's document with ([`super::managed_instances`]): an environment created over a
//! template that service does not hold could back no instance, so the reference is judged where
//! the template lives rather than taken on trust.
//!
//! A refusal that service answers is RELAYED, not re-worded: the sentence Amazon EC2 stated, in
//! the rendering the SDK layer puts around a caught service exception
//! ([`::service_common::relayed_refusal::caught_exception_message`]) — the service that
//! answered, the status and error code it answered under and that answer's own request id — and
//! the whole of it inside Batch's own frontend envelope at the call site, which names the Batch
//! call being refused. The template is Amazon EC2's resource, so what it says about one it
//! cannot read is what a caller reads.
//!
//! BEST EFFORT, as every cross-service hop in this crate is: only an answer that refuses the
//! REFERENCE — one of [`LAUNCH_TEMPLATE_REFUSAL_CODES`], carrying a sentence to relay — grounds
//! a refusal. Anything else is this emulator failing to ASK (an emulator with no Amazon EC2
//! mounted beside Batch), which grounds nothing: it is reported in tracing and the create goes
//! on, so no environment is refused over a template nothing answered for.

use super::*;

/// The name the SDK layer that relays a call reports Amazon EC2 under, which is neither that
/// service's endpoint prefix nor the casing of its `sdkId`.
const EC2_RELAY_SERVICE: &str = "AmazonEC2";

/// The error codes Amazon EC2 refuses a LAUNCH TEMPLATE REFERENCE under — the two spellings for
/// a name and the two for an id (`service_com_amazonaws_ec2_amazonec2::state`'s launch-template
/// refusals) — which are the answers that say the reference itself cannot be resolved.
///
/// An answer under any other code is about something else entirely, so it is not relayed as a
/// refusal of this reference.
const LAUNCH_TEMPLATE_REFUSAL_CODES: [&str; 4] = [
    "InvalidLaunchTemplateName.NotFoundException",
    "InvalidLaunchTemplateName.MalformedException",
    "InvalidLaunchTemplateId.NotFound",
    "InvalidLaunchTemplateId.Malformed",
];

/// Resolve every launch template `resources` references against Amazon EC2, as the create does
/// before it stores anything.
///
/// Both places a reference can sit are resolved: the compute resources' own `launchTemplate`
/// and the template each of its `overrides` names, since an override "can be used to specify a
/// different launch template" and is a reference of the same kind — as many of them as the
/// member publishes ([`super::MAX_LAUNCH_TEMPLATE_OVERRIDES`]), so one create makes a bounded
/// number of calls however many overrides it lists. `Err` carries the sentence the refusal
/// states — the one Amazon EC2 answered, inside the clause naming the relayed call — for the
/// FIRST reference that service refused, so one create draws one refusal however many
/// templates it named.
pub async fn resolve_compute_resource_launch_templates(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    resources: Option<&ComputeResource>,
) -> Result<(), String> {
    let Some(template) = resources.and_then(|resources| resources.launch_template.as_ref()) else {
        return Ok(());
    };
    let client = super::managed_instances::ec2_client(callback, region);
    resolve_one(
        &client,
        template.launch_template_id.as_deref(),
        template.launch_template_name.as_deref(),
        template.version.as_deref(),
    )
    .await?;
    for stated in template
        .overrides
        .as_deref()
        .unwrap_or_default()
        .iter()
        .take(MAX_LAUNCH_TEMPLATE_OVERRIDES)
    {
        resolve_one(
            &client,
            stated.launch_template_id.as_deref(),
            stated.launch_template_name.as_deref(),
            stated.version.as_deref(),
        )
        .await?;
    }
    Ok(())
}

/// Resolve ONE launch template reference, by whichever key it was stated with.
///
/// A reference that names neither key resolves to nothing to ask about: the model makes both
/// members optional, and an override may carry only the instance types it targets.
async fn resolve_one(
    client: &::aws_sdk_ec2::Client,
    launch_template_id: Option<&str>,
    launch_template_name: Option<&str>,
    version: Option<&str>,
) -> Result<(), String> {
    use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

    let named = launch_template_id
        .or(launch_template_name)
        .is_some_and(|key| !key.is_empty());
    if !named {
        return Ok(());
    }
    let mut request = client
        .describe_launch_template_versions()
        .set_launch_template_id(launch_template_id.map(str::to_string))
        .set_launch_template_name(launch_template_name.map(str::to_string));
    // "A value of `$Latest` uses the latest version of the launch template. A value of
    // `$Default` uses the default version" (`LaunchTemplateSpecification$Version`): a reference
    // that states a version is resolved AT that version, which is the document the launch of a
    // machine would read, and one that states none resolves the template's default.
    if let Some(version) = version {
        request = request.versions(version);
    }
    let error = match request.send().await {
        Ok(_) => return Ok(()),
        Err(error) => error,
    };
    let service_error = error.as_service_error();
    let code = service_error
        .and_then(ProvideErrorMetadata::code)
        .unwrap_or_default();
    let reason = service_error
        .and_then(ProvideErrorMetadata::message)
        .unwrap_or_default();
    let refused = LAUNCH_TEMPLATE_REFUSAL_CODES.contains(&code) && !reason.is_empty();
    let (true, Some(response)) = (refused, error.raw_response()) else {
        ::tracing::warn!(
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the launch template a Batch compute environment names could not be resolved, so \
             nothing about it is held against the request"
        );
        return Ok(());
    };
    let request_id = ::service_common::relayed_refusal::answered_request_id(response.headers());
    Err(::service_common::relayed_refusal::caught_exception_message(
        "",
        "",
        reason,
        ::service_common::relayed_refusal::CaughtCall {
            service: EC2_RELAY_SERVICE,
            status: response.status().as_u16(),
            code,
            request_id: &request_id,
        },
    ))
}
