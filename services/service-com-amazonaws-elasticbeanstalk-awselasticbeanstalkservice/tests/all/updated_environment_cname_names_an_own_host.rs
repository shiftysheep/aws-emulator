// SPDX-License-Identifier: CC0-1.0

//! The HOST an `UpdateEnvironment` answer announces for the name an environment
//! carries, over this service's awsQuery HTTP surface.
//!
//! RULE: `EnvironmentDescription$CNAME` ("The URL to the CNAME for this
//! environment", target `DNSCname` @length 1..255, from
//! `smithy_query(query="operation", operation="UpdateEnvironment")`) is the
//! address THIS EMULATOR answers the name the environment carries at — a host of
//! the machine it runs on, which answers that environment's traffic — and never
//! the name that CNAME prefix forms in the zone Amazon Web Services serves, which
//! is what `CheckDNSAvailability$FullyQualifiedCNAME` reports for a prefix while
//! it is FREE and which resolves nowhere near this process. A client reads the
//! member out of the update's own answer and immediately probes it, so an answer
//! announcing a host other than the one the environment is reached on reports an
//! application that is reachable nowhere.
//!
//! The address belongs to the NAME rather than to the environment: a
//! `SwapEnvironmentCNAMEs` hands each environment the other's name, so the next
//! update of either announces the host the other was reached at.
//!
//! The rows span how an environment came to CARRY the name it announces — its
//! launch stated the prefix, its launch left the prefix to be generated, or a swap
//! handed it the name another launch took — and what the update changes (a
//! configuration option, or the description beside it).
//!
//! The HTTP harness, the poll for a settled status, the statement of the published
//! value's form and the statement of the free prefix's name are the ones
//! `all/lifecycle.rs` owns in this same test binary; the dial is
//! `all/dialled_published_address.rs`'s.

use crate::lifecycle::{
    assert_published_cname, assert_reserved_cname, wait_for_status, Answer, Emulator, CNAME_ZONE,
    SOLUTION_STACK, TEST_REGION,
};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every environment below is launched under.
const APPLICATION: &str = "updated-cname-host-app";

/// The configuration-option namespace and option one row's update changes, from
/// Elastic Beanstalk's published configuration-option reference:
/// "Application Healthcheck URL" of `aws:elasticbeanstalk:application`, an option
/// the catalogue carries for every environment.
const NAMESPACE_APPLICATION: &str = "aws:elasticbeanstalk:application";
/// See [`NAMESPACE_APPLICATION`].
const OPTION_HEALTHCHECK_URL: &str = "Application Healthcheck URL";

/// What this emulator answers a request it serves for an environment whose launch
/// named no application version: such an environment runs the SAMPLE APPLICATION
/// (`CreateEnvironmentMessage$VersionLabel`: "Default: If not specified, Elastic
/// Beanstalk attempts to deploy the sample application"), so that application
/// answers — an answer FOR that environment, as against the 404 a host no
/// environment of this store answers at is given.
const SAMPLE_APPLICATION_STATUS: u16 = 200;
/// See [`SAMPLE_APPLICATION_STATUS`]: what a host this emulator answers for NO
/// environment is given, which is the answer this rule is about not getting.
const NOT_SERVED_STATUS: u16 = 404;

/// What one row's `UpdateEnvironment` changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Change {
    /// A configuration option setting, the update that deploys a draft
    /// configuration.
    OptionSetting,
    /// The description beside it, which deploys nothing.
    Description,
}

/// One launch, how it came to carry the name it announces, and what its update
/// changes.
struct Row {
    case: &'static str,
    environment_name: &'static str,
    /// The `CNAMEPrefix` the launch states, or `None` for one that leaves it to be
    /// generated ("if not specified, the CNAME is generated automatically by
    /// appending a random alphanumeric string to the environment name").
    cname_prefix: Option<&'static str>,
    /// The environment this one exchanges names with through
    /// `SwapEnvironmentCNAMEs` before either is updated, by index into [`rows`].
    swaps_with: Option<usize>,
    change: Change,
}

