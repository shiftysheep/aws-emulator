// SPDX-License-Identifier: CC0-1.0

//! The `ResourceNotFoundException` message rule, over every operation of this service
//! that can raise one.
//!
//! The model declares `Message` required but states no text; two independent recordings
//! of different resources through different operations (`UpdateGlobalNetwork` on a
//! deleted global network, `TagResource` on the ARN of a deleted site) both answer the
//! identical string. So the rule is: the message is a fixed, resource-INDEPENDENT
//! constant and the identifying detail travels in the required `ResourceId` and
//! `ResourceType` members, never in the prose.
//!
//! Every row below addresses a different resource kind through a different operation, so
//! a message built from the request would differ between rows and fail here.
//!
//! The identifying detail is the VALUE the request addressed the resource by, except where
//! AWS reports the NAME of the member that addressed it: a recorded poll of
//! `GetCoreNetwork` on a deleted core network answers `ResourceId` = `coreNetworkId`, the
//! service's own lowerCamelCase spelling of that request member, beside the same constant
//! message and the `core-network` resource type. The two `GetCoreNetwork` rows below are
//! what pin it: they address two DIFFERENT unresolvable ids and both answer that same
//! `ResourceId`, which no refusal built from the request could.
//!
//! Every row is an operation acting on an EXISTING resource, which is what makes the
//! absent resource a not-found. A CREATE whose input merely REFERENCES a parent that does
//! not exist is the other half of the rule — a field-validation failure on the referencing
//! member — and is pinned by `unknown_parent_reference`. A LISTING whose query string
//! merely SELECTS among stored resources is neither: an id it names that matches nothing
//! is dropped and the page is answered (`describe_global_networks_id_resolution`), so no
//! row below is such a request.
//!
//! The message is a property of the resource KIND. Some kinds ARE named in the prose, with
//! the addressed id in it — `sse_connect_not_found_refusals_name_the_kind_and_the_id` and
//! `network_scope_not_found_refusals_name_the_kind_and_the_id` below table the two families
//! whose recorded refusals read "SSE Connect <id> not found." and "Network scope <id> not
//! found." — so what every row asserts is the text ITS kind carries
//! ([`expected_not_found_message`]), which for the kinds above is the constant.

use serde_json::{json, Value};

use crate::global_network_lifecycle::sse_connects::{
    await_available, create as create_connect, id_of as connect_id_of,
};
use crate::global_network_lifecycle::{error_code, expected_arn, expected_scoped_arn, Emulator};
use crate::resource_tagging::{tags_uri, untag_uri};

/// The constant text AWS answers for a kind it names in no prose of its own, from the two
/// recordings above.
const NOT_FOUND_MESSAGE: &str = "Resource not found.";

/// The `Message` a not-found refusal of `resource_type` carries, naming `resource_id` where
/// AWS names the resource in the prose.
///
/// The recorded refusals of the SSE connect family name their subject and the id addressed —
/// "SSE Connect <id> not found." for a connect and "SSE Connect transit gateway attachment
/// <id> not found." for one of its transit gateway attachments — and so does the recorded
/// refusal of a request addressed at a NETWORK SCOPE by an id that names none ("Network scope
/// <id> not found."), while every other kind recorded for this service answers
/// [`NOT_FOUND_MESSAGE`]. Which text a refusal carries is therefore decided by the KIND alone,
/// never by the operation that refused.
fn expected_not_found_message(resource_type: &str, resource_id: &str) -> String {
    match resource_type {
        SSE_CONNECT => format!("SSE Connect {resource_id} not found."),
        SSE_CONNECT_TRANSIT_GATEWAY_ATTACHMENT => {
            format!("SSE Connect transit gateway attachment {resource_id} not found.")
        }
        NETWORK_SCOPE => format!("Network scope {resource_id} not found."),
        _ => NOT_FOUND_MESSAGE.to_string(),
    }
}

