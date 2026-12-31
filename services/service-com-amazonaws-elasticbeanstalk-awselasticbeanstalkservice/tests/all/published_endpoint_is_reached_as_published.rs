// SPDX-License-Identifier: CC0-1.0

//! Reaching an environment at the address it published, TAKING THE WHOLE ADDRESS OFF
//! THAT VALUE — the host it names and the port it names, and nothing else.
//!
//! RULE under test: `EnvironmentDescription$CNAME` ("the URL to the CNAME for this
//! environment",
//! `smithy_query(query="operation", operation="DescribeEnvironments")`) is the
//! `host:port` of a socket THIS EMULATOR ANSWERS ON, so a client that concatenates a
//! scheme onto the value and opens a connection is answered by that environment's own
//! deployed application. A client is handed nothing beside the value: a value naming a
//! host of a zone Amazon Web Services serves, or one carrying no port this emulator
//! answers anything on, is an address no request a client sends ever arrives at.
//!
//! The `EndpointURL` beside it is NOT such an address: each of its two documented
//! halves ("for load-balanced, autoscaling environments, the URL to the LoadBalancer.
//! For single-instance environments, the IP address of the instance") names one
//! RESOURCE and carries no port, so it is reached the way a client reaches a name — by
//! resolving the host here and stating it, which this suite does for it beside the
//! port-carrying dial of the `CNAME`.
//!
//! This is the one thing the sibling dial suites do NOT hold for the `CNAME`. They
//! accept a published
//! value that carries no port of its own and reach it by dialling the socket the
//! environment plane itself is served on, stating the value as the request's `Host`
//! (`published_endpoint_is_dialable.rs::answered`) — a client that resolved the host
//! here, which is a fair reading of a NAME but supplies the port the `CNAME` owed. This
//! suite takes that branch away for the `CNAME`: it has to name a socket
//! of this emulator on its own, and the dial is made at the port the value itself
//! carries. The form suites beside them read the value's labels without dialling it
//! (`published_address_hosts.rs`, `published_endpoint_is_a_dns_host.rs`).
//!
//! The rows span what the rule generalises over: WHICH member published the value,
//! what the environment is MADE of — which is what decides which of the
//! `EndpointURL`'s two documented halves answers behind it (a single instance with no
//! load balancer, and the documented default load balancer in front of it) — whether
//! the launch stated the CNAME prefix or left it to be generated, and the path asked
//! for under the value (the bundle's root document, a second file of it, and a file
//! the bundle does not carry, which the application itself answers for).
//!
//! The dial itself, the HTTP harness, the archive writer and the object-storage upload
//! are the ones `dialled_published_address.rs`, `lifecycle.rs` and
//! `application_version_processing.rs` own in this same test binary: there is one
//! statement of how a published authority is reached and of which answers are the
//! application's.

use crate::application_version_processing::zip_of;
use crate::harness::{wait_for_status, Emulator, SOLUTION_STACK};
use crate::lifecycle::{assert_published_address, TEST_REGION};
use crate::published_environment_name::ok_in;

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every environment below is launched under.
const APPLICATION: &str = "reached-as-published-app";

/// The bucket each source bundle is uploaded into, one per version label.
const BUNDLE_BUCKET_PREFIX: &str = "eb-reached-as-published-bundles";

/// The key every source bundle is uploaded under in its own bucket.
const BUNDLE_KEY: &str = "bundles/app.zip";

/// The path of the second file every bundle carries, so a dial reads back more than
/// the one document a root request answers.
const SECOND_PATH: &str = "/second.html";

/// A path no bundle carries, which the application answers as a file it does not
/// have — the answer that says the APPLICATION answered rather than this emulator.
const MISSING_PATH: &str = "/nowhere.html";