impl Row {
    /// The CNAME PREFIX this launch takes: the one it stated, and the
    /// environment's own name for a launch that stated none.
    fn held_prefix(&self) -> String {
        self.cname_prefix.unwrap_or(self.environment_name).to_string()
    }
}

/// The rows, one per way an environment comes to carry the name it announces.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a launch that stated its CNAME prefix",
            environment_name: "cname-host-stated",
            cname_prefix: Some("cname-host-stated-site"),
            swaps_with: None,
            change: Change::OptionSetting,
        },
        Row {
            case: "a launch whose CNAME prefix was generated",
            environment_name: "cname-host-generated",
            cname_prefix: None,
            swaps_with: None,
            change: Change::Description,
        },
        Row {
            case: "the blue side of a swap, carrying the name the other launch took",
            environment_name: "cname-host-blue",
            cname_prefix: Some("cname-host-blue-site"),
            swaps_with: Some(3),
            change: Change::OptionSetting,
        },
        Row {
            case: "the green side of that swap",
            environment_name: "cname-host-green",
            cname_prefix: Some("cname-host-green-site"),
            swaps_with: Some(2),
            change: Change::Description,
        },
    ]
}

/// Call `action`, failing the named case unless it answered 200.
async fn ok(emulator: &Emulator, case: &str, action: &str, params: &[(&str, &str)]) -> Answer {
    let answer = emulator.call(action, params).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from {action}, got {} and body {}",
        answer.status, answer.body
    );
    answer
}

/// The `CNAME` the environment `environment_name` publishes, read back through
/// `DescribeEnvironments` — the owning read every other report of it agrees with.
async fn described_cname(emulator: &Emulator, case: &str, environment_name: &str) -> String {
    ok(
        emulator,
        case,
        "DescribeEnvironments",
        &[("EnvironmentNames.member.1", environment_name)],
    )
    .await
    .expect("Environments/member/CNAME", case)
    .to_string()
}

/// Hold `cname` — the value an answer announced — to the rule: a host of the
/// machine this emulator runs on, and never the name `free_name` that prefix forms
/// in the zone Amazon Web Services serves.
fn assert_names_an_own_host(case: &str, cname: &str, free_name: &str) {
    // The form: the `host:port` this emulator answers that name at, carrying no
    // scheme and no path.
    assert_published_cname(case, cname);
    let host = service_common::data_plane_addressing::host_only(cname);
    assert!(
        !host.eq_ignore_ascii_case(CNAME_ZONE)
            && !host
                .to_ascii_lowercase()
                .ends_with(&format!(".{CNAME_ZONE}")),
        "case {case:?}: the announced host sits in no zone Amazon Web Services serves, got \
         {cname:?}"
    );
    assert!(
        !service_common::data_plane_addressing::addresses_an_aws_endpoint(host),
        "case {case:?}: the announced host is this emulator's and not an endpoint of Amazon Web \
         Services', got {cname:?}"
    );
    assert_ne!(
        cname, free_name,
        "case {case:?}: the name this prefix forms is what a FREE prefix is reported under, not \
         the address the environment carrying it announces"
    );
}

