// SPDX-License-Identifier: CC0-1.0

//! `AWS::S3::AccessPoint`: the ACCESS POINT Amazon S3 Control's own `CreateAccessPoint` makes
//! on a bucket, `GetAccessPoint` reports and `DeleteAccessPoint` takes off.
//!
//! An access point is a named addressing surface onto one bucket — a client addresses objects
//! through its ARN or through the ALIAS S3 gives it, which resolves as a bucket name does — so
//! the resource is only real once that service holds it: "Ref returns the name of the access
//! point", and what a stack publishes for it is what the create answered.
//!
//! ## What the stack publishes, and where each value comes from
//!
//! Three of this type's return values are S3's own to decide, which is why they are READ BACK
//! rather than computed from the declaration:
//!
//! * `Alias` is the alias S3 minted for the access point ("the alias of the access point", in
//!   the `…-s3alias` form that service's own `Alias` publishes) — never a value a template
//!   states, since the declaration cannot choose it;
//! * `Arn` is the ARN that create answered with, whose resource path is `accesspoint/<name>`;
//! * `NetworkOrigin` is "the network origin of the access point", which S3 decides FROM THE
//!   VPC CONFIGURATION: a point created with one is reachable only from that VPC and a point
//!   created without one from the internet. A declaration that states a network origin of its
//!   own states nothing S3 reads — the member is the access point's own, reported by
//!   `GetAccessPoint` — so what the stack publishes is what that read answers.
//!
//! The declaration's own members travel as `CreateAccessPoint`'s: the `Bucket` the point
//! fronts, the `BucketAccountId` that bucket lives under, the `VpcConfiguration` that confines
//! it and the `PublicAccessBlockConfiguration` it is created with.
//!
//! ## The wire
//!
//! S3 Control is a `restXml` service whose operations live under `/v20180820` and which signs
//! as `s3`, so each call here is written on the binding its model declares and read back with
//! the one in-process REST-XML caller this crate makes such calls through. The account the
//! point is made in travels in `x-amz-account-id`, which that model binds every operation's
//! `AccountId` to.

use ::std::collections::BTreeMap;

use ::serde_json::Value;

use super::{call_rest_xml_named, xml_element, Created, Readiness, Refusal, Removal};
use crate::state::StoredResource;

/// The resource type this module provisions, as a template declares it.
pub(in crate::state) const S3_ACCESS_POINT: &str = "AWS::S3::AccessPoint";

/// The signing name Amazon S3 Control shares with Amazon S3, and the path space its own model
/// publishes every operation under — which is what tells the two services apart.
const S3_SIGNING_NAME: &str = "s3";
const ACCESS_POINT_PATH: &str = "/v20180820/accesspoint";

/// The header that model binds every operation's `AccountId` to.
const ACCOUNT_ID_HEADER: &str = "x-amz-account-id";

/// The XML namespace Amazon S3 Control's own documents are written in, which its model declares
/// and which a request document names on its root element.
const XML_NAMESPACE: &str = "http://awss3control.amazonaws.com/doc/2018-08-20/";

/// The properties an `AWS::S3::AccessPoint` declares that travel as `CreateAccessPoint`'s own
/// members, each spelled as both sides spell it.
const BUCKET: &str = "Bucket";
const BUCKET_ACCOUNT_ID: &str = "BucketAccountId";
const VPC_CONFIGURATION: &str = "VpcConfiguration";
const PUBLIC_ACCESS_BLOCK_CONFIGURATION: &str = "PublicAccessBlockConfiguration";

/// The members those two structures carry, as the model publishes them.
const VPC_ID: &str = "VpcId";
const PUBLIC_ACCESS_BLOCK_FLAGS: [&str; 4] = [
    "BlockPublicAcls",
    "BlockPublicPolicy",
    "IgnorePublicAcls",
    "RestrictPublicBuckets",
];

