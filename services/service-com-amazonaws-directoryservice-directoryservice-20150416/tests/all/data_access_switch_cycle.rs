// SPDX-License-Identifier: CC0-1.0

//! THE DS DATA FEATURE SWITCH, as a client that only calls the API observes it — across the
//! two planes of this service over one shared engine.
//!
//! `ds:EnableDirectoryDataAccess` and `ds:DisableDirectoryDataAccess` switch a setting of a
//! directory the control plane already holds, and neither is modelled with an output member
//! (`smithy_query(query="operation",operation="EnableDirectoryDataAccess")`: input
//! `{DirectoryId}`, output `{}`), so neither reports a status a caller could be told to wait
//! out and nothing is built or torn down for either.
//!
//! RULE: the switch is applied by the CALL that moves it, so the first read after a toggle —
//! `ds:DescribeDirectoryDataAccess` in the control plane, any `ds-data` route in the data
//! plane — already answers for the new position; the switch belongs to ONE directory, so a
//! directory nobody toggled is unmoved by it; and while the feature is off every `ds-data`
//! route is refused with the modelled `AccessDeniedException`, the `DATA_DISABLED` reason and
//! the fixed sentence that class carries, having created nothing.
//!
//! The rows span what the rule generalises over: the LENGTH of the cycle (one, two and three
//! disable/enable round trips), the `ds-data` resource family the switch is observed through
//! (a user listing and a group listing), and the side of the switch the look is taken on — with
//! a second directory in the same store that is never toggled as the control, so a switch that
//! is not per-directory cannot pass.
//!
//! It lives in THIS crate because it needs this service's two planes and nothing else: the
//! router's one integration-test target links every service crate of the workspace, and a suite
//! that needs ONE service's planes belongs in that service's own test binary. The harness is
//! the one `crate::data_realm_trust_and_account_activity` exports, so both cross-plane suites of
//! this crate address the two planes the same way. The only span any case waits out is the
//! directory's own create chain, which is POLLED for, so no case depends on how fast the host
//! runs.

use serde_json::{json, Value};

use crate::data_realm_trust_and_account_activity::{poll_until, Emulator};

/// The administrator password the creates below are called with: `@sensitive`, reported back
/// by no operation, and well inside the published password policy.
const PASSWORD: &str = "Sim2Real#Switch42";

/// The stage an in-service directory reports, and the `DataAccessStatus` values this suite
/// reads off the control plane (`smithy_query(query="shape",shape="DataAccessStatus")` answers
/// `["Disabled", "Disabling", "Enabled", "Enabling", "Failed"]`).
const STAGE_ACTIVE: &str = "Active";
const DISABLED: &str = "Disabled";
const ENABLED: &str = "Enabled";

/// The modelled refusal the data plane gives for a directory whose feature is off, and the
/// reason it carries (`smithy_query(query="shape",shape="AccessDeniedException")`: `@httpError`
/// 403 with `Message` and `Reason`; `AccessDeniedReason` declares `IAM_AUTH`,
/// `DIRECTORY_AUTH`, `DATA_DISABLED`).
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";
const DATA_DISABLED: &str = "DATA_DISABLED";
const ACCESS_DENIED_STATUS: u16 = 403;

/// The whole `Message` that refusal carries: fixed text naming the control-plane call that
/// turns the feature on, and nothing of the request.
const DATA_DISABLED_MESSAGE: &str = "DS Data feature is not enabled on this directory. \
     This feature must first be enabled by calling the EnableDirectoryDataAccess API.";

/// The `ds-data` reads the switch is observed through: one per resource family, each a route
/// that answers for the directory the query string names.
const READS: [&str; 2] = ["/Users/ListUsers", "/Groups/ListGroups"];

/// One row of the table: how many disable/enable round trips the cycle runs.
struct Row {
    case: &'static str,
    round_trips: usize,
}

