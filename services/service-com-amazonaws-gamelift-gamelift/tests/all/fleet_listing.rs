// SPDX-License-Identifier: CC0-1.0

//! The fleet listing contract, over the wire: `ListFleets` reports the identifiers of the
//! fleets this service stores, narrowed by the build or script selector the request
//! carries and handed out in sequential pages.
//!
//! The rule the rows below assert: a reporting list answers the stored collection narrowed
//! by every selector the request sets — each matching the corresponding member of the
//! stored record exactly, whichever of the identifier forms the member accepts the request
//! spells it in — and pages that narrowed collection, where a `NextToken` resumes at the
//! boundary the previous page ended on and a token the collection did not issue is
//! refused.
//!
//! The harness (`GameLift`) is the one `hosting_loop` already drives the production
//! dispatch path with; the fleet helpers are its own.

use serde_json::{json, Value};

use super::hosting_loop::{anywhere_fleet, settle_due_transitions, GameLift};

/// A managed fleet request deploying `build`, with the parameters `CreateFleet` documents
/// as required for compute type `EC2`.
fn build_fleet(name: &str, build: &str) -> Value {
    json!({
        "Name": name,
        "BuildId": build,
        "EC2InstanceType": "c5.large",
        "ComputeType": "EC2",
    })
}

/// A managed fleet request deploying `script` — the Realtime spelling of
/// [`build_fleet`], the other of the two a managed fleet may carry.
fn script_fleet(name: &str, script: &str) -> Value {
    json!({
        "Name": name,
        "ScriptId": script,
        "EC2InstanceType": "c5.large",
        "ComputeType": "EC2",
    })
}

/// The `FleetIds` `ListFleets` reports for `request`, in the order it reports them.
async fn list_fleets(gamelift: &GameLift, request: Value) -> Vec<String> {
    let listed = gamelift.ok("ListFleets", request).await;
    listed["FleetIds"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("ListFleets must report a list, got {listed}"))
        .iter()
        .map(|id| {
            id.as_str()
                .unwrap_or_else(|| panic!("a reported FleetId must be a string, got {id}"))
                .to_string()
        })
        .collect()
}

/// One fleet to store before the selector rows run.
struct Stored {
    label: &'static str,
    request: Value,
}

/// The fleets every selector row below is asserted against. They differ along what the
/// selectors narrow over: two fleets SHARE one build, one build id is a strict extension
/// of that shared one (so an exact-match selector cannot behave like a prefix one), two
/// fleets deploy a script instead of a build, and one fleet (an Anywhere fleet) deploys
/// neither.
fn stored_fleets() -> Vec<Stored> {
    vec![
        Stored {
            label: "one of two fleets deploying the shared build",
            request: build_fleet("shared-build-one", "build-shared"),
        },
        Stored {
            label: "the other fleet deploying the shared build",
            request: build_fleet("shared-build-two", "build-shared"),
        },
        Stored {
            label: "a fleet whose build id extends the shared one",
            request: build_fleet("extended-build", "build-shared-extra"),
        },
        Stored {
            label: "a fleet deploying a build of its own",
            request: build_fleet("solo-build", "build-solo"),
        },
        Stored {
            label: "a fleet deploying a script",
            request: script_fleet("script-live", "script-live"),
        },
        Stored {
            label: "a fleet deploying another script",
            request: script_fleet("script-other", "script-other"),
        },
        Stored {
            label: "a fleet deploying neither a build nor a script",
            request: anywhere_fleet("anywhere-listed", &["custom-listing-rack"]),
        },
    ]
}

