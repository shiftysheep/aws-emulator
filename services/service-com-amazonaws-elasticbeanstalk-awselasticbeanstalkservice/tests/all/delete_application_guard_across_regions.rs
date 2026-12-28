// SPDX-License-Identifier: CC0-1.0

//! WHICH REGION's environments the `DeleteApplication` guard counts.
//!
//! RULE: an application is a record of the ACCOUNT (`CreateApplication$ApplicationName`:
//! "the name of the application. Must be unique within your account"), while an
//! environment belongs to the Region it was created in ("this name must be unique
//! within a region in your account") — so "you cannot delete an application that has a
//! running environment" holds while ANY environment of the application the request
//! names has not reached `Terminated`, whichever Region that environment was launched
//! in and whichever Region the delete itself is signed for. The unforced delete is
//! refused `400` `InvalidParameterValue` with `Unable to delete application
//! <ApplicationName> because it has a version that is deployed to a running
//! environment.` — the only variable part being the `ApplicationName` the request
//! carried — and destroys nothing; `TerminateEnvByForce` ("when set to true, running
//! environments will be terminated before deleting the application") takes down every
//! one of that application's environments, in every Region, and the application then
//! stops being described anywhere.
//!
//! ## What this suite adds to the guard's coverage
//!
//! The refusal's status, code and sentence are pinned by `state_guard_refusals`, the
//! STATUS an environment blocks in by `delete_application_environment_statuses`, the
//! NAME the sentence carries by `delete_application_refusal_names`, the guard's scope
//! across neighbouring applications by `delete_application_guard_scope`, the whole
//! client sequence across the services an environment's configuration names by
//! `application_lifecycle_guard` and the settling against a filled store by
//! `lifecycle_settles_in_a_filled_store` — every one of them with every call signed for
//! the one Region the shared harness signs with.
//!
//! What is driven HERE is the REGION dimension, which only calls signed for more than
//! one Region can show: `DescribeEnvironments` reports the environments of the Region
//! the call was signed for alone, so a guard that counted the environments it can SEE
//! from the calling Region — rather than the ones the application holds — would answer
//! every suite above exactly as it does now, and still serve an unforced delete that
//! destroys an application whose environment is running in another Region, which is
//! precisely the delete the guard exists to refuse. Each row therefore reads back, from
//! the Region the delete is signed for, that none of the blocking environments is even
//! described there before the refusal is asserted.
//!
//! The rows span what the rule generalises over: the Region the sequence is performed
//! in (another Region throughout), where the blocking environment lives relative to the
//! delete (the same Region, another Region), and how many Regions one application's
//! environments are spread over (one, two). Every wait is a poll for the CONDITION under
//! a generous deadline, never a fixed sleep, and nothing asserts on elapsed time.

use crate::harness::{
    wait_for_status_in_region, Answer, Emulator, POLL_INTERVAL, SOLUTION_STACK, STATUS_DEADLINE,
    TEST_REGION,
};
// The ONE statement of the sentence this guard refuses with, read from the suite that
// writes it out, so a change to the handler's wording fails both rather than moving
// past one of them.
use crate::state_guard_refusals::unable_to_delete_application;

/// One environment the application holds: its name, inside `EnvironmentName`'s modelled
/// length of 4 to 40, and the Region the launch is signed for.
type Held = (&'static str, &'static str);

/// One row: where the application is created, which Regions its environments run in,
/// and the Region both deletes are signed for.
struct RegionRow {
    case: &'static str,
    /// The Region `CreateApplication` is signed for.
    created_in: &'static str,
    application: &'static str,
    /// The environments the application holds, each in its own Region.
    held: &'static [Held],
    /// The Region both `DeleteApplication` calls are signed for.
    deleted_in: &'static str,
}

/// The Regions beside the harness's own that the rows drive — ordinary commercial
/// Region codes, so nothing here depends on which Region a call happens to be signed
/// for.
const EUROPE: &str = "eu-central-1";
const ASIA_PACIFIC: &str = "ap-northeast-1";