/// The configuration-option namespace and option that say whether an environment
/// sits behind a load balancer, from Elastic Beanstalk's published
/// configuration-option reference: "EnvironmentType: Set to SingleInstance to launch
/// one EC2 instance with no load balancer", whose documented default is
/// `LoadBalanced`.
const NAMESPACE_ENVIRONMENT: &str = "aws:elasticbeanstalk:environment";
/// See [`NAMESPACE_ENVIRONMENT`].
const OPTION_ENVIRONMENT_TYPE: &str = "EnvironmentType";

/// Which member published the value a row dials.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Member {
    /// `EnvironmentDescription$CNAME`.
    Cname,
    /// `EnvironmentDescription$EndpointURL`.
    Endpoint,
}

impl Member {
    /// The element name `DescribeEnvironments` reports this member as.
    fn element(self) -> &'static str {
        match self {
            Self::Cname => "CNAME",
            Self::Endpoint => "EndpointURL",
        }
    }
}

/// One launch whose published values are dialled.
struct Row {
    case: &'static str,
    environment_name: &'static str,
    /// The `CNAMEPrefix` the launch supplies, or `None` for a launch that leaves it
    /// to be generated from the environment's own name.
    cname_prefix: Option<&'static str>,
    version_label: &'static str,
    /// Whether the launch asks for a single instance, which is what decides which of
    /// the `EndpointURL`'s two documented halves answers behind the environment: an
    /// instance of its own, or the default load balancer in front of it.
    single_instance: bool,
    /// The root document this environment's OWN bundle carries, so the body a dial
    /// reads back says WHICH environment answered it.
    document: &'static str,
    /// And the second file of that bundle.
    second: &'static str,
}

/// The launches, one per form the rule generalises over.
const ROWS: &[Row] = &[
    Row {
        case: "a single instance with no load balancer in front of it",
        environment_name: "reached-single",
        cname_prefix: Some("reached-single-site"),
        version_label: "v-reached-single",
        single_instance: true,
        document: "the single-instance environment answers\n",
        second: "the single-instance environment's second file\n",
    },
    Row {
        case: "behind the default load balancer",
        environment_name: "reached-balanced",
        cname_prefix: Some("reached-balanced-site"),
        version_label: "v-reached-balanced",
        single_instance: false,
        document: "the balanced environment answers\n",
        second: "the balanced environment's second file\n",
    },
    Row {
        case: "a prefix the launch leaves to be generated",
        environment_name: "reached-generated",
        cname_prefix: None,
        version_label: "v-reached-generated",
        single_instance: true,
        document: "the environment with a generated prefix answers\n",
        second: "the generated-prefix environment's second file\n",
    },
];

/// Upload the bundle for `row` and create that application version.
async fn given_version(emulator: &Emulator, row: &Row) {
    let bucket = format!("{BUNDLE_BUCKET_PREFIX}-{}", row.version_label);
    emulator
        .put_object(
            &bucket,
            BUNDLE_KEY,
            &zip_of(&[
                ("index.html", row.document.as_bytes()),
                (SECOND_PATH.trim_start_matches('/'), row.second.as_bytes()),
            ]),
        )
        .await;
    ok_in(
        emulator,
        row.case,
        TEST_REGION,
        "CreateApplicationVersion",
        &[
            ("ApplicationName", APPLICATION),
            ("VersionLabel", row.version_label),
            ("SourceBundle.S3Bucket", &bucket),
            ("SourceBundle.S3Key", BUNDLE_KEY),
        ],
    )
    .await;
}

/// The value `member` publishes for `environment_name`, read back through
/// `DescribeEnvironments`.
async fn published(
    emulator: &Emulator,
    case: &str,
    environment_name: &str,
    member: Member,
) -> String {
    ok_in(
        emulator,
        case,
        TEST_REGION,
        "DescribeEnvironments",
        &[("EnvironmentNames.member.1", environment_name)],
    )
    .await
    .expect(&format!("Environments/member/{}", member.element()), case)
    .to_string()
}

