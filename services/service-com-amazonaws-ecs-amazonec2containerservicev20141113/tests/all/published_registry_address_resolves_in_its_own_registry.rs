// SPDX-License-Identifier: CC0-1.0

//! WHICH registry an image reference written on an ADDRESS of this emulator names, driven end
//! to end over the shared wire harness in [`crate::ecs_wire`].
//!
//! The rule under test:
//!
//! > A container's image reference names the registry its authority addresses, and the pull is
//! > served by THAT registry. `Repository$repositoryUri` is "The URI for the repository. You
//! > can use this URI for container image push and pull operations", and on this machine that
//! > value carries an address this emulator answers the repository's own registry at — one
//! > address per registry, because an Amazon ECR registry is one account's in ONE Region — so a
//! > reference composed on it resolves in the registry that address serves and never in
//! > whichever registry happens to share the task's own Region. A task whose reference names a
//! > registry holding the image runs; one naming a registry that holds none stops with
//! > `Task$stopCode` `TaskFailedToStart` and a `CannotPullContainerError` `stoppedReason`.
//!
//! (The value Amazon ECR publishes is that registry's own documented host
//! `<registryId>.dkr.ecr.<region>.<zone>` over the zone and port of the socket serving it, since
//! the zone AWS serves its own registries in resolves nowhere near the machine this emulator runs
//! on.)
//!
//! The rows differ along the registry the published value addresses — the one the image was
//! pushed into, and another Region's, which holds the same repository name and no image — and
//! each reference is composed the way a client composes one: on the value Amazon ECR itself
//! published for the repository, never on a host written here. The table over what a pull
//! through cache rule serves such a reference is [`crate::cached_image_upstream_releases`],
//! whose harness this suite shares.

use serde_json::json;

use crate::cached_image_upstream_releases::{
    cluster, ecr_in, execution_role, run, stopped, Launched, Outcome, Row, CANNOT_PULL,
    ESSENTIAL_CONTAINER_EXITED, OTHER_REGION, TASK_FAILED_TO_START,
};
use crate::ecs_wire::{emulator_with_ecr_and_iam, string, SIGNED_REGION};

#[tokio::test]
async fn a_reference_on_a_published_address_resolves_in_the_registry_that_address_serves() {
    let router = emulator_with_ecr_and_iam();
    cluster(&router).await;
    let role = execution_role(&router).await;
    let manifest = json!({
        "schemaVersion": 2,
        "mediaType": "application/vnd.docker.distribution.manifest.v2+json",
        "layers": [{"size": 1}],
    })
    .to_string();

    // One repository name in two Regions' registries, the image pushed into one of them: what
    // tells the two references apart is the address each was published at.
    let mut rows: Vec<Row> = Vec::new();
    for (case, region, family, pushed) in [
        (
            "the address of the registry holding the image",
            SIGNED_REGION,
            "addressheld",
            true,
        ),
        (
            "the address of another Region's registry, which holds none",
            OTHER_REGION,
            "addressaway",
            false,
        ),
    ] {
        let created = ecr_in(
            &router,
            region,
            "CreateRepository",
            json!({ "repositoryName": "app" }),
        )
        .await;
        let uri = string(&created["repository"], "repositoryUri", case);
        // The value the registry published addresses the registry holding the image: its
        // authority is an address this emulator answers that registry at, so the reference under
        // test is the one Amazon ECR itself handed out.
        let authority = uri
            .split_once('/')
            .map(|(authority, _path)| authority.to_string())
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected <authority>/<repository>, got {uri:?}")
            });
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
                    "repositoryName": "app",
                    "imageManifest": manifest,
                    "imageTag": "1",
                }),
            )
            .await;
        }
        rows.push(Row {
            case,
            family,
            image: format!("{uri}:1"),
            expected: match pushed {
                true => Outcome::Ran,
                false => Outcome::FailedToStart,
            },
        });
    }
    // The two published addresses are the two registries' own, so the references really do
    // address different registries.
    assert_ne!(
        rows[0].image, rows[1].image,
        "case \"the published addresses\": expected each Region's registry to publish its own \
         address, got {:?} for both",
        rows[0].image
    );

    // Both tasks are launched before either is read back, so the spans the clock owes them run
    // together rather than one after another.
    let mut launched: Vec<Launched> = Vec::new();
    for row in &rows {
        let task_arn = run(&router, row.family, &row.image, &role, row.case).await;
        launched.push(Launched {
            case: row.case,
            image: row.image.clone(),
            task_arn,
            expected: row.expected,
        });
    }
    for Launched {
        case,
        image,
        task_arn,
        expected,
    } in &launched
    {
        let case = *case;
        let task = stopped(&router, task_arn, case).await;
        let stop_code = string(&task, "stopCode", case);
        let wanted = match expected {
            Outcome::Ran => ESSENTIAL_CONTAINER_EXITED,
            Outcome::FailedToStart => TASK_FAILED_TO_START,
        };
        assert_eq!(
            stop_code, wanted,
            "case {case:?}: expected the task running {image} to stop with {wanted}, got {task}"
        );
        if *expected == Outcome::FailedToStart {
            let reason = string(&task, "stoppedReason", case);
            assert!(
                reason.contains(CANNOT_PULL) && reason.contains(image.as_str()),
                "case {case:?}: expected the stoppedReason to report {CANNOT_PULL} for {image}, \
                 got {reason:?}"
            );
        }
    }
}
