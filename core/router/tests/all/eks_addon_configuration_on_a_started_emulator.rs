// SPDX-License-Identifier: CC0-1.0

//! What an Amazon EKS add-on's `configurationValues` RUN in the cluster a client dials, on
//! the emulator BINARY — the started front door, over TLS, as a client holding nothing but
//! the address and the authority `DescribeCluster` published reaches it.
//!
//! The RULE under test: an add-on the control plane reports `ACTIVE` IS a workload of the
//! cluster it was installed on, so the replica count its `configurationValues` names is the
//! count that workload's `spec.replicas` reports and converges to in `status.readyReplicas`;
//! an `UpdateAddon` carrying another count MOVES both; and a `DeleteAddon` that preserves
//! nothing takes the workload off the cluster, after which a read of that object answers the
//! not-found every Kubernetes client reads a missing object as and a further `UpdateAddon` is
//! refused `ResourceNotFoundException`.
//!
//! The in-process leg of that rule is
//! `crate::eks_addon_configuration_runs_in_the_dialled_cluster`. What this one adds is the
//! path a CLIENT actually takes: the started binary's own front door with signed requests on
//! it, the cluster's published Kubernetes address dialled over TLS verified by the published
//! authority alone, and — because the whole flow is several accepted calls in ONE session —
//! every one of the add-on's owed moves (install, change, removal) driven through to its
//! terminal state inside that one session. A flow that cannot be driven to the end on the
//! binary is one no client of this emulator can drive at all, however well the handlers
//! answer in process.
//!
//! The rows differ along what the rule generalises over: the count the install asks for (one
//! past the count the build ships, and the shipped count itself), the count the update then
//! asks for (back to the shipped count, and several past it — so the move is read in both
//! directions), and whether the install pins a build of the catalogue or takes the default
//! one. The replica property and the count the build ships are READ OFF the catalogue
//! (`DescribeAddonConfiguration`), never written here.

use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::{Started, REGION};
use crate::eks_published_kubeconfig_is_usable_and_audited::tls_exchange;
use crate::eks_wire::base64url;
use crate::query_wire::elements;

/// The add-on the rule is asserted over: the one whose published configuration document
/// declares a replica count, so a client can ask for another one, and whose workload is a
/// Deployment, so that count is the object's own `spec.replicas`.
const ADDON: &str = "metrics-server";

/// The path that workload is addressed at on the cluster's own API server.
const DEPLOYMENT_PATH: &str = "/apis/apps/v1/namespaces/kube-system/deployments/metrics-server";

/// The cluster the flow runs on.
const CLUSTER: &str = "started-addon-configuration-host";
/// The node group the add-on's pods are placed on.
const NODEGROUP: &str = "started-addon-configuration-workers";
/// How many nodes that group holds — enough capacity for every count a row asks for.
const NODES: i64 = 3;

/// The EC2 wire version this suite's own read of the account's subnets is made at.
const EC2_API_VERSION: &str = "2016-11-15";

/// How long a condition is looked for. Generous: what is asserted is that each condition
/// arrives at all, never how fast the host runs, and nothing here waits out a span — every
/// wait is a look at the condition again.
const DEADLINE: Duration = Duration::from_secs(120);
/// How often it is looked for; see [`DEADLINE`].
const LOOK: Duration = Duration::from_millis(100);

/// The statuses the cluster's API server answers about ITSELF rather than about the object
/// asked for: a shed request, and one its own deadline ended, say nothing about the workload,
/// so a read answered with one is looked at again.
const SELF_REPORTED: &[u16] = &[429, 504];

/// The header a token presigned for a cluster carries that cluster's name in.
const CLUSTER_ID_HEADER: &str = "x-k8s-aws-id";
/// How long such a token is presigned for.
const TOKEN_WINDOW: Duration = Duration::from_secs(60);

/// One row: what the install asks for, what the update then asks for, and whether the
/// install pins a build.
struct Configured {
    case: &'static str,
    /// How far past the count the build ships the install asks for.
    installed_above_shipped: u64,
    /// How far past it the update then asks for, which is 0 for an update back to the
    /// shipped count.
    reconfigured_above_shipped: u64,
    /// Whether the install names a build of the catalogue rather than taking the default.
    pins_a_build: bool,
}

/// One answer from the started emulator's front door: the status, the document, and the error
/// shape the answer named where it named one.
struct Answered {
    status: u16,
    body: Value,
    text: String,
    error_type: Option<String>,
}

