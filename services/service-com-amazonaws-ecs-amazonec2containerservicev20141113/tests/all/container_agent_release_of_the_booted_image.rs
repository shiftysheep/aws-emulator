// SPDX-License-Identifier: CC0-1.0

//! WHICH container-agent release a host reports: the release published for the IMAGE that host
//! booted, served consistently by every read of the container instance.
//!
//! # The rule under test
//!
//! > `ContainerInstance$versionInfo` is "the Docker and Amazon ECS container agent version
//! > information about a container instance" — `agentVersion` "the version number of the Amazon
//! > ECS container agent" — so the release a host reports is the one published about the image it
//! > booted, and a host whose image publishes none reports a release BEHIND the one AWS
//! > recommends. Every operation that reports the instance replays that release:
//! > `UpdateContainerAgent` answers with the instance's own stored `versionInfo`, not with the
//! > release the update it accepted will bring the agent to — and a host already running the
//! > recommended release has nothing to update to at all.
//!
//! > The two facts a host reports about its build therefore tell ONE story: the release
//! > `versionInfo.agentVersion` carries and the image the `ecs.ami-id` attribute names are the
//! > `ecs_agent_version` and the `image_id` of the SAME published metadata document, so a client
//! > that joins a host against the recommended publication finds the agent it recommends rather
//! > than one to upgrade.
//!
//! Nothing here is written down: the images are DISCOVERED through the published metadata
//! hierarchies Amazon ECS recommends a container host by (Amazon ECS Developer Guide, "Retrieve
//! Amazon ECS-optimized AMI metadata"), read the way a client reads them — Parameter Store's own
//! `GetParametersByPath` over the published namespace, and the hierarchy path itself, which
//! resolves to the JSON metadata document of the build it describes — so the release each row
//! expects is the release the publishing service published beside the very image the launch
//! booted. The hosts come up through Amazon EC2's own `RunInstances`, and every value asserted is
//! read back over the Amazon ECS wire.
//!
//! # What the rows span
//!
//! One row per published ECS-optimized variant: both Amazon Linux families, both architectures
//! each is built for, and the accelerator builds beside them — so the rows differ along the image
//! the host booted, which is what the rule generalises over. The contrast row is a host booted
//! from an image of no published hierarchy at all, which is also the one host an agent update has
//! anything to do for.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    create_cluster, ec2_element, ec2_form, list, ok, poll_until, refusal, string, xml_element,
    SIGNED_REGION,
};

/// `NoUpdateAvailableException`'s wire message: fixed text in full, with no variable part.
const NO_UPDATE_AVAILABLE: &str = "There is no update available for your container agent.";

/// The cluster every host of this suite joins.
const CLUSTER: &str = "agentimages";

/// The namespace the metadata hierarchies of the recommended container-host images are
/// published in.
const ECS_OPTIMIZED_NAMESPACE: &str = "/aws/service/ecs/optimized-ami";

/// The leaf naming the image a hierarchy describes.
const IMAGE_ID_LEAF: &str = "image_id";

/// The leaf carrying the container-agent release that build ships.
const AGENT_VERSION_LEAF: &str = "ecs_agent_version";

/// The leaf carrying the container runtime it ships, which is the daemon the agent reports
/// beside itself.
const RUNTIME_VERSION_LEAF: &str = "ecs_runtime_version";

/// The attribute a registered host reports the image it booted under
/// (`ContainerInstance$attributes`, the built-in attribute naming the AMI of the machine).
const ATTRIBUTE_AMI_ID: &str = "ecs.ami-id";

/// What `VersionInfo$dockerVersion` prefixes the daemon's version with, as the agent reports it
/// ("the Docker version that's running on the container instance").
const REPORTED_DOCKER_PREFIX: &str = "DockerVersion: ";

/// How many hexadecimal digits the SHORT build identifier `VersionInfo$agentHash` carries.
const AGENT_HASH_DIGITS: usize = 8;