/// A Managed Microsoft AD in service, created through the control plane the way a client does,
/// with the chain its create owes POLLED for rather than waited out.
async fn directory_in_service(emulator: &Emulator, name: &str, case: &str) -> String {
    let created = emulator
        .ds(
            "CreateMicrosoftAD",
            json!({
                "Name": name,
                "Password": PASSWORD,
                "Edition": "Standard",
                "VpcSettings": {
                    "VpcId": "vpc-0a1b2c3d",
                    "SubnetIds": ["subnet-0a1b2c3d", "subnet-1a2b3c4d"],
                },
            }),
            case,
        )
        .await;
    let directory_id = created["DirectoryId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a DirectoryId, got {created}"))
        .to_string();
    poll_until(
        case,
        &format!("{directory_id} to report itself in service"),
        || emulator.stage(&directory_id, case),
        |observed: &String| observed == STAGE_ACTIVE,
    )
    .await;
    directory_id
}

/// Assert that every `ds-data` read of `directory_id` is SERVED, and that the control plane
/// reports the feature on — both read once, which is what makes this a statement about the
/// first look after the toggle.
async fn serves_its_data_plane(emulator: &Emulator, directory_id: &str, case: &str) {
    let reported = emulator.data_access(directory_id, case).await;
    assert_eq!(
        reported, ENABLED,
        "case {case:?}: expected the first control-plane read after the enable to report \
         {ENABLED}, got {reported:?}"
    );
    for route in READS {
        let (status, body) = emulator.data_call(route, directory_id, json!({})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the first {route} after the enable to be served, got \
             {status} with {body}"
        );
    }
}

/// Assert that every `ds-data` read of `directory_id` is REFUSED in the modelled class, with
/// the reason and the whole sentence that class carries, and that the control plane reports the
/// feature off.
async fn refuses_its_data_plane(emulator: &Emulator, directory_id: &str, case: &str) {
    let reported = emulator.data_access(directory_id, case).await;
    assert_eq!(
        reported, DISABLED,
        "case {case:?}: expected the first control-plane read after the disable to report \
         {DISABLED}, got {reported:?}"
    );
    for route in READS {
        let (status, body) = emulator.data_call(route, directory_id, json!({})).await;
        assert_eq!(
            status, ACCESS_DENIED_STATUS,
            "case {case:?}: expected {route} to be refused while the feature is off, got \
             {status} with {body}"
        );
        let class = body["__type"].as_str().unwrap_or_default();
        assert!(
            class.contains(ACCESS_DENIED_EXCEPTION),
            "case {case:?}: expected {ACCESS_DENIED_EXCEPTION} from {route}, got {body}"
        );
        assert_eq!(
            body["Reason"],
            json!(DATA_DISABLED),
            "case {case:?}: expected the {DATA_DISABLED} reason from {route}, got {body}"
        );
        assert_eq!(
            body["Message"],
            json!(DATA_DISABLED_MESSAGE),
            "case {case:?}: expected the sentence this class states from {route}, got {body}"
        );
    }
}

/// Move the switch, and assert the toggle itself was accepted with the empty result its model
/// declares.
async fn toggle(emulator: &Emulator, operation: &str, directory_id: &str, case: &str) {
    let answered = emulator
        .ds(operation, json!({ "DirectoryId": directory_id }), case)
        .await;
    assert_eq!(
        answered,
        json!({}),
        "case {case:?}: expected {operation} to answer the empty result it models, got {answered}"
    );
}

