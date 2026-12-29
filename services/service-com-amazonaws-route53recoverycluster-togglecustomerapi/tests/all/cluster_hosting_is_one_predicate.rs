// SPDX-License-Identifier: CC0-1.0

//! WHETHER the three lookups of this data plane decide "hosted on the cluster this request
//! reached" the same way, end to end over both planes.
//!
//! The rule under test: a resource of the control plane's registry is served at a cluster
//! endpoint of this API only when the cluster whose endpoint the request reached hosts it,
//! and a request that named no cluster is held to none ("You access one of the endpoints
//! for the cluster to get or update the routing control state", and an unfiltered listing
//! "lists all the routing controls in the cluster"). That is ONE predicate over the cluster
//! a registry record names as its host, and the three lookups that narrow this plane reach
//! it: the single-control lookup behind `GetRoutingControlState`, the listing behind an
//! unfiltered `ListRoutingControls`, and the existence check a `ControlPanelArn` filter is
//! held to.
//!
//! The suites beside this one pin each lookup's own answer against a fixture; this one pins
//! the three AGAINST EACH OTHER, so a lookup that decided hosting differently from the
//! others — which is what three separate copies of the predicate allow — fails here.
//!
//! Every call goes to the address the CONTROL plane published for the cluster
//! (`Cluster.ClusterEndpoints[].Endpoint`), over the wire the real SDK uses (`POST` with
//! `X-Amz-Target: ToggleCustomerAPI.<Op>` and an awsJson1_0 body).
//!
//! The rows span what the predicate generalises over: clusters differing in how much they
//! host (two panels with two controls between them, one panel with one, and a cluster
//! hosting only an empty panel); a control panel holding controls and one holding none;
//! every routing control and every control panel of the account asked for at every address,
//! so each is asked both where it is served and where it is not; and the address that names
//! no cluster, which is this emulator's own endpoint.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::common::{
    call_at, create_cluster, create_control_panel, create_routing_control, emulator_at,
    error_code, listed_arns, published_endpoint, Control, Panel, REGION,
    RESOURCE_NOT_FOUND_STATUS,
};

/// The base this emulator is reachable at for these rows: the published endpoints are
/// addresses on it, and every row dials exactly what was published.
const BASE: &str = "https://127.0.0.1:39841";

/// One cluster of the fixture: the address it publishes for this data plane and the control
/// panels created on it.
struct Cluster {
    /// The name the cluster was created under, which names the case.
    name: &'static str,
    arn: String,
    /// The address `DescribeCluster` published for it.
    endpoint: String,
    panels: Vec<Panel>,
}

