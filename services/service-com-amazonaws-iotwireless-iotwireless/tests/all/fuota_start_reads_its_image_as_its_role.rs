// SPDX-License-Identifier: CC0-1.0

//! `StartFuotaTask` takes the task's own firmware image AS the task's own role, so a start
//! is accepted only where that image can be READ under that role.
//!
//! The rule under test: **starting a FUOTA task is the service fetching the image the task
//! names (`FirmwareUpdateImage`, "The S3 URI points to a firmware update image that is to be
//! used with a FUOTA task") as the role it names (`FirmwareUpdateRole`, "The firmware update
//! role that is to be used with a FUOTA task"), so the start is accepted (204) only where the
//! object store HOLDS that object and the permissions in force on that role allow Amazon S3's
//! own read of it. A start whose image cannot be read that way is refused 400
//! `ValidationException` with the sentence naming the bucket, the key and the role, and
//! leaves the task unscheduled — `GetFuotaTask` still reports `Pending` and no
//! `LoRaWAN.StartTime` — while an accepted start moves the task to `FuotaSession_Waiting`
//! with `LoRaWAN.StartTime` at the instant the request asked for.**
//!
//! The question spans three services over ONE engine exactly as `core/router/src/lib.rs`
//! mounts them — this service for the task and its start, Amazon S3 for the bucket and the
//! image object, and IAM for the role whose documents decide the read — so this crate's own
//! test target mounts those two beside it, through the harness its sibling
//! [`crate::fuota_image_location_decides_the_start`] holds, rather than driving the whole
//! assembled router.
//!
//! The rows differ along what the rule generalises over and what that sibling holds fixed:
//! WHY the image can or cannot be read under the role (the read allowed on that one object,
//! allowed over every object of its bucket, allowed on another object, allowed on another
//! bucket's objects, denied outright, stated nowhere at all) and whether the object store
//! holds the object at all. Nothing here asserts how fast the host ran: every start time is
//! far from any bound and no case waits.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::fuota_image_location_decides_the_start::{
    assert_scheduled, assert_unscheduled, date_time_in, emulator, error_code, given_bucket,
    given_object, given_role, given_task, identity_statement, object_arn, role_arn, start_task,
    unreadable_message, READ_ACTION, START_LEAD,
};

/// The bucket every row's image lives in.
const BUCKET: &str = "iotwireless-fuota-images";

/// Another bucket, so a row can scope its role's read to a bucket that is not the image's.
const OTHER_BUCKET: &str = "iotwireless-fuota-images-elsewhere";

/// The key every row's image is written at.
const IMAGE_KEY: &str = "images/update.bin";

/// Another key of the same bucket, so a row can scope its role's read to an object that is
/// not the image.
const OTHER_KEY: &str = "images/other.bin";

/// The key a row's task points at that NOTHING was ever written to.
const ABSENT_KEY: &str = "images/never-written.bin";

/// What a row's role says about reading the image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Grant {
    /// The read, on the image object itself — the least-privilege grant that covers it.
    TheImageObject,
    /// The read, on every object of the image's own bucket.
    EveryObjectOfTheBucket,
    /// The read, on another object of that same bucket.
    AnotherObjectOfTheBucket,
    /// The read, on another bucket's objects altogether.
    AnotherBucketsObjects,
    /// The read allowed over everything and DENIED on the image: an explicit no.
    DeniedOnTheImage,
    /// Nothing at all: a role created for the task and never given a policy.
    Nothing,
}

/// What `StartFuotaTask` must answer for a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The start is accepted and the task is scheduled.
    Scheduled,
    /// The start is refused and the task is left as it was.
    Refused,
}

/// One row: a FUOTA task, the image it points at and the role it is fetched as.
struct Row {
    case: &'static str,
    /// The infix of this row's resource names, so no two rows collide.
    key: &'static str,
    /// The key under [`BUCKET`] this row's task points at.
    image_key: &'static str,
    grant: Grant,
    outcome: Outcome,
}

impl Row {
    /// The role this row's task is fetched as.
    fn role_name(&self) -> String {
        format!("{}-fuota-role", self.key)
    }

    /// The `s3://` location this row's task names its image by.
    fn image(&self) -> String {
        format!("s3://{BUCKET}/{}", self.image_key)
    }

    /// The statements this row's role carries, and `None` for the role that carries none.
    fn statements(&self) -> Option<Value> {
        match self.grant {
            Grant::TheImageObject => Some(identity_statement(
                "Allow",
                &object_arn(BUCKET, self.image_key),
            )),
            Grant::EveryObjectOfTheBucket => {
                Some(identity_statement("Allow", &object_arn(BUCKET, "*")))
            }
            Grant::AnotherObjectOfTheBucket => {
                Some(identity_statement("Allow", &object_arn(BUCKET, OTHER_KEY)))
            }
            Grant::AnotherBucketsObjects => Some(identity_statement(
                "Allow",
                &object_arn(OTHER_BUCKET, "*"),
            )),
            // Everything allowed and the image itself denied: the one row whose role needs two
            // statements, so it is the one row the shared single-statement helper cannot build.
            Grant::DeniedOnTheImage => Some(json!([
                {
                    "Effect": "Allow",
                    "Action": READ_ACTION,
                    "Resource": object_arn(BUCKET, "*"),
                },
                {
                    "Effect": "Deny",
                    "Action": READ_ACTION,
                    "Resource": object_arn(BUCKET, self.image_key),
                },
            ])),
            Grant::Nothing => None,
        }
    }
}

