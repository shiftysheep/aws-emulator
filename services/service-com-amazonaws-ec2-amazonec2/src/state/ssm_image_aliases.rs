// SPDX-License-Identifier: CC0-1.0

//! WHAT AN `ImageId` OF THE `resolve:ssm:` FORM RESOLVES TO, asked of the service that OWNS
//! Systems Manager parameters.
//!
//! "Alternatively, you can specify a Systems Manager parameter, using one of the following
//! formats. The Systems Manager parameter WILL RESOLVE TO AN AMI ID ON LAUNCH"
//! (`RequestLaunchTemplateData$ImageId`): the value is a reference to a parameter, so the
//! parameter it names is the one Parameter Store holds — the account's own and the ones AWS
//! publishes alike — and not a second catalogue kept here. Which parameter the value names is
//! Parameter Store's own reading of "the name or Amazon Resource Name (ARN) of the parameter",
//! selector included, so every documented form — `<name>`, `<name>:<version>`,
//! `<name>:<label>` and the parameter ARN in each of those three shapes — resolves wherever
//! that service resolves it, and nothing here enumerates them.
//!
//! The ask is `ssm:GetParameter`, made over the in-process callback every emulated service
//! reaches another through ([`smithy_server_runtime::OperationContext::callback`]): this
//! crate names no other service's crate, no socket is opened and nothing outside this process
//! is reachable. The endpoint URL is built by the ONE construction of that client this
//! workspace has ([`::service_common::ssm_client`]), whose only variable part is the Region
//! the request was signed for; no caller-supplied value becomes a destination, and the
//! caller's `Authorization` header is never forwarded — the credentials are the emulator's
//! own.
//!
//! An emulator assembled WITHOUT a Systems Manager can resolve nothing through it, and the
//! transport's own refusal says nothing about the parameter. Such a call answers
//! [`AliasResolution::Unknown`], and the caller falls back to the published image catalog this
//! service itself projects into that store
//! ([`super::ComAmazonawsEc2Amazonec2State::public_ssm_parameter_values`]) — so the published
//! names resolve either way and no reference is refused on evidence this emulator does not
//! have.
//!
//! A READ throughout: resolving an alias reads a parameter and writes nothing, so a launch
//! that resolves one changes nothing a later caller of either service sees.
//!
//! WHICH parameters such a reference may stand on is the other half of the ask: the value
//! behind the reference has to be an AMI id at every launch that reads it, so a parameter of
//! the ACCOUNT's own is taken only where it DECLARES that it holds one
//! ([`SSM_IMAGE_DATA_TYPE`]) and is otherwise refused
//! ([`unsupported_image_parameter_data_type`]) — while the parameters AWS itself publishes,
//! which belong to no account and which no account can write, resolve with whatever data type
//! their publisher recorded ([`admits_the_data_type`]).

use ::aws_sdk_ssm::error::ProvideErrorMetadata;

use crate::scaffolded::Scaffolded;

use super::{ComAmazonawsEc2Amazonec2State, SSM_INVALID_PARAMETER, invalid_ssm_image_aliases};

/// The error codes the in-process TRANSPORT answers when this emulator holds no Systems
/// Manager at the endpoint that was called, or when more than one of its services claims that
/// request. Either way the call reached no Parameter Store, so it says nothing about the
/// parameter.
const TRANSPORT_REFUSALS: [&str; 2] = ["UnknownService", "AmbiguousService"];

/// Whether `code` is one of [`TRANSPORT_REFUSALS`] — the answer of an emulator assembled
/// WITHOUT a Systems Manager, as opposed to a refusal Parameter Store itself worded.
///
/// The one reading of that difference in this crate, so every ask this crate makes of that
/// service tells "there is no Parameter Store here" from "Parameter Store refused this".
pub(super) fn names_no_parameter_store(code: Option<&str>) -> bool {
    code.is_some_and(|code| TRANSPORT_REFUSALS.contains(&code))
}