/// RULE: the `CNAME` this service publishes for an environment names a socket of this
/// emulator ON ITS OWN — host and port both — and a client holding nothing but that
/// value is answered there by that environment's own deployed application; the
/// `EndpointURL` beside it names the RESOURCE answering behind the environment,
/// carrying no port, and a client that resolves that host here is answered by the same
/// application, whichever of the member's two documented halves answers behind it.
#[tokio::test]
async fn a_published_value_is_reached_at_the_address_it_names() {
    let emulator = Emulator::with_object_storage();
    ok_in(
        &emulator,
        "setup",
        TEST_REGION,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    // Every environment is launched first and waited on afterwards, so each
    // transition the clock owes is waited for as a CONDITION rather than once per row
    // in turn.
    for row in ROWS {
        given_version(&emulator, row).await;
        let mut params: Vec<(&str, &str)> = vec![
            ("ApplicationName", APPLICATION),
            ("EnvironmentName", row.environment_name),
            ("SolutionStackName", SOLUTION_STACK.as_str()),
            ("VersionLabel", row.version_label),
        ];
        if let Some(prefix) = row.cname_prefix {
            params.push(("CNAMEPrefix", prefix));
        }
        if row.single_instance {
            params.push(("OptionSettings.member.1.Namespace", NAMESPACE_ENVIRONMENT));
            params.push(("OptionSettings.member.1.OptionName", OPTION_ENVIRONMENT_TYPE));
            params.push((
                "OptionSettings.member.1.Value",
                eb::state::ENVIRONMENT_TYPE_SINGLE_INSTANCE,
            ));
        }
        ok_in(&emulator, row.case, TEST_REGION, "CreateEnvironment", &params).await;
    }

    for row in ROWS {
        let case = row.case;
        // "Ready: Environment is available to have an action performed on it" — the
        // CONDITION the reads below wait on, never a fixed wait.
        wait_for_status(&emulator, case, row.environment_name, eb::state::STATUS_READY).await;

        for member in [Member::Cname, Member::Endpoint] {
            let element = member.element();
            let value = published(&emulator, case, row.environment_name, member).await;
            // The shared statement of the member's form: an address of the machine
            // this emulator runs on, with no scheme and no path.
            assert_published_address(case, element, &value);
            // And the half this suite adds for the CNAME: the value names the PORT too,
            // so a client holding nothing else has a socket to open rather than a host
            // it would have to guess a port for. The `EndpointURL` names a resource
            // instead, which carries no port on either of its documented halves.
            match member {
                Member::Cname => assert!(
                    value.contains(':'),
                    "case {case:?}: the published {element} {value:?} must name the socket this \
                     emulator answers the environment on, port and all, so a client holding only \
                     this value can open a connection"
                ),
                Member::Endpoint => assert!(
                    !value.contains(':'),
                    "case {case:?}: the published {element} {value:?} names the resource \
                     answering behind the environment, which carries no port"
                ),
            }

            for (what, target, status, body) in [
                ("the root document", "/", 200, Some(row.document)),
                (
                    "a second file of the bundle",
                    SECOND_PATH,
                    200,
                    Some(row.second),
                ),
                // The application's own answer for a file no bundle carries, which is
                // what says the APPLICATION answered and not this emulator.
                ("a file the bundle does not carry", MISSING_PATH, 404, None),
            ] {
                let case = format!("{case}, {element}, {what}");
                // Dialled through the one statement of how a published authority is
                // reached that this binary already has: a real connection to the
                // socket the value names where it names one, and otherwise to the
                // socket the plane is served on, stating the value as the `Host`.
                let (answered_status, answered_body) =
                    crate::published_endpoint_is_dialable::answered(
                        &emulator, &case, &value, target,
                    )
                    .await;
                assert_eq!(
                    answered_status, status,
                    "case {case:?}: expected {status} from {value}{target}, got \
                     {answered_status} and body {answered_body:?}"
                );
                if let Some(body) = body {
                    assert_eq!(
                        answered_body, body,
                        "case {case:?}: expected this environment's own file at {value}{target}, \
                         got {answered_body:?}"
                    );
                }
            }
        }
    }
}
