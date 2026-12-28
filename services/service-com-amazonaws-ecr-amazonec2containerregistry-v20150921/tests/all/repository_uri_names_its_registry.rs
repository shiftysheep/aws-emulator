// SPDX-License-Identifier: CC0-1.0

//! What a client RECOVERS from `Repository$repositoryUri`: WHICH registry holds the repository.
//!
//! The rule under test: **the authority of every `repositoryUri` this service publishes is an
//! address this emulator ANSWERS the registry holding the repository at, and never a name in a
//! zone AWS serves its own endpoints in — so a consumer that splits the value on the first `/`
//! dials one registry of this emulator, and WHICH one is the registry that address serves, which
//! is the account and the Region the same response reports beside the value.**
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations", and the registry URL format the model states for such an
//! authority is `aws_account_id.dkr.ecr.region.amazonaws.com`
//! (`AuthorizationData$proxyEndpoint`). A client DIALS that authority, so what this emulator
//! publishes there is an address of the interface the core bound for that registry: a NAME —
//! AWS's own host, which resolves nowhere near this process or, worse, at genuine Amazon ECR,
//! and the same labels over the zone reserved for the loopback interface, which no resolver on
//! the machine a client outside this process runs on answers — reaches nothing for the client
//! that was handed it. Both names stay SERVED beside the address for a client that does resolve
//! them (`crate::repository_uri_is_dialable_out_of_this_process`,
//! `crate::published_repository_address_is_dialable`).
//!
//! What this suite adds to those siblings is the IDENTITY half: the registry holding the
//! repository is recovered from the published value by the reading this service states for it —
//! the registry an address SERVES, one socket per registry — and compared against the member the
//! SAME response reports it in (`Repository$registryId`, and the Region
//! `Repository$repositoryArn` names), so a value that took its account or its Region from
//! anywhere else fails these rows. One invariant closes it: a client holding nothing but such a
//! value dials that authority and is served the image the repository holds, so the identity half
//! is not bought at the price of the address half.
//!
//! The rows differ along what the rule generalises over: the Region — and so the partition —
//! whose registry holds the repository, the repository-name forms `RepositoryName`'s pattern
//! admits, the address this emulator is served at (a loopback literal, another port of it, an
//! IPv6 literal, the loopback name, and a name an operator serves the process under), and the
//! operation reporting the repository (the create, the read-back and the delete, which echoes
//! the repository it removed).
//!
//! ```text
//! smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```

use std::sync::Arc;

use serde_json::{json, Value};

use crate::wire::{
    at, dialled_repository_reference, emulator_served_at_with_engine, given_layer_in_region,
    ok_in_region, registry_connect_and_get, registry_region_served_at,
};

/// How many digits `Repository$registryId` carries, as its pattern `^[0-9]{12}$` states.
const ACCOUNT_ID_DIGITS: usize = 12;

/// The DNS suffixes AWS publishes its OWN endpoints under, spelled out here rather than imported
/// so that an authority this service announces slipping into one of them fails this suite.
///
/// Source: `service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES`, the tree's one
/// list of them.
const AWS_ENDPOINT_DNS_SUFFIXES: [&str; 4] =
    [".amazonaws.com", ".amazonaws.com.cn", ".api.aws", ".on.aws"];

/// The media type a Docker v2 manifest is pushed and served under.
const DOCKER_V2_MANIFEST: &str = "application/vnd.docker.distribution.manifest.v2+json";

/// The media type of the config blob a Docker v2 manifest references.
const DOCKER_CONFIG_MEDIA_TYPE: &str = "application/vnd.docker.container.image.v1+json";

/// The tag the round trip pushes its image under.
const TAG: &str = "v1";

/// The addresses the rows serve this emulator's own API at: what a value taking its zone or its
/// port from the serving endpoint follows, including a name of an operator's own and a port other
/// than the default.
const SERVED_BASES: [(&str, &str); 5] = [
    ("a loopback literal", "https://127.0.0.1:9297"),
    ("another port of the loopback interface", "https://127.0.0.1:34567"),
    ("an IPv6 literal", "https://[::1]:9443"),
    ("the loopback name with a port", "https://localhost:41181"),
    (
        "a name an operator serves the process under",
        "https://registry.emulator.test:8443",
    ),
];

