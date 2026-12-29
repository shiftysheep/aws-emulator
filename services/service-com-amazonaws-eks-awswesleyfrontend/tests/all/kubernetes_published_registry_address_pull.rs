// SPDX-License-Identifier: CC0-1.0

//! WHICH registry a pod's image reference names, for a reference written on an ADDRESS of this
//! emulator.
//!
//! The RULE under test: **a container runs an image, the kubelet of the node that took the pod
//! fetches that image before it creates the container, and the registry the reference's
//! AUTHORITY addresses is the one that answers the fetch.** `Repository$repositoryUri` is "The
//! URI for the repository. You can use this URI for container image push and pull operations",
//! and on this machine that value carries an address this emulator answers the repository's own
//! registry at — one address per registry, because an Amazon ECR registry is one account's in
//! ONE Region ("the Amazon Web Services account ID associated with the registry") — so a pod
//! reference composed on it is resolved in the registry THAT address serves, never in whichever
//! registry happens to share the cluster's own Region. A reference naming a registry that holds
//! the image is pulled (`Pulling`, then `Pulled`, with the manifest digest that registry
//! resolved on the container's `imageID`); one naming a registry that holds none is refused
//! (`Failed`, `Error: ErrImagePull`, and the container waiting on `ImagePullBackOff`).
//!
//! The rows differ along the registry the published value addresses: the one the image was
//! pushed into, and another Region's, which holds the same repository name and no image. Each
//! reference is composed the way a client composes one — on the value Amazon ECR itself
//! published for the repository — rather than on a host written here, which is what makes the
//! address the only thing that tells the rows apart. The same reading for a TASK's image is
//! pinned in the Amazon ECS crate
//! (`tests/all/published_registry_address_resolves_in_its_own_registry.rs`).
//!
//! The client is the raw, kubeconfig-built one `kubernetes_api.rs` dials with, and the node the
//! pods are scheduled onto is the one `kubernetes_cluster_resources.rs` registers on a node
//! group of the cluster — with Amazon ECR mounted beside this service on the one shared engine,
//! because the registry that answers the pull is that service's. Every wait is for a CONDITION,
//! re-read until it holds or a generous deadline passes; nothing here measures elapsed time.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_eks_awswesleyfrontend::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_authority::{create_cluster, REGION};
use crate::kubernetes_api::{dial, kubeconfig_of, poll_until_active, ApiAnswer, Kubeconfig};
use crate::kubernetes_cluster_resources::{active_nodegroup, instance, register_nodes};

/// How long a polled condition is given before the case fails, and how often it is looked at
/// again. Generous: the spans these cases wait out are the service's own pod-start and
/// image-pull spans.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The container every pod of this suite declares.
const CONTAINER: &str = "app";

/// Another Region's registry, which holds the same repository name and no image.
const OTHER_REGION: &str = "us-east-1";

/// The repository both Regions' registries hold, and the tag the image is pushed under.
const REPOSITORY: &str = "pods/app";
const IMAGE_TAG: &str = "1";

/// A Docker image manifest V2 schema 2 referencing no blob: what is under test is WHICH
/// registry answers the fetch, not which blobs an image is built from.
const MANIFEST: &str = concat!(
    r#"{"schemaVersion":2,"#,
    r#""mediaType":"application/vnd.docker.distribution.manifest.v2+json","#,
    r#""layers":[{"size":1}]}"#
);

/// An emulator carrying this service and Amazon ECR over ONE engine, as the assembled router
/// mounts them, with a cluster that has finished provisioning and a node group holding one
/// node — the kubelet that takes the pods below.
async fn cluster_with_registry(
    name: &str,
) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>, Kubeconfig) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_ecr_amazonec2containerregistry_v20150921::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    let created = create_cluster(&router, REGION, name).await;
    assert_eq!(
        created.status, 200,
        "cluster {name:?}: expected 200 from CreateCluster, got {created:?}"
    );
    let described = poll_until_active(&router, REGION, name).await;
    let config = kubeconfig_of(name, &described);
    (router, engine, config)
}

/// One `awsJson1_1` call to Amazon ECR signed for `region`, which must be answered.
async fn ecr_in(router: &MultiServiceRouter, region: &str, operation: &str, body: Value) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AmazonEC2ContainerRegistry_V20150921.{operation}"),
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEKSTEST/20260101/{region}\
                 /ecr/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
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
        serde_json::from_slice(&payload).unwrap_or(Value::Null)
    };
    assert_eq!(
        status, 200,
        "case {operation:?} in {region:?}: expected HTTP 200, got {status} with {parsed}"
    );
    parsed
}

