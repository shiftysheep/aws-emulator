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
//! it, the `PublicAccessBlockConfiguration` it is created with and the `Tags` it carries.
//!
//! ## What a changed declaration does
//!
//! Everything `CreateAccessPoint` fixes is create-only: that service publishes no call that
//! re-points an access point at another bucket, moves it to a bucket of another account,
//! confines an existing point to a VPC or re-states the Block Public Access settings it was
//! created with — so a declaration stating one of them differently asks for a DIFFERENT access
//! point, which the deployment replaces
//! ([`crate::state::template::replacement_properties`] records them).
//!
//! Its TAG SET is the one exception: `TagResource` and `UntagResource` address the access
//! point's own ARN, so the set a point that already exists is to end up carrying is reconciled
//! on it in place ([`retag`]) and the point keeps its name, its ARN and its alias.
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

use super::s3control_wire::{
    declared_public_access_block, declared_text, tag_set_element, ACCOUNT_ID_HEADER, BUCKET,
    BUCKET_ACCOUNT_ID, S3_SIGNING_NAME, TAGS, VERSION_PATH, XML_NAMESPACE,
};
use super::{
    applicable_tags, call_rest_xml_named, percent_encoded, xml_element, Created, Readiness,
    Refusal, Removal,
};
use crate::state::StoredResource;

/// The resource type this module provisions, as a template declares it.
pub(in crate::state) const S3_ACCESS_POINT: &str = "AWS::S3::AccessPoint";

/// The path space this type's operations live under, inside the one every operation of that
/// service shares ([`super::s3control_wire::VERSION_PATH`]).
const ACCESS_POINT_SEGMENT: &str = "accesspoint";

/// The properties an `AWS::S3::AccessPoint` declares that travel as `CreateAccessPoint`'s own
/// members, beside the two every resource of this service states
/// ([`super::s3control_wire::BUCKET`]), each spelled as both sides spell it.
const VPC_CONFIGURATION: &str = "VpcConfiguration";

/// The member that structure carries, as the model publishes it.
const VPC_ID: &str = "VpcId";

/// The properties of this type a point that ALREADY EXISTS takes anew: its tag set, which
/// travels on its own ([`retag`]). Every other property is one `CreateAccessPoint` fixed.
const UPDATABLE_PROPERTIES: &[&str] = &[TAGS];

/// The path space the tagging calls of this service address a resource under, inside the one
/// every operation of it shares ([`super::s3control_wire::VERSION_PATH`]): `TagResource`,
/// `UntagResource` and `ListTagsForResource` each bind the resource's ARN as the greedy label
/// of `/v20180820/tags/{ResourceArn+}`.
const TAGS_SEGMENT: &str = "tags";

