// SPDX-License-Identifier: CC0-1.0

//! The FORM `EnvironmentDescription$EndpointURL` is published in, over this
//! service's awsQuery HTTP surface.
//!
//! RULE under test: `EndpointURL` is "for load-balanced, autoscaling environments,
//! the URL to the LoadBalancer. For single-instance environments, the IP address of
//! the instance" (`smithy_query(query="operation",
//! operation="DescribeEnvironments")`), so every operation that reports an
//! `EnvironmentDescription` publishes it for an environment whose own inventory has
//! something answering for it — a load balancer in front of it, or the instance
//! running its application where it has none — as the ADDRESS this emulator ANSWERS
//! that environment's own traffic at, with no scheme and no path. A client
//! concatenates a scheme and that value into a request URL, opens a connection and
//! asks the application for a path under it, or points a health check at it, so the
//! value has to name a socket this emulator really answers on: the one opened for
//! that environment, whose port alone says which environment a request is for, and
//! the bare host of that load balancer or instance where this engine vended no
//! listener to open one on.
//!
//! The rows span what the rule generalises over: what the environment is MADE of,
//! which is what decides which of the member's two documented halves it publishes
//! (behind the documented default load balancer, a single instance with none, and a
//! worker environment, which takes its work from a queue and has none either),
//! whether the launch stated the CNAME prefix or left it to be generated, and the
//! Region, which is a label of the load balancer's host. Each row asserts the value
//! on the OWNING read and on `UpdateEnvironment`'s own answer, which is the response
//! a deploy pipeline reads straight after a change and so the first endpoint most
//! callers see.
//!
//! What this suite does NOT repeat: the `CNAME` beside it
//! (`published_environment_name.rs`), the dial of a published value with an
//! application behind it (`published_endpoint_is_dialable.rs`) and the pair across
//! the calls that change an environment (`published_pair_across_mutations.rs`).
//! What it adds is the member's own form, asserted against the inventory that
//! answers behind it.
//!
//! The HTTP harness, the poll for a settled status in another Region and the shared
//! statement of the member's form are the ones `lifecycle.rs`,
//! `published_endpoint_is_an_own_address.rs` and `published_environment_name.rs`
//! own in this same test binary.

use crate::harness::{Answer, Emulator, SOLUTION_STACK};
use crate::lifecycle::{assert_published_endpoint, TEST_REGION};
use crate::published_endpoint_is_an_own_address::wait_for_status_in;
use crate::published_environment_name::ok_in;

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every environment below is launched under.
const APPLICATION: &str = "dns-endpoint-app";

/// The configuration-option namespace and option that say whether an environment
/// sits behind a load balancer, from Elastic Beanstalk's published
/// configuration-option reference: "EnvironmentType: Set to SingleInstance to
/// launch one EC2 instance with no load balancer", whose documented default is
/// `LoadBalanced`.
const NAMESPACE_ENVIRONMENT: &str = "aws:elasticbeanstalk:environment";
/// See [`NAMESPACE_ENVIRONMENT`].
const OPTION_ENVIRONMENT_TYPE: &str = "EnvironmentType";

/// The DNS label naming the load-balancing service in the host Amazon Web Services
/// publishes a load balancer under, and the domain that host sits in:
/// `<load balancer>.<region>.elb.amazonaws.com`. Spelled out here so the suite
/// holds the service to the published form rather than to whatever the crate
/// composes.
const LOAD_BALANCER_SUFFIX: &str = "elb.amazonaws.com";

/// What this emulator answers a request it SERVES whose environment's launch named
/// no application version: such an environment runs the SAMPLE APPLICATION
/// (`CreateEnvironmentMessage$VersionLabel`: "Default: If not specified, Elastic
/// Beanstalk attempts to deploy the sample application"), so that application
/// answers — an answer FOR that environment, as opposed to the 404 a host no
/// environment of this store answers at is given.
const SAMPLE_APPLICATION_STATUS: u16 = 200;

/// And the status a host no environment of this store answers at is given (same
/// module, `NOT_SERVED_STATUS`).
const NOT_SERVED_STATUS: u16 = 404;

/// One launch whose published endpoint is read.
struct Row {
    case: &'static str,
    /// The Region the launch is signed for, which is a label of the load
    /// balancer's host.
    region: &'static str,
    environment_name: &'static str,
    /// The `CNAMEPrefix` the launch supplies, or `None` for a launch that leaves
    /// it to be generated from the environment's own name.
    cname_prefix: Option<&'static str>,
    /// The `EnvironmentType` the launch sets, or `None` to leave the documented
    /// default (`LoadBalanced`) in force.
    environment_type: Option<&'static str>,
    /// The `Tier` the launch asks for, as a request sends it: a worker environment
    /// pulls its work from a queue and has no load balancer either.
    tier: &'static [(&'static str, &'static str)],
}

