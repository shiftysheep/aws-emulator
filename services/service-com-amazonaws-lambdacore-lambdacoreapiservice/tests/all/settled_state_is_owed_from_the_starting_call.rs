// SPDX-License-Identifier: CC0-1.0

//! WHO owes the outcome of an asynchronous call of this control plane, and what a client meets
//! until it falls due, over the same router the emulator serves from (the shared
//! `network_connector_lifecycle` harness), with NOTHING about the store arranged.
//!
//! RULE under test: the outcome of the asynchronous work a call of this control plane starts is
//! owed by the CLOCK from that call onwards and falls due a span past it, so the transient is
//! both the starting call's own answer AND the state the record carries to the calls that follow;
//! no client action brings the outcome forward and no number of reads advances it, and the loop
//! the documentation prescribes converges on it on the look that finds it.
//! `CreateNetworkConnector` is asynchronous — the connector "starts in `PENDING` state while ENIs
//! are provisioned in your VPC" and a client is told to "use `GetNetworkConnector` to poll the
//! connector state until it reaches `ACTIVE`" — and an update's `LastUpdateStatus` "transitions
//! through `InProgress` to `Successful`". A window of no length at all would leave `PENDING`
//! ("being created, resources provisioning") a value no request could ever be answered, and with
//! it the two refusals the model states over a connector that is not `ACTIVE`.
//!
//! The rows span what the rule generalises over: WHICH call starts the work (a connector create,
//! a connector update, and the create of a runtime version and of a runtime alias in this
//! service's other resource family), WHICH operation reports the record afterwards
//! (`GetNetworkConnector` in each `Identifier` form, `ListNetworkConnectors`,
//! `ListNetworkConnectorVersions`, the runtime family's own reads), HOW MANY reads a client takes
//! before it polls, and WHICH configuration the connector was created with.
//!
//! What the sibling suites add to the same rule is the arrangement this one deliberately does
//! without: they put a record on a NAMED side of its due instant by moving that instant
//! ([`crate::pending_window_outlives_the_calls_that_follow`],
//! [`crate::provisioning_window_is_open_to_the_next_call`],
//! [`crate::lifecycle_convergence`]), where every case here is simply the next call a client
//! makes, decided by the span the service itself armed.
//!
//! Nothing here sleeps outside a poll loop or asserts on the wall clock: every report that has to
//! find the work still in flight is the call a client makes NEXT, and every wait for a transition
//! is the harness's poll looking for the CONDITION until a generous deadline passes.

use serde_json::{json, Value};

use crate::network_connector_lifecycle::{
    asked_configuration, assert_status, at, call, create, delete, emulator, get, list,
    list_versions, minimal_create, poll_until, provisioned, report_answer, state_pointer, text,
    update, update_settled, vpc_egress, Answer, Created, EVERY_REPORT, OPERATOR_ROLE,
};

/// The URI prefix the customer-managed runtime family is bound under (`CreateRuntime` is
/// `POST /2026-10-01/runtimes`).
const RUNTIME_PREFIX: &str = "/2026-10-01/runtimes";

/// Assert the value `answer` reports at `pointer` is `expected`, naming `what`.
fn assert_reports(case: &str, what: &str, answer: &Answer, pointer: &str, expected: &str) {
    assert_eq!(
        text(&answer.body, pointer),
        expected,
        "case {case:?}: {what} must report {pointer} as {expected:?}, got {} with {:?}",
        answer.status,
        answer.body
    );
}

