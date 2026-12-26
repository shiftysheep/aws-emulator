// SPDX-License-Identifier: CC0-1.0

//! Reaching an environment's application with NOTHING but the value the API
//! published for it.
//!
//! RULE under test: every value this service publishes for a client to reach an
//! environment — `EnvironmentDescription$CNAME` ("the URL to the CNAME for this
//! environment") and the `EndpointURL` beside it ("for load-balanced, autoscaling
//! environments, the URL to the LoadBalancer. For single-instance environments, the
//! IP address of the instance"), both from
//! `smithy_query(query="operation", operation="DescribeEnvironments")` — is a value
//! this emulator answers for that environment, and a client that REACHES it as it
//! stands is served the application the environment's deployed version runs —
//! which is the only published way to that application.
//!
//! The dial here is a REAL TCP connection, to the socket the published value
//! names, stating that value as the request's `Host` and nothing else about the
//! environment: no plane path, no rewriting of the value. WHICH environment answers
//! is decided by the published value alone. (A value carrying no port of its own,
//! which is what an engine vending no listener publishes, is dialled at the socket
//! this emulator serves the environment plane on, stating that value — the client
//! that resolved it here.)
//!
//! The table spans what the rule generalises over: WHICH member published the value
//! (the name's address and the environment's own), whether the launch supplied the
//! CNAME prefix or left it to be generated, the Region the environment was launched
//! in, and the request path asked for under the published value (the bundle's root
//! document, a second file of it, and a file the bundle does not carry, which the
//! application itself answers for). Beside it, a second table holds the
//! `EndpointURL` on its own to being the ENVIRONMENT's address: one per
//! environment, dialled as published, whichever of the member's two documented
//! halves answers behind it.
//!
//! `published_address_hosts.rs` holds the FORM of the two members and
//! `dialled_published_address.rs` what a swap does to them; what this suite adds is
//! the reachability of the value as published, from a client holding nothing else.
//! The dial itself, the HTTP harness, the archive writer and the object-storage
//! upload are the ones `dialled_published_address.rs`, `lifecycle.rs` and
//! `application_version_processing.rs` own in this same test binary.

use std::time::Instant;

use crate::application_version_processing::zip_of;
use crate::harness::{wait_for_status, Emulator, SOLUTION_STACK};
use crate::lifecycle::{assert_published_address, POLL_INTERVAL, TEST_REGION};
use crate::published_environment_name::ok_in;

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every environment below is launched under.
const APPLICATION: &str = "dialable-endpoint-app";

/// The bucket each source bundle is uploaded into, one per version label.
const BUNDLE_BUCKET_PREFIX: &str = "eb-dialable-endpoint-bundles";

/// The key every source bundle is uploaded under in its own bucket.
const BUNDLE_KEY: &str = "bundles/app.zip";

/// The two files the deployed bundle carries: a bundle with no runnable entry point
/// serves the file a request addresses, so what a dial reads back is the content of
/// the archive the launch deployed.
const ROOT_DOCUMENT: &[u8] = b"<!doctype html><title>root</title><p>the root answers\n";
/// See [`ROOT_DOCUMENT`].
const SECOND_DOCUMENT: &[u8] = b"<!doctype html><title>second</title><p>the second answers\n";
/// The path of [`SECOND_DOCUMENT`] inside that bundle.
const SECOND_PATH: &str = "/second.html";
/// A path the bundle does NOT carry, which the application answers as a file it
/// does not have.
const MISSING_PATH: &str = "/nowhere.html";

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
struct LaunchRow {
    case: &'static str,
    region: &'static str,
    environment_name: &'static str,
    /// The `CNAMEPrefix` the launch supplies, or `None` for a launch that leaves it
    /// to be generated from the environment's own name.
    cname_prefix: Option<&'static str>,
    version_label: &'static str,
}

/// The launches, one per form the rule generalises over.
fn launch_rows() -> Vec<LaunchRow> {
    vec![
        LaunchRow {
            case: "a supplied prefix",
            region: TEST_REGION,
            environment_name: "dialable-supplied",
            cname_prefix: Some("dialable-supplied-site"),
            version_label: "v-dialable-supplied",
        },
        LaunchRow {
            case: "a generated prefix",
            region: TEST_REGION,
            environment_name: "dialable-generated",
            cname_prefix: None,
            version_label: "v-dialable-generated",
        },
        LaunchRow {
            // The same application in another Region: the published address names
            // that Region, and the dial still reaches the application.
            case: "another Region",
            region: "eu-central-1",
            environment_name: "dialable-elsewhere",
            cname_prefix: Some("dialable-elsewhere-site"),
            version_label: "v-dialable-elsewhere",
        },
    ]
}