/// RULE: the DS Data feature switch is in force for the FIRST read after the call that moved
/// it, in both planes; it moves one directory and not another; and while it is off every
/// `ds-data` route is refused in the modelled class, with its reason and its sentence.
#[tokio::test]
async fn the_data_access_switch_is_in_force_for_the_first_read_after_each_toggle() {
    let rows: [Row; 3] = [
        Row {
            case: "one round trip",
            round_trips: 1,
        },
        Row {
            case: "two round trips",
            round_trips: 2,
        },
        Row {
            case: "three round trips",
            round_trips: 3,
        },
    ];

    for row in rows {
        let case = row.case;
        let emulator = Emulator::new();
        let subject =
            directory_in_service(&emulator, "switch.sim2real.net", case).await;
        // The control: a directory of the same account, in the same store, that no toggle below
        // names. Its own switch must stay where its create left it throughout.
        let bystander =
            directory_in_service(&emulator, "bystander.sim2real.net", case).await;

        // A freshly created directory is closed to the data API: the feature is something a
        // call turns on, so the first read before any toggle is already the refusal.
        refuses_its_data_plane(&emulator, &subject, &format!("{case}, before the first enable"))
            .await;

        for trip in 0..row.round_trips {
            let leg = &format!("{case}, enable {} of {}", trip + 1, row.round_trips);
            toggle(&emulator, "EnableDirectoryDataAccess", &subject, leg).await;
            serves_its_data_plane(&emulator, &subject, leg).await;
            refuses_its_data_plane(&emulator, &bystander, &format!("{leg}, the bystander")).await;

            let leg = &format!("{case}, disable {} of {}", trip + 1, row.round_trips);
            toggle(&emulator, "DisableDirectoryDataAccess", &subject, leg).await;
            refuses_its_data_plane(&emulator, &subject, leg).await;
            refuses_its_data_plane(&emulator, &bystander, &format!("{leg}, the bystander")).await;
        }

        // The cycle left the directories themselves alone: both still report themselves in
        // service, so the switch moved a setting and not the directory.
        for directory_id in [&subject, &bystander] {
            let stage = emulator.stage(directory_id, case).await;
            assert_eq!(
                stage, STAGE_ACTIVE,
                "case {case:?}: expected {directory_id} to still report itself in service after \
                 the cycle, got {stage:?}"
            );
        }
    }
}

/// RULE: the objects the data plane holds for a directory outlive the switch — a cycle that
/// bought its answers by losing the directory's contents would pass the rows above and fail
/// here.
#[tokio::test]
async fn the_objects_a_directory_holds_outlive_a_switch_cycle() {
    let case = "the contents across a cycle";
    let emulator = Emulator::new();
    let directory_id = directory_in_service(&emulator, "contents.sim2real.net", case).await;
    toggle(&emulator, "EnableDirectoryDataAccess", &directory_id, case).await;

    // Created while the feature is on, so the data plane is what holds them.
    let created: [(&str, Value); 2] = [
        ("/Users/CreateUser", json!({ "SAMAccountName": "s2rKeeper" })),
        (
            "/Groups/CreateGroup",
            json!({ "SAMAccountName": "s2rGroupKeeper" }),
        ),
    ];
    for (route, body) in &created {
        let (status, answered) = emulator.data_call(route, &directory_id, body.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {route} to be served while the feature is on, got {status} \
             with {answered}"
        );
    }
    let before = listed(&emulator, &directory_id, case).await;

    // Off and on again, each leg read once.
    toggle(&emulator, "DisableDirectoryDataAccess", &directory_id, case).await;
    refuses_its_data_plane(&emulator, &directory_id, case).await;
    toggle(&emulator, "EnableDirectoryDataAccess", &directory_id, case).await;

    let after = listed(&emulator, &directory_id, case).await;
    assert_eq!(
        after, before,
        "case {case:?}: expected the directory to hold what it held before the cycle, got \
         {after:?}"
    );
    assert!(
        !before.is_empty() && before.iter().all(|page| !page.is_empty()),
        "case {case:?}: expected the creates above to have put something in each listing to \
         compare, got {before:?}"
    );
}

/// What each `ds-data` listing reports for `directory_id`, as the raw pages, so a comparison is
/// over what the plane really answered rather than over a count.
async fn listed(emulator: &Emulator, directory_id: &str, case: &str) -> Vec<Vec<Value>> {
    let mut pages: Vec<Vec<Value>> = Vec::new();
    for route in READS {
        let (status, body) = emulator.data_call(route, directory_id, json!({})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {route} to be served, got {status} with {body}"
        );
        let page = body
            .as_object()
            .and_then(|fields| {
                fields
                    .values()
                    .find_map(|value| value.as_array().cloned())
            })
            .unwrap_or_default();
        pages.push(page);
    }
    pages
}