/// The rows under test. Several must be scheduled and several refused, so neither answer can
/// be had by a service that accepts every start or refuses every one.
const ROWS: &[Row] = &[
    Row {
        case: "a role allowed the read of the task's own image",
        key: "allowed-object",
        image_key: IMAGE_KEY,
        grant: Grant::TheImageObject,
        outcome: Outcome::Scheduled,
    },
    Row {
        case: "a role allowed the read of every object of the image's bucket",
        key: "allowed-bucket",
        image_key: IMAGE_KEY,
        grant: Grant::EveryObjectOfTheBucket,
        outcome: Outcome::Scheduled,
    },
    Row {
        case: "a role carrying no policy at all",
        key: "unstated",
        image_key: IMAGE_KEY,
        grant: Grant::Nothing,
        outcome: Outcome::Refused,
    },
    Row {
        case: "a role whose read is scoped to another object of the bucket",
        key: "other-object",
        image_key: IMAGE_KEY,
        grant: Grant::AnotherObjectOfTheBucket,
        outcome: Outcome::Refused,
    },
    Row {
        case: "a role whose read is scoped to another bucket's objects",
        key: "other-bucket",
        image_key: IMAGE_KEY,
        grant: Grant::AnotherBucketsObjects,
        outcome: Outcome::Refused,
    },
    Row {
        case: "a role denied the read of the image it allows everything else of",
        key: "denied",
        image_key: IMAGE_KEY,
        grant: Grant::DeniedOnTheImage,
        outcome: Outcome::Refused,
    },
    Row {
        case: "an image the object store holds nothing at, read by a role allowed everything",
        key: "absent-object",
        image_key: ABSENT_KEY,
        grant: Grant::EveryObjectOfTheBucket,
        outcome: Outcome::Refused,
    },
];

/// The bucket and the objects every row reads against: the image, another object of the same
/// bucket, and the same key in another bucket — while [`ABSENT_KEY`] is written nowhere.
async fn given_the_image_store(router: &MultiServiceRouter) {
    given_bucket(router, BUCKET).await;
    given_object(router, BUCKET, IMAGE_KEY).await;
    given_object(router, BUCKET, OTHER_KEY).await;
    given_bucket(router, OTHER_BUCKET).await;
    given_object(router, OTHER_BUCKET, IMAGE_KEY).await;
}

#[tokio::test]
async fn a_fuota_start_is_accepted_only_where_its_role_can_read_its_image() {
    let router = emulator();
    given_the_image_store(&router).await;

    // Far from any bound the service holds a start time to, so no row is deciding anything
    // about the clock.
    let requested = date_time_in(START_LEAD);

    for row in ROWS {
        let role = row.role_name();
        given_role(&router, row.case, &role, row.statements()).await;
        let role_arn = role_arn(&role);
        let id = given_task(
            &router,
            row.case,
            &format!("{}-task", row.key),
            &row.image(),
            &role_arn,
        )
        .await;

        let (status, body) = start_task(&router, &id, &requested).await;

        match row.outcome {
            Outcome::Scheduled => {
                assert_eq!(
                    status, 204,
                    "case {:?}: expected the start to be accepted, got {status} {body}",
                    row.case
                );
                assert_scheduled(&router, row.case, &id, &requested).await;
            }
            Outcome::Refused => {
                assert_eq!(
                    status, 400,
                    "case {:?}: expected the start to be refused, got {status} {body}",
                    row.case
                );
                assert_eq!(
                    error_code(&body),
                    "ValidationException",
                    "case {:?}: expected a ValidationException, got {body}",
                    row.case
                );
                let expected = unreadable_message(BUCKET, row.image_key, &role_arn);
                assert_eq!(
                    body["Message"],
                    json!(expected),
                    "case {:?}: expected {expected:?}, got {:?}",
                    row.case,
                    body["Message"]
                );
                assert_unscheduled(&router, row.case, &id).await;
            }
        }
    }
}

#[tokio::test]
async fn a_second_start_of_a_readable_task_conflicts_with_the_one_already_set() {
    let router = emulator();
    given_bucket(&router, BUCKET).await;
    given_object(&router, BUCKET, IMAGE_KEY).await;

    let case = "a task started twice";
    let role = "restarted-fuota-role";
    given_role(
        &router,
        case,
        role,
        Some(identity_statement("Allow", &object_arn(BUCKET, "*"))),
    )
    .await;
    let role_arn = role_arn(role);
    let id = given_task(
        &router,
        case,
        "restarted-task",
        &format!("s3://{BUCKET}/{IMAGE_KEY}"),
        &role_arn,
    )
    .await;

    let first = date_time_in(START_LEAD);
    let (status, body) = start_task(&router, &id, &first).await;
    assert_eq!(
        status, 204,
        "case {case:?}: the first start must be accepted, got {status} {body}"
    );

    // The image is still readable, so what the second start answers is the task's own state: a
    // start time is already set, which is the modelled conflict rather than the image refusal.
    let second = date_time_in(START_LEAD * 2);
    let (status, body) = start_task(&router, &id, &second).await;
    assert_eq!(
        status, 409,
        "case {case:?}: a second start must conflict, got {status} {body}"
    );
    assert_eq!(
        error_code(&body),
        "ConflictException",
        "case {case:?}: a second start must be a ConflictException, got {body}"
    );
    assert_eq!(
        body["Message"],
        json!(format!(
            "Can not complete step because startTime is already set for resource type \
             FuotaTask, resource Id {id}"
        )),
        "case {case:?}: a second start must name the resource already started, got {:?}",
        body["Message"]
    );
    assert_scheduled(&router, case, &id, &first).await;
}
