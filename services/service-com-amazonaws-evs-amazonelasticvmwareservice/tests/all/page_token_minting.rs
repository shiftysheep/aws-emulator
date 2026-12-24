// SPDX-License-Identifier: CC0-1.0

//! WHEN a `@paginated` operation of this service mints a `nextToken` and WHICH position
//! the one it mints names, driven end to end over awsJson1_0 through all five of them.
//!
//! The rule under test: a page reports at most the items the request's bound allows and
//! then hands back a token only when the scan held ONE more item — "If nextToken is
//! returned, there are more results available. Make the call again using the returned
//! token with all other arguments unchanged to retrieve the next page" (the `nextToken`
//! doc every `@paginated` operation of this service carries,
//! `smithy_query(query="operation",operation="ListEnvironments")`) — and the position the
//! minted token names is the KEY of the first item that page did not report, whatever
//! type that collection's key is. A page that exhausted its scan mints no token at all,
//! which is how a caller learns the listing is finished.
//!
//! This is the closing half of the pagination rule whose opening halves
//! `tests/all/page_size_bound.rs` (the page bound) and `tests/all/page_token_binding.rs`
//! (which tokens resume a listing) own, and the handlers of all five operations now take
//! it from one place, so these rows go through that one step for every one of them.
//!
//! The rows span what the rule generalises over:
//!
//! * the LISTING, as all five `@paginated` operations — over collections of different
//!   lengths (two environments, three hosts, two connectors, three entitlements, ten VLAN
//!   subnets) and keyed in different ways: by an environment id, by a DNS host name, by a
//!   connector id, by an INTEGER VLAN id, and by a composite entitlement key;
//! * the page BOUND, as every bound that leaves a different number of items over: one
//!   item, two, three, one short of the collection, exactly the collection, one more than
//!   it, and no bound at all — so each listing is walked both with a leftover item at
//!   every page and with none at all.
//!
//! The token a page mints is read back through this service's own decoder, under the
//! scope the handler builds, so a row asserts the cursor itself and not merely that the
//! next page happens to start in the right place.
//!
//! The harness (`emulator`, `call`, `create_settled`) is the one `environment_lifecycle`
//! owns and the connector helper the one `entitlement_connector` owns, so every listing
//! is driven the way a client drives it.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_evs_amazonelasticvmwareservice as evs;

use crate::entitlement_connector::connector_in;
use crate::environment_lifecycle::{call, create_settled, emulator, error_type, Emulator, REGION};

/// The `ConnectorType` values this suite gives an environment, from the catalog this
/// crate generated from the model (`smithy_query(query="shape", shape="ConnectorType")`):
/// two of them, so the connector listing holds more than one page. Only one LIVE connector
/// of a type can exist in an environment, and an entitlement is tracked through the
/// vCenter Server appliance, so `VCENTER` is one of the two.
const SDDC_MANAGER: &str = "SDDC_MANAGER";
/// See [`SDDC_MANAGER`].
const VCENTER: &str = "VCENTER";

/// The only `EntitlementType` the model declares
/// (`smithy_query(query="shape", shape="EntitlementType")`).
const WINDOWS_SERVER: &str = "WINDOWS_SERVER";

/// How a reported item names the position a token of its listing would resume at: the KEY
/// of the collection that listing pages over, built from the item as it arrives on the
/// wire.
type CursorOf = fn(&Value) -> String;

/// One paginated listing: the request that addresses the collection it pages over, how
/// the items of that collection are keyed, and the scope a token of it belongs to.
struct Listing {
    /// How a case names this listing in an assertion message.
    case: String,
    /// The operation the request targets.
    operation: &'static str,
    /// The output member the page arrives in.
    member: &'static str,
    /// Everything the request carries apart from `maxResults` and `nextToken`.
    request: Value,
    /// The request members that SELECT what this listing pages over, in the order the
    /// handler adds them to the scope a token of it is authenticated under.
    selectors: Vec<String>,
    /// The key of a reported item, as the cursor of a token naming it would be written.
    cursor_of: CursorOf,
    /// How many items the addressed collection holds.
    total: usize,
}

impl Listing {
    /// The scope a token of this listing is authenticated under — the listing's identity
    /// as the service states it, so a token decoded under it is a token the handler
    /// minted for THIS listing.
    fn scope(&self) -> evs::state::PageScope {
        self.selectors.iter().fold(
            evs::state::PageScope::new(self.operation, REGION),
            |scope, selector| scope.selecting(selector),
        )
    }
}

/// The cursor of an environment: the `environmentId` the store keys it by.
fn environment_cursor(item: &Value) -> String {
    text(item, "environmentId")
}