/// RULE: the create's own `202` carries `PENDING`, the read a client takes NEXT still finds the
/// connector `PENDING` — the work is owed, not done — and the poll the documentation prescribes
/// then reports it `ACTIVE`, reporting throughout the connector the create minted.
///
/// The rows differ in which `Identifier` form that read addresses the connector in (`Name`, the
/// service-assigned `Id` and the `Arn` are all forms `NetworkConnectorIdentifier` accepts) and in
/// the configuration the create carried, since the window is the resource's and is no property of
/// the request's payload. The configuration members and their value sets come from
/// `NetworkConnectorVpcEgressConfiguration` (SubnetIds 1..16, SecurityGroupIds 0..16,
/// NetworkProtocol one of `IPv4` / `DualStack`, AssociatedComputeResourceTypes one of `MicroVm`
/// / `WebFunction`).
#[tokio::test]
async fn the_first_read_after_a_create_reports_the_settled_state() {
    // (the row, how the read addresses the connector, the configuration the create carried)
    let rows: [(&str, &str, Value); 4] = [
        (
            "read by name, one subnet",
            "name",
            vpc_egress(&["subnet-0123456789abcdef0"], &[], None, None),
        ),
        (
            "read by id, two subnets and two security groups",
            "id",
            vpc_egress(
                &["subnet-0123456789abcdef0", "subnet-00112233445566778"],
                &["sg-0123456789abcdef0", "sg-0fedcba9876543210"],
                None,
                None,
            ),
        ),
        (
            "read by arn, the dual-stack protocol and the web-function compute type",
            "arn",
            vpc_egress(
                &["subnet-00112233445566778"],
                &["sg-0123456789abcdef0"],
                Some("DualStack"),
                Some("WebFunction"),
            ),
        ),
        (
            "read by name, the IPv4 protocol and the micro-VM compute type",
            "name",
            vpc_egress(
                &["subnet-0fedcba9876543210"],
                &[],
                Some("IPv4"),
                Some("MicroVm"),
            ),
        ),
    ];

    for (case, form, configuration) in rows {
        let router = emulator();
        let name = "first_read";
        let created = create(
            &router,
            json!({
                "Name": name,
                "Configuration": configuration,
                "OperatorRole": OPERATOR_ROLE,
            }),
        )
        .await;
        assert_status(case, "the create", &created, 202);
        assert_reports(case, "the create's own answer", &created, "/State", "PENDING");
        let id = text(&created.body, "/Id");
        let arn = text(&created.body, "/Arn");
        let identifier = match form {
            "name" => name.to_string(),
            "id" => id.clone(),
            _ => arn.clone(),
        };

        // The one read the poll the documentation prescribes takes first. Nothing is arranged:
        // the provisioning the create armed is still owed, so this is the window the service's
        // own span holds open.
        let first = get(&router, &identifier).await;
        assert_status(case, "the first read after the create", &first, 200);
        assert_reports(case, "the first read after the create", &first, "/State", "PENDING");

        // The rest of that poll, looking for the CONDITION: no call brought the provisioning
        // forward, and the loop converges on the look that finds it reached.
        let settled = provisioned(&router, &identifier).await;
        assert_reports(case, "the poll the documentation prescribes", &settled, "/State", "ACTIVE");
        // The state the connector reached is still explained by the creation that provisioned
        // it, and the read reports the connector the create minted.
        assert_reports(
            case,
            "the poll the documentation prescribes",
            &settled,
            "/StateReason",
            "Initial creation",
        );
        assert_eq!(
            at(&settled.body, "/Id"),
            json!(id),
            "case {case:?}: the poll reports the connector the create minted, got {:?}",
            at(&settled.body, "/Id")
        );
        assert_eq!(
            at(&settled.body, "/Configuration"),
            at(&created.body, "/Configuration"),
            "case {case:?}: the poll reports the configuration the create stored, got {:?}",
            at(&settled.body, "/Configuration")
        );

        // The version the create minted provisions with the connector, so the version listing
        // reports it settled too.
        let versions = list_versions(&router, &identifier, "").await;
        assert_status(case, "the version listing", &versions, 200);
        assert_eq!(
            at(&versions.body, "/NetworkConnectorVersions/0/State"),
            json!("ACTIVE"),
            "case {case:?}: the version the create minted is settled with it, got {:?}",
            at(&versions.body, "/NetworkConnectorVersions/0/State")
        );
    }
}

/// RULE, stated of the reads a client takes before it polls: NO number of reads advances the
/// outcome and none is needed to materialise it — the record keeps the transient until the span
/// the create armed runs out, and the poll then converges whether the client looked once or
/// several times.
///
/// The rows differ in how many reads the client takes before the poll; no row waits between two
/// reads, so no row is decided by how fast the host runs, and every one of those reads has to
/// find the connector still provisioning.
#[tokio::test]
async fn a_poll_that_pays_for_one_probe_still_converges() {
    for reads in [1_u32, 2, 3] {
        let case = format!("a client that reads {reads} time(s) before it polls");
        let router = emulator();
        let name = "one_probe";
        let created = create(&router, minimal_create(name)).await;
        assert_status(&case, "the create", &created, 202);
        assert_reports(&case, "the create's own answer", &created, "/State", "PENDING");

        for read in 1..=reads {
            let answer = get(&router, name).await;
            assert_status(&case, "a read taken before the poll", &answer, 200);
            assert_eq!(
                text(&answer.body, "/State"),
                "PENDING",
                "case {case:?}: read {read} is answered from the record, which still owes the \
                 provisioning, got {:?}",
                at(&answer.body, "/State")
            );
        }

        let settled = provisioned(&router, name).await;
        assert_eq!(
            text(&settled.body, "/State"),
            "ACTIVE",
            "case {case:?}: the documented poll must converge on State ACTIVE, last answer {} \
             with {:?}",
            settled.status,
            settled.body
        );
    }
}

