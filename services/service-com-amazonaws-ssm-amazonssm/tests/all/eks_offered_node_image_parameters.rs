// SPDX-License-Identifier: CC0-1.0

//! The EKS-optimized node-image public parameter of every cluster version Amazon EKS offers —
//! the name a managed node group, a launch template or a node-group module resolves its AMI by.
//!
//! RULE under test: AWS publishes the recommended EKS-optimized node image of a Kubernetes minor
//! as a public parameter of the
//! `/aws/service/eks/optimized-ami/<minor>/amazon-linux-2023/<architecture>/<accelerator
//! variant>/recommended` hierarchy for every minor Amazon EKS OFFERS a cluster at — the default
//! version its own version catalogue marks among them — so a read of such a name answers a
//! published `String`/`text` parameter whose value is the id of an AMI Amazon EC2 itself
//! describes, while a minor that service never offered is answered among `InvalidParameters` by
//! a batch read and refused `ParameterNotFound` when it is asked for on its own. A version one
//! service calls its default and the other publishes nothing for leaves every node-provisioning
//! flow that resolves a node AMI by name with no image to launch.
//!
//! The catalogue, the read of it and the images it names belong to three services, so all three
//! are mounted on ONE engine the way the assembled router mounts them: Amazon EKS publishes
//! which versions are offered (`DescribeClusterVersions`), Parameter Store resolves a published
//! name against the catalogue AWS publishes, and Amazon EC2 owns the images that catalogue names
//! — the state Parameter Store projects the published values from. The population of the
//! published namespace alone is pinned crate-locally by the Amazon EC2 crate
//! (`src/state/published_eks_node_images.rs`), and the shape of a published node-image read by
//! `node_image_parameter_namespaces.rs` beside this suite; what is read here is the AGREEMENT
//! between the two services.
//!
//! The rows differ along what the rule generalises over: every Kubernetes minor the catalogue
//! offers (read from it, so no row names a recorded version string), both architectures a node
//! group runs, each accelerator variant a build carries drivers for, and — for the refusal half
//! — minors below, inside and above the published range. Each call goes over the wire a client
//! uses: `POST /` with `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body for
//! Parameter Store, a restJson1 `GET /cluster-versions` for Amazon EKS, and an `ec2Query` form
//! POST for Amazon EC2. Nothing reaches into a state struct.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, error_code, REGION};
use crate::public_parameter_catalog::{
    describe_image, element, emulator_with_engine, is_ami_id, PUBLISHED_DATA_TYPE, PUBLISHED_TYPE,
};

/// The namespace Amazon EKS publishes its recommended node images in (Amazon EKS User Guide,
/// "Retrieve recommended Amazon Linux AMI IDs").
const EKS_OPTIMIZED_NAMESPACE: &str = "/aws/service/eks/optimized-ami";

/// The first version of a parameter, which is the lowest a read can report
/// (`Parameter$Version`).
const FIRST_VERSION: i64 = 1;

/// How many names one batch read may ask for, from the modelled bound on the list it carries
/// (`smithy_query(query="shape", shape="ParameterNameList")`: length 1..10).
const MAX_NAMES_PER_BATCH: usize = 10;

/// A runaway guard on the paged walk of the version catalogue — not a size it is expected to
/// have: the published Kubernetes release calendar is a few dozen rows, so this stops a read
/// that hands out a token forever without bounding the catalogue itself.
const RUNAWAY_PAGING: usize = 100;

/// Kubernetes minors Amazon EKS never offered a cluster at, so nothing is published for them:
/// one below the range Kubernetes itself has released minors in, one inside that range but older
/// than any Amazon EKS serves, and one above.
const UNOFFERED_MINORS: &[&str] = &["1.0", "1.21", "9.99"];

/// The `(architecture, accelerator variant)` grid a node group chooses from — the standard and
/// NVIDIA builds of both architectures, and the AWS Neuron build, whose instances are 64-bit x86
/// hosts.
///
/// SOURCE: the paths the recommended node images are published under, as the Amazon EKS User
/// Guide section above spells them. The same grid is what the publishing service's own catalogue
/// enumerates (the Amazon EC2 crate's `state::published_eks_node_images`, which generates one
/// hierarchy per row of it and pins its own population crate-locally), restated here as the
/// independent expectation this suite reads the published namespace against.
const NODE_IMAGE_GRID: &[(&str, &str)] = &[
    ("x86_64", "standard"),
    ("arm64", "standard"),
    ("x86_64", "nvidia"),
    ("arm64", "nvidia"),
    ("x86_64", "neuron"),
];

/// The public parameter the recommended node image of `minor` is published under, for the
/// `variant` build on `architecture`.
fn node_image_parameter(minor: &str, architecture: &str, variant: &str) -> String {
    format!(
        "{EKS_OPTIMIZED_NAMESPACE}/{minor}/amazon-linux-2023/{architecture}/{variant}/\
         recommended/image_id"
    )
}