/// The cursor of a host: the DNS host name the store keys it by.
fn host_cursor(item: &Value) -> String {
    text(item, "hostName")
}

/// The cursor of a connector: the `connectorId` the store keys it by.
fn connector_cursor(item: &Value) -> String {
    text(item, "connectorId")
}

/// The cursor of a VLAN: the `vlanId`, which is an INTEGER on the wire
/// (`smithy_query(query="shape", shape="Vlan")`) and so is rendered to the token's text
/// as the decimal that integer is.
fn vlan_cursor(item: &Value) -> String {
    item["vlanId"]
        .as_i64()
        .unwrap_or_else(|| panic!("a reported VLAN carries an integer vlanId, got {item}"))
        .to_string()
}

/// The cursor of an entitlement: the composite key the store keys it by, built by this
/// service's own [`evs::state::entitlement_key`] from the three members a reported
/// entitlement carries.
fn entitlement_cursor(item: &Value) -> String {
    evs::state::entitlement_key(
        &text(item, "connectorId"),
        &text(item, "vmId"),
        &text(item, "type"),
    )
}

/// One text member of a reported item.
fn text(item: &Value, member: &str) -> String {
    item[member]
        .as_str()
        .unwrap_or_else(|| panic!("a reported item carries {member}, got {item}"))
        .to_string()
}

/// Call one listing with the page bound and the token the case names.
async fn page(
    router: &Emulator,
    listing: &Listing,
    max_results: Option<i64>,
    token: Option<&str>,
) -> (u16, Value) {
    let mut request = listing.request.clone();
    if let Some(bound) = max_results {
        request["maxResults"] = json!(bound);
    }
    if let Some(token) = token {
        request["nextToken"] = json!(token);
    }
    call(router, listing.operation, &request).await
}

/// Walk one listing to its end with the bound the case names, returning the items of each
/// page and the `nextToken` each page reported, in page order.
async fn walk(
    router: &Emulator,
    listing: &Listing,
    max_results: Option<i64>,
) -> (Vec<Vec<Value>>, Vec<Option<String>>) {
    let case = format!("{} with maxResults {max_results:?}", listing.case);
    let mut pages: Vec<Vec<Value>> = Vec::new();
    let mut tokens: Vec<Option<String>> = Vec::new();
    let mut next_token: Option<String> = None;
    loop {
        let (status, body) = page(router, listing, max_results, next_token.as_deref()).await;
        assert_eq!(
            status, 200,
            "case {case}: expected HTTP 200, got {status} ({}) {body}",
            error_type(&body)
        );
        let items = body[listing.member]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: no {} in {body}", listing.member))
            .clone();
        pages.push(items);
        next_token = body["nextToken"].as_str().map(str::to_string);
        tokens.push(next_token.clone());
        assert!(
            pages.len() <= listing.total + 1,
            "case {case}: pagination did not terminate after {} pages",
            pages.len()
        );
        if next_token.is_none() {
            return (pages, tokens);
        }
    }
}