/// `ListFleets` reports the identifiers of the stored fleets, narrowed by the build or
/// script selector the request carries, and the fleets it names are the ones
/// `DescribeFleetAttributes` reports.
#[tokio::test]
async fn the_list_reports_the_stored_fleet_ids_narrowed_by_each_selector() {
    struct Case {
        label: &'static str,
        request: Value,
        /// The labels of [`stored_fleets`] rows the request must report, in no particular
        /// order ("Fleet IDs are returned in no particular order").
        expected: Vec<&'static str>,
    }

    let gamelift = GameLift::new();

    // A fresh store holds no fleets, so the list is an empty collection rather than a
    // refusal or a missing member.
    assert_eq!(
        list_fleets(&gamelift, json!({})).await,
        Vec::<String>::new(),
        "a store holding no fleets must report an empty collection"
    );

    let stored = stored_fleets();
    let mut created: Vec<Value> = Vec::new();
    for fleet in &stored {
        let response = gamelift.ok("CreateFleet", fleet.request.clone()).await;
        created.push(response["FleetAttributes"].clone());
    }
    let attributes_of = |label: &str| -> Value {
        let index = stored
            .iter()
            .position(|fleet| fleet.label == label)
            .unwrap_or_else(|| panic!("no stored fleet is labelled {label:?}"));
        created[index].clone()
    };
    let id_of_label = |label: &str| -> String {
        attributes_of(label)["FleetId"]
            .as_str()
            .expect("CreateFleet must report a FleetId")
            .to_string()
    };
    // The ARN forms `BuildIdOrArn` and `ScriptIdOrArn` also accept: the very ARNs the
    // creates reported for the resources those fleets deploy.
    let shared_build_arn = attributes_of("one of two fleets deploying the shared build")["BuildArn"]
        .as_str()
        .expect("a fleet deploying a build must report its BuildArn")
        .to_string();
    let script_arn = attributes_of("a fleet deploying a script")["ScriptArn"]
        .as_str()
        .expect("a fleet deploying a script must report its ScriptArn")
        .to_string();

    let cases = vec![
        Case {
            label: "no selector at all reports every stored fleet",
            request: json!({}),
            expected: stored.iter().map(|fleet| fleet.label).collect(),
        },
        Case {
            label: "a build two fleets deploy reports both of them",
            request: json!({"BuildId": "build-shared"}),
            expected: vec![
                "one of two fleets deploying the shared build",
                "the other fleet deploying the shared build",
            ],
        },
        Case {
            label: "the ARN of that build selects exactly the same fleets",
            request: json!({"BuildId": &shared_build_arn}),
            expected: vec![
                "one of two fleets deploying the shared build",
                "the other fleet deploying the shared build",
            ],
        },
        Case {
            label: "a build id is matched whole, not as a prefix",
            request: json!({"BuildId": "build-shared-extra"}),
            expected: vec!["a fleet whose build id extends the shared one"],
        },
        Case {
            label: "a build one fleet deploys reports that fleet",
            request: json!({"BuildId": "build-solo"}),
            expected: vec!["a fleet deploying a build of its own"],
        },
        Case {
            label: "a build no fleet deploys reports nothing",
            request: json!({"BuildId": "build-nowhere"}),
            expected: vec![],
        },
        Case {
            label: "a script one fleet deploys reports that fleet",
            request: json!({"ScriptId": "script-live"}),
            expected: vec!["a fleet deploying a script"],
        },
        Case {
            label: "the ARN of that script selects exactly the same fleet",
            request: json!({"ScriptId": &script_arn}),
            expected: vec!["a fleet deploying a script"],
        },
        Case {
            label: "a script no fleet deploys reports nothing",
            request: json!({"ScriptId": "script-nowhere"}),
            expected: vec![],
        },
        Case {
            label: "a build and a script together report nothing, since no fleet deploys both",
            request: json!({"BuildId": "build-shared", "ScriptId": "script-live"}),
            expected: vec![],
        },
    ];

    for case in &cases {
        let label = case.label;
        let mut reported = list_fleets(&gamelift, case.request.clone()).await;
        reported.sort();
        let mut expected: Vec<String> = case.expected.iter().map(|row| id_of_label(row)).collect();
        expected.sort();
        assert_eq!(
            reported, expected,
            "case {label:?}: the list must report exactly the matching fleet ids, got {reported:?}"
        );
    }

    // The ids name the STORED fleets: exactly the collection `DescribeFleetAttributes`
    // reports, and each one resolves through a describe to the record its create reported.
    let described = gamelift.ok("DescribeFleetAttributes", json!({})).await;
    let mut described_ids: Vec<String> = described["FleetAttributes"]
        .as_array()
        .expect("DescribeFleetAttributes must report a list")
        .iter()
        .map(|fleet| fleet["FleetId"].as_str().unwrap_or_default().to_string())
        .collect();
    described_ids.sort();
    let mut listed_ids = list_fleets(&gamelift, json!({})).await;
    listed_ids.sort();
    assert_eq!(
        listed_ids, described_ids,
        "the list and the describe must report the one stored collection, got {listed_ids:?}"
    );
    for fleet in &stored {
        let fleet_id = id_of_label(fleet.label);
        let one = gamelift
            .ok("DescribeFleetAttributes", json!({"FleetIds": [&fleet_id]}))
            .await;
        assert_eq!(
            one["FleetAttributes"][0],
            attributes_of(fleet.label),
            "case {:?}: a listed fleet must describe as the record its create reported",
            fleet.label
        );
    }

    // Listing the fleets changed nothing: the same list, run again, reports exactly the
    // same collection.
    let first = list_fleets(&gamelift, json!({})).await;
    let second = list_fleets(&gamelift, json!({})).await;
    assert_eq!(
        first, second,
        "listing the fleets must not change what a later list reports, got {second:?}"
    );
}