/// RULE: the `CNAME` an `UpdateEnvironment` answer announces is the address this
/// emulator answers the name that environment carries at — never the name that
/// prefix forms in the zone Amazon Web Services serves — and a request dialling it
/// is answered for that environment.
#[tokio::test]
async fn an_update_announces_a_host_this_emulator_answers_for() {
    let emulator = Emulator::new();
    let rows = rows();
    ok(
        &emulator,
        "the fixture application",
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    // The name each prefix forms while it is still FREE: what
    // `CheckDNSAvailability` reports for it before any launch has taken it, which
    // is the value no published address may be.
    let mut free_names: Vec<String> = Vec::new();
    for row in &rows {
        let prefix = row.held_prefix();
        let checked = ok(
            &emulator,
            row.case,
            "CheckDNSAvailability",
            &[("CNAMEPrefix", prefix.as_str())],
        )
        .await;
        assert_eq!(
            checked.value("Available"),
            Some("true"),
            "case {:?}: the prefix is free before the launch takes it, got body {}",
            row.case,
            checked.body
        );
        let free_name = checked
            .expect("FullyQualifiedCNAME", row.case)
            .to_string();
        assert_reserved_cname(row.case, &free_name, TEST_REGION, &prefix);
        free_names.push(free_name);
    }

    // The launches, and the address each environment announces before anything
    // moves a name.
    let mut announced: Vec<String> = Vec::new();
    for row in &rows {
        let mut params: Vec<(&str, &str)> = vec![
            ("ApplicationName", APPLICATION),
            ("EnvironmentName", row.environment_name),
            ("SolutionStackName", SOLUTION_STACK.as_str()),
        ];
        if let Some(prefix) = row.cname_prefix {
            params.push(("CNAMEPrefix", prefix));
        }
        ok(&emulator, row.case, "CreateEnvironment", &params).await;
        // "Ready: Environment is available to have an action performed on it, such
        // as update or terminate" — the CONDITION the update waits on, never a
        // fixed time.
        wait_for_status(
            &emulator,
            row.case,
            row.environment_name,
            eb::state::STATUS_READY,
        )
        .await;
        announced.push(described_cname(&emulator, row.case, row.environment_name).await);
    }

    // The swap, which hands each of its two environments the other's name.
    let swapped: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter_map(|(at, row)| row.swaps_with.map(|_| at))
        .collect();
    if let [source, destination] = swapped[..] {
        ok(
            &emulator,
            rows[source].case,
            "SwapEnvironmentCNAMEs",
            &[
                ("SourceEnvironmentName", rows[source].environment_name),
                (
                    "DestinationEnvironmentName",
                    rows[destination].environment_name,
                ),
            ],
        )
        .await;
    } else {
        panic!("the rows state exactly one pair of environments that exchange names");
    }

    for (at, row) in rows.iter().enumerate() {
        let case = row.case;
        wait_for_status(&emulator, case, row.environment_name, eb::state::STATUS_READY).await;

        let mut update: Vec<(&str, &str)> = vec![("EnvironmentName", row.environment_name)];
        match row.change {
            Change::OptionSetting => {
                update.push(("OptionSettings.member.1.Namespace", NAMESPACE_APPLICATION));
                update.push(("OptionSettings.member.1.OptionName", OPTION_HEALTHCHECK_URL));
                update.push(("OptionSettings.member.1.Value", "/health"));
            }
            Change::Description => update.push(("Description", "reconfigured")),
        }
        let updated = ok(&emulator, case, "UpdateEnvironment", &update).await;
        let cname = updated.expect("CNAME", case).to_string();
        assert_names_an_own_host(case, &cname, &free_names[at]);

        // WHICH host it is: the one the NAME it carries is answered at. A swap
        // moved the names, so each of its two environments announces the address
        // the other was reached at; every other environment goes on announcing
        // its own.
        let carried_by = row.swaps_with.unwrap_or(at);
        assert_eq!(
            cname, announced[carried_by],
            "case {case:?}: the update announces the address of the name this environment \
             carries now, got {cname:?} where the name is answered at {:?}",
            announced[carried_by]
        );

        // And the announced host is one this emulator ANSWERS FOR that
        // environment: a client holding nothing but the value dials it and is
        // answered by the plane for the environment carrying that name — which
        // deploys no application here — rather than told no environment answers
        // there.
        let (status, body) = crate::dialled_published_address::dialled_answer(case, &cname, "/").await;
        assert_ne!(
            status, NOT_SERVED_STATUS,
            "case {case:?}: the announced host {cname:?} is one this emulator answers for this \
             environment, got {status} and body {body:?}"
        );
        assert_eq!(
            status, SAMPLE_APPLICATION_STATUS,
            "case {case:?}: dialling the announced {cname:?} is answered for the environment that \
             announced it, which runs the sample application, got {status} and body {body:?}"
        );

        // The owning read agrees: the update reports what every later read of the
        // environment reports.
        let read_back = described_cname(&emulator, case, row.environment_name).await;
        assert_eq!(
            read_back, cname,
            "case {case:?}: every read of the environment reports the CNAME the update announced"
        );
    }
}