/// The `DataType` a parameter whose value is an AMI id is DECLARED to hold: "when you create a
/// String parameter and specify `aws:ec2:image`, Amazon Web Services Systems Manager validates
/// the parameter value is in the required format … and that the specified AMI is available in
/// your Amazon Web Services account"
/// (`smithy_query(query="doc",shape="PutParameterRequest",member="DataType",model_path="services/service-com-amazonaws-ssm-amazonssm/smithy-model/com-amazonaws-ssm-amazonssm.json")`).
///
/// It is the declaration an `ImageId` reference stands on: the value behind such a reference
/// has to BE an AMI id at every later launch, and that is what this data type — and only this
/// one — says about a parameter ([`admits_the_data_type`]).
pub const SSM_IMAGE_DATA_TYPE: &str = "aws:ec2:image";

/// What the service that owns parameters answered about one `resolve:ssm:` reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AliasResolution {
    /// The value the parameter the reference names holds.
    Value(String),
    /// Parameter Store produced no value for the reference: nothing of that name at this
    /// endpoint, or a selector the parameter does not carry.
    Unresolved,
    /// The parameter is the ACCOUNT's own and is not declared to hold an AMI id: its
    /// `DataType` is not [`SSM_IMAGE_DATA_TYPE`], so nothing says the value behind the
    /// reference is an image id ([`admits_the_data_type`]).
    UnsupportedDataType,
    /// Nothing was said about the parameter at all, because no Systems Manager answered.
    Unknown,
}

/// The FIXED text EC2 states for a reference to a parameter that is not declared to hold an
/// AMI id, which names the data types it takes and carries no variable part.
pub const UNSUPPORTED_IMAGE_DATA_TYPE_MESSAGE: &str =
    "Unsupported data type. The following parameter data types are supported: aws:ec2:image";

/// Refuse a request whose `ImageId` names a parameter of the account's own whose data type is
/// not [`SSM_IMAGE_DATA_TYPE`]: HTTP 400 [`SSM_INVALID_PARAMETER`] — the class every refusal
/// ABOUT the parameter a reference names travels with — stating
/// [`UNSUPPORTED_IMAGE_DATA_TYPE_MESSAGE`].
pub fn unsupported_image_parameter_data_type<E>() -> Scaffolded<E> {
    Scaffolded::service_error(
        SSM_INVALID_PARAMETER,
        400,
        UNSUPPORTED_IMAGE_DATA_TYPE_MESSAGE,
    )
}

/// Whether the parameter an answer describes is one an `ImageId` reference may stand on: it
/// declares [`SSM_IMAGE_DATA_TYPE`], or it is a parameter AWS itself PUBLISHES.
///
/// `arn` is the `Parameter$ARN` the owning service answered. A parameter AWS publishes belongs
/// to no account — AWS publishes it in every account and Region alike and no account can write
/// it — so its ARN names none, which is what tells the two apart. AWS validates the data type
/// of a parameter THE ACCOUNT wrote, which is the only kind the declaration is a caller's to
/// make; the published AMI aliases resolve with whatever data type their publisher recorded.
fn admits_the_data_type(arn: Option<&str>, data_type: Option<&str>) -> bool {
    if data_type == Some(SSM_IMAGE_DATA_TYPE) {
        return true;
    }
    arn.and_then(::service_common::arn::parse)
        .is_some_and(|arn| arn.account.is_empty())
}