/// The ARN resource types this service holds, which are also the `ResourceType` values a
/// not-found refusal reports.
pub(crate) const GLOBAL_NETWORK: &str = "global-network";
/// See [`GLOBAL_NETWORK`].
const SITE: &str = "site";
/// See [`GLOBAL_NETWORK`].
pub(crate) const LINK: &str = "link";
/// See [`GLOBAL_NETWORK`].
pub(crate) const DEVICE: &str = "device";
/// See [`GLOBAL_NETWORK`].
const CORE_NETWORK: &str = "core-network";
/// See [`GLOBAL_NETWORK`]: the ARN resource types of the SSE connect family
/// (`smithy_query shape=SseConnectArn,SseConnectTransitGatewayAttachmentArn`).
const SSE_CONNECT: &str = "sse-connect";
/// See [`SSE_CONNECT`].
const SSE_CONNECT_TRANSIT_GATEWAY_ATTACHMENT: &str = "sse-connect-tgw-attachment";
/// See [`GLOBAL_NETWORK`]: the ARN resource type of a network scope, which is also the prefix
/// of its id (`network-scope-<hex>`).
const NETWORK_SCOPE: &str = "network-scope";

/// The request member `GetCoreNetwork` addresses a core network through, in the
/// lowerCamelCase spelling this service names its members in — which is the identifying
/// detail its not-found refusal reports, whatever id the request carried.
const CORE_NETWORK_ID_MEMBER: &str = "coreNetworkId";

/// One row: a request that must be refused as not found, and the resource the refusal
/// has to identify.
struct NotFoundCase {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    resource_id: String,
    resource_type: &'static str,
}

/// Assert the refusal `case` produces: 404, the modelled code, the CONSTANT message, and
/// the identifying detail in `ResourceId` / `ResourceType`.
async fn assert_not_found(emulator: &Emulator, row: &NotFoundCase) {
    let NotFoundCase {
        case,
        method,
        uri,
        body,
        resource_id,
        resource_type,
    } = row;
    assert_not_found_answer(
        emulator,
        case,
        method,
        uri,
        body.clone(),
        resource_id,
        resource_type,
    )
    .await;
}

/// The assertion above, over arguments rather than a row, answering the parsed body so a
/// caller can assert whatever else its own operation owes.
///
/// Shared with the suites that pin ONE operation's not-found refusal
/// (`crate::get_core_network_policy_selection`), so the message rule — the constant text
/// plus the identifying detail in `ResourceId` / `ResourceType` — is asserted in exactly
/// one place.
pub(crate) async fn assert_not_found_answer(
    emulator: &Emulator,
    case: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
    resource_id: &str,
    resource_type: &str,
) -> Value {
    let (status, answer) = emulator.call(method, uri, body).await;
    assert_not_found_body(case, status, &answer, resource_id, resource_type);
    answer
}

/// The BODY half of the assertion above, over an answer a caller already has: the status, the
/// modelled code, the CONSTANT message that kind carries and the identifying detail in
/// `ResourceId` / `ResourceType`.
///
/// Shared with the suites that reach a refusal through their own slice's request helpers
/// rather than through a method/uri pair
/// (`crate::refusal_wording::single_association_refusals`), so one rule keeps one expected
/// message and one expected identity however the call was made.
pub(crate) fn assert_not_found_body(
    case: &str,
    status: u16,
    answer: &Value,
    resource_id: &str,
    resource_type: &str,
) {
    assert_eq!(
        status, 404,
        "case {case}: expected 404, got {status} with {answer}"
    );
    assert_eq!(
        error_code(answer),
        "ResourceNotFoundException",
        "case {case}: wrong error code in {answer}"
    );
    let expected_message = expected_not_found_message(resource_type, resource_id);
    assert_eq!(
        answer["Message"].as_str(),
        Some(expected_message.as_str()),
        "case {case}: expected the message {expected_message:?}, got {answer}"
    );
    assert_eq!(
        answer["ResourceId"].as_str(),
        Some(resource_id),
        "case {case}: expected ResourceId {resource_id:?}, got {answer}"
    );
    assert_eq!(
        answer["ResourceType"].as_str(),
        Some(resource_type),
        "case {case}: expected ResourceType {resource_type:?}, got {answer}"
    );
}