/// The rows, one per form the rule generalises over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "behind the default load balancer",
            region: TEST_REGION,
            environment_name: "dns-endpoint-balanced",
            cname_prefix: Some("dns-endpoint-balanced-site"),
            environment_type: None,
            tier: &[],
        },
        Row {
            case: "a prefix the launch leaves to be generated",
            region: TEST_REGION,
            environment_name: "dns-endpoint-generated",
            cname_prefix: None,
            environment_type: None,
            tier: &[],
        },
        Row {
            case: "a single instance with no load balancer in front of it",
            region: TEST_REGION,
            environment_name: "dns-endpoint-single",
            cname_prefix: Some("dns-endpoint-single-site"),
            environment_type: Some(eb::state::ENVIRONMENT_TYPE_SINGLE_INSTANCE),
            tier: &[],
        },
        Row {
            case: "a worker environment, which has no load balancer either",
            region: TEST_REGION,
            environment_name: "dns-endpoint-worker",
            cname_prefix: Some("dns-endpoint-worker-site"),
            environment_type: None,
            tier: &[("Tier.Name", "Worker"), ("Tier.Type", "SQS/HTTP")],
        },
        Row {
            // The Region is a label of the load balancer's host, so the same launch
            // elsewhere publishes a host naming that Region.
            case: "another Region",
            region: "eu-central-1",
            environment_name: "dns-endpoint-elsewhere",
            cname_prefix: Some("dns-endpoint-elsewhere-site"),
            environment_type: None,
            tier: &[],
        },
    ]
}

/// Launch the environment `row` describes.
async fn launch(emulator: &Emulator, row: &Row) -> Answer {
    let mut params: Vec<(&str, &str)> = vec![
        ("ApplicationName", APPLICATION),
        ("EnvironmentName", row.environment_name),
        ("SolutionStackName", SOLUTION_STACK.as_str()),
    ];
    if let Some(prefix) = row.cname_prefix {
        params.push(("CNAMEPrefix", prefix));
    }
    if let Some(environment_type) = row.environment_type {
        params.push(("OptionSettings.member.1.Namespace", NAMESPACE_ENVIRONMENT));
        params.push(("OptionSettings.member.1.OptionName", OPTION_ENVIRONMENT_TYPE));
        params.push(("OptionSettings.member.1.Value", environment_type));
    }
    params.extend_from_slice(row.tier);
    ok_in(emulator, row.case, row.region, "CreateEnvironment", &params).await
}

/// What the environment `row` describes is MADE of, as the OWNING read
/// (`DescribeEnvironmentResources`) reports it: the name of the load balancer in
/// front of it, if any, and the ids of the instances running its application.
async fn inventory(emulator: &Emulator, row: &Row) -> (Option<String>, Vec<String>) {
    let reported = ok_in(
        emulator,
        row.case,
        row.region,
        "DescribeEnvironmentResources",
        &[("EnvironmentName", row.environment_name)],
    )
    .await;
    (
        reported
            .value("EnvironmentResources/LoadBalancers/member/Name")
            .map(str::to_string),
        reported
            .values_at("EnvironmentResources/Instances/member/Id")
            .into_iter()
            .map(str::to_string)
            .collect(),
    )
}

/// Hold the published `endpoint` to the member's form AND to the inventory above
/// having something that answers for the environment: a load balancer in front of
/// it, or the one instance running its application where it has none.
///
/// WHAT the value is, is the address this emulator answers that environment at
/// ([`assert_published_endpoint`] states the form): the socket opened for it where
/// this engine vended a listener, and otherwise the host of that load balancer or
/// the address of that instance.
fn assert_names_the_inventory(
    case: &str,
    region: &str,
    endpoint: &str,
    load_balancer: Option<&str>,
    instances: &[String],
) {
    // The shared statement of the form: an address of this machine, with no scheme
    // and no path.
    assert_published_endpoint(case, "EndpointURL", endpoint);
    match load_balancer {
        // "The URL to the LoadBalancer": where no socket of this environment's own
        // was opened, the host Amazon Web Services publishes that load balancer
        // under, whose leading label is the load balancer's own name as one DNS
        // label and whose Region is the environment's.
        Some(name) => {
            let label = service_common::data_plane_addressing::dns_label(name);
            assert!(
                endpoint == format!("{label}.{region}.{LOAD_BALANCER_SUFFIX}")
                    || answers_this_machine(endpoint),
                "case {case:?}: expected the address this emulator answers the environment behind \
                 the load balancer the inventory reports ({name:?}) at, got {endpoint:?}"
            );
        }
        // "The IP address of the instance": the one instance such an environment
        // runs is what answers for it, at the address this emulator answers that
        // environment at.
        None => {
            assert_eq!(
                instances.len(),
                1,
                "case {case:?}: an environment with no load balancer in front of it runs the one \
                 instance its endpoint names, got {instances:?}"
            );
            assert!(
                answers_this_machine(endpoint),
                "case {case:?}: expected the address this emulator answers the environment running \
                 the instance the inventory reports ({instances:?}) at, got {endpoint:?}"
            );
        }
    }
}

