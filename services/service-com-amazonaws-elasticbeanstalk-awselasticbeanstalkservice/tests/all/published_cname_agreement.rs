// SPDX-License-Identifier: CC0-1.0

//! The ONE prefix a CNAME names: what `CheckDNSAvailability` reports for a prefix
//! and what the environment holding that prefix publishes as its `CNAME` are two
//! reads of ONE reservation.
//!
//! RULE: `CheckDNSAvailability$FullyQualifiedCNAME` is "the fully qualified CNAME
//! to reserve when CreateEnvironment is called with the provided prefix"
//! (`smithy_query(operation="CheckDNSAvailability")`), so it is the DNS name this
//! service reports for that prefix — and the environment that reserves the prefix
//! answers at that name, publishing as `EnvironmentDescription$CNAME` ("the URL to
//! the CNAME for this environment") the ADDRESS this emulator answers that name
//! at, which belongs to the same prefix in the same Region. One prefix in one
//! Region is one reservation, so the two reads cannot disagree about WHICH prefix
//! in WHICH Region they are about, nor about where that name's traffic goes: a
//! client that reads the report, creates the environment and reads its description
//! back is handed one reservation every time, the name and the address are both
//! served for the environment holding that prefix, and a client that reads the
//! report after the environment has been TERMINATED and its prefix freed is told
//! that same reserved name again.
//!
//! The table spans what the rule generalises over: a prefix a caller supplies and
//! one the launch derives for itself, a prefix read back before the environment
//! exists and after it is gone, the Region the prefix is asked about in, and a
//! prefix that passes between two environments through `SwapEnvironmentCNAMEs` —
//! which exchanges the names and carries each name's reservation with it.
//!
//! What each value's own FORM is holds in `fully_qualified_cname_form.rs` and
//! `published_environment_name.rs`; this suite is about the two reads AGREEING.

use crate::lifecycle::{
    assert_published_cname, wait_for_status, Emulator, SOLUTION_STACK, TEST_REGION,
};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every environment below is launched under.
const APPLICATION: &str = "cname-agreement-app";

/// One prefix the two reads are made about.
struct Row {
    case: &'static str,
    environment: &'static str,
    /// The `CNAMEPrefix` the launch supplies, or `None` for a launch that leaves
    /// the service to derive one.
    prefix: Option<&'static str>,
    /// The Region the environment is launched in and the prefix asked about.
    region: &'static str,
}

/// The rows.
const ROWS: &[Row] = &[
    Row {
        case: "a prefix the caller supplied",
        environment: "agree-supplied",
        prefix: Some("agree-supplied-prefix"),
        region: TEST_REGION,
    },
    Row {
        case: "a prefix the launch derived for itself",
        environment: "agree-derived",
        prefix: None,
        region: TEST_REGION,
    },
    Row {
        case: "a prefix in another Region",
        environment: "agree-other-region",
        prefix: Some("agree-other-prefix"),
        region: "eu-central-1",
    },
];

/// The status this emulator answers a request it serves an environment at whose
/// launch named no application version: such an environment runs the SAMPLE
/// APPLICATION (`CreateEnvironmentMessage$VersionLabel`: "Default: If not
/// specified, Elastic Beanstalk attempts to deploy the sample application"), so
/// that application answers.
const SAMPLE_APPLICATION_STATUS: u16 = 200;

/// And the status a name no live environment of this store carries is answered with
/// (same module, `NOT_SERVED_STATUS`).
const NOT_SERVED_STATUS: u16 = 404;

/// The `FullyQualifiedCNAME` `CheckDNSAvailability` reports for `prefix` in
/// `region`, beside the `Available` it reports with it.
async fn checked(
    emulator: &Emulator,
    case: &str,
    region: &str,
    prefix: &str,
) -> (String, Option<String>) {
    let answer = emulator
        .call_in_region(region, "CheckDNSAvailability", &[("CNAMEPrefix", prefix)])
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from CheckDNSAvailability, got {} and body {}",
        answer.status, answer.body
    );
    (
        answer.expect("Available", case).to_string(),
        answer.value("FullyQualifiedCNAME").map(str::to_string),
    )
}

/// The `CNAME` `DescribeEnvironments` reports for `environment` in `region`.
async fn published_cname(emulator: &Emulator, case: &str, region: &str, environment: &str) -> String {
    let described = emulator
        .call_in_region(
            region,
            "DescribeEnvironments",
            &[
                ("EnvironmentNames.member.1", environment),
                ("IncludeDeleted", "true"),
            ],
        )
        .await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: expected 200 from DescribeEnvironments, got {} and body {}",
        described.status, described.body
    );
    described
        .expect("Environments/member/CNAME", case)
        .to_string()
}

/// What a request sent to the value `host` is answered with: a client dialling
/// exactly what this service reported for that prefix, carrying nothing but that
/// value to say which environment the request is for.
async fn answered_at(emulator: &Emulator, host: &str) -> u16 {
    emulator.get_url(&format!("http://{host}/")).await.status
}