/// One control panel of the fixture's layout: its name and the routing controls created in
/// it.
type PanelLayout = (&'static str, &'static [&'static str]);

/// The fixture: three clusters created through the CONTROL plane — the only way a routing
/// control or a control panel exists — each with the address it publishes for this data
/// plane.
///
/// They differ in how much they host: two panels with two controls between them, one panel
/// with one control, and a panel holding no control at all. Control and panel names repeat
/// across clusters, so nothing can be told apart by name.
async fn fixture(router: &MultiServiceRouter) -> Vec<Cluster> {
    let layout: &[(&'static str, &'static [PanelLayout])] = &[
        (
            "alpha",
            &[("panel-one", &["control-a"]), ("panel-two", &["control-a"])],
        ),
        ("beta", &[("panel-one", &["control-a"])]),
        ("gamma", &[("panel-one", &[])]),
    ];

    let mut clusters = Vec::new();
    for (name, panels) in layout {
        let arn = create_cluster(router, &format!("hosting-{name}")).await;
        let mut created = Vec::new();
        for (panel_name, control_names) in *panels {
            let mut panel = create_control_panel(router, &arn, panel_name).await;
            for control_name in *control_names {
                let control = create_routing_control(router, &panel, control_name).await;
                panel.controls.push(control);
            }
            created.push(panel);
        }
        let endpoint = published_endpoint(router, &arn, REGION, name).await;
        clusters.push(Cluster {
            name,
            arn,
            endpoint,
            panels: created,
        });
    }
    clusters
}

/// One address a row is asked at: how a case names it, the endpoint dialled, and the
/// cluster it names — `None` for this emulator's own endpoint, which names no cluster.
struct Address {
    label: String,
    endpoint: String,
    suffix: &'static str,
    cluster_arn: Option<String>,
}

/// Every address the rows are asked at: each cluster's own published endpoint, and this
/// emulator's own endpoint under the bare `/` request URI of this protocol.
fn addresses(clusters: &[Cluster]) -> Vec<Address> {
    let mut addresses: Vec<Address> = clusters
        .iter()
        .map(|cluster| Address {
            label: format!("cluster {}'s endpoint {}", cluster.name, cluster.endpoint),
            endpoint: cluster.endpoint.clone(),
            suffix: "",
            cluster_arn: Some(cluster.arn.clone()),
        })
        .collect();
    addresses.push(Address {
        label: format!("this emulator's own endpoint {BASE}, which names no cluster"),
        endpoint: BASE.to_string(),
        suffix: "/",
        cluster_arn: None,
    });
    addresses
}

/// Every `RoutingControl` a `ListRoutingControls` reports at `address`, optionally narrowed
/// to `control_panel_arn`, following `NextToken` to the end of the set — or the status and
/// body of the refusal the call was answered with instead.
///
/// `bound` is one page more than the account's whole set can need, so a token that never
/// terminates fails the case instead of hanging.
async fn listed_at(
    router: &MultiServiceRouter,
    address: &Address,
    control_panel_arn: Option<&str>,
    bound: usize,
    case: &str,
) -> Result<Vec<Value>, (u16, Value)> {
    let mut collected = Vec::new();
    let mut next_token: Option<String> = None;
    for _ in 0..(bound + 2) {
        let mut request = serde_json::Map::new();
        if let Some(panel) = control_panel_arn {
            request.insert("ControlPanelArn".to_string(), json!(panel));
        }
        if let Some(token) = &next_token {
            request.insert("NextToken".to_string(), json!(token));
        }
        let (status, body) = call_at(
            router,
            &address.endpoint,
            address.suffix,
            "ListRoutingControls",
            &Value::Object(request),
            case,
        )
        .await;
        if status != 200 {
            return Err((status, body));
        }
        let page = body
            .get("RoutingControls")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case}: RoutingControls is required, got {body}"))
            .clone();
        collected.extend(page);
        next_token = body
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if next_token.is_none() {
            return Ok(collected);
        }
    }
    panic!("case {case}: ListRoutingControls kept issuing a NextToken past the end of the set");
}

/// RULE: at one address, the single-control lookup, the unfiltered listing and the
/// `ControlPanelArn` filter's existence check all serve exactly the resources the cluster
/// that address names hosts — and an address that names no cluster serves them all.
#[tokio::test]
async fn the_three_lookups_agree_on_which_cluster_hosts_a_resource() {
    let router = emulator_at(BASE);
    let clusters = fixture(&router).await;

    let controls: Vec<(&Control, &str)> = clusters
        .iter()
        .flat_map(|cluster| {
            cluster.panels.iter().flat_map(move |panel| {
                panel
                    .controls
                    .iter()
                    .map(move |control| (control, cluster.arn.as_str()))
            })
        })
        .collect();
    let panels: Vec<(&Panel, &str)> = clusters
        .iter()
        .flat_map(|cluster| {
            cluster
                .panels
                .iter()
                .map(move |panel| (panel, cluster.arn.as_str()))
        })
        .collect();

    // The fixture spreads the account's resources over more than one cluster, so every row
    // below is asked both where it is served and where it is not.
    assert!(
        clusters.len() > 1 && controls.len() > 2 && panels.len() > 2,
        "case \"the fixture\": the account's resources must span more than one cluster, got \
         {} clusters, {} controls and {} panels",
        clusters.len(),
        controls.len(),
        panels.len()
    );

    for address in addresses(&clusters) {
        // What the cluster this address names hosts, which is what all three lookups are
        // held to: every resource of the account when the address names no cluster.
        let hosted_here = |cluster_arn: &str| {
            address
                .cluster_arn
                .as_ref()
                .is_none_or(|addressed| addressed == cluster_arn)
        };

        // Lookup 1 — the unfiltered listing.
        let listed = listed_at(&router, &address, None, controls.len() + 1, &address.label)
            .await
            .unwrap_or_else(|(status, body)| {
                panic!(
                    "case {}: an unfiltered listing is served at every address, got {status} \
                     with {body}",
                    address.label
                )
            });
        let reported = listed_arns(&listed);
        let mut sorted = reported.clone();
        sorted.sort();
        let mut expected: Vec<String> = controls
            .iter()
            .filter(|(_, cluster_arn)| hosted_here(cluster_arn))
            .map(|(control, _)| control.arn.clone())
            .collect();
        expected.sort();
        assert_eq!(
            sorted, expected,
            "case {}: the listing must report exactly the routing controls this address \
             serves, got {sorted:?}",
            address.label
        );

        // Lookup 2 — the single-control lookup, over every routing control of the account.
        for (control, cluster_arn) in &controls {
            let case = format!("GetRoutingControlState({}) at {}", control.arn, address.label);
            let (status, body) = call_at(
                &router,
                &address.endpoint,
                address.suffix,
                "GetRoutingControlState",
                &json!({ "RoutingControlArn": control.arn }),
                &case,
            )
            .await;
            let served = status == 200;
            assert_eq!(
                served,
                hosted_here(cluster_arn),
                "case {case}: the state read must serve exactly the routing controls this \
                 address hosts, got {status} with {body}"
            );
            assert_eq!(
                served,
                reported.contains(&control.arn),
                "case {case}: the state read and the listing must agree about what this \
                 address serves, got {status} beside {reported:?}"
            );
            if !served {
                assert_eq!(
                    error_code(&body),
                    "ResourceNotFoundException",
                    "case {case}: a control another cluster hosts is as unknown here as one \
                     the control plane never minted, got {body}"
                );
            }
        }

        // Lookup 3 — the existence check a `ControlPanelArn` filter is held to, over every
        // control panel of the account.
        for (panel, cluster_arn) in &panels {
            let case = format!("ListRoutingControls(panel={}) at {}", panel.arn, address.label);
            let filtered = listed_at(
                &router,
                &address,
                Some(&panel.arn),
                controls.len() + 1,
                &case,
            )
            .await;
            assert_eq!(
                filtered.is_ok(),
                hosted_here(cluster_arn),
                "case {case}: the filter must serve exactly the control panels this address \
                 hosts, got {filtered:?}"
            );
            match filtered {
                Ok(entries) => {
                    // The filter narrows the very set the unfiltered listing reported, so
                    // the two lookups cannot disagree about which controls are hosted here.
                    let mut narrowed = listed_arns(&entries);
                    narrowed.sort();
                    let mut from_unfiltered: Vec<String> = listed
                        .iter()
                        .filter(|entry| {
                            entry["ControlPanelArn"].as_str() == Some(panel.arn.as_str())
                        })
                        .map(|entry| {
                            entry["RoutingControlArn"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string()
                        })
                        .collect();
                    from_unfiltered.sort();
                    assert_eq!(
                        narrowed, from_unfiltered,
                        "case {case}: a filtered listing must report the unfiltered listing's \
                         controls of that panel, got {narrowed:?}"
                    );
                }
                Err((status, body)) => {
                    assert_eq!(
                        status, RESOURCE_NOT_FOUND_STATUS,
                        "case {case}: a panel another cluster hosts is not served here, got \
                         {status} with {body}"
                    );
                    assert_eq!(
                        error_code(&body),
                        "ResourceNotFoundException",
                        "case {case}: expected the not-found class, got {body}"
                    );
                }
            }
        }
    }
}