/// Whether `endpoint` is an address of the MACHINE this emulator runs on — the
/// `host:port` of a socket it answers on, or the address literal of an instance it
/// runs — which is what a client that read the member dials.
///
/// The host behind the port is read by the one statement of "names the machine this
/// emulator runs on" this binary already has
/// ([`crate::lifecycle::names_this_machine`]), so this suite and the shared form
/// statement cannot disagree about it.
fn answers_this_machine(endpoint: &str) -> bool {
    let host = endpoint.rsplit_once(':').map_or(endpoint, |(host, _)| host);
    crate::lifecycle::names_this_machine(host)
}

/// The `EndpointURL` `DescribeEnvironments` reports for the row's environment.
async fn published_endpoint(emulator: &Emulator, row: &Row) -> String {
    ok_in(
        emulator,
        row.case,
        row.region,
        "DescribeEnvironments",
        &[("EnvironmentNames.member.1", row.environment_name)],
    )
    .await
    .expect("Environments/member/EndpointURL", row.case)
    .to_string()
}

/// RULE: the published `EndpointURL` is the address this emulator answers the
/// environment's own traffic at — the socket opened for that environment, or the
/// host of the load balancer or instance answering for it where this engine vended
/// no listener — carrying no scheme and no path, reported alike by the owning read
/// and by `UpdateEnvironment`, and this emulator answers a request stating it for
/// the environment that published it.
#[tokio::test]
async fn the_published_endpoint_is_the_address_the_environment_is_answered_at() {
    let emulator = Emulator::new();
    ok_in(
        &emulator,
        "setup",
        TEST_REGION,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    let mut published_endpoints: Vec<(&str, String)> = Vec::new();
    for row in rows() {
        let case = row.case;
        let launched = launch(&emulator, &row).await;
        // What the `EndpointURL` names is provisioned by the launch, so nothing is
        // published for an environment still in its initial deployment.
        assert!(
            launched.value("EndpointURL").is_none(),
            "case {case:?}: a launching environment publishes no EndpointURL, got {:?} in body {}",
            launched.value("EndpointURL"),
            launched.body
        );
        // "Ready: Environment is available to have an action performed on it" — the
        // CONDITION the reads below wait on, never a fixed time.
        wait_for_status_in(&emulator, case, row.region, row.environment_name).await;

        let (load_balancer, instances) = inventory(&emulator, &row).await;
        assert_eq!(
            load_balancer.is_none(),
            row.environment_type == Some(eb::state::ENVIRONMENT_TYPE_SINGLE_INSTANCE)
                || !row.tier.is_empty(),
            "case {case:?}: only an environment with no load balancer in front of it has none, \
             got {load_balancer:?}"
        );

        let endpoint = published_endpoint(&emulator, &row).await;
        assert_names_the_inventory(
            case,
            row.region,
            &endpoint,
            load_balancer.as_deref(),
            &instances,
        );
        published_endpoints.push((case, endpoint.clone()));

        // The value a client CONCATENATES a scheme onto: the URL it builds that way
        // is answered for this environment, which runs the sample application here —
        // while a
        // host of the same shape that nothing of this store answers for is served
        // nothing, which is what makes the answer above this environment's.
        let answered = emulator.get_url(&format!("http://{endpoint}/")).await;
        assert_eq!(
            answered.status, SAMPLE_APPLICATION_STATUS,
            "case {case:?}: a request to http://{endpoint}/ must be answered for the environment \
             that published it, got {} and body {}",
            answered.status, answered.body
        );
        let unheld = match endpoint.rsplit_once(':') {
            // An address of this machine carrying a PORT this emulator answers
            // nothing on: a client that dialled it reaches no environment, which is
            // what makes the answer above this environment's.
            Some((host, _)) => format!("{host}:1"),
            // An address literal of this machine that no instance of this store is
            // reached at, which the plane reads the same way and answers for
            // nobody.
            None => "127.254.254.254".to_string(),
        };
        let answered = emulator.get_url(&format!("http://{unheld}/")).await;
        assert_eq!(
            answered.status, NOT_SERVED_STATUS,
            "case {case:?}: a host nothing of this store answers for must be served nothing, got \
             {} for {unheld:?}",
            answered.status
        );

        // And `UpdateEnvironment` — the answer a deploy pipeline reads straight
        // after a change — publishes that same host, not a value of its own.
        let updated = ok_in(
            &emulator,
            case,
            row.region,
            "UpdateEnvironment",
            &[
                ("EnvironmentName", row.environment_name),
                ("Description", "reconfigured"),
            ],
        )
        .await;
        let reported = updated.expect("EndpointURL", case);
        assert_eq!(
            reported, endpoint,
            "case {case:?}: UpdateEnvironment must publish the address this environment's own \
             traffic is answered at, got body {}",
            updated.body
        );
        assert_names_the_inventory(
            case,
            row.region,
            reported,
            load_balancer.as_deref(),
            &instances,
        );
    }

    // The address is the ENVIRONMENT's own: no two of the environments above are
    // published one, so the value is tied to the environment that published it
    // rather than being any address of this machine.
    for (at, (case, endpoint)) in published_endpoints.iter().enumerate() {
        assert!(
            published_endpoints
                .iter()
                .enumerate()
                .all(|(other, (_, beside))| other == at || beside != endpoint),
            "case {case:?}: every environment publishes its own address, got \
             {published_endpoints:?}"
        );
    }
}