/// An AMI of no published hierarchy: well-formed (`ami-` and hexadecimal digits), which is all a
/// launch needs, and nothing is published about the agent of a host booted from it.
const UNPUBLISHED_IMAGE: &str = "ami-0fedcba987654321f";

/// The first `AgentUpdateStatus` stage an accepted update reports.
const UPDATE_PENDING: &str = "PENDING";

/// Amazon ECS, Amazon EC2 and Parameter Store over ONE shared engine: the hosts come up through
/// Amazon EC2's own API, and the publication each row's expectation is read from is served by the
/// service that publishes it.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        engine,
    ));
    router
}

/// One `awsJson1_1` call to Parameter Store, the way a client makes it.
async fn parameter_store(
    router: &MultiServiceRouter,
    operation: &str,
    body: Value,
    case: &str,
) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AmazonSSM.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDECSTEST/20260101/{SIGNED_REGION}\
                 /ssm/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed: Value = if payload.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    assert_eq!(
        status, 200,
        "case {case:?}: expected Parameter Store {operation} to answer 200, got {status} with \
         {parsed}"
    );
    parsed
}

/// Every published container-host hierarchy that describes an image AND publishes a
/// container-agent release for it, as `path -> (leaf -> value)`.
///
/// Read with Parameter Store's own hierarchy read, paged the way a client's paginator walks it,
/// so the rows below are the namespace's own population rather than a list written here.
async fn published_hierarchies(
    router: &MultiServiceRouter,
    case: &str,
) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut parameters: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut body = json!({ "Path": ECS_OPTIMIZED_NAMESPACE, "Recursive": true });
        if let Some(resume) = &token {
            body["NextToken"] = json!(resume);
        }
        let answered = parameter_store(router, "GetParametersByPath", body, case).await;
        parameters.extend(list(&answered, "Parameters", case));
        match answered["NextToken"].as_str() {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
        assert!(
            parameters.len() < 1_000,
            "case {case:?}: the published namespace kept handing out tokens past {} parameters",
            parameters.len()
        );
    }
    let mut hierarchies: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for parameter in parameters {
        let name = string(&parameter, "Name", case);
        let value = string(&parameter, "Value", case);
        if let Some((path, leaf)) = name.rsplit_once('/') {
            hierarchies
                .entry(path.to_string())
                .or_default()
                .insert(leaf.to_string(), value);
        }
    }
    hierarchies.retain(|_, leaves| {
        leaves.contains_key(IMAGE_ID_LEAF) && leaves.contains_key(AGENT_VERSION_LEAF)
    });
    hierarchies
}

/// The JSON metadata document published AT a hierarchy's own path, or `None` for a path that
/// resolves to no document at all.
///
/// Read with Parameter Store's own `GetParameters`, the way a client reads the recommended
/// build's metadata: a name nothing publishes comes back among `InvalidParameters` rather than
/// as a parameter, which is what distinguishes the two.
async fn published_manifest(router: &MultiServiceRouter, path: &str, case: &str) -> Option<Value> {
    let answered =
        parameter_store(router, "GetParameters", json!({ "Names": [path] }), case).await;
    let parameter = list(&answered, "Parameters", case).into_iter().next()?;
    let value = string(&parameter, "Value", case);
    Some(serde_json::from_str(&value).unwrap_or_else(|error| {
        panic!("case {case:?}: expected the metadata document at {path}, got {value:?} ({error})")
    }))
}

/// What a registered host reports under the built-in attribute `name`, out of
/// `ContainerInstance$attributes`.
fn attribute(instance: &Value, name: &str) -> Option<String> {
    instance["attributes"]
        .as_array()?
        .iter()
        .find(|attribute| attribute["name"].as_str() == Some(name))
        .and_then(|attribute| attribute["value"].as_str())
        .map(str::to_string)
}