#[tokio::test]
async fn every_not_found_refusal_carries_the_constant_message_and_identifies_the_resource() {
    let emulator = Emulator::new();

    // A global network and a site that are then deleted, so their ids and ARNs are
    // well-formed and name nothing — the recordings' own situation.
    let gone_network = emulator.create_global_network("to be deleted").await;
    let live_network = emulator.create_global_network("kept").await;
    let gone_site = emulator.create_site(&live_network, "to be deleted").await;
    let (status, deleted_site) = emulator
        .delete(&format!(
            "/global-networks/{live_network}/sites/{gone_site}"
        ))
        .await;
    assert_eq!(
        status, 200,
        "DeleteSite: expected 200, got {status} with {deleted_site}"
    );
    let (status, deleted_network) = emulator
        .delete(&format!("/global-networks/{gone_network}"))
        .await;
    assert_eq!(
        status, 200,
        "DeleteGlobalNetwork: expected 200, got {status} with {deleted_network}"
    );

    // A core network of the kept global network, created and then deleted, so its id is
    // well-formed and names nothing.
    let (status, created_core) = emulator
        .post(
            "/core-networks",
            json!({ "GlobalNetworkId": live_network, "Description": "to be deleted" }),
        )
        .await;
    assert_eq!(
        status, 200,
        "CreateCoreNetwork: expected 200, got {status} with {created_core}"
    );
    let gone_core = created_core["CoreNetwork"]["CoreNetworkId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateCoreNetwork: no CoreNetworkId in {created_core}"))
        .to_string();
    let (status, deleted_core) = emulator
        .delete(&format!("/core-networks/{gone_core}"))
        .await;
    assert_eq!(
        status, 200,
        "DeleteCoreNetwork: expected 200, got {status} with {deleted_core}"
    );

    // Ids and ARNs that were never minted, for the rows that address a resource the store
    // never held at all.
    let unknown_network = "global-network-00000000000000099".to_string();
    let unknown_site = "site-00000000000000099".to_string();
    let unknown_link = "link-00000000000000099".to_string();
    let unknown_device = "device-00000000000000099".to_string();
    let unknown_core = "core-network-00000000000000099".to_string();

    let rows = vec![
        NotFoundCase {
            case: "UpdateGlobalNetwork on a deleted global network",
            method: "PATCH",
            uri: format!("/global-networks/{gone_network}"),
            body: Some(json!({ "Description": "post-delete" })),
            resource_id: gone_network.clone(),
            resource_type: GLOBAL_NETWORK,
        },
        NotFoundCase {
            case: "DeleteGlobalNetwork on a deleted global network",
            method: "DELETE",
            uri: format!("/global-networks/{gone_network}"),
            body: None,
            resource_id: gone_network.clone(),
            resource_type: GLOBAL_NETWORK,
        },
        NotFoundCase {
            case: "GetSites on a global network that never existed",
            method: "GET",
            uri: format!("/global-networks/{unknown_network}/sites"),
            body: None,
            resource_id: unknown_network.clone(),
            resource_type: GLOBAL_NETWORK,
        },
        NotFoundCase {
            case: "GetLinks on a global network that never existed",
            method: "GET",
            uri: format!("/global-networks/{unknown_network}/links"),
            body: None,
            resource_id: unknown_network.clone(),
            resource_type: GLOBAL_NETWORK,
        },
        NotFoundCase {
            case: "GetDevices on a global network that never existed",
            method: "GET",
            uri: format!("/global-networks/{unknown_network}/devices"),
            body: None,
            resource_id: unknown_network.clone(),
            resource_type: GLOBAL_NETWORK,
        },
        NotFoundCase {
            case: "ListTagsForResource on the ARN of a device that never existed",
            method: "GET",
            uri: tags_uri(&expected_scoped_arn(DEVICE, &live_network, &unknown_device)),
            body: None,
            resource_id: unknown_device.clone(),
            resource_type: DEVICE,
        },
        NotFoundCase {
            case: "DeleteSite on a deleted site",
            method: "DELETE",
            uri: format!("/global-networks/{live_network}/sites/{gone_site}"),
            body: None,
            resource_id: gone_site.clone(),
            resource_type: SITE,
        },
        NotFoundCase {
            case: "TagResource on the ARN of a deleted site",
            method: "POST",
            uri: tags_uri(&expected_scoped_arn(SITE, &live_network, &gone_site)),
            body: Some(json!({ "Tags": [{ "Key": "env", "Value": "test" }] })),
            resource_id: gone_site.clone(),
            resource_type: SITE,
        },
        NotFoundCase {
            case: "ListTagsForResource on the ARN of a deleted global network",
            method: "GET",
            uri: tags_uri(&expected_arn(GLOBAL_NETWORK, &gone_network)),
            body: None,
            resource_id: gone_network.clone(),
            resource_type: GLOBAL_NETWORK,
        },
        NotFoundCase {
            case: "UntagResource on the ARN of a link that never existed",
            method: "DELETE",
            uri: untag_uri(&expected_scoped_arn(LINK, &live_network, &unknown_link), &["env"]),
            body: None,
            resource_id: unknown_link.clone(),
            resource_type: LINK,
        },
        NotFoundCase {
            case: "ListTagsForResource on the ARN of a site that never existed",
            method: "GET",
            uri: tags_uri(&expected_scoped_arn(SITE, &live_network, &unknown_site)),
            body: None,
            resource_id: unknown_site,
            resource_type: SITE,
        },
        // The two rows AWS answers the MEMBER NAME for: two different unresolvable ids,
        // one never minted and one deleted, both identified by the member that addressed
        // them.
        NotFoundCase {
            case: "GetCoreNetwork on a core network that never existed",
            method: "GET",
            uri: format!("/core-networks/{unknown_core}"),
            body: None,
            resource_id: CORE_NETWORK_ID_MEMBER.to_string(),
            resource_type: CORE_NETWORK,
        },
        NotFoundCase {
            case: "GetCoreNetwork on a deleted core network",
            method: "GET",
            uri: format!("/core-networks/{gone_core}"),
            body: None,
            resource_id: CORE_NETWORK_ID_MEMBER.to_string(),
            resource_type: CORE_NETWORK,
        },
    ];

    for row in &rows {
        assert_not_found(&emulator, row).await;
    }
}