/// The attributes this type publishes, each carrying a value Amazon S3 decided.
pub(in crate::state) const ALIAS_ATTRIBUTE: &str = "Alias";
pub(in crate::state) const ARN_ATTRIBUTE: &str = "Arn";
pub(in crate::state) const NAME_ATTRIBUTE: &str = "Name";
pub(in crate::state) const NETWORK_ORIGIN_ATTRIBUTE: &str = "NetworkOrigin";

/// The elements those values arrive in: the create answers the ARN and the alias, and the read
/// answers the network origin beside them.
const ACCESS_POINT_ARN_ELEMENT: &str = "AccessPointArn";
const ALIAS_ELEMENT: &str = "Alias";
const NETWORK_ORIGIN_ELEMENT: &str = "NetworkOrigin";

/// The code Amazon S3 Control answers for an access point it does not hold.
const NO_SUCH_ACCESS_POINT: &str = "NoSuchAccessPoint";

/// Create the access point an `AWS::S3::AccessPoint` declares, in Amazon S3 Control itself — so
/// a request addressed at its ARN or its alias really resolves to the bucket it fronts.
///
/// The point is created under the NAME CloudFormation decided, which is this resource's own
/// identity ("Ref returns the name of the access point"), and what the stack publishes for it
/// is read off that service: the ARN and the ALIAS its create answered, and the NETWORK ORIGIN
/// the point it made carries ([`read_network_origin`]).
///
/// `Err` is that service's own refusal — a name it already holds, a bucket it cannot find, an
/// account id outside the form it takes — so a stack over a declaration S3 Control will not
/// take fails the resource rather than reporting an access point nothing made.
pub(super) async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let name = &resource.physical_resource_id;
    let answered = call(
        ctx,
        region,
        "CreateAccessPoint",
        "PUT",
        name,
        Some(&create_request(&resource.properties)),
    )
    .await?;
    let mut attributes = BTreeMap::new();
    attributes.insert(NAME_ATTRIBUTE.to_string(), name.clone());
    for (attribute, element) in [
        (ARN_ATTRIBUTE, ACCESS_POINT_ARN_ELEMENT),
        (ALIAS_ATTRIBUTE, ALIAS_ELEMENT),
    ] {
        if let Some(value) = xml_element(&answered, element) {
            attributes.insert(attribute.to_string(), value);
        }
    }
    // The network origin is the access point's OWN — S3 sets it from the VPC configuration the
    // create carried — so it is read off the point that service now holds rather than taken
    // from the declaration.
    if let Some(origin) = read_network_origin(ctx, region, name).await? {
        attributes.insert(NETWORK_ORIGIN_ATTRIBUTE.to_string(), origin);
    }
    Ok(Created {
        physical_resource_id: Some(name.clone()),
        attributes,
    })
}

/// The `CreateAccessPoint` request one declaration amounts to: the bucket the point fronts and
/// the members that create takes beside it, each under the name both sides spell it with.
///
/// A member the declaration does not state is not sent, which is what leaves the point on the
/// setting S3 creates one with — including the VPC configuration, whose absence is what makes
/// the point an internet-facing one.
fn create_request(properties: &Value) -> String {
    let mut members = String::new();
    for property in [BUCKET, BUCKET_ACCOUNT_ID] {
        if let Some(stated) = declared_text(properties, property) {
            members.push_str(&super::xml_leaf(property, &stated));
        }
    }
    if let Some(vpc) = properties
        .get(VPC_CONFIGURATION)
        .and_then(|configuration| declared_text(configuration, VPC_ID))
    {
        members.push_str(&format!(
            "<{VPC_CONFIGURATION}>{}</{VPC_CONFIGURATION}>",
            super::xml_leaf(VPC_ID, &vpc)
        ));
    }
    if let Some(block) = properties.get(PUBLIC_ACCESS_BLOCK_CONFIGURATION) {
        let flags: String = PUBLIC_ACCESS_BLOCK_FLAGS
            .iter()
            .filter_map(|flag| {
                let stated = block.get(*flag)?.as_bool()?;
                Some(super::xml_leaf(flag, &stated.to_string()))
            })
            .collect();
        members.push_str(&format!(
            "<{PUBLIC_ACCESS_BLOCK_CONFIGURATION}>{flags}</{PUBLIC_ACCESS_BLOCK_CONFIGURATION}>"
        ));
    }
    format!("<CreateAccessPointRequest xmlns=\"{XML_NAMESPACE}\">{members}</CreateAccessPointRequest>")
}