/// One signed Amazon EKS call against the started binary.
fn eks(emulator: &Started, method: &str, path: &str, body: Option<&Value>) -> Answered {
    let payload = body.map(Value::to_string).unwrap_or_default();
    let (status, error_type, text) = emulator
        .call_at_naming_its_error_shape(
            &emulator.authority(),
            "eks",
            method,
            path,
            &[("content-type", "application/json")],
            payload.into_bytes(),
        )
        .unwrap_or_else(|error| panic!("the started emulator must answer {path}: {error}"));
    Answered {
        status,
        body: serde_json::from_str(&text).unwrap_or(Value::Null),
        text,
        error_type,
    }
}

/// Make `read` again until `holds` answers true of what it answered, and give back that
/// answer; panic naming `what` when the deadline passes first.
fn read_until(
    what: &str,
    mut read: impl FnMut() -> Answered,
    holds: impl Fn(&Answered) -> bool,
) -> Answered {
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let answered = read();
        if holds(&answered) {
            return answered;
        }
        assert!(
            Instant::now() < giving_up_at,
            "expected {what}; the last answer was {} ({})",
            answered.status,
            answered.text
        );
        std::thread::sleep(LOOK);
    }
}

/// The bearer token a kubeconfig's credential plugin presents for `cluster`: `k8s-aws-v1.`
/// and the base64url of a presigned `sts:GetCallerIdentity` request signed with the
/// credentials this emulator published, carrying the cluster's name as the signed
/// `x-k8s-aws-id` header.
fn kubeconfig_token(emulator: &Started, cluster: &str) -> String {
    use aws_sigv4::http_request::{
        sign, SignableBody, SignableRequest, SignatureLocation, SigningSettings,
    };
    use aws_sigv4::sign::v4::SigningParams;

    let (key, secret) = emulator.credentials();
    let identity =
        aws_credential_types::Credentials::new(key, secret, None, None, "the published key pair")
            .into();
    let mut settings = SigningSettings::default();
    settings.signature_location = SignatureLocation::QueryParams;
    settings.expires_in = Some(TOKEN_WINDOW);
    let params = SigningParams::builder()
        .identity(&identity)
        .region(REGION)
        .name("sts")
        .time(SystemTime::now())
        .settings(settings)
        .build()
        .expect("signing parameters")
        .into();
    let authority = emulator.authority();
    let url = format!("https://{authority}/?Action=GetCallerIdentity&Version=2011-06-15");
    let headers = [("host", authority.as_str()), (CLUSTER_ID_HEADER, cluster)];
    let signable = SignableRequest::new(
        "GET",
        &url,
        headers.iter().map(|(name, value)| (*name, *value)),
        SignableBody::Bytes(&[]),
    )
    .expect("the request is signable");
    let (instructions, _) = sign(signable, &params)
        .expect("the request presigns")
        .into_parts();
    let mut request = ::http::Request::get(&url)
        .header("host", authority.as_str())
        .header(CLUSTER_ID_HEADER, cluster)
        .body(Vec::<u8>::new())
        .expect("a well-formed request");
    instructions.apply_to_request_http1x(&mut request);
    format!("k8s-aws-v1.{}", base64url(&request.uri().to_string()))
}

/// The address and the authority a client builds its Kubernetes client from, with the token
/// it presents.
struct Published {
    host: String,
    port: u16,
    authority_pem: String,
    token: String,
}

/// One request to the cluster's published Kubernetes API address, over TLS verified by the
/// published authority alone and carrying that token.
fn k8s(published: &Published, what: &str, path: &str) -> (u16, Value) {
    let Published {
        host,
        port,
        authority_pem,
        token,
    } = published;
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}:{port}\r\nAuthorization: Bearer {token}\r\n\
         Accept: application/json\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    let text = tls_exchange(host.clone(), *port, authority_pem.clone(), Some(request))
        .unwrap_or_else(|error| panic!("{what}: the published address must answer: {error}"));
    let (head, answered) = text
        .split_once("\r\n\r\n")
        .unwrap_or_else(|| panic!("{what}: expected an HTTP answer, got {text:?}"));
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or_else(|| panic!("{what}: expected a status line, got {head:?}"));
    (status, serde_json::from_str(answered).unwrap_or(Value::Null))
}

/// The same read, looked at again while the server answers only about itself
/// ([`SELF_REPORTED`]) or while what it answers has not reached `holds` yet.
fn k8s_until(
    published: &Published,
    what: &str,
    path: &str,
    holds: impl Fn(u16, &Value) -> bool,
) -> (u16, Value) {
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let (status, document) = k8s(published, what, path);
        if !SELF_REPORTED.contains(&status) && holds(status, &document) {
            return (status, document);
        }
        assert!(
            Instant::now() < giving_up_at,
            "expected {what}; the last read answered {status} with {document}"
        );
        std::thread::sleep(LOOK);
    }
}