/// The ids below satisfy the modelled patterns and name nothing stored: `SseConnectId` is
/// `^sse-connect-[0-9a-f]{8,17}$` and `SseConnectTransitGatewayAttachmentId` is
/// `^sse-connect-tgw-attach-[0-9a-f]{17}$` (`smithy_query
/// shape=SseConnectId,SseConnectTransitGatewayAttachmentId`), so the rows differ in the
/// WIDTH of the hex the pattern allows as well as in the kind addressed.
const UNKNOWN_CONNECT_WIDEST: &str = "sse-connect-00000000000000999";
/// See [`UNKNOWN_CONNECT_WIDEST`]: the narrowest id the pattern allows, eight hex digits.
const UNKNOWN_CONNECT_NARROWEST: &str = "sse-connect-0a1b2c3d";
/// See [`UNKNOWN_CONNECT_WIDEST`]: the attachment pattern admits exactly seventeen.
const UNKNOWN_GATEWAY_ATTACHMENT: &str = "sse-connect-tgw-attach-0123456789abcdef0";
/// See [`UNKNOWN_GATEWAY_ATTACHMENT`].
const OTHER_UNKNOWN_GATEWAY_ATTACHMENT: &str = "sse-connect-tgw-attach-fedcba98765432100";

/// A transit gateway for an attachment create to name. `TransitGatewayArn` carries only a
/// length and a permissive pattern, and the connect is resolved ahead of it, so what this
/// string names is immaterial to the refusal under test.
const SOME_TRANSIT_GATEWAY: &str =
    "arn:aws:ec2:us-west-2:123456789012:transit-gateway/tgw-0123456789abcdef0";