/// The query parameter `UntagResource` takes the keys to drop in, as its `@httpQuery` names it.
const TAG_KEYS_QUERY: &str = "tagKeys";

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
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let name = &resource.physical_resource_id;
    let answered = call(
        ctx,
        region,
        "CreateAccessPoint",
        "PUT",
        name,
        Some(&create_request(&resource.properties, propagated)),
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
///
/// The `Tags` the create carries are [`wanted_tags`]: the declaration's own set plus the tags
/// the stack propagates to the resources it manages.
fn create_request(properties: &Value, propagated: &[(String, String)]) -> String {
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
    members.push_str(&declared_public_access_block(
        properties,
        super::s3control_wire::PUBLIC_ACCESS_BLOCK_CONFIGURATION,
    ));
    members.push_str(&tag_set_element(&wanted_tags(properties, propagated)));
    format!("<CreateAccessPointRequest xmlns=\"{XML_NAMESPACE}\">{members}</CreateAccessPointRequest>")
}

/// The tag set an access point is to carry: the tags its own declaration asks for and the ones
/// CloudFormation propagates to the resources the stack manages ([`super::applicable_tags`]
/// leaves out the reserved namespace, which this service states it does not take — "system
/// created tags that begin with `aws:` aren't supported", `Tag$Key`).
///
/// The one reading of that set for both halves of a tag's life here: the `Tags` the create
/// carries ([`create_request`]) and the set a point that already exists is reconciled onto
/// ([`retag`]) — a create that sent a key the reconciliation did not want would take it off
/// again on the first deployment that reached it.
fn wanted_tags(properties: &Value, propagated: &[(String, String)]) -> Vec<(String, String)> {
    crate::state::provisioner::tags_of(properties, &applicable_tags(propagated))
}

/// Apply a CHANGED `AWS::S3::AccessPoint` declaration to the access point the stack already
/// has.
///
/// The only property a point that exists takes anew is its TAG SET
/// ([`UPDATABLE_PROPERTIES`]), which travels on its own ([`retag`]) — so a declaration whose
/// only change is its tags reaches this with nothing left to ask of that service and the point
/// keeps its name, its ARN and its alias. A change to any other property is one no call of
/// Amazon S3 Control carries, so it is reported as not applied (`Ok(None)`); such a property is
/// a replacement one ([`crate::state::template::replacement_properties`]), so the deployment
/// replaces the point rather than reaching this at all.
pub(super) fn update(
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    let changed_elsewhere = stated_properties(declared)
        .into_iter()
        .chain(stated_properties(&resource.properties))
        .any(|property| {
            !UPDATABLE_PROPERTIES.contains(&property.as_str())
                && declared.get(&property) != resource.properties.get(&property)
        });
    if changed_elsewhere {
        return Ok(None);
    }
    Ok(Some(Created {
        physical_resource_id: Some(resource.physical_resource_id.clone()),
        attributes: resource.attributes.clone(),
    }))
}

/// The names one property document states, so a change is judged over the union of what the
/// record carries and what this deployment declares — a property the new declaration DROPS is a
/// change as much as one it restates.
fn stated_properties(properties: &Value) -> Vec<String> {
    match properties {
        Value::Object(members) => members.keys().cloned().collect(),
        _ => Vec::new(),
    }
}

/// Bring the tag set of an access point that ALREADY EXISTS into line with what this deployment
/// gives it, through Amazon S3 Control's own `TagResource` and `UntagResource` on the point's
/// ARN.
///
/// `CreateAccessPoint`'s `Tags` apply to the point that call creates and to no point that
/// already exists, and no other call of that service about an access point carries a tag — so
/// this is where the set one is to end up carrying is reconciled. What it HOLDS is read from
/// that service's own `ListTagsForResource` rather than from the stack's record, so the point
/// ends up with the declared set whatever else touched it, and the arithmetic of the two halves
/// is the one every re-tagging arm asks ([`crate::state::provisioner::tag_delta`]) — which is
/// what makes this idempotent, so a point whose tags already agree has nothing called about it.
///
/// Only a key CloudFormation itself gave the point before this deployment (`applied_before`) is
/// taken away: every other key was written through that service's own `TagResource` and is none
/// of a deployment's to remove. A point that service no longer holds has no tag set to
/// reconcile at all.
pub(super) async fn retag(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
    applied_before: &::std::collections::BTreeSet<String>,
) -> Result<(), Refusal> {
    if resource.physical_resource_id.is_empty() {
        return Ok(());
    }
    // The ARN the tagging calls address the point by is the point's OWN, so it is read off that
    // service rather than built here — and a point it no longer holds is one there is nothing
    // to reconcile on.
    let reported = match call(
        ctx,
        region,
        "GetAccessPoint",
        "GET",
        &resource.physical_resource_id,
        None,
    )
    .await
    {
        Ok(reported) => reported,
        Err(refusal) if refusal.code == NO_SUCH_ACCESS_POINT => return Ok(()),
        Err(refusal) => return Err(refusal),
    };
    let Some(arn) = xml_element(&reported, ACCESS_POINT_ARN_ELEMENT) else {
        return Ok(());
    };
    let wanted = wanted_tags(declared, propagated);
    let held = listed_tags(ctx, region, &arn).await?;
    let (added, removed) = crate::state::provisioner::tag_delta(&held, &wanted);
    let removed: Vec<String> = removed
        .into_iter()
        .filter(|key| applied_before.contains(key))
        .collect();
    if !added.is_empty() {
        // `TagResource` takes the tags to set beside the ones the resource already carries, so
        // the keys this deployment adds or re-values are the whole of what it carries.
        tagging_call(
            ctx,
            region,
            "TagResource",
            "POST",
            &tags_uri(&arn),
            Some(&format!(
                "<TagResourceRequest xmlns=\"{XML_NAMESPACE}\">{}</TagResourceRequest>",
                tag_set_element(&added)
            )),
        )
        .await?;
    }
    if !removed.is_empty() {
        tagging_call(
            ctx,
            region,
            "UntagResource",
            "DELETE",
            &untag_uri(&arn, &removed),
            None,
        )
        .await?;
    }
    Ok(())
}

/// The tags Amazon S3 Control reports for the resource `arn` names, as the key/value pairs its
/// `ListTagsForResource` answers them in (`Tags` of `Tag` elements, each a `Key` and a
/// `Value`).
async fn listed_tags(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    arn: &str,
) -> Result<Vec<(String, String)>, Refusal> {
    let answered = tagging_call(
        ctx,
        region,
        "ListTagsForResource",
        "GET",
        &tags_uri(arn),
        None,
    )
    .await?;
    Ok(super::xml_entry_structures(&answered, TAGS, "Tag")
        .into_iter()
        .filter_map(|tag| {
            let key = tag.get("Key").and_then(Value::as_str)?;
            let value = tag.get("Value").and_then(Value::as_str).unwrap_or_default();
            (!key.is_empty()).then(|| (key.to_string(), value.to_string()))
        })
        .collect())
}

/// The URI those three operations address one resource at, the ARN escaped as a single path
/// segment so its own `:` and `/` reach the greedy label as ONE value rather than as extra URI
/// structure.
fn tags_uri(arn: &str) -> String {
    format!("{VERSION_PATH}/{TAGS_SEGMENT}/{}", percent_encoded(arn))
}

/// That URI with the keys `UntagResource` is to drop as its query list — one parameter per key,
/// which is how a list bound to a query string travels.
fn untag_uri(arn: &str, keys: &[String]) -> String {
    let parameters = keys
        .iter()
        .map(|key| format!("{TAG_KEYS_QUERY}={}", percent_encoded(key)))
        .collect::<Vec<String>>()
        .join("&");
    format!("{}?{parameters}", tags_uri(arn))
}

/// One of this service's tagging calls, on the URI its own `@http` binding states.
async fn tagging_call(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    method: &'static str,
    uri: &str,
    body: Option<&str>,
) -> Result<String, Refusal> {
    call_rest_xml_named(
        ctx,
        S3_SIGNING_NAME,
        region,
        Some(operation),
        method,
        uri,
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
            "{VERSION_PATH}/{ACCESS_POINT_SEGMENT}/{}",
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