/// The Regions the rows hold repositories in: one of four partitions, so a value that took the
/// Region from anywhere but the record shows up here. None is the Region this crate's harness
/// signs for by default.
const HOLDING_REGIONS: [&str; 4] = ["us-west-2", "ap-southeast-2", "us-gov-east-1", "cn-north-1"];

/// The repository names the rows span — the forms `RepositoryName`'s pattern admits: the shortest
/// it allows, a plain name, a namespaced one, and one carrying the separators the pattern allows.
const REPOSITORY_NAMES: [&str; 4] = ["ab", "app", "team/app", "a.b_c--d"];

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// The Region an ECR repository ARN names: its fourth colon-separated field,
/// `arn:<partition>:ecr:<region>:<account>:repository/<name>`.
fn arn_region(case: &str, arn: &str) -> String {
    arn.split(':')
        .nth(3)
        .filter(|region| !region.is_empty())
        .unwrap_or_else(|| panic!("case {case:?}: {arn:?} names no Region"))
        .to_string()
}

/// What a consumer recovers from one published value: the authority ahead of the first `/`, the
/// Region of the registry that authority SERVES, and the path the registry is asked for.
struct Recovered {
    authority: String,
    region: Option<String>,
    path: String,
}

/// Read `uri` the way a client that was handed it does: split it on the first `/`, dial what is
/// ahead of that `/` and ask it for the path — and read WHICH registry that address serves
/// through this service's own reading of the question (`state::registry_region_served_at`), one
/// socket per registry.
fn recovered(case: &str, engine: &Arc<engine::InMemoryEngine>, uri: &str) -> Recovered {
    let (authority, path) = dialled_repository_reference(case, uri);
    let region = registry_region_served_at(engine, &authority);
    Recovered {
        region,
        authority,
        path,
    }
}

/// Assert that the `Repository` at `pointer` publishes `name` at an address serving the registry
/// that same response reports, and answer what a consumer recovered from it.
fn assert_names_its_registry(
    case: &str,
    engine: &Arc<engine::InMemoryEngine>,
    body: &Value,
    pointer: &str,
    name: &str,
) -> Recovered {
    let uri = text(case, body, &format!("{pointer}/repositoryUri"));
    let reported_id = text(case, body, &format!("{pointer}/registryId"));
    let reported_region =
        arn_region(case, &text(case, body, &format!("{pointer}/repositoryArn")));
    let read = recovered(case, engine, &uri);

    assert_eq!(
        read.path, name,
        "case {case:?}: expected the path of {uri:?} to be the repository name {name:?}, got {:?}",
        read.path
    );
    // The identity a consumer recovers from the value is the identity the SAME response reports
    // beside it: the Region the repository's ARN names is the Region of the registry the
    // published address serves.
    assert_eq!(
        read.region.as_deref(),
        Some(reported_region.as_str()),
        "case {case:?}: expected the authority of {uri:?} to serve the registry of \
         {reported_region:?}, the Region the ARN beside it names, got {:?}",
        read.region
    );
    assert!(
        reported_id.len() == ACCOUNT_ID_DIGITS
            && reported_id.chars().all(|digit| digit.is_ascii_digit()),
        "case {case:?}: expected a {ACCOUNT_ID_DIGITS}-digit account id beside {uri:?}, got \
         {reported_id:?}"
    );
    // The authority is an address of the interface the core binds its listeners on — one a client
    // handed the value opens a connection to as it stands — and no name in a zone AWS serves its
    // own endpoints in, which would resolve at genuine Amazon ECR instead.
    let host = service_common::data_plane_addressing::host_only(&read.authority)
        .to_ascii_lowercase();
    assert!(
        service_common::data_plane_addressing::names_the_loopback_interface(&host),
        "case {case:?}: expected an address of the interface this emulator binds its listeners \
         on in {uri:?}, got the host {host:?}"
    );
    for suffix in AWS_ENDPOINT_DNS_SUFFIXES {
        assert!(
            !host.ends_with(suffix),
            "case {case:?}: a published authority must not sit in a zone AWS serves, got {uri:?}"
        );
    }
    read
}