/// One request a row makes under a published value, and what the application must
/// answer it with.
struct RequestRow {
    case: &'static str,
    member: Member,
    path: &'static str,
    status: u16,
    /// The body the application answers with, or `None` where only the status is
    /// the application's own statement.
    body: Option<&'static [u8]>,
}

/// The requests, made under every published value of every launch.
const REQUEST_ROWS: &[RequestRow] = &[
    RequestRow {
        case: "the root document",
        member: Member::Cname,
        path: "/",
        status: 200,
        body: Some(ROOT_DOCUMENT),
    },
    RequestRow {
        case: "a second file of the bundle",
        member: Member::Cname,
        path: SECOND_PATH,
        status: 200,
        body: Some(SECOND_DOCUMENT),
    },
    RequestRow {
        case: "a file the bundle does not carry",
        member: Member::Cname,
        path: MISSING_PATH,
        status: 404,
        body: None,
    },
    RequestRow {
        case: "the root document at the environment's own address",
        member: Member::Endpoint,
        path: "/",
        status: 200,
        body: Some(ROOT_DOCUMENT),
    },
    RequestRow {
        case: "a second file of the bundle at the environment's own address",
        member: Member::Endpoint,
        path: SECOND_PATH,
        status: 200,
        body: Some(SECOND_DOCUMENT),
    },
];

/// Upload the bundle for `version_label` and create that application version.
async fn given_version(emulator: &Emulator, case: &str, version_label: &str) {
    let bucket = format!("{BUNDLE_BUCKET_PREFIX}-{version_label}");
    emulator
        .put_object(
            &bucket,
            BUNDLE_KEY,
            &zip_of(&[
                ("index.html", ROOT_DOCUMENT),
                (SECOND_PATH.trim_start_matches('/'), SECOND_DOCUMENT),
            ]),
        )
        .await;
    ok_in(
        emulator,
        case,
        TEST_REGION,
        "CreateApplicationVersion",
        &[
            ("ApplicationName", APPLICATION),
            ("VersionLabel", version_label),
            ("SourceBundle.S3Bucket", &bucket),
            ("SourceBundle.S3Key", BUNDLE_KEY),
        ],
    )
    .await;
}

/// The value `member` publishes for the environment `environment_name`, read back
/// through `DescribeEnvironments`.
async fn published(
    emulator: &Emulator,
    case: &str,
    region: &str,
    environment_name: &str,
    member: Member,
) -> String {
    ok_in(
        emulator,
        case,
        region,
        "DescribeEnvironments",
        &[("EnvironmentNames.member.1", environment_name)],
    )
    .await
    .expect(
        &format!("Environments/member/{}", member.element()),
        case,
    )
    .to_string()
}

/// The status and the body a client gets for `path` under the published value
/// `value` of `member`, stated exactly as published: a connection to the socket
/// that value names, and — for a value carrying no port of its own, which is what
/// an engine vending no listener publishes — to the socket this emulator serves the
/// plane on, with the value itself as the request's `Host`.
///
/// The dial itself is the one this binary already owns
/// (`dialled_published_address::dialled_read`), so there is one statement of how a
/// published value is reached and of which answers are the application's.
async fn answered(emulator: &Emulator, case: &str, value: &str, path: &str) -> (u16, String) {
    match value.contains(':') {
        true => crate::dialled_published_address::dialled_read(case, value, path).await,
        false => {
            crate::dialled_published_address::dialled_read_at(
                case,
                &emulator.plane_authority(),
                value,
                path,
            )
            .await
        }
    }
}