/// One property of a declaration as the text an S3 Control member takes, or `None` where the
/// declaration states it as nothing, as the empty string or as a composite.
fn declared_text(properties: &Value, property: &str) -> Option<String> {
    properties
        .get(property)
        .and_then(crate::state::scalar_text)
        .filter(|text| !text.is_empty())
}

/// The `NetworkOrigin` Amazon S3 Control reports for the access point named `name`, or `None`
/// where its read reports none.
///
/// "The network origin of the access point" is that service's to decide, and `GetAccessPoint`
/// is the read that answers it. A read the service refuses is the refusal: a point whose origin
/// cannot be read is not a point with an origin of this service's invention.
async fn read_network_origin(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    name: &str,
) -> Result<Option<String>, Refusal> {
    let answered = call(ctx, region, "GetAccessPoint", "GET", name, None).await?;
    Ok(xml_element(&answered, NETWORK_ORIGIN_ELEMENT))
}

/// `CreateAccessPoint` has made the access point as it answers — a request addressed at its ARN
/// resolves through it from then on — so there is nothing for a later read to wait on.
pub(super) fn readiness() -> Readiness {
    Readiness::Ready
}

/// `DeleteAccessPoint` takes the point off as it answers, so there is nothing to wait on there
/// either.
pub(super) fn removal() -> Removal {
    Removal::Gone
}

/// Delete the access point a stack created, addressed by the name it was created under.
///
/// A point Amazon S3 Control no longer holds is already in the state the removal asks for,
/// judged on the CODE and never on a message. The BUCKET the point fronted is a resource of its
/// own and is not touched, exactly as `DeleteAccessPoint` leaves it.
pub(super) async fn delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    if resource.physical_resource_id.is_empty() {
        return Ok(());
    }
    match call(
        ctx,
        region,
        "DeleteAccessPoint",
        "DELETE",
        &resource.physical_resource_id,
        None,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == NO_SUCH_ACCESS_POINT => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The access point as Amazon S3 Control reports it, for drift detection: the bucket it fronts
/// and the account that bucket lives under, under the properties that declared them.
///
/// A point that service no longer holds was deleted. A member its read does not report is not
/// compared at all, which is the reading every other type's drift read is held to.
pub(super) async fn actual_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    if resource.physical_resource_id.is_empty() {
        return Ok(None);
    }
    let answered = match call(
        ctx,
        region,
        "GetAccessPoint",
        "GET",
        &resource.physical_resource_id,
        None,
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == NO_SUCH_ACCESS_POINT => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let mut actual = ::serde_json::Map::new();
    for (property, element) in [(BUCKET, "Bucket"), (BUCKET_ACCOUNT_ID, "BucketAccountId")] {
        if let Some(value) = xml_element(&answered, element) {
            actual.insert(property.to_string(), Value::String(value));
        }
    }
    Ok(Some(Value::Object(actual)))
}

/// One Amazon S3 Control call about the access point named `name`: the operation's own binding,
/// with the account the point is made in in the header that model binds it to.
async fn call(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    method: &'static str,
    name: &str,
    body: Option<&str>,
) -> Result<String, Refusal> {
    call_rest_xml_named(
        ctx,
        S3_SIGNING_NAME,
        region,
        Some(operation),
        method,
        &format!(
            "{ACCESS_POINT_PATH}/{}",
            super::percent_encoded(name)
        ),
        body,
        &[(
            ACCOUNT_ID_HEADER,
            ::emulator_server::emulator_account_id().to_string(),
        )],
        &[],
    )
    .await
    .map(|(document, _headers)| document)
}