/// One Elastic Beanstalk call signed for `region` that must be served.
async fn served(
    emulator: &Emulator,
    case: &str,
    region: &str,
    action: &str,
    params: &[(&str, &str)],
) -> Answer {
    let answered = emulator.call_in_region(region, action, params).await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: {action} signed for {region} must be served, got {} and body {}",
        answered.status, answered.body
    );
    answered
}

/// Launch `environment` under `application` in `region`, on a platform this service
/// publishes, and assert the launch answers the status an initial deployment reports.
async fn launch(
    emulator: &Emulator,
    case: &str,
    region: &str,
    application: &str,
    environment: &str,
) {
    let launched = served(
        emulator,
        case,
        region,
        "CreateEnvironment",
        &[
            ("ApplicationName", application),
            ("EnvironmentName", environment),
            ("SolutionStackName", SOLUTION_STACK.as_str()),
        ],
    )
    .await;
    assert_eq!(
        launched.value("Status"),
        Some("Launching"),
        "case {case:?}: expected the launch of {environment:?} in {region} to answer Launching, \
         got {}",
        launched.body
    );
}

/// The applications `DescribeApplications` reports under `application` when the call is
/// signed for `region` — the filtered form a client polling one application's existence
/// sends.
async fn described_applications_in(
    emulator: &Emulator,
    case: &str,
    region: &str,
    application: &str,
) -> Vec<String> {
    let described = served(
        emulator,
        case,
        region,
        "DescribeApplications",
        &[("ApplicationNames.member.1", application)],
    )
    .await;
    described
        .values_at("Applications/member/ApplicationName")
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// The status `DescribeEnvironments` reports for `environment` when the call is signed
/// for `region`, or `None` when that Region's report names no environment under it —
/// both filters, with deleted records left out, as a client that knows which
/// application holds the environment reads it.
async fn status_in(
    emulator: &Emulator,
    case: &str,
    region: &str,
    application: &str,
    environment: &str,
) -> Option<String> {
    let described = served(
        emulator,
        case,
        region,
        "DescribeEnvironments",
        &[
            ("ApplicationName", application),
            ("EnvironmentNames.member.1", environment),
            ("IncludeDeleted", "false"),
        ],
    )
    .await;
    described
        .value("Environments/member/Status")
        .map(str::to_string)
}

/// Look again until `application` is no longer described to a caller in `region`, under
/// [`STATUS_DEADLINE`] — the CONDITION a client polling its own delete waits on.
async fn wait_until_deleted_in(emulator: &Emulator, case: &str, region: &str, application: &str) {
    let started = std::time::Instant::now();
    loop {
        let held = described_applications_in(emulator, case, region, application).await;
        if !held.iter().any(|name| name == application) {
            return;
        }
        assert!(
            started.elapsed() < STATUS_DEADLINE,
            "case {case:?}: the deleted application {application:?} is still described in \
             {region} as {held:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every Region this row touches: the one the application was created in, the one each
/// delete is signed for, and the one each environment runs in.
fn regions_of(row: &RegionRow) -> Vec<&'static str> {
    let mut regions: Vec<&'static str> = Vec::new();
    for region in [row.created_in, row.deleted_in]
        .into_iter()
        .chain(row.held.iter().map(|(_, region)| *region))
    {
        if !regions.contains(&region) {
            regions.push(region);
        }
    }
    regions
}

/// RULE: the guard holds on every environment the application holds, in every Region,
/// and the forced delete takes all of them.
#[tokio::test]
async fn the_delete_guard_counts_the_applications_environments_in_every_region() {
    let rows = [
        RegionRow {
            case: "the whole sequence in another Region",
            created_in: EUROPE,
            application: "region-guard-europe-app",
            held: &[("region-guard-europe-env", EUROPE)],
            deleted_in: EUROPE,
        },
        RegionRow {
            case: "the only environment in a Region the delete is not signed for",
            created_in: TEST_REGION,
            application: "region-guard-remote-app",
            held: &[("region-guard-remote-env", ASIA_PACIFIC)],
            deleted_in: TEST_REGION,
        },
        RegionRow {
            case: "environments in two Regions, deleted from one of them",
            created_in: TEST_REGION,
            application: "region-guard-spread-app",
            held: &[
                ("region-guard-spread-west", TEST_REGION),
                ("region-guard-spread-east", EUROPE),
            ],
            deleted_in: EUROPE,
        },
    ];

    for row in &rows {
        let case = row.case;
        // A fresh emulator per row, so what one row's account holds says nothing about
        // the next row's.
        let emulator = Emulator::new();
        served(
            &emulator,
            case,
            row.created_in,
            "CreateApplication",
            &[("ApplicationName", row.application)],
        )
        .await;
        // The application is the ACCOUNT's record: every Region this row calls in
        // describes it, however it was created.
        for region in regions_of(row) {
            let held = described_applications_in(&emulator, case, region, row.application).await;
            assert_eq!(
                held,
                vec![row.application.to_string()],
                "case {case:?}: expected the account's application to be described in {region}, \
                 got {held:?}"
            );
        }

        // The environments it holds, launched together so the spans the clock owes them
        // run side by side, then polled to the CONDITION each settles in.
        for (environment, region) in row.held {
            launch(&emulator, case, region, row.application, environment).await;
        }
        for (environment, region) in row.held {
            wait_for_status_in_region(&emulator, region, case, environment, "Ready").await;
        }

        // What the Region the delete is signed for can SEE: an environment of another
        // Region is described in none of its reports, so the guard below cannot be
        // reading the calling Region's own records.
        for (environment, region) in row.held {
            let seen = status_in(
                &emulator,
                case,
                row.deleted_in,
                row.application,
                environment,
            )
            .await;
            let expected = (*region == row.deleted_in).then(|| "Ready".to_string());
            assert_eq!(
                seen, expected,
                "case {case:?}: a caller in {} must read {environment:?} of {region} as \
                 {expected:?}, it reads {seen:?}",
                row.deleted_in
            );
        }

        // The guard: the unforced delete is refused wherever it is signed, naming the
        // application the request named.
        let refused = emulator
            .call_in_region(
                row.deleted_in,
                "DeleteApplication",
                &[("ApplicationName", row.application)],
            )
            .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400 from a delete signed for {} while the application \
             holds a running environment, got {} and body {}",
            row.deleted_in, refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            "InvalidParameterValue",
            "case {case:?}: expected InvalidParameterValue, got body {}",
            refused.body
        );
        let expected = unable_to_delete_application(row.application);
        assert_eq!(
            refused.error_message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            refused.error_message()
        );

        // And it destroyed nothing, in any Region: the application is still described
        // and every environment it holds still reports the status it had.
        for region in regions_of(row) {
            let held = described_applications_in(&emulator, case, region, row.application).await;
            assert_eq!(
                held,
                vec![row.application.to_string()],
                "case {case:?}: the refused delete must leave the application described in \
                 {region}, got {held:?}"
            );
        }
        for (environment, region) in row.held {
            let status = status_in(&emulator, case, region, row.application, environment).await;
            assert_eq!(
                status.as_deref(),
                Some("Ready"),
                "case {case:?}: the refused delete must leave {environment:?} of {region} \
                 running, it reports {status:?}"
            );
        }

        // The identical call with the flag set is served: every environment of the
        // application is taken down, in whatever Region it ran, and the application
        // stops being described anywhere.
        served(
            &emulator,
            case,
            row.deleted_in,
            "DeleteApplication",
            &[
                ("ApplicationName", row.application),
                ("TerminateEnvByForce", "true"),
            ],
        )
        .await;
        for (environment, region) in row.held {
            // Read with deleted records INCLUDED: a terminated environment is no longer
            // reported by the filtered read above.
            wait_for_status_in_region(&emulator, region, case, environment, "Terminated").await;
        }
        for region in regions_of(row) {
            wait_until_deleted_in(&emulator, case, region, row.application).await;
        }
    }
}