/// RULE applied to what the convergence is FOR: the calls the model gates on the state the work
/// reaches are served to a client that polled the connector it created — an update ("the
/// connector must be in `ACTIVE` state to accept updates"), the poll that reports that update
/// settled, and a delete ("you can delete connectors in `ACTIVE` or `FAILED` states").
///
/// The rows differ in which `Identifier` form each of those calls addresses the connector in,
/// since what they are stated over is the resource and not the reference.
#[tokio::test]
async fn the_connector_a_create_minted_is_usable_from_the_next_call_on() {
    for form in ["name", "id", "arn"] {
        let case = format!("the calls address the connector by {form}");
        let router = emulator();
        let name = "usable_at_once";
        let created = create(&router, minimal_create(name)).await;
        assert_status(&case, "the create", &created, 202);
        let identifier = match form {
            "name" => name.to_string(),
            "id" => text(&created.body, "/Id"),
            _ => text(&created.body, "/Arn"),
        };
        provisioned(&router, &identifier).await;

        let accepted = update(
            &router,
            &identifier,
            json!({ "Configuration": asked_configuration() }),
        )
        .await;
        assert_status(&case, "the update of the connector just polled", &accepted, 202);
        assert_reports(
            &case,
            "the update's own answer",
            &accepted,
            "/LastUpdateStatus",
            "InProgress",
        );

        // The read a client takes next: the update's outcome is owed from the update onwards, so
        // this one still finds it in flight.
        let in_flight = get(&router, &identifier).await;
        assert_reports(
            &case,
            "the read taken while the update is in flight",
            &in_flight,
            "/LastUpdateStatus",
            "InProgress",
        );

        let settled = update_settled(&router, &identifier).await;
        assert_reports(
            &case,
            "the poll over the update",
            &settled,
            "/LastUpdateStatus",
            "Successful",
        );
        assert_eq!(
            at(
                &settled.body,
                "/Configuration/VpcEgressConfiguration/SubnetIds"
            ),
            json!(["subnet-0fedcba9876543210"]),
            "case {case:?}: the accepted update is what the settled connector reports, got {:?}",
            at(
                &settled.body,
                "/Configuration/VpcEgressConfiguration/SubnetIds"
            )
        );

        let deleted = delete(&router, &identifier).await;
        assert_status(&case, "the delete of the connector just updated", &deleted, 202);
        assert_reports(&case, "the delete's own answer", &deleted, "/State", "DELETING");
    }
}

/// RULE for what the catalog and the version listing report of an update: the version it appended
/// is reported from the update onwards — "each configuration update creates a new immutable
/// version" — carrying the transient while the update is in flight and the reached state once the
/// clock has settled it.
#[tokio::test]
async fn the_first_listing_after_an_update_reports_the_version_it_appended() {
    let router = emulator();
    let name = "listed_after_update";
    let created = create(&router, minimal_create(name)).await;
    assert_status("the update's listings", "the create", &created, 202);
    provisioned(&router, name).await;
    let accepted = update(
        &router,
        name,
        json!({ "Configuration": asked_configuration() }),
    )
    .await;
    assert_status("the update's listings", "the update", &accepted, 202);

    let catalog = list(&router, "").await;
    assert_status("the update's listings", "the catalog", &catalog, 200);
    assert_eq!(
        at(&catalog.body, "/NetworkConnectors/0/LatestVersion"),
        json!(2),
        "the first catalog after the update reports the version it appended, got {:?}",
        at(&catalog.body, "/NetworkConnectors/0/LatestVersion")
    );
    let in_flight = list_versions(&router, name, "").await;
    assert_status("the update's listings", "the version listing", &in_flight, 200);
    assert_eq!(
        at(&in_flight.body, "/NetworkConnectorVersions/1/State"),
        json!("PENDING"),
        "the version listing taken while the update is in flight reports that version \
         provisioning, got {:?}",
        at(&in_flight.body, "/NetworkConnectorVersions/1/State")
    );

    // The same listing once the clock has settled the update, looked for as a condition.
    let settled = poll_until(
        "the appended version reaches ACTIVE",
        || list_versions(&router, name, ""),
        |answer| at(&answer.body, "/NetworkConnectorVersions/1/State") == json!("ACTIVE"),
    )
    .await;
    assert_eq!(
        at(&settled.body, "/NetworkConnectorVersions/1/State"),
        json!("ACTIVE"),
        "the version listing reports the appended version settled, got {:?}",
        at(&settled.body, "/NetworkConnectorVersions/1/State")
    );
}