/// RULE: every operation that reports a `Repository` publishes its `repositoryUri` at an
/// address serving the registry holding it — the socket this emulator answers that one
/// registry on — whatever Region holds the repository, whatever the
/// repository is named and whatever address this emulator is served at.
#[tokio::test]
async fn a_published_repository_uri_names_the_registry_holding_it() {
    for (served_case, served_base) in SERVED_BASES {
        let (router, engine) = emulator_served_at_with_engine(served_base);
        for region in HOLDING_REGIONS {
            for name in REPOSITORY_NAMES {
                let case = format!("{served_case}, {region}, repository {name}");

                let created = ok_in_region(
                    &router,
                    &case,
                    region,
                    "CreateRepository",
                    &json!({"repositoryName": name}),
                )
                .await;
                let published =
                    assert_names_its_registry(&case, &engine, &created, "/repository", name);
                assert_eq!(
                    published.region.as_deref(),
                    Some(region),
                    "case {case:?}: expected the authority to serve the registry of the Region the \
                     repository was created in, got {:?}",
                    published.authority
                );

                // The read-back publishes the very same value: a client that stored what the
                // create answered and one that discovered the repository later hold one address.
                let described = ok_in_region(
                    &router,
                    &case,
                    region,
                    "DescribeRepositories",
                    &json!({"repositoryNames": [name]}),
                )
                .await;
                let read =
                    assert_names_its_registry(&case, &engine, &described, "/repositories/0", name);
                assert_eq!(
                    read.authority, published.authority,
                    "case {case:?}: expected the read to publish the authority the create did, \
                     got {:?} after {:?}",
                    read.authority, published.authority
                );

                // ...and so does the delete, which echoes the repository it removed.
                let deleted = ok_in_region(
                    &router,
                    &case,
                    region,
                    "DeleteRepository",
                    &json!({"repositoryName": name}),
                )
                .await;
                let echoed =
                    assert_names_its_registry(&case, &engine, &deleted, "/repository", name);
                assert_eq!(
                    echoed.authority, published.authority,
                    "case {case:?}: expected the delete to echo the authority the create \
                     published, got {:?}",
                    echoed.authority
                );
            }
        }
    }
}

/// RULE: the identity half is not bought at the price of the address half — a client holding
/// nothing but a published URI opens a connection to the authority serving that registry and is
/// served the image that repository holds.
#[tokio::test]
async fn a_client_dials_the_authority_that_names_the_registry_and_is_served_its_image() {
    let case = "a pull through the published value";
    let region = "us-west-2";
    let name = "team/app";
    let (router, engine) = emulator_served_at_with_engine("https://127.0.0.1:9297");

    let created = ok_in_region(
        &router,
        case,
        region,
        "CreateRepository",
        &json!({"repositoryName": name}),
    )
    .await;
    let published = assert_names_its_registry(case, &engine, &created, "/repository", name);

    // One image, pushed the documented way, so the pull answers what the push stored.
    let config_bytes = format!("config of {name}").into_bytes();
    let config = given_layer_in_region(&router, case, region, name, &config_bytes).await;
    let manifest = json!({
        "schemaVersion": 2,
        "mediaType": DOCKER_V2_MANIFEST,
        "config": {
            "mediaType": DOCKER_CONFIG_MEDIA_TYPE,
            "digest": config,
            "size": config_bytes.len(),
        },
        // An image has to have at least one layer, and this one's is that same blob: a
        // manifest naming one blob as its configuration and as its only layer is what the
        // recorded probe images push.
        "layers": [{"digest": config, "size": config_bytes.len()}],
    })
    .to_string();
    ok_in_region(
        &router,
        case,
        region,
        "PutImage",
        &json!({
            "repositoryName": name,
            "imageManifest": manifest,
            "imageTag": TAG,
        }),
    )
    .await;

    let issued = ok_in_region(&router, case, region, "GetAuthorizationToken", &json!({})).await;
    let token = text(case, &issued, "/authorizationData/0/authorizationToken");
    let (status, served) = registry_connect_and_get(
        &engine,
        case,
        &published.authority,
        &format!("/v2/{}/manifests/{TAG}", published.path),
        &token,
        Some(DOCKER_V2_MANIFEST),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a pull at {:?} must reach the repository it names, got HTTP {status} with \
         {served:?}",
        published.authority
    );
    assert_eq!(
        served, manifest,
        "case {case:?}: expected the manifest the push stored, got {served:?}"
    );
}