/// The value the Systems Manager parameter `reference` names in `region`, asked of the
/// service that holds it.
///
/// `reference` is the text an `ImageId` carries after [`super::SSM_IMAGE_ALIAS_PREFIX`] — a
/// name or an ARN, either optionally carrying a `:<version>` or `:<label>` selector — handed
/// over as the `Name` of the read, so the form is read by the service that owns the parameter
/// rather than a second time here.
pub async fn resolved_image_alias(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    reference: &str,
) -> AliasResolution {
    let client = ::service_common::ssm_client::ssm_client(ctx.callback(), region);
    match client.get_parameter().name(reference).send().await {
        Ok(answer) => {
            let parameter = answer.parameter();
            match parameter
                .and_then(|parameter| parameter.value())
                .filter(|value| !value.is_empty())
            {
                // A parameter the account wrote without DECLARING that it holds an AMI id
                // says nothing about the value behind the reference, whatever that value
                // happens to look like today ([`admits_the_data_type`]).
                Some(_)
                    if !admits_the_data_type(
                        parameter.and_then(|parameter| parameter.arn()),
                        parameter.and_then(|parameter| parameter.data_type()),
                    ) =>
                {
                    AliasResolution::UnsupportedDataType
                }
                Some(value) => AliasResolution::Value(value.to_string()),
                // A parameter with no value at all resolves to no AMI, which is the same
                // answer as no parameter: there is nothing behind the reference either way.
                None => AliasResolution::Unresolved,
            }
        }
        Err(error) => {
            let Some(code) = error.code() else {
                // No answer was reached at all, so nothing is known about the parameter.
                ::tracing::debug!(
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "Systems Manager did not answer what this image reference resolves to"
                );
                return AliasResolution::Unknown;
            };
            if names_no_parameter_store(Some(code)) {
                ::tracing::debug!(
                    code,
                    "no Systems Manager answered this image reference, so the published \
                     image catalog resolves it"
                );
                return AliasResolution::Unknown;
            }
            AliasResolution::Unresolved
        }
    }
}

/// The AMI id the `resolve:ssm:` reference `reference` names, or the refusal a reference this
/// account resolves no AMI for earns.
///
/// The ONE reading of an answered resolution in this crate: the LAUNCH that runs from the AMI
/// the parameter names and the launch template WRITERS that resolve the reference as they store
/// it cannot disagree about which references resolve, nor about how one that resolves to
/// nothing is refused — HTTP 400 `SsmInvalidParameter` naming the reference the request wrote
/// ([`invalid_ssm_image_aliases`]).
///
/// `resolution` is what the service that OWNS parameters answered
/// ([`resolved_image_alias`], called with no lock of this store held).
/// [`AliasResolution::Unknown`] is "no Systems Manager answered" and
/// [`AliasResolution::Unresolved`] is "that store holds no such parameter"; neither is evidence
/// about a parameter AWS itself publishes, so both resolve the reference against the published
/// image catalog this service itself projects into that store
/// ([`ComAmazonawsEc2Amazonec2State::public_ssm_parameter_image_ids`]) — a published name
/// resolves either way, and nothing is refused on evidence this emulator does not have beyond
/// its own catalog.
///
/// A READ of this store: resolving a reference writes nothing.
pub fn resolved_image_alias_id<E>(
    store: &ComAmazonawsEc2Amazonec2State,
    reference: &str,
    resolution: AliasResolution,
) -> Result<String, Scaffolded<E>> {
    match resolution {
        AliasResolution::Value(value) => Ok(value),
        // The parameter IS there and resolves to something; what it is not is a parameter
        // declared to hold an AMI id, which is a different thing from a reference nothing
        // resolves and earns its own sentence
        // ([`unsupported_image_parameter_data_type`]).
        AliasResolution::UnsupportedDataType => Err(unsupported_image_parameter_data_type()),
        // "Nothing of that name at this endpoint" and "no Systems Manager answered" are the
        // same evidence about a parameter AWS itself PUBLISHES: the `/aws/service/` names
        // belong to no account and no account's Parameter Store holds them, so a store that
        // answered for the account says nothing about them. Both are therefore resolved against
        // the published image catalog this service itself projects into that store
        // ([`ComAmazonawsEc2Amazonec2State::public_ssm_parameter_image_ids`]), and a reference
        // neither of them knows is the one that is refused — HTTP 400 `SsmInvalidParameter`
        // naming the reference the request wrote.
        AliasResolution::Unresolved | AliasResolution::Unknown => store
            .public_ssm_parameter_image_ids(::engine::emulator_account_id())
            .remove(reference)
            .ok_or_else(|| invalid_ssm_image_aliases([reference])),
    }
}