/// `ListFleets` pages the collection it reports: a `Limit` bounds the page, the
/// `NextToken` it hands back resumes exactly where that page ended, and a token this
/// collection did not issue is refused.
#[tokio::test]
async fn the_list_pages_the_fleet_ids_and_refuses_a_foreign_token() {
    let gamelift = GameLift::new();
    // Nine fleets, so a page size divides the collection evenly for some rows and leaves a
    // partial last page for others. Every third one deploys a shared build, so a narrowed
    // walk pages a narrowed collection too.
    for index in 0..9 {
        let request = if index % 3 == 0 {
            build_fleet(&format!("paged-{index}"), "build-paged")
        } else {
            build_fleet(&format!("paged-{index}"), &format!("build-paged-{index}"))
        };
        gamelift.ok("CreateFleet", request).await;
    }

    // The order the unpaged list reports is the order a paged walk must reproduce.
    let selectors = [
        ("no selector", json!({})),
        ("one shared build", json!({"BuildId": "build-paged"})),
        ("one fleet's own build", json!({"BuildId": "build-paged-4"})),
    ];
    for (selector_label, selector) in &selectors {
        let whole = list_fleets(&gamelift, selector.clone()).await;
        for page_size in [1_usize, 2, 3, 9, 50] {
            let mut walked: Vec<String> = Vec::new();
            let mut token: Option<String> = None;
            loop {
                let mut request = selector.clone();
                request["Limit"] = json!(page_size);
                if let Some(token) = &token {
                    request["NextToken"] = json!(token);
                }
                let response = gamelift.ok("ListFleets", request).await;
                let page = response["FleetIds"].as_array().cloned().unwrap_or_default();
                assert!(
                    page.len() <= page_size,
                    "case {selector_label:?} page size {page_size}: a page must hold at most Limit \
                     fleet ids, got {}",
                    page.len()
                );
                walked.extend(
                    page.iter()
                        .map(|id| id.as_str().unwrap_or_default().to_string()),
                );
                match response["NextToken"].as_str() {
                    Some(next) => token = Some(next.to_string()),
                    None => break,
                }
            }
            assert_eq!(
                walked, whole,
                "case {selector_label:?} page size {page_size}: the paged walk must report every \
                 matching fleet once, in the order the unpaged list reports, got {walked:?}"
            );
        }
    }

    // A token minted for another collection is not an offset into this one — not even the
    // one the attribute describe of the same fleets issues — and neither is a value this
    // service never issued.
    let other = gamelift
        .ok("DescribeFleetAttributes", json!({"Limit": 1}))
        .await;
    let mut tokens = vec!["not-a-token-this-service-issued".to_string()];
    tokens.extend(other["NextToken"].as_str().map(str::to_string));
    for token in tokens {
        let (status, code) = gamelift.err("ListFleets", json!({"NextToken": token})).await;
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidRequestException"),
            "case token {token:?}: a token this collection did not issue must be refused, got \
             {status} {code}"
        );
    }

    // `Limit` is modelled `PositiveInteger` with range min 1, so the bound is the model's:
    // one below it is refused by the boundary walk.
    for limit in [0, -1] {
        let (status, code) = gamelift.err("ListFleets", json!({"Limit": limit})).await;
        assert_eq!(
            status, 400,
            "case Limit {limit}: a Limit below the modelled minimum must be refused with 400, got \
             {status} {code}"
        );
    }

    // The refused calls stored nothing and reported nothing: the collection is the nine
    // fleets the creates made.
    assert_eq!(
        list_fleets(&gamelift, json!({})).await.len(),
        9,
        "the refused calls must leave the collection as it was"
    );
}

/// A fleet the caller deleted leaves the collection this list reports, once the deletion
/// the clock owes has come due — "attribute objects are returned only for fleets that
/// currently exist", and this list names the same fleets.
#[tokio::test]
async fn a_deleted_fleet_leaves_the_list() {
    let gamelift = GameLift::new();
    let mut fleet_ids: Vec<String> = Vec::new();
    for index in 0..3 {
        let created = gamelift
            .ok(
                "CreateFleet",
                build_fleet(&format!("deleted-{index}"), "build-deleted"),
            )
            .await;
        fleet_ids.push(
            created["FleetAttributes"]["FleetId"]
                .as_str()
                .expect("CreateFleet must report a FleetId")
                .to_string(),
        );
    }

    let mut remaining = fleet_ids.clone();
    while let Some(deleted) = remaining.pop() {
        gamelift
            .ok("DeleteFleet", json!({"FleetId": &deleted}))
            .await;
        // "During the deletion process, the fleet status is changed to DELETING": the
        // fleet leaves state when that deletion comes due, so the list is read at the
        // instant the store has materialised it rather than after a wait.
        settle_due_transitions(&gamelift);

        let mut listed = list_fleets(&gamelift, json!({})).await;
        listed.sort();
        let mut expected = remaining.clone();
        expected.sort();
        assert_eq!(
            listed, expected,
            "case {deleted:?}: a deleted fleet must leave the list, got {listed:?}"
        );
        // The build selector walks the same collection, so it loses the fleet too.
        let mut narrowed = list_fleets(&gamelift, json!({"BuildId": "build-deleted"})).await;
        narrowed.sort();
        assert_eq!(
            narrowed, expected,
            "case {deleted:?}: a deleted fleet must leave the narrowed list as well, got \
             {narrowed:?}"
        );
    }
}