#[tokio::test]
async fn sse_connect_not_found_refusals_name_the_kind_and_the_id() {
    let emulator = Emulator::new();

    // Every row addresses an SSE connect, or one of its transit gateway attachments, that
    // the store does not hold — through a different operation, carrying the id in a
    // different place: a path label, a query parameter, a body member, and an id inside the
    // ARN a body carries.
    let rows = vec![
        NotFoundCase {
            case: "GetSseConnect on a connect that never existed",
            method: "GET",
            uri: format!("/sse-connects/{UNKNOWN_CONNECT_WIDEST}"),
            body: None,
            resource_id: UNKNOWN_CONNECT_WIDEST.to_string(),
            resource_type: SSE_CONNECT,
        },
        NotFoundCase {
            case: "GetSseConnect on the narrowest id the pattern allows",
            method: "GET",
            uri: format!("/sse-connects/{UNKNOWN_CONNECT_NARROWEST}"),
            body: None,
            resource_id: UNKNOWN_CONNECT_NARROWEST.to_string(),
            resource_type: SSE_CONNECT,
        },
        NotFoundCase {
            case: "UpdateSseConnect on a connect that never existed",
            method: "PATCH",
            uri: format!("/sse-connects/{UNKNOWN_CONNECT_WIDEST}"),
            body: Some(json!({ "Description": "post-delete" })),
            resource_id: UNKNOWN_CONNECT_WIDEST.to_string(),
            resource_type: SSE_CONNECT,
        },
        NotFoundCase {
            case: "DeleteSseConnect on a connect that never existed",
            method: "DELETE",
            uri: format!("/sse-connects/{UNKNOWN_CONNECT_NARROWEST}"),
            body: None,
            resource_id: UNKNOWN_CONNECT_NARROWEST.to_string(),
            resource_type: SSE_CONNECT,
        },
        NotFoundCase {
            case: "GetSseConnectRoutes on a connect that never existed",
            method: "POST",
            uri: format!("/sse-connects/{UNKNOWN_CONNECT_WIDEST}/routes"),
            body: Some(json!({ "RegionName": "us-west-2" })),
            resource_id: UNKNOWN_CONNECT_WIDEST.to_string(),
            resource_type: SSE_CONNECT,
        },
        NotFoundCase {
            case: "ListSseConnectTransitGatewayAttachments selected by a connect that never existed",
            method: "GET",
            uri: format!("/sse-connect-tgw-attachments?sseConnectId={UNKNOWN_CONNECT_NARROWEST}"),
            body: None,
            resource_id: UNKNOWN_CONNECT_NARROWEST.to_string(),
            resource_type: SSE_CONNECT,
        },
        // The id travels inside the ARN this body carries, and the core network it names is
        // absent too: the refusal still names the CONNECT, which is the resource the call is
        // about.
        NotFoundCase {
            case: "CreateSseConnectAttachment naming a connect that never existed",
            method: "POST",
            uri: "/sse-connect-attachments".to_string(),
            body: Some(json!({
                "CoreNetworkId": "core-network-00000000000000099",
                "SseConnectArn": expected_arn(SSE_CONNECT, UNKNOWN_CONNECT_WIDEST),
            })),
            resource_id: UNKNOWN_CONNECT_WIDEST.to_string(),
            resource_type: SSE_CONNECT,
        },
        // The id travels in a body member here, and the operation models the field failure
        // as well — an id naming no connect is still the missing resource, not a malformed
        // request.
        NotFoundCase {
            case: "CreateSseConnectTransitGatewayAttachment naming a connect that never existed",
            method: "POST",
            uri: "/sse-connect-tgw-attachments".to_string(),
            body: Some(json!({
                "SseConnectId": UNKNOWN_CONNECT_WIDEST,
                "TransitGatewayArn": SOME_TRANSIT_GATEWAY,
            })),
            resource_id: UNKNOWN_CONNECT_WIDEST.to_string(),
            resource_type: SSE_CONNECT,
        },
        // The other kind of the family: the attachment itself.
        NotFoundCase {
            case: "GetSseConnectTransitGatewayAttachment on an attachment that never existed",
            method: "GET",
            uri: format!("/sse-connect-tgw-attachments/{UNKNOWN_GATEWAY_ATTACHMENT}"),
            body: None,
            resource_id: UNKNOWN_GATEWAY_ATTACHMENT.to_string(),
            resource_type: SSE_CONNECT_TRANSIT_GATEWAY_ATTACHMENT,
        },
        NotFoundCase {
            case: "DeleteSseConnectTransitGatewayAttachment on an attachment that never existed",
            method: "DELETE",
            uri: format!("/sse-connect-tgw-attachments/{OTHER_UNKNOWN_GATEWAY_ATTACHMENT}"),
            body: None,
            resource_id: OTHER_UNKNOWN_GATEWAY_ATTACHMENT.to_string(),
            resource_type: SSE_CONNECT_TRANSIT_GATEWAY_ATTACHMENT,
        },
    ];

    for row in &rows {
        assert_not_found(&emulator, row).await;
    }

    // The text belongs to the KIND, not to the operation: the same create, with a connect it
    // CAN resolve and a core network it cannot, answers for the core network — which is one
    // of the kinds AWS names in no prose, so that refusal carries the constant message.
    let case = "CreateSseConnectAttachment naming a core network that never existed";
    let (status, created) = create_connect(
        &emulator,
        json!({ "SseVendor": "not-found-message", "SseRegions": ["us-west-2", "eu-west-1"] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case}: CreateSseConnect expected 200, got {status} with {created}"
    );
    let connect = connect_id_of(case, &created);
    await_available(&emulator, case, &connect).await;
    let unknown_core = "core-network-00000000000000099";
    assert_not_found(
        &emulator,
        &NotFoundCase {
            case,
            method: "POST",
            uri: "/sse-connect-attachments".to_string(),
            body: Some(json!({
                "CoreNetworkId": unknown_core,
                "SseConnectArn": expected_arn(SSE_CONNECT, &connect),
            })),
            resource_id: unknown_core.to_string(),
            resource_type: CORE_NETWORK,
        },
    )
    .await;
}

/// The ids below are of the form this service mints for a network scope and name nothing
/// stored. The model gives `NetworkScopeId` no form of its own (length 1 to 50 and the
/// all-permissive `^[\s\S]*$`, `smithy_query shape=NetworkScopeId`), so the form is the one
/// this service's ids are drawn over — the `network-scope-` prefix and 8 to 17 lowercase hex
/// digits, the band every id pattern the model DOES publish uses (`smithy_query
/// shape=CoreNetworkId,ContextStoreId`) — and the rows differ in the WIDTH of that hex as well
/// as in the kind the operation is addressed at.
const UNKNOWN_SCOPE_WIDEST: &str = "network-scope-0123456789abcdef0";
/// See [`UNKNOWN_SCOPE_WIDEST`]: the narrowest id the service's own band allows.
const UNKNOWN_SCOPE_NARROWEST: &str = "network-scope-0a1b2c3d";

/// An AWS account id for the principal routes to carry: "the 12-digit ID of the AWS account to
/// associate with the network scope" (`smithy_query query="doc"
/// shape="AssociateNetworkScopePrincipalRequest" member="Principal"`). The scope is resolved
/// ahead of it, so what it names is immaterial to the refusal under test.
const SOME_ACCOUNT: &str = "210987654321";

#[tokio::test]
async fn network_scope_not_found_refusals_name_the_kind_and_the_id() {
    let emulator = Emulator::new();

    // Every row addresses a network scope the store does not hold — through a different
    // operation, carrying the id in a different place: a path label, and the id inside the ARN
    // a tagging route carries.
    let rows = vec![
        NotFoundCase {
            case: "GetNetworkScope on a scope that never existed",
            method: "GET",
            uri: format!("/network-scopes/{UNKNOWN_SCOPE_WIDEST}"),
            body: None,
            resource_id: UNKNOWN_SCOPE_WIDEST.to_string(),
            resource_type: NETWORK_SCOPE,
        },
        NotFoundCase {
            case: "GetNetworkScope on the narrowest id the form allows",
            method: "GET",
            uri: format!("/network-scopes/{UNKNOWN_SCOPE_NARROWEST}"),
            body: None,
            resource_id: UNKNOWN_SCOPE_NARROWEST.to_string(),
            resource_type: NETWORK_SCOPE,
        },
        NotFoundCase {
            case: "UpdateNetworkScope on a scope that never existed",
            method: "PATCH",
            uri: format!("/network-scopes/{UNKNOWN_SCOPE_WIDEST}"),
            body: Some(json!({ "Name": "renamed" })),
            resource_id: UNKNOWN_SCOPE_WIDEST.to_string(),
            resource_type: NETWORK_SCOPE,
        },
        NotFoundCase {
            case: "DeleteNetworkScope on a scope that never existed",
            method: "DELETE",
            uri: format!("/network-scopes/{UNKNOWN_SCOPE_NARROWEST}"),
            body: None,
            resource_id: UNKNOWN_SCOPE_NARROWEST.to_string(),
            resource_type: NETWORK_SCOPE,
        },
        NotFoundCase {
            case: "ListNetworkScopePrincipals of a scope that never existed",
            method: "GET",
            uri: format!("/network-scopes/{UNKNOWN_SCOPE_WIDEST}/principals"),
            body: None,
            resource_id: UNKNOWN_SCOPE_WIDEST.to_string(),
            resource_type: NETWORK_SCOPE,
        },
        NotFoundCase {
            case: "ListNetworkScopePrincipals of a scope that never existed, with a selector",
            method: "GET",
            uri: format!(
                "/network-scopes/{UNKNOWN_SCOPE_NARROWEST}/principals?principals={SOME_ACCOUNT}"
            ),
            body: None,
            resource_id: UNKNOWN_SCOPE_NARROWEST.to_string(),
            resource_type: NETWORK_SCOPE,
        },
        NotFoundCase {
            case: "AssociateNetworkScopePrincipal with a scope that never existed",
            method: "POST",
            uri: format!("/network-scopes/{UNKNOWN_SCOPE_WIDEST}/principals"),
            body: Some(json!({ "Principal": SOME_ACCOUNT })),
            resource_id: UNKNOWN_SCOPE_WIDEST.to_string(),
            resource_type: NETWORK_SCOPE,
        },
        // The removal of ONE principal is published on the one route this endpoint's front
        // door can place on no action to authorize, so it is refused there whatever scope the
        // path names — never answered about the resource. That refusal is tabled beside the
        // rest of the network-scope surface, in
        // `global_network_lifecycle::network_scopes`.
        // The id travels inside the ARN this route carries rather than in a label of its own:
        // the refusal still names the scope the way every refusal about one does.
        NotFoundCase {
            case: "ListTagsForResource on the ARN of a scope that never existed",
            method: "GET",
            uri: tags_uri(&expected_arn(NETWORK_SCOPE, UNKNOWN_SCOPE_NARROWEST)),
            body: None,
            resource_id: UNKNOWN_SCOPE_NARROWEST.to_string(),
            resource_type: NETWORK_SCOPE,
        },
    ];

    for row in &rows {
        assert_not_found(&emulator, row).await;
    }
}