/// Parameter Store, Amazon EC2 and Amazon EKS over ONE shared engine: the pair every suite of
/// the published catalog mounts ([`emulator_with_engine`]) plus the service that publishes WHICH
/// cluster versions are offered, which this suite reads its rows from.
fn emulator() -> MultiServiceRouter {
    let (mut router, engine) = emulator_with_engine();
    router.register_service(
        service_com_amazonaws_eks_awswesleyfrontend::EmulatedService::new(engine),
    );
    router
}

/// One Amazon EKS read on its restJson1 wire, as its status and JSON body.
async fn eks_get(router: &MultiServiceRouter, uri: &str) -> (u16, Value) {
    let host = format!("eks.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("https://{host}{uri}"))
        .header("host", &host)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20240101/{REGION}/eks/aws4_request, \
                 SignedHeaders=host;x-amz-date, Signature=0000"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("a well-formed restJson1 request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

/// The cluster versions Amazon EKS OFFERS, as `(Kubernetes minor, whether it is the default)` —
/// the listing a caller reads unasked, walked to its last page.
async fn offered_cluster_versions(router: &MultiServiceRouter) -> Vec<(String, bool)> {
    let mut offered: Vec<(String, bool)> = Vec::new();
    let mut token: Option<String> = None;
    for _page in 0..RUNAWAY_PAGING {
        let uri = match &token {
            Some(cursor) => format!("/cluster-versions?nextToken={cursor}"),
            None => "/cluster-versions".to_string(),
        };
        let (status, body) = eks_get(router, &uri).await;
        assert_eq!(
            status, 200,
            "setup: DescribeClusterVersions must be served, got {status} with {body}"
        );
        let rows = body["clusterVersions"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| panic!("setup: expected a clusterVersions list, got {body}"));
        for row in &rows {
            let version = row["clusterVersion"]
                .as_str()
                .unwrap_or_else(|| panic!("setup: expected a clusterVersion string, got {row}"))
                .to_string();
            offered.push((version, row["defaultVersion"].as_bool().unwrap_or(false)));
        }
        token = body["nextToken"].as_str().map(str::to_string);
        if token.is_none() {
            break;
        }
    }
    assert!(
        token.is_none(),
        "setup: the version catalogue must end, got a token after {RUNAWAY_PAGING} pages"
    );
    assert!(
        !offered.is_empty(),
        "setup: Amazon EKS must offer at least one cluster version, got none"
    );
    offered
}

/// The version the catalogue marks as the default — the one a cluster created without a version
/// lands on, and so the minor whose node image every such cluster resolves.
fn default_version(offered: &[(String, bool)]) -> String {
    let defaults: Vec<&str> = offered
        .iter()
        .filter(|(_version, is_default)| *is_default)
        .map(|(version, _is_default)| version.as_str())
        .collect();
    assert_eq!(
        defaults.len(),
        1,
        "setup: exactly one offered version is the default, got {defaults:?}"
    );
    defaults[0].to_string()
}

/// Read `names` through one `GetParameters`, answered as `(the parameters, the names it could
/// not resolve)`.
async fn published_batch(
    router: &MultiServiceRouter,
    case: &str,
    names: &[String],
) -> (Vec<Value>, BTreeSet<String>) {
    let (status, body) = call(router, "GetParameters", &json!({ "Names": names })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetParameters, got {status} with {body}"
    );
    let parameters = body["Parameters"].as_array().cloned().unwrap_or_default();
    let invalid: BTreeSet<String> = body["InvalidParameters"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|name| name.as_str().map(str::to_string))
        .collect();
    (parameters, invalid)
}

/// Assert that `parameter` is the published node image `name` names: the members a published
/// read reports, and an id Amazon EC2 describes with the architecture the path itself names.
async fn assert_published_node_image(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    architecture: &str,
    parameter: &Value,
) {
    assert_eq!(
        parameter["Name"].as_str(),
        Some(name),
        "case {case:?}: expected the read to echo the requested name, got {parameter}"
    );
    assert_eq!(
        parameter["Type"].as_str(),
        Some(PUBLISHED_TYPE),
        "case {case:?}: expected Type {PUBLISHED_TYPE}, got {parameter}"
    );
    assert_eq!(
        parameter["DataType"].as_str(),
        Some(PUBLISHED_DATA_TYPE),
        "case {case:?}: expected DataType {PUBLISHED_DATA_TYPE}, got {parameter}"
    );
    let version = parameter["Version"].as_i64().unwrap_or_default();
    assert!(
        version >= FIRST_VERSION,
        "case {case:?}: expected a version of at least {FIRST_VERSION}, got {version}"
    );
    assert_eq!(
        parameter["ARN"].as_str(),
        Some(format!("arn:aws:ssm:{REGION}::parameter{name}").as_str()),
        "case {case:?}: expected the ARN of a parameter no account owns, got {parameter}"
    );

    let image_id = parameter["Value"].as_str().unwrap_or_default().to_string();
    assert!(
        is_ami_id(&image_id),
        "case {case:?}: expected an AMI id, got {image_id:?}"
    );
    let (status, body) = describe_image(router, &image_id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeImages for {image_id}, got {status} with \
         {body}"
    );
    assert_eq!(
        element(&body, "imageId"),
        Some(image_id.clone()),
        "case {case:?}: expected DescribeImages to report {image_id}, got {body}"
    );
    assert_eq!(
        element(&body, "architecture").as_deref(),
        Some(architecture),
        "case {case:?}: expected an {architecture} image, got {body}"
    );
}

/// RULE: every cluster version Amazon EKS offers resolves its recommended node image through
/// Parameter Store, and the whole grid of the DEFAULT version does — so a node group of any
/// offered version, and of any architecture and accelerator variant of the default one, has an
/// AMI to launch.
#[tokio::test]
async fn every_offered_cluster_version_resolves_its_node_image_parameter() {
    let router = emulator();
    let offered = offered_cluster_versions(&router).await;
    let default = default_version(&offered);

    // One case per offered version, read through the standard x86 build every node group can
    // ask for, plus the whole grid of the default version.
    let mut cases: Vec<(String, String, String)> = offered
        .iter()
        .map(|(version, _is_default)| {
            (version.clone(), "x86_64".to_string(), "standard".to_string())
        })
        .collect();
    for (architecture, variant) in NODE_IMAGE_GRID {
        cases.push((
            default.clone(),
            (*architecture).to_string(),
            (*variant).to_string(),
        ));
    }

    // One read per batch of the size the model allows, so a catalogue offering more versions
    // than one call may name is still read through the batch operation.
    let names: Vec<String> = cases
        .iter()
        .map(|(minor, architecture, variant)| node_image_parameter(minor, architecture, variant))
        .collect::<BTreeSet<String>>()
        .into_iter()
        .collect();
    let mut parameters: Vec<Value> = Vec::new();
    let mut invalid: BTreeSet<String> = BTreeSet::new();
    for batch in names.chunks(MAX_NAMES_PER_BATCH) {
        let (answered, unresolved) =
            published_batch(&router, "every offered version", batch).await;
        parameters.extend(answered);
        invalid.extend(unresolved);
    }
    assert!(
        invalid.is_empty(),
        "case \"every offered version\": expected every offered version's node image to resolve, \
         got {invalid:?} unresolved"
    );

    for (minor, architecture, variant) in &cases {
        let name = node_image_parameter(minor, architecture, variant);
        let case = format!("Kubernetes {minor} / {architecture} / {variant}");
        let parameter = parameters
            .iter()
            .find(|parameter| parameter["Name"].as_str() == Some(name.as_str()))
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected {name} among the parameters, got {parameters:?}")
            })
            .clone();
        assert_published_node_image(&router, &case, &name, architecture, &parameter).await;
    }
}