/// Create the fixture application.
async fn application(emulator: &Emulator, case: &str, region: &str) {
    let created = emulator
        .call_in_region(region, "CreateApplication", &[("ApplicationName", APPLICATION)])
        .await;
    assert!(
        created.status == 200 || created.error_code() == "InvalidParameterValue",
        "case {case:?}: expected the fixture application, got {} and body {}",
        created.status,
        created.body
    );
}

/// The ONE name this service reports for the CNAME prefix `prefix` in `region`,
/// minted the way the service mints it ([`eb::state::fully_qualified_cname`]).
///
/// It is what `CheckDNSAvailability` reports for that prefix while it is free, and
/// the reads are held to agreeing on the prefix and the Region it names.
fn name_of(case: &str, region: &str, prefix: &str) -> String {
    let name = eb::state::fully_qualified_cname(region, prefix);
    let label = service_common::data_plane_addressing::dns_label(prefix);
    assert_eq!(
        eb::state::environment_address_parts(&name),
        Some((region, label.as_str())),
        "case {case:?}: the value a prefix names reads back as that prefix in that Region, got \
         {name:?}"
    );
    name
}

/// RULE: the name `CheckDNSAvailability` reports for a prefix is the name the
/// environment taking that prefix is served at, and that environment publishes it
/// under a label of its own — before the environment exists, and again once it has
/// been terminated and the prefix is free.
#[tokio::test]
async fn one_prefix_names_one_cname_in_both_reads() {
    let emulator = Emulator::new();

    for row in ROWS {
        application(&emulator, row.case, row.region).await;

        // What the report says the prefix WOULD reserve, read before anything
        // holds it. A launch that derives its own prefix has none to ask about
        // yet, so this read is made for the prefixes a caller supplies.
        let before = match row.prefix {
            Some(prefix) => {
                let (available, named) = checked(&emulator, row.case, row.region, prefix).await;
                assert_eq!(
                    available, "true",
                    "case {:?}: nothing holds {prefix} yet, got {available}",
                    row.case
                );
                named
            }
            None => None,
        };

        let mut params: Vec<(&str, &str)> = vec![
            ("ApplicationName", APPLICATION),
            ("EnvironmentName", row.environment),
            ("SolutionStackName", SOLUTION_STACK.as_str()),
        ];
        if let Some(prefix) = row.prefix {
            params.push(("CNAMEPrefix", prefix));
        }
        let launched = emulator
            .call_in_region(row.region, "CreateEnvironment", &params)
            .await;
        assert_eq!(
            launched.status, 200,
            "case {:?}: expected 200 from CreateEnvironment, got {} and body {}",
            row.case, launched.status, launched.body
        );
        let environment_id = launched.expect("EnvironmentId", row.case).to_string();
        // A launch that STATED its prefix reports, in this very response, the
        // address this emulator answers the name it carries for that prefix at; a
        // launch that stated none has its prefix generated by the provisioning and
        // reports nothing yet. The launch the clock owes is then waited out before
        // the environment is acted on.
        assert_eq!(
            launched.value("CNAME").is_some(),
            row.prefix.is_some(),
            "case {:?}: a launch that stated its prefix publishes the address that name is \
             answered at and one that stated none publishes nothing yet, got {:?} in body {}",
            row.case,
            launched.value("CNAME"),
            launched.body
        );
        wait_for_status_in(&emulator, row, eb::state::STATUS_READY).await;
        let cname = published_cname(&emulator, row.case, row.region, row.environment).await;

        // Every read of the settled environment names the SAME address.
        assert_eq!(
            published_cname(&emulator, row.case, row.region, row.environment).await,
            cname,
            "case {:?}: every read of the environment reports the address it is reached at",
            row.case
        );

        // The prefix this environment RESERVES, and the one name it forms — which
        // is what the two reads are about. WHICH name the published address
        // answers is the socket's own question, so what the published value is
        // held to here is its FORM; that dialling it reaches this environment's
        // application is `published_endpoint_is_dialable.rs`'s subject.
        let prefix = emulator
            .reserved_prefix(&environment_id)
            .unwrap_or_else(|| panic!("case {:?}: expected the launch to reserve a prefix", row.case));
        let name = name_of(row.case, row.region, &prefix);
        assert_published_cname(row.case, &cname);
        if let Some(before) = before.as_deref() {
            assert_eq!(
                before, name,
                "case {:?}: the value the prefix was reported to reserve is the name that prefix \
                 forms",
                row.case
            );
        }
        // And the name the report named is the one this emulator SERVES for the
        // environment taking that prefix: a client stating it is served that
        // environment.
        assert_eq!(
            answered_at(&emulator, &name).await,
            SAMPLE_APPLICATION_STATUS,
            "case {:?}: a request stating {name:?} must be answered for the environment \
             taking that prefix",
            row.case
        );

        // Asking about the prefix now says this environment reserves it.
        let (available, named) = checked(&emulator, row.case, row.region, &prefix).await;
        assert_eq!(
            available, "false",
            "case {:?}: the launched environment reserves {prefix}, got {available}",
            row.case
        );
        assert_eq!(
            named, None,
            "case {:?}: a prefix that is not available reserves no name for this caller, got \
             {named:?}",
            row.case
        );

        // And once the environment is gone the prefix is free again, the name it
        // reserves is the same name as before, and nothing is served there.
        let terminated = emulator
            .call_in_region(
                row.region,
                "TerminateEnvironment",
                &[("EnvironmentName", row.environment)],
            )
            .await;
        assert_eq!(
            terminated.status, 200,
            "case {:?}: expected 200 from TerminateEnvironment, got {} and body {}",
            row.case, terminated.status, terminated.body
        );
        wait_for_status_in(&emulator, row, eb::state::STATUS_TERMINATED).await;
        let (freed, named) = checked(&emulator, row.case, row.region, &prefix).await;
        assert_eq!(
            freed, "true",
            "case {:?}: the terminated environment freed {prefix}, got {freed}",
            row.case
        );
        assert_eq!(
            named.as_deref(),
            Some(name.as_str()),
            "case {:?}: the freed prefix reserves the same name it did before",
            row.case
        );
        assert_eq!(
            answered_at(&emulator, &name).await,
            NOT_SERVED_STATUS,
            "case {:?}: a name no live environment carries must be served nothing, got an \
             answer at {name:?}",
            row.case
        );
    }
}