/// The numbers a release is spelled with: the container-agent releases are numbered as semantic
/// versions, so `1.108.3` is NEWER than `1.95.0` rather than ordered as text.
fn release_numbers(version: &str) -> Vec<u64> {
    version
        .split('.')
        .map(|part| part.trim().parse().unwrap_or_default())
        .collect()
}

/// The version NUMBER a published container-runtime fact names ("Docker version 25.0.8" ->
/// "25.0.8"), which is what the daemon a host reports has to name.
fn runtime_number(published: &str) -> String {
    published
        .split_whitespace()
        .next_back()
        .unwrap_or_default()
        .to_string()
}

/// The network every host of this suite is launched into, created through Amazon EC2's own API.
async fn network(router: &MultiServiceRouter, case: &str) -> String {
    let vpc = ec2_element(
        &ec2_form(router, "CreateVpc", &[("CidrBlock", "10.92.0.0/16")], case).await,
        "vpcId",
        case,
    );
    let zone = format!("{SIGNED_REGION}a");
    ec2_element(
        &ec2_form(
            router,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", "10.92.0.0/20"),
                ("AvailabilityZone", zone.as_str()),
            ],
            case,
        )
        .await,
        "subnetId",
        case,
    )
}

/// `Image$Architecture` of a published image, read off the image through `DescribeImages` — the
/// operation that owns it — so no row writes down which architecture a published build is for.
async fn image_architecture(router: &MultiServiceRouter, image_id: &str, case: &str) -> String {
    let described = ec2_form(router, "DescribeImages", &[("ImageId.1", image_id)], case).await;
    xml_element(&described, "architecture")
        .unwrap_or_else(|| panic!("case {case:?}: expected the image's architecture, got {described}"))
}

/// Launch ONE host from `image_id` into [`CLUSTER`] and answer the Amazon EC2 instance id its
/// agent will register.
///
/// An instance runs the machine code its AMI holds, so the launch names an instance type of the
/// AMI's own `architecture` rather than leaving the pair to chance. A host booted from an image
/// this account describes none of has no architecture to match, and the default type runs it.
async fn launch(
    router: &MultiServiceRouter,
    subnet: &str,
    image_id: &str,
    architecture: Option<&str>,
    case: &str,
) -> String {
    let instance_type = match architecture {
        Some("arm64") => "t4g.micro",
        _ => "t3.micro",
    };
    // The documented way of joining a cluster: the user-data program appends the agent's
    // cluster to its configuration file.
    use ::base64::Engine as _;
    let user_data = ::base64::engine::general_purpose::STANDARD.encode(format!(
        "#!/bin/bash\necho ECS_CLUSTER={CLUSTER} >> /etc/ecs/ecs.config\n"
    ));
    let launched = ec2_form(
        router,
        "RunInstances",
        &[
            ("ImageId", image_id),
            ("InstanceType", instance_type),
            ("SubnetId", subnet),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            ("UserData", user_data.as_str()),
        ],
        case,
    )
    .await;
    ec2_element(&launched, "instanceId", case)
}

/// One host of the reading: which image it booted, and what the publication says the agent and
/// the runtime on it are.
struct Row {
    case: String,
    image_id: String,
    agent_version: String,
    /// The runtime the image publishes, or `None` for an image nothing publishes one for.
    runtime_version: Option<String>,
    /// The architecture the image is built for, or `None` for an image this account describes
    /// none of.
    architecture: Option<String>,
    /// The JSON metadata document published for this build, for a hierarchy that publishes one.
    manifest: Option<Value>,
    /// The Amazon EC2 instance the launch created, filled in once it has been launched.
    ec2_instance_id: String,
}