/// RULE generalised over every operation that reports a connector: the report a client takes next
/// carries the transient, and the poll taken through that same operation converges on the state
/// the provisioning reached — so no report path can be special-cased.
///
/// The rows are the shared harness's `EVERY_REPORT` — `GetNetworkConnector` in each `Identifier`
/// form the model admits (`Name`, `Id`, the unqualified ARN and the version-qualified one),
/// `ListNetworkConnectors` and `ListNetworkConnectorVersions`. The sibling suite
/// [`crate::lifecycle_convergence`] states the same over a due instant it arranges; what this row
/// set adds is that NOTHING is arranged: the report is simply the next call after the create.
#[tokio::test]
async fn the_first_report_after_the_create_carries_the_provisioned_state() {
    for report in EVERY_REPORT {
        let case = format!("the provisioning reported through {report:?}");
        let router = emulator();
        let name = "first_report";
        let created = create(&router, minimal_create(name)).await;
        assert_status(&case, "the create", &created, 202);
        let connector = Created {
            name: name.to_string(),
            id: text(&created.body, "/Id"),
            arn: text(&created.body, "/Arn"),
        };
        let pointer = state_pointer(report);

        let first = report_answer(&router, report, &connector).await;
        assert_status(&case, "the first report after the create", &first, 200);
        assert_eq!(
            text(&first.body, pointer),
            "PENDING",
            "case {case:?}: the report a client takes next must carry {pointer} as PENDING, got \
             {} with {:?}",
            first.status,
            first.body
        );

        let converged = poll_until(
            &format!("case {case:?}: {pointer} reaches ACTIVE"),
            || report_answer(&router, report, &connector),
            |answer| answer.status == 200 && text(&answer.body, pointer) == "ACTIVE",
        )
        .await;
        assert_eq!(
            text(&converged.body, pointer),
            "ACTIVE",
            "case {case:?}: the poll taken through this report must carry {pointer} as ACTIVE, \
             got {} with {:?}",
            converged.status,
            converged.body
        );
    }
}

/// RULE applied to this service's OTHER resource family, which provisions under the same clock:
/// a runtime version is minted `CREATING` (`RuntimeVersionState$CREATING` is "being created")
/// and a runtime alias `CREATING` ("not yet available for use"), each in the create's own
/// answer; the read a client takes next still finds it `CREATING`, and the poll converges on
/// `ACTIVE`.
///
/// The rows are the two resources that family mints asynchronously, so the rule is not one the
/// connector handlers hold alone. (`CreateRuntime` is not a row: `RuntimeState` declares no
/// state for a runtime being created, so that create owes the clock nothing.)
#[tokio::test]
async fn the_first_read_after_a_runtime_child_create_reports_the_settled_state() {
    let router = emulator();
    let runtime = "settled.runtime";
    let created = call(
        &router,
        "POST",
        RUNTIME_PREFIX,
        Some(json!({ "Name": runtime })),
    )
    .await;
    assert_status("the runtime the children hang under", "CreateRuntime", &created, 202);

    // (the row, the create's URI, its request, the status it answers, the read's URI)
    let rows: [(&str, String, Value, u16, String); 2] = [
        (
            "a runtime version",
            format!("{RUNTIME_PREFIX}/{runtime}/versions"),
            json!({ "Name": "v1", "ImageUri": "registry/image:v1" }),
            201,
            format!("{RUNTIME_PREFIX}/{runtime}/versions/v1"),
        ),
        (
            "a runtime alias",
            format!("{RUNTIME_PREFIX}/{runtime}/aliases"),
            json!({ "Name": "live", "RuntimeVersion": "v1" }),
            201,
            format!("{RUNTIME_PREFIX}/{runtime}/aliases/live"),
        ),
    ];

    for (case, uri, request, status, read_uri) in rows {
        let created = call(&router, "POST", &uri, Some(request)).await;
        assert_status(case, "the create", &created, status);
        assert_reports(case, "the create's own answer", &created, "/State", "CREATING");

        let first = call(&router, "GET", &read_uri, None).await;
        assert_status(case, "the first read after the create", &first, 200);
        assert_reports(
            case,
            "the first read after the create",
            &first,
            "/State",
            "CREATING",
        );

        let converged = poll_until(
            &format!("case {case:?}: {read_uri} reaches ACTIVE"),
            || call(&router, "GET", &read_uri, None),
            |answer| answer.status == 200 && text(&answer.body, "/State") == "ACTIVE",
        )
        .await;
        assert_reports(case, "the poll over the create", &converged, "/State", "ACTIVE");
    }
}