/// [`wait_for_status`] in the row's own Region.
async fn wait_for_status_in(emulator: &Emulator, row: &Row, expected: &str) {
    if row.region == TEST_REGION {
        wait_for_status(emulator, row.case, row.environment, expected).await;
        return;
    }
    // The shared poll signs for the suite's Region; another Region's records are
    // read by asking in it, so the same CONDITION is polled for here.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    loop {
        let status = emulator
            .call_in_region(
                row.region,
                "DescribeEnvironments",
                &[
                    ("EnvironmentNames.member.1", row.environment),
                    ("IncludeDeleted", "true"),
                ],
            )
            .await;
        if status.value("Environments/member/Status") == Some(expected) {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {:?}: environment {} never reached {expected}, got body {}",
            row.case,
            row.environment,
            status.body
        );
        tokio::time::sleep(crate::lifecycle::POLL_INTERVAL).await;
    }
}

/// RULE: the published value follows the NAME and not the environment, so after a
/// `SwapEnvironmentCNAMEs` each environment publishes the name the other was
/// reached at — and each prefix's reservation travels with its name, so both
/// prefixes go on reporting unavailable while each name is served by whichever
/// environment carries it now.
#[tokio::test]
async fn a_swapped_prefix_is_published_by_the_environment_holding_it() {
    let case = "a swapped prefix";
    let emulator = Emulator::new();
    application(&emulator, case, TEST_REGION).await;

    let environments = [
        ("agree-swap-blue", "agree-swap-blue-prefix"),
        ("agree-swap-green", "agree-swap-green-prefix"),
    ];
    let mut published = Vec::new();
    for (environment, prefix) in environments {
        let launched = emulator
            .call(
                "CreateEnvironment",
                &[
                    ("ApplicationName", APPLICATION),
                    ("EnvironmentName", environment),
                    ("SolutionStackName", SOLUTION_STACK.as_str()),
                    ("CNAMEPrefix", prefix),
                ],
            )
            .await;
        assert_eq!(
            launched.status, 200,
            "case {case:?}: expected 200 from CreateEnvironment for {environment}, got {} and \
             body {}",
            launched.status, launched.body
        );
        let cname = {
            wait_for_status(&emulator, case, environment, eb::state::STATUS_READY).await;
            published_cname(&emulator, case, TEST_REGION, environment).await
        };
        assert_published_cname(case, &cname);
        published.push(cname);
    }

    let swapped = emulator
        .call(
            "SwapEnvironmentCNAMEs",
            &[
                ("SourceEnvironmentName", environments[0].0),
                ("DestinationEnvironmentName", environments[1].0),
            ],
        )
        .await;
    assert_eq!(
        swapped.status, 200,
        "case {case:?}: expected 200 from SwapEnvironmentCNAMEs, got {} and body {}",
        swapped.status, swapped.body
    );

    // Each environment now publishes the name the other was reached at, and
    // each name is served by the environment carrying it now.
    for (at, (environment, prefix)) in environments.iter().enumerate() {
        let now_held = published_cname(&emulator, case, TEST_REGION, environment).await;
        let was_the_others = published[1 - at].clone();
        assert_eq!(
            now_held, was_the_others,
            "case {case:?}: the swap gives {environment} the name the other was reached at"
        );
        // Each prefix's RESERVATION travelled with its name: both are still
        // held, by the environment carrying that name now, so the report names no
        // CNAME for either while the names go on being served.
        let (available, named) = checked(&emulator, case, TEST_REGION, prefix).await;
        assert_eq!(
            available, "false",
            "case {case:?}: the swap left {prefix} held by the other environment, got {available}"
        );
        let name = name_of(case, TEST_REGION, prefix);
        assert_eq!(
            named, None,
            "case {case:?}: a prefix that is not available reserves no name for this caller, got \
             {named:?}"
        );
        assert_eq!(
            answered_at(&emulator, &name).await,
            SAMPLE_APPLICATION_STATUS,
            "case {case:?}: {name:?} must still be served by the environment carrying it"
        );
    }
}