#[tokio::test]
async fn a_host_reports_the_agent_release_published_for_the_image_it_booted() {
    let router = emulator();
    let case = "the published container-host images";
    create_cluster(&router, CLUSTER, case).await;
    let subnet = network(&router, case).await;

    let published = published_hierarchies(&router, case).await;
    assert!(
        published.len() > 1,
        "case {case:?}: expected the published namespace to recommend several container-host \
         images, got {published:?}"
    );
    // What a host whose image publishes no agent release runs: a release BEHIND the one the
    // recommended images ship (`state::UNPUBLISHED_IMAGE_AGENT_VERSION`) — such an image is not
    // one AWS keeps current.
    let newest = published
        .values()
        .filter_map(|leaves| leaves.get(AGENT_VERSION_LEAF))
        .max_by_key(|version| release_numbers(version))
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected a published agent release"));
    let unpublished_release = "1.94.0".to_string();
    assert!(
        release_numbers(&unpublished_release) < release_numbers(&newest),
        "case {case:?}: expected the unpublished-image release {unpublished_release:?} to be \
         behind the recommended one {newest:?}"
    );

    let mut rows: Vec<Row> = Vec::new();
    for (path, leaves) in &published {
        let case = format!("a host booted from the build published at {path}");
        let image_id = leaves[IMAGE_ID_LEAF].clone();
        let architecture = image_architecture(&router, &image_id, &case).await;
        let manifest = published_manifest(&router, path, &case).await;
        rows.push(Row {
            case,
            image_id,
            agent_version: leaves[AGENT_VERSION_LEAF].clone(),
            runtime_version: leaves.get(RUNTIME_VERSION_LEAF).cloned(),
            architecture: Some(architecture),
            manifest,
            ec2_instance_id: String::new(),
        });
    }
    // The recommended builds publish their metadata as a DOCUMENT at the hierarchy's own path as
    // well, which is the form a client joins a host against; a reading where none resolved would
    // leave that join unexercised.
    assert!(
        rows.iter().any(|row| row.manifest.is_some()),
        "case {case:?}: expected the recommended builds to publish a metadata document, got {:?}",
        rows.iter().map(|row| row.case.clone()).collect::<Vec<_>>()
    );
    rows.push(Row {
        case: "a host booted from an image no hierarchy publishes".to_string(),
        image_id: UNPUBLISHED_IMAGE.to_string(),
        agent_version: unpublished_release.clone(),
        runtime_version: None,
        architecture: None,
        manifest: None,
        ec2_instance_id: String::new(),
    });

    // Every host is launched first, so the registrations the clock owes are waited out ONCE
    // rather than once per row.
    for row in &mut rows {
        row.ec2_instance_id = launch(
            &router,
            &subnet,
            &row.image_id,
            row.architecture.as_deref(),
            &row.case,
        )
        .await;
    }
    let listed = poll_until(
        case,
        "every launched host to register as capacity",
        || {
            ok(
                &router,
                "ListContainerInstances",
                json!({ "cluster": CLUSTER }),
                case,
            )
        },
        |body| list(body, "containerInstanceArns", case).len() >= rows.len(),
    )
    .await;
    let arns = list(&listed, "containerInstanceArns", case);

    // The STORED record of each host, read back through the describe rather than taken from the
    // answer of whatever wrote it.
    let described = ok(
        &router,
        "DescribeContainerInstances",
        json!({ "cluster": CLUSTER, "containerInstances": arns }),
        case,
    )
    .await;
    let instances: BTreeMap<String, Value> = list(&described, "containerInstances", case)
        .into_iter()
        .map(|instance| (string(&instance, "ec2InstanceId", case), instance))
        .collect();

    for row in &rows {
        let case = &row.case;
        let instance = instances
            .get(&row.ec2_instance_id)
            .unwrap_or_else(|| panic!("case {case:?}: expected the host to be registered"));

        // The release the publication carries for the image this host booted, and nothing else.
        assert_eq!(
            instance["versionInfo"]["agentVersion"].as_str(),
            Some(row.agent_version.as_str()),
            "case {case:?}: expected the agent release published for {}, got {instance}",
            row.image_id
        );
        // The build identifier of that release, in the short hexadecimal form the member
        // carries.
        let agent_hash = instance["versionInfo"]["agentHash"]
            .as_str()
            .unwrap_or_default();
        assert!(
            agent_hash.len() == AGENT_HASH_DIGITS
                && agent_hash.chars().all(|digit| digit.is_ascii_hexdigit()),
            "case {case:?}: expected the build identifier of that release, got {instance}"
        );
        // The image the host reports booting from is the one it was launched from, so the two
        // facts a client joins on are read off one host.
        assert_eq!(
            attribute(instance, ATTRIBUTE_AMI_ID).as_deref(),
            Some(row.image_id.as_str()),
            "case {case:?}: expected the host to report the image it booted, got {instance}"
        );
        // And where the build publishes a metadata DOCUMENT, that document is what the join
        // lands on: the release the host runs and the image it names are the document's own
        // members, so a reconciliation against the recommended publication finds nothing to
        // upgrade.
        if let Some(manifest) = &row.manifest {
            let published_pair = (
                manifest[AGENT_VERSION_LEAF].as_str(),
                manifest[IMAGE_ID_LEAF].as_str(),
            );
            assert_eq!(
                published_pair,
                (Some(row.agent_version.as_str()), Some(row.image_id.as_str())),
                "case {case:?}: expected the document to publish what its leaves do, got \
                 {manifest}"
            );
            let reported_pair = (
                instance["versionInfo"]["agentVersion"].as_str(),
                attribute(instance, ATTRIBUTE_AMI_ID),
            );
            assert_eq!(
                reported_pair,
                (published_pair.0, published_pair.1.map(str::to_string)),
                "case {case:?}: expected the host's (agent release, image) to be the \
                 document's, got {reported_pair:?} from {instance}"
            );
        }
        // And the daemon beside it names the runtime that same image publishes: one publication
        // cannot tell a host two different builds.
        let docker_version = instance["versionInfo"]["dockerVersion"]
            .as_str()
            .unwrap_or_default();
        assert!(
            docker_version.starts_with(REPORTED_DOCKER_PREFIX),
            "case {case:?}: expected the daemon the agent reports, got {instance}"
        );
        if let Some(published_runtime) = &row.runtime_version {
            assert_eq!(
                docker_version,
                format!(
                    "{REPORTED_DOCKER_PREFIX}{}",
                    runtime_number(published_runtime)
                ),
                "case {case:?}: expected the runtime published as {published_runtime:?}, got \
                 {instance}"
            );
        }

        // The OTHER read of the same release: `UpdateContainerAgent`. A host whose image
        // publishes nothing is BEHIND the release AWS recommends, so its update is accepted and
        // answers with the instance's stored version information — the agent it is running now —
        // rather than with the release the update will bring it to; a host booted from a
        // RECOMMENDED build is already running that release and has nothing to update to.
        let arn = string(instance, "containerInstanceArn", case);
        if row.agent_version == unpublished_release {
            let accepted = ok(
                &router,
                "UpdateContainerAgent",
                json!({ "cluster": CLUSTER, "containerInstance": arn }),
                case,
            )
            .await;
            let reported = accepted["containerInstance"].clone();
            assert_eq!(
                reported["agentUpdateStatus"].as_str(),
                Some(UPDATE_PENDING),
                "case {case:?}: expected the accepted update's first stage, got {accepted}"
            );
            assert_eq!(
                reported["versionInfo"], instance["versionInfo"],
                "case {case:?}: expected the update to report the version the host is running, \
                 got {accepted}"
            );
        } else {
            let (code, message) = refusal(
                &router,
                "UpdateContainerAgent",
                json!({ "cluster": CLUSTER, "containerInstance": arn }),
                case,
            )
            .await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                ("NoUpdateAvailableException", NO_UPDATE_AVAILABLE),
                "case {case:?}: expected a host on the recommended agent to have nothing to \
                 update to, got {code} with {message:?}"
            );
        }
    }
}