/// The count the published document declares as the one the build SHIPS, read the way a
/// client reads it: the one integer key of the document carrying a JSON Schema `default`.
fn shipped_replicas(document: &Value) -> (String, u64) {
    let properties = document["properties"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    let carrying: Vec<(String, u64)> = properties
        .iter()
        .filter(|(_, declared)| declared["type"] == json!("integer"))
        .filter_map(|(key, declared)| {
            declared["default"]
                .as_u64()
                .map(|default| (key.clone(), default))
        })
        .collect();
    assert_eq!(
        carrying.len(),
        1,
        "the published document must declare exactly one integer key carrying a default, got \
         {carrying:?} among {:?}",
        properties.keys().collect::<Vec<&String>>()
    );
    carrying
        .first()
        .cloned()
        .unwrap_or_else(|| unreachable!("the assertion above holds one entry"))
}

/// How many nodes of the cluster report their `Ready` condition `True`.
fn ready_nodes(document: &Value) -> usize {
    document["items"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|node| {
            node["status"]["conditions"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .any(|condition| {
                    condition["type"] == json!("Ready") && condition["status"] == json!("True")
                })
        })
        .count()
}

/// RULE: the replica count an install's `configurationValues` asks for is the count the
/// add-on's workload runs in the cluster a client dials on the STARTED emulator, an update
/// MOVES it, and a delete that preserves nothing takes the workload away with the add-on —
/// every step driven to its terminal state inside one client session.
#[test]
fn an_addons_configuration_reaches_the_workload_on_a_started_emulator() {
    let emulator = Started::start();

    // The account's own default subnets, read from the EC2 that binary serves.
    let (status, described) = emulator.form_call(
        "ec2",
        EC2_API_VERSION,
        "DescribeSubnets",
        &[
            ("Filter.1.Name", "default-for-az"),
            ("Filter.1.Value.1", "true"),
        ],
    );
    assert_eq!(
        status, 200,
        "setup: DescribeSubnets must be served, got {status} with {described}"
    );
    let available = elements(&described, "subnetId");
    assert!(
        available.len() >= 2,
        "setup: the account must have default subnets in two zones, got {available:?}"
    );
    let subnets = vec![available[0].clone(), available[1].clone()];

    // THE CLUSTER a client creates, with the creator mapped to a Kubernetes identity so its
    // own reads of the cluster are served.
    let created = eks(
        &emulator,
        "POST",
        "/clusters",
        Some(&json!({
            "name": CLUSTER,
            "roleArn": format!("arn:aws:iam::{}:role/eksClusterRole", engine::emulator_account_id()),
            "resourcesVpcConfig": { "subnetIds": subnets, "endpointPublicAccess": true },
            "accessConfig": {
                "authenticationMode": "API_AND_CONFIG_MAP",
                "bootstrapClusterCreatorAdminPermissions": true,
            },
        })),
    );
    assert_eq!(
        created.status, 200,
        "setup: the cluster must be created, got {} with {}",
        created.status, created.text
    );
    let active = read_until(
        "the cluster to reach ACTIVE with its API server address and authority published",
        || eks(&emulator, "GET", &format!("/clusters/{CLUSTER}"), None),
        |answer| {
            answer.body["cluster"]["status"] == json!("ACTIVE")
                && answer.body["cluster"]["endpoint"].is_string()
                && answer.body["cluster"]["certificateAuthority"]["data"].is_string()
        },
    );
    let endpoint = active.body["cluster"]["endpoint"]
        .as_str()
        .expect("the published API server address")
        .to_string();
    let kubernetes_version = active.body["cluster"]["version"]
        .as_str()
        .expect("the cluster's own Kubernetes version")
        .to_string();
    let authority = endpoint
        .strip_prefix("https://")
        .unwrap_or_else(|| panic!("expected an https endpoint, got {endpoint:?}"));
    let (host, port) = authority
        .rsplit_once(':')
        .unwrap_or_else(|| panic!("the endpoint must carry a port, got {authority:?}"));
    let authority_pem = String::from_utf8(
        aws_smithy_types::base64::decode(
            active.body["cluster"]["certificateAuthority"]["data"]
                .as_str()
                .unwrap_or_default(),
        )
        .unwrap_or_else(|error| panic!("the published authority must be Base64: {error}")),
    )
    .unwrap_or_else(|error| panic!("the published authority must be text: {error}"));
    let published = Published {
        host: host.to_string(),
        port: port
            .parse()
            .unwrap_or_else(|error| panic!("{port:?} must be a port: {error}")),
        authority_pem,
        token: kubeconfig_token(&emulator, CLUSTER),
    };

    // THE CAPACITY its add-on's pods are placed on: instances the node group created in the
    // services that own them, read back as the cluster's own Ready nodes.
    let nodegroup = eks(
        &emulator,
        "POST",
        &format!("/clusters/{CLUSTER}/node-groups"),
        Some(&json!({
            "nodegroupName": NODEGROUP,
            "nodeRole": format!("arn:aws:iam::{}:role/eksNodeRole", engine::emulator_account_id()),
            "subnets": subnets,
            "scalingConfig": { "minSize": NODES, "maxSize": NODES, "desiredSize": NODES },
            "instanceTypes": ["t3.medium"],
            "amiType": "AL2023_x86_64_STANDARD",
        })),
    );
    assert_eq!(
        nodegroup.status, 200,
        "setup: the node group must be created, got {} with {}",
        nodegroup.status, nodegroup.text
    );
    read_until(
        "the node group to reach ACTIVE",
        || {
            eks(
                &emulator,
                "GET",
                &format!("/clusters/{CLUSTER}/node-groups/{NODEGROUP}"),
                None,
            )
        },
        |answer| answer.body["nodegroup"]["status"] == json!("ACTIVE"),
    );
    let (status, nodes) = k8s_until(
        &published,
        "the cluster's nodes",
        "/api/v1/nodes",
        |status, document| {
            status == 200
                && u64::try_from(ready_nodes(document)).unwrap_or_default()
                    >= u64::try_from(NODES).unwrap_or_default()
        },
    );
    assert_eq!(
        (status, u64::try_from(ready_nodes(&nodes)).unwrap_or_default()),
        (200, u64::try_from(NODES).unwrap_or_default()),
        "an ACTIVE node group of {NODES} must serve that many Ready nodes, got {nodes}"
    );

    // WHAT THE CATALOGUE OFFERS THIS CLUSTER, which is what an install may pin, and the
    // count the build it installs ships — both read off the emulator rather than written
    // here.
    let offered = eks(
        &emulator,
        "GET",
        &format!(
            "/addons/supported-versions?addonName={ADDON}&kubernetesVersion={kubernetes_version}"
        ),
        None,
    );
    assert_eq!(
        offered.status, 200,
        "DescribeAddonVersions must be served, got {} with {}",
        offered.status, offered.text
    );
    let builds: Vec<Value> = offered.body["addons"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|addon| addon["addonName"] == json!(ADDON))
        .flat_map(|addon| {
            addon["addonVersions"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .collect();
    let pinned = builds
        .iter()
        .find(|build| {
            build["compatibilities"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .any(|compatibility| compatibility["clusterVersion"] == json!(kubernetes_version))
        })
        .and_then(|build| build["addonVersion"].as_str())
        .unwrap_or_else(|| {
            panic!(
                "the catalogue must offer this cluster a build of {ADDON:?} declaring \
                 {kubernetes_version:?}, got {builds:?}"
            )
        })
        .to_string();
    let schema = eks(
        &emulator,
        "GET",
        &format!("/addons/configuration-schemas?addonName={ADDON}&addonVersion={pinned}"),
        None,
    );
    assert_eq!(
        schema.status, 200,
        "DescribeAddonConfiguration must be served, got {} with {}",
        schema.status, schema.text
    );
    let document: Value = schema.body["configurationSchema"]
        .as_str()
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or_else(|| {
            panic!(
                "the published document must be a JSON schema, got {}",
                schema.text
            )
        });
    let (replica_key, shipped) = shipped_replicas(&document);

    let rows = [
        Configured {
            case: "one past the shipped count, at a pinned build, back to the shipped one",
            installed_above_shipped: 1,
            reconfigured_above_shipped: 0,
            pins_a_build: true,
        },
        Configured {
            case: "the shipped count, at the catalogue's default build, moved up by several",
            installed_above_shipped: 0,
            reconfigured_above_shipped: 2,
            pins_a_build: false,
        },
    ];

    for row in rows {
        let case = row.case;
        let installed = shipped + row.installed_above_shipped;
        let reconfigured = shipped + row.reconfigured_above_shipped;

        // Nothing of this add-on is on the cluster yet, and the path ANSWERS.
        let (before, document) = k8s_until(
            &published,
            "the workload before the install",
            DEPLOYMENT_PATH,
            |status, _| status == 404,
        );
        assert_eq!(
            before, 404,
            "case {case:?}: an add-on that is not installed runs no workload, got {before} with \
             {document}"
        );

        let mut request = json!({
            "addonName": ADDON,
            "configurationValues": json!({ replica_key.as_str(): installed }).to_string(),
            // What a client asks for when the add-on's resources may already be in the
            // cluster.
            "resolveConflicts": "OVERWRITE",
        });
        if row.pins_a_build {
            request["addonVersion"] = json!(pinned);
        }
        let install = eks(
            &emulator,
            "POST",
            &format!("/clusters/{CLUSTER}/addons"),
            Some(&request),
        );
        assert_eq!(
            install.status, 200,
            "case {case:?}: expected 200 from CreateAddon, got {} with {}",
            install.status, install.text
        );

        // The control plane settles the install inside this session, and the cluster then
        // runs the count it was asked for and has converged to it.
        let settled = read_until(
            "the install to settle ACTIVE",
            || {
                eks(
                    &emulator,
                    "GET",
                    &format!("/clusters/{CLUSTER}/addons/{ADDON}"),
                    None,
                )
            },
            |answer| answer.body["addon"]["status"] == json!("ACTIVE"),
        );
        assert_eq!(
            settled.body["addon"]["configurationValues"],
            request["configurationValues"],
            "case {case:?}: the add-on must report the configuration it was installed with, \
             got {}",
            settled.text
        );
        let (status, workload) = k8s_until(
            &published,
            "the installed add-on's workload",
            DEPLOYMENT_PATH,
            |status, _| status == 200,
        );
        assert_eq!(
            (
                status,
                workload["spec"]["replicas"].as_u64(),
                workload["status"]["readyReplicas"].as_u64(),
                workload["status"]["availableReplicas"].as_u64(),
            ),
            (200, Some(installed), Some(installed), Some(installed)),
            "case {case:?}: a settled install runs the {installed} replicas it was configured \
             with, got {workload}"
        );

        // A change to the count MOVES the workload.
        let update = eks(
            &emulator,
            "POST",
            &format!("/clusters/{CLUSTER}/addons/{ADDON}/update"),
            Some(&json!({
                "configurationValues": json!({ replica_key.as_str(): reconfigured }).to_string(),
                "resolveConflicts": "OVERWRITE",
            })),
        );
        assert_eq!(
            update.status, 200,
            "case {case:?}: expected 200 from UpdateAddon, got {} with {}",
            update.status, update.text
        );
        read_until(
            "the reconfigured add-on to settle ACTIVE again",
            || {
                eks(
                    &emulator,
                    "GET",
                    &format!("/clusters/{CLUSTER}/addons/{ADDON}"),
                    None,
                )
            },
            |answer| answer.body["addon"]["status"] == json!("ACTIVE"),
        );
        let (status, moved) = k8s_until(
            &published,
            "the reconfigured add-on's workload",
            DEPLOYMENT_PATH,
            |status, document| {
                status == 200 && document["spec"]["replicas"].as_u64() == Some(reconfigured)
            },
        );
        assert_eq!(
            (
                status,
                moved["spec"]["replicas"].as_u64(),
                moved["status"]["readyReplicas"].as_u64(),
            ),
            (200, Some(reconfigured), Some(reconfigured)),
            "case {case:?}: the reconfigured count {reconfigured} must reach the workload, got \
             {moved}"
        );

        // And the removal takes the workload with it.
        let deleted = eks(
            &emulator,
            "DELETE",
            &format!("/clusters/{CLUSTER}/addons/{ADDON}?preserve=false"),
            None,
        );
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected 200 from DeleteAddon, got {} with {}",
            deleted.status, deleted.text
        );
        read_until(
            "the add-on to leave the cluster",
            || {
                eks(
                    &emulator,
                    "GET",
                    &format!("/clusters/{CLUSTER}/addons/{ADDON}"),
                    None,
                )
            },
            |answer| answer.status == 404,
        );
        let (gone, document) = k8s_until(
            &published,
            "the removed add-on's workload to leave the cluster",
            DEPLOYMENT_PATH,
            |status, _| status == 404,
        );
        assert_eq!(
            gone, 404,
            "case {case:?}: the removed add-on's workload must leave the cluster, got {gone} \
             with {document}"
        );

        // An add-on that is gone takes no update: the modelled refusal for a resource this
        // API does not hold.
        let refused = eks(
            &emulator,
            "POST",
            &format!("/clusters/{CLUSTER}/addons/{ADDON}/update"),
            Some(&json!({
                "configurationValues": json!({ replica_key.as_str(): shipped }).to_string(),
            })),
        );
        assert_eq!(
            (refused.status, refused.error_type.clone()),
            (404, Some("ResourceNotFoundException".to_string())),
            "case {case:?}: expected the modelled refusal of a removed add-on, got {} with {}",
            refused.status,
            refused.text
        );
    }
}