/// RULE: a Kubernetes minor Amazon EKS never offered has no node image published for it, so a
/// batch read answers that name among `InvalidParameters` while the offered name beside it is
/// answered in full, and a read of it on its own is the ordinary miss — `ParameterNotFound`, the
/// error code alone.
#[tokio::test]
async fn a_version_eks_never_offered_resolves_no_node_image() {
    let router = emulator();
    let offered = offered_cluster_versions(&router).await;
    let default = default_version(&offered);
    let offered_versions: BTreeSet<String> = offered
        .iter()
        .map(|(version, _is_default)| version.clone())
        .collect();

    for unoffered in UNOFFERED_MINORS.iter().copied() {
        assert!(
            !offered_versions.contains(unoffered),
            "setup: {unoffered} must be a version Amazon EKS does not offer, got \
             {offered_versions:?}"
        );
        let absent = node_image_parameter(unoffered, "x86_64", "standard");
        let present = node_image_parameter(&default, "x86_64", "standard");
        let case = format!("Kubernetes {unoffered} beside the default {default}");
        let (parameters, invalid) =
            published_batch(&router, &case, &[absent.clone(), present.clone()]).await;
        assert_eq!(
            invalid,
            BTreeSet::from([absent.clone()]),
            "case {case:?}: expected only the unoffered name among InvalidParameters, got \
             {invalid:?}"
        );
        let reported: Vec<&str> = parameters
            .iter()
            .filter_map(|parameter| parameter["Name"].as_str())
            .collect();
        assert_eq!(
            reported,
            vec![present.as_str()],
            "case {case:?}: expected the default version's entry alone, got {reported:?}"
        );
        assert_published_node_image(&router, &case, &present, "x86_64", &parameters[0]).await;

        let (status, response) = call(&router, "GetParameter", &json!({ "Name": absent })).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 from GetParameter for {absent}, got {status} with \
             {response}"
        );
        assert_eq!(
            error_code(&response),
            "ParameterNotFound",
            "case {case:?}: expected ParameterNotFound, got {response}"
        );
        assert!(
            response.get("message").and_then(Value::as_str).is_none(),
            "case {case:?}: ParameterNotFound carries the code alone, got {response}"
        );
    }
}