/// The events the cluster recorded about `pod`, narrowed by the field the API server indexes an
/// event's object by.
async fn pod_events(config: &Kubeconfig, case: &str, pod: &str) -> Vec<Value> {
    let answered = dial(
        config,
        case,
        "GET",
        &format!("/api/v1/namespaces/default/events?fieldSelector=involvedObject.name%3D{pod}"),
        None,
    )
    .await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: the pod's events must be served, got {answered:?}"
    );
    answered.body["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The event of `pod` carrying `reason` whose message starts with `starts_with`, looked for
/// again until the clock-owed pull has been made; `None` once the deadline passes.
async fn event_until(
    config: &Kubeconfig,
    case: &str,
    pod: &str,
    reason: &str,
    starts_with: &str,
) -> Option<Value> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let found = pod_events(config, case, pod)
            .await
            .into_iter()
            .find(|event| {
                event["reason"] == json!(reason)
                    && event["message"]
                        .as_str()
                        .is_some_and(|message| message.starts_with(starts_with))
            });
        if found.is_some() {
            return found;
        }
        if Instant::now() >= deadline {
            return None;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The pod `pod`, read again until `holds` answers true; panics naming `case` when the deadline
/// passes first.
async fn pod_until(
    config: &Kubeconfig,
    case: &str,
    pod: &str,
    what: &str,
    holds: impl Fn(&ApiAnswer) -> bool,
) -> ApiAnswer {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = dial(
            config,
            case,
            "GET",
            &format!("/api/v1/namespaces/default/pods/{pod}"),
            None,
        )
        .await;
        if holds(&read) {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {what}; the last answer was {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

#[tokio::test]
async fn a_pod_reference_on_a_published_address_is_pulled_from_the_registry_that_address_serves() {
    let cluster = "published-address-cluster";
    let (router, engine, config) = cluster_with_registry(cluster).await;
    active_nodegroup(&router, cluster, "pullers").await;
    register_nodes(
        &engine,
        cluster,
        "pullers",
        std::slice::from_ref(&instance(
            "i-0ee5555eee5555ee5",
            "us-west-2a",
            "t3.medium",
            "10.0.5.55",
        )),
    );

    // One repository name in two Regions' registries, the image pushed into the cluster's own
    // Region alone: what tells the two references apart is the address each was published at.
    let mut rows: Vec<(&str, &str, String, bool)> = Vec::new();
    for (case, region, pod, pushed) in [
        (
            "the address of the registry holding the image",
            REGION,
            "address-held",
            true,
        ),
        (
            "the address of another Region's registry, which holds none",
            OTHER_REGION,
            "address-away",
            false,
        ),
    ] {
        let created = ecr_in(
            &router,
            region,
            "CreateRepository",
            json!({ "repositoryName": REPOSITORY }),
        )
        .await;
        let uri = created["repository"]["repositoryUri"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        // The value the registry published addresses the registry holding the image: its
        // authority is an address this emulator answers that registry at, so the reference under
        // test is the one Amazon ECR itself handed out.
        let authority = uri
            .split_once('/')
            .map(|(authority, _path)| authority.to_string())
            .unwrap_or_default();
        assert!(
            service_common::data_plane_addressing::names_the_loopback_interface(
                service_common::data_plane_addressing::host_only(&authority)
            ) && service_common::data_plane_addressing::addressed_port(Some(&authority)).is_some(),
            "case {case:?}: expected Amazon ECR to publish its registry over an address of this \
             emulator, got {uri:?}"
        );
        if pushed {
            ecr_in(
                &router,
                region,
                "PutImage",
                json!({
                    "repositoryName": REPOSITORY,
                    "imageManifest": MANIFEST,
                    "imageTag": IMAGE_TAG,
                }),
            )
            .await;
        }
        rows.push((case, pod, format!("{uri}:{IMAGE_TAG}"), pushed));
    }
    assert_ne!(
        rows[0].2, rows[1].2,
        "case \"the published addresses\": expected each Region's registry to publish its own \
         address, got {:?} for both",
        rows[0].2
    );

    for (case, pod, image, pushed) in &rows {
        let case = *case;
        let created = dial(
            &config,
            case,
            "POST",
            "/api/v1/namespaces/default/pods",
            Some(&json!({
                "metadata": { "name": pod },
                "spec": {
                    "restartPolicy": "Never",
                    "containers": [{
                        "name": CONTAINER,
                        "image": image,
                        "command": ["sh", "-c", "exit 0"],
                    }],
                },
            })),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: the pod must be created, got {created:?}"
        );

        if *pushed {
            // The registry the address serves holds the image, so the kubelet pulls it and
            // reports the manifest digest that registry resolved.
            let pulled = event_until(
                &config,
                case,
                pod,
                "Pulled",
                &format!("Successfully pulled image \"{image}\""),
            )
            .await;
            assert!(
                pulled.is_some(),
                "case {case:?}: expected the pull the registry served, got {:?}",
                pod_events(&config, case, pod).await
            );
            let read = pod_until(
                &config,
                case,
                pod,
                "the container to report the image it ran",
                |read| {
                    read.body["status"]["containerStatuses"][0]["imageID"]
                        .as_str()
                        .is_some_and(|image_id| image_id.contains("@sha256:"))
                },
            )
            .await;
            let held = read.body["status"]["containerStatuses"][0].clone();
            assert!(
                held["imageID"]
                    .as_str()
                    .is_some_and(|image_id| image_id.contains("@sha256:")),
                "case {case:?}: expected the digest that registry resolved, got {held}"
            );
        } else {
            // The registry THAT address serves holds no such image, so the pull is refused and
            // the container waits on it — the registry of the cluster's own Region, which does
            // hold the image, is not the registry this reference names.
            let failed = event_until(
                &config,
                case,
                pod,
                "Failed",
                &format!("Failed to pull image \"{image}\": "),
            )
            .await;
            assert!(
                failed.is_some(),
                "case {case:?}: expected the pull the registry refused, got {:?}",
                pod_events(&config, case, pod).await
            );
            let read = pod_until(
                &config,
                case,
                pod,
                "the container to wait on the pull that was refused",
                |read| {
                    read.body["status"]["containerStatuses"][0]["state"]["waiting"]["reason"]
                        == json!("ImagePullBackOff")
                },
            )
            .await;
            let held = read.body["status"]["containerStatuses"][0].clone();
            assert_eq!(
                held["imageID"],
                json!(""),
                "case {case:?}: no digest was resolved for it, got {held}"
            );
        }
    }
}