/// The five collections this suite pages over, in one emulator: two environments, and on
/// one of them three hosts, two connectors, three entitlements and the ten VLAN subnets
/// every create provisions.
async fn listings(router: &Emulator) -> Vec<Listing> {
    // Settled, because a list addressed to an environment that is still initializing is
    // refused (`tests/all/list_while_initializing.rs` owns that rule), and because a host
    // can only join a deployed environment.
    let subject = create_settled(router, Some("minting-subject")).await;
    create_settled(router, Some("minting-other")).await;

    for index in 0..3 {
        let host_name = format!("esx-mint-{index}");
        let (status, body) = call(
            router,
            "CreateEnvironmentHost",
            &json!({
                "environmentId": subject,
                "host": {
                    "hostName": host_name,
                    "keyName": "evs-key",
                    "instanceType": "i4i.metal",
                },
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "host {host_name}: expected HTTP 200, got {status} ({}) {body}",
            error_type(&body)
        );
    }

    let mut vcenter = String::new();
    for connector_type in [SDDC_MANAGER, VCENTER] {
        let connector = connector_in(router, "the minted tokens", &subject, connector_type).await;
        if connector_type == VCENTER {
            vcenter = connector;
        }
    }

    let (status, body) = call(
        router,
        "CreateEntitlement",
        &json!({
            "environmentId": subject,
            "connectorId": vcenter,
            "entitlementType": WINDOWS_SERVER,
            // The modelled `VmId` pattern is `^vm-[0-9]+$`.
            "vmIds": ["vm-1", "vm-2", "vm-3"],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the entitlements: expected HTTP 200, got {status} ({}) {body}",
        error_type(&body)
    );

    vec![
        Listing {
            case: "ListEnvironments".to_string(),
            operation: "ListEnvironments",
            member: "environmentSummaries",
            request: json!({}),
            selectors: Vec::new(),
            cursor_of: environment_cursor,
            total: 2,
        },
        Listing {
            case: "ListEnvironmentHosts".to_string(),
            operation: "ListEnvironmentHosts",
            member: "environmentHosts",
            request: json!({ "environmentId": subject }),
            selectors: vec![subject.clone()],
            cursor_of: host_cursor,
            total: 3,
        },
        Listing {
            case: "ListEnvironmentConnectors".to_string(),
            operation: "ListEnvironmentConnectors",
            member: "connectors",
            request: json!({ "environmentId": subject }),
            selectors: vec![subject.clone()],
            cursor_of: connector_cursor,
            total: 2,
        },
        Listing {
            case: "ListEnvironmentVlans".to_string(),
            operation: "ListEnvironmentVlans",
            member: "environmentVlans",
            // The ten VLAN subnets `InitialVlans` names, one per member.
            request: json!({ "environmentId": subject }),
            selectors: vec![subject.clone()],
            cursor_of: vlan_cursor,
            total: 10,
        },
        Listing {
            case: "ListVmEntitlements".to_string(),
            operation: "ListVmEntitlements",
            member: "entitlements",
            request: json!({
                "environmentId": subject,
                "connectorId": vcenter,
                "entitlementType": WINDOWS_SERVER,
            }),
            selectors: vec![subject, vcenter, WINDOWS_SERVER.to_string()],
            cursor_of: entitlement_cursor,
            total: 3,
        },
    ]
}

/// The secret the emulator's Amazon EVS store authenticates its own page tokens under:
/// what a token a handler minted is read back with, through the very code the handler
/// uses.
fn page_token_key(router: &Emulator) -> evs::state::PageTokenKey {
    evs::state::service_state(&*router.engine)
        .expect("the in-memory engine carries this service's store")
        .lock()
        .page_token_key
}

#[tokio::test]
async fn a_page_mints_a_token_for_the_first_item_it_did_not_report_and_none_when_there_is_no_such_item(
) {
    let router = emulator();
    let listings = listings(&router).await;
    let key = page_token_key(&router);

    for listing in &listings {
        // Every bound that leaves a different number of items over, plus no bound at all.
        let mut bounds: Vec<Option<i64>> = vec![
            None,
            Some(1),
            Some(2),
            Some(3),
            Some(listing.total as i64 - 1),
            Some(listing.total as i64),
            Some(listing.total as i64 + 1),
        ];
        bounds.dedup();
        for max_results in bounds {
            if max_results.is_some_and(|bound| bound < 1) {
                continue;
            }
            let case = format!("{} with maxResults {max_results:?}", listing.case);
            let (pages, tokens) = walk(&router, listing, max_results).await;

            // The fixture itself: the walk reported every item of the collection exactly
            // once, so "the first item this page did not report" is well defined below.
            let reported: Vec<&Value> = pages.iter().flatten().collect();
            let distinct: BTreeSet<String> = reported
                .iter()
                .map(|item| (listing.cursor_of)(item))
                .collect();
            assert_eq!(
                (reported.len(), distinct.len()),
                (listing.total, listing.total),
                "case {case}: the walk must report each of the {} items once, got {reported:?}",
                listing.total
            );

            let mut already_reported = 0_usize;
            for (index, items) in pages.iter().enumerate() {
                already_reported += items.len();
                let leftover = pages.get(index + 1).and_then(|next| next.first());
                let token = tokens[index].as_deref();
                assert_eq!(
                    token.is_some(),
                    leftover.is_some(),
                    "case {case}: page {index} reported {already_reported} of {} items, so a \
                     token is minted exactly when one is left over; got token {token:?} for \
                     leftover {leftover:?}",
                    listing.total
                );
                let (Some(token), Some(leftover)) = (token, leftover) else {
                    continue;
                };
                let expected = (listing.cursor_of)(leftover);
                let cursor = evs::state::decode_page_token(&key, &listing.scope(), token)
                    .unwrap_or_else(|error| {
                        panic!(
                            "case {case}: page {index} must mint a token of its own listing, \
                             got {error:?} for {token}"
                        )
                    });
                assert_eq!(
                    cursor, expected,
                    "case {case}: page {index} must mint a token naming the first item it did \
                     not report, expected {expected:?}, got {cursor:?}"
                );
            }
        }
    }
}