/// RULE: a client holding nothing but a value this service published reaches the
/// environment's deployed application by resolving it here and stating it.
#[tokio::test]
async fn a_published_value_is_dialled_as_published_and_answered_by_the_application() {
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
    // transition the clock owes is waited for as a CONDITION rather than once per
    // row in turn.
    for row in launch_rows() {
        given_version(&emulator, row.case, row.version_label).await;
        let mut params: Vec<(&str, &str)> = vec![
            ("ApplicationName", APPLICATION),
            ("EnvironmentName", row.environment_name),
            ("SolutionStackName", SOLUTION_STACK.as_str()),
            ("VersionLabel", row.version_label),
        ];
        if let Some(prefix) = row.cname_prefix {
            params.push(("CNAMEPrefix", prefix));
        }
        ok_in(&emulator, row.case, row.region, "CreateEnvironment", &params).await;
    }

    for row in launch_rows() {
        let case = row.case;
        // "Ready: Environment is available to have an action performed on it" — the
        // CONDITION the environment reaches, never a fixed wait.
        wait_for_status_in(&emulator, case, row.region, row.environment_name).await;

        for request in REQUEST_ROWS {
            let case = format!("{case}, {}", request.case);
            let value =
                published(&emulator, &case, row.region, row.environment_name, request.member)
                    .await;
            // The value names what answers for this environment, which is what the
            // dial below then holds it to for real.
            assert_published_address(&case, request.member.element(), &value);
            let (status, body) = answered(&emulator, &case, &value, request.path).await;
            assert_eq!(
                status, request.status,
                "case {case:?}: expected {} from {value}{}, got {status} and body {body:?}",
                request.status, request.path
            );
            if let Some(expected) = request.body {
                let expected = String::from_utf8_lossy(expected).to_string();
                assert_eq!(
                    body, expected,
                    "case {case:?}: expected the deployed application's own file at \
                     {value}{}, got {body:?}",
                    request.path
                );
            }
        }
    }
}

/// The environments of
/// [`the_published_endpoint_is_dialled_at_the_socket_it_names`], one per form the
/// endpoint rule generalises over.
struct OwnAddressRow {
    case: &'static str,
    environment_name: &'static str,
    /// The `CNAMEPrefix` the launch supplies, or `None` for a launch that leaves it
    /// to be generated from the environment's own name.
    cname_prefix: Option<&'static str>,
    version_label: &'static str,
    /// Whether the launch asks for a single instance, which is what decides which
    /// of the member's two documented halves the environment has answering for it:
    /// an instance of its own, or the default load balancer in front of it.
    single_instance: bool,
    /// The one document this environment's OWN bundle carries, so the body a dial
    /// reads back says WHICH environment answered it.
    document: &'static str,
}

/// The rows: the two halves the member is documented in, and a launch that leaves
/// the CNAME prefix to be generated.
const OWN_ADDRESS_ROWS: &[OwnAddressRow] = &[
    OwnAddressRow {
        case: "behind the default load balancer",
        environment_name: "own-address-balanced",
        cname_prefix: Some("own-address-balanced-site"),
        version_label: "v-own-address-balanced",
        single_instance: false,
        document: "the balanced environment answers\n",
    },
    OwnAddressRow {
        case: "a single instance with no load balancer in front of it",
        environment_name: "own-address-single",
        cname_prefix: Some("own-address-single-site"),
        version_label: "v-own-address-single",
        single_instance: true,
        document: "the single-instance environment answers\n",
    },
    OwnAddressRow {
        case: "a prefix the launch leaves to be generated",
        environment_name: "own-address-generated",
        cname_prefix: None,
        version_label: "v-own-address-generated",
        single_instance: true,
        document: "the environment with a generated prefix answers\n",
    },
];

/// The configuration-option namespace and option that say whether an environment
/// sits behind a load balancer, from Elastic Beanstalk's published
/// configuration-option reference: "EnvironmentType: Set to SingleInstance to
/// launch one EC2 instance with no load balancer", whose documented default is
/// `LoadBalanced`.
const NAMESPACE_ENVIRONMENT: &str = "aws:elasticbeanstalk:environment";
/// See [`NAMESPACE_ENVIRONMENT`].
const OPTION_ENVIRONMENT_TYPE: &str = "EnvironmentType";

/// Upload a bundle carrying `document` as its root document for `version_label`,
/// and create that application version — so what a dial of this environment's
/// published address reads back is this environment's own file.
async fn given_version_carrying(
    emulator: &Emulator,
    case: &str,
    version_label: &str,
    document: &str,
) {
    let bucket = format!("{BUNDLE_BUCKET_PREFIX}-{version_label}");
    emulator
        .put_object(
            &bucket,
            BUNDLE_KEY,
            &zip_of(&[("index.html", document.as_bytes())]),
        )
        .await;
    ok_in(
        emulator,
        case,
        TEST_REGION,
        "CreateApplicationVersion",
        &[
            ("ApplicationName", APPLICATION),
            ("VersionLabel", version_label),
            ("SourceBundle.S3Bucket", &bucket),
            ("SourceBundle.S3Key", BUNDLE_KEY),
        ],
    )
    .await;
}

/// RULE: `EnvironmentDescription$EndpointURL` is an address a client that read it
/// REACHES the environment at — the socket this emulator answers that environment's
/// own traffic on — so a client holding nothing but that value opens a connection
/// to the socket it names and is answered by that environment's own deployed
/// application, whichever of the member's two documented halves answers behind it,
/// and the address is the environment's own: one per environment, and neither the
/// name it carries nor the socket every environment's traffic is served on.
#[tokio::test]
async fn the_published_endpoint_is_dialled_at_the_socket_it_names() {
    let emulator = Emulator::with_object_storage();
    ok_in(
        &emulator,
        "setup",
        TEST_REGION,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    // Launched first and waited on afterwards, so the transitions the clock owes
    // are waited for as a CONDITION rather than one row at a time.
    for row in OWN_ADDRESS_ROWS {
        given_version_carrying(&emulator, row.case, row.version_label, row.document).await;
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
        ok_in(
            &emulator,
            row.case,
            TEST_REGION,
            "CreateEnvironment",
            &params,
        )
        .await;
    }

    let mut published_endpoints: Vec<(&str, String)> = Vec::new();
    for row in OWN_ADDRESS_ROWS {
        let case = row.case;
        // "Ready: Environment is available to have an action performed on it" — the
        // CONDITION each read below waits on, never a fixed wait.
        wait_for_status_in(&emulator, case, TEST_REGION, row.environment_name).await;

        let endpoint = published(
            &emulator,
            case,
            TEST_REGION,
            row.environment_name,
            Member::Endpoint,
        )
        .await;
        assert_published_address(case, Member::Endpoint.element(), &endpoint);
        // The ENVIRONMENT's own address: not the name it carries, and not the
        // socket every environment of this engine is served on.
        let cname = published(
            &emulator,
            case,
            TEST_REGION,
            row.environment_name,
            Member::Cname,
        )
        .await;
        assert_ne!(
            endpoint, cname,
            "case {case:?}: the environment's own address is not the address its name is answered \
             at"
        );
        assert_ne!(
            endpoint,
            emulator.plane_authority(),
            "case {case:?}: the environment's own address is not the socket every environment is \
             served on"
        );

        // Dialled EXACTLY as published, by a client that knows nothing else: a
        // connection to the socket that value names, which answers with this
        // environment's own document …
        let (status, body) = crate::dialled_published_address::dialled_read(case, &endpoint, "/").await;
        assert_eq!(
            (status, body.as_str()),
            (200, row.document),
            "case {case:?}: expected this environment's own document from {endpoint}/, got \
             {status} and body {body:?}"
        );
        // … and whose answer for a file no bundle carries is the application's own,
        // so what answered is the deployed application rather than this emulator.
        let (missing, _) =
            crate::dialled_published_address::dialled_read(case, &endpoint, MISSING_PATH).await;
        assert_eq!(
            missing, 404,
            "case {case:?}: expected the application's own answer for {MISSING_PATH} at \
             {endpoint}, got {missing}"
        );
        published_endpoints.push((row.environment_name, endpoint));
    }

    // One address per environment: no two environments are published one.
    for (at, (environment_name, endpoint)) in published_endpoints.iter().enumerate() {
        assert!(
            published_endpoints
                .iter()
                .enumerate()
                .all(|(other, (_, beside))| other == at || beside != endpoint),
            "case {environment_name:?}: every environment publishes its own address, got \
             {published_endpoints:?}"
        );
    }
}

/// [`wait_for_status`] for an environment of `region`, which the shared poll signs
/// for this suite's Region alone.
async fn wait_for_status_in(emulator: &Emulator, case: &str, region: &str, name: &str) {
    if region == TEST_REGION {
        wait_for_status(emulator, case, name, eb::state::STATUS_READY).await;
        return;
    }
    let deadline = Instant::now() + crate::lifecycle::STATUS_DEADLINE;
    loop {
        let described = emulator
            .call_in_region(
                region,
                "DescribeEnvironments",
                &[("EnvironmentNames.member.1", name)],
            )
            .await;
        if described.value("Environments/member/Status") == Some(eb::state::STATUS_READY) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: environment {name:?} never became ready, got body {}",
            described.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
