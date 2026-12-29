// SPDX-License-Identifier: CC0-1.0

//! Resolving an `AppInstanceAdmin` grant is ONE decision in `DescribeAppInstanceAdmin`, end
//! to end over HTTP.
//!
//! The RULE pinned here: the read resolves the promotion its pair of ARNs names in the
//! family's shared app-instance admin directory, and every way that record can be missing —
//! an identity never promoted, one demoted again, or a pair naming an app instance this
//! service no longer holds, whose promotions the delete of that instance took with it — is
//! the SAME modelled refusal, resolved by that one lookup: the identical status, error
//! shape, `Code` and fixed sentence, whatever the store's own view of the app instance ARN
//! is.
//!
//! The table spans what the rule generalises over: how the grant came to be missing (never
//! recorded, recorded and dropped by a demotion, recorded and dropped by the delete of the
//! app instance that scoped it), the identity kind named (a stored `AppInstanceUser`, a
//! stored `AppInstanceBot`), and the store's classification of the app-instance ARN at the
//! time of the read (held, deleted and remembered as deleted, and deleted so long ago that
//! the store has forgotten the deletion and reads the ARN as one it never held). Every row
//! is compared against ONE baseline answer, and that baseline is pinned to the modelled 403
//! so the comparison cannot pass vacuously. A held grant is the control: it still reads 200,
//! so the refusal is a resolution rather than a blanket answer.

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkidentity_chimeidentityservice::state::MAX_DELETED_APP_INSTANCES;
use service_common::chime_app_instance_admins::AppInstanceAdminDirectory;

use crate::app_instance_bots::bot;
use crate::app_instance_lifecycle::{uri_encode, Emulator};

/// The one sentence this service's `ForbiddenException` carries, as AWS words it for a
/// request the caller may not make.
const FORBIDDEN_MESSAGE: &str = "You are not allowed to make this request.";

/// The wire error-shape name a restJson1 client resolves the failure from.
const ERROR_SHAPE_HEADER: &str = "x-amzn-errortype";

/// The identity kinds an app instance can promote, as `CreateAppInstanceAdmin` accepts them.
#[derive(Debug, Clone, Copy)]
enum IdentityKind {
    User,
    Bot,
}

/// How a row makes the grant it reads back missing.
#[derive(Debug, Clone, Copy)]
enum Route {
    /// The identity is never promoted at all.
    NeverPromoted,
    /// The identity is promoted and then demoted again.
    Demoted,
    /// The identity is promoted and the app instance that scoped the promotion is deleted,
    /// followed by `further_deletions` further app-instance deletions — enough of them and
    /// the store no longer remembers this deletion either.
    InstanceDeleted { further_deletions: usize },
}

/// One row of the one-answer table.
#[derive(Debug)]
struct Case {
    /// Doubles as the prefix of every name and token the row mints, so no two rows collide.
    label: &'static str,
    kind: IdentityKind,
    route: Route,
}

/// A response as a client sees it: the status, the error shape the header names, and the
/// whole body apart from the per-request id the framework mints for every answer.
type Answer = (u16, Option<String>, Value);

/// The member of an error body that carries the id of THAT request, which is new on every
/// answer and so is not part of what two answers have to agree on.
const REQUEST_ID: &str = "RequestId";

async fn promote(emulator: &Emulator, app_instance_arn: &str, admin_arn: &str) -> (u16, Value) {
    emulator
        .call(
            "POST",
            &format!("/app-instances/{}/admins", uri_encode(app_instance_arn)),
            Some(json!({ "AppInstanceAdminArn": admin_arn })),
        )
        .await
}

async fn demote(emulator: &Emulator, app_instance_arn: &str, admin_arn: &str) -> (u16, Value) {
    emulator
        .call(
            "DELETE",
            &format!(
                "/app-instances/{}/admins/{}",
                uri_encode(app_instance_arn),
                uri_encode(admin_arn)
            ),
            None,
        )
        .await
}

/// `DescribeAppInstanceAdmin`, with everything a client resolves the answer from.
async fn describe_admin(emulator: &Emulator, app_instance_arn: &str, admin_arn: &str) -> Answer {
    let (status, headers, body) = emulator
        .call_with_headers(
            "GET",
            &format!(
                "/app-instances/{}/admins/{}",
                uri_encode(app_instance_arn),
                uri_encode(admin_arn)
            ),
            None,
        )
        .await;
    let shape = headers
        .get(ERROR_SHAPE_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    (status, shape, without_request_id(body))
}

/// The body with its per-request id taken out, so two answers are compared on everything the
/// service decides and nothing the framework mints anew per request. A body that carries one
/// must carry a non-empty one.
fn without_request_id(mut body: Value) -> Value {
    if let Some(object) = body.as_object_mut() {
        if let Some(request_id) = object.remove(REQUEST_ID) {
            assert!(
                request_id.as_str().is_some_and(|id| !id.is_empty()),
                "an answer carrying a request id must carry a non-empty one, got \
                 {request_id:?}"
            );
        }
    }
    body
}

async fn delete_app_instance(emulator: &Emulator, app_instance_arn: &str) -> (u16, Value) {
    emulator
        .call(
            "DELETE",
            &format!("/app-instances/{}", uri_encode(app_instance_arn)),
            None,
        )
        .await
}

/// Mint a stored identity of `kind` under `app_instance_arn` and return its ARN.
async fn identity(
    emulator: &Emulator,
    app_instance_arn: &str,
    kind: IdentityKind,
    id: &str,
) -> String {
    match kind {
        IdentityKind::User => emulator.user(app_instance_arn, id, &format!("{id}-token")).await,
        IdentityKind::Bot => bot(emulator, app_instance_arn, &format!("{id}-token"), id).await,
    }
}

/// Whether the family's SHARED admin directory holds a promotion of `admin_arn` over
/// `app_instance_arn`, read from the engine this emulator was built on.
///
/// The record is what the read resolves, and no response of this service reports what the
/// directory holds for a pair it refuses, so the absence the one lookup answers on is only
/// visible here.
fn directory_holds(emulator: &Emulator, app_instance_arn: &str, admin_arn: &str) -> bool {
    let directory = emulator.engine().state::<AppInstanceAdminDirectory>();
    let directory = directory.lock();
    directory.administers(app_instance_arn, admin_arn)
}

/// How many promotions the shared directory holds in total, for the before/after comparison
/// that pins the read as a reporting operation.
fn recorded_promotions(emulator: &Emulator) -> usize {
    let directory = emulator.engine().state::<AppInstanceAdminDirectory>();
    let directory = directory.lock();
    directory.registered_admins()
}

/// Create and immediately delete `count` further app instances, which is how a test reaches
/// the state where the store's bounded memory of deletions no longer holds the deletion under
/// test.
async fn delete_further_app_instances(emulator: &Emulator, label: &str, count: usize) {
    for n in 0..count {
        let arn = emulator
            .app_instance(
                &format!("filler-{label}-{n}"),
                &format!("filler-token-{label}-{n}"),
            )
            .await;
        let (status, body) = delete_app_instance(emulator, &arn).await;
        assert_eq!(
            status, 204,
            "case {label:?}: deleting the {n}th further app instance must answer 204, got \
             {status} {body:?}"
        );
    }
}

/// The answer a read of a grant this service never recorded gets, every row is compared
/// against.
async fn baseline_answer() -> Answer {
    let emulator = Emulator::new();
    let instance = emulator
        .app_instance("one-answer-baseline", "one-answer-baseline-token")
        .await;
    let admin = identity(
        &emulator,
        &instance,
        IdentityKind::User,
        "one-answer-baseline-user",
    )
    .await;
    let answer = describe_admin(&emulator, &instance, &admin).await;
    assert_eq!(
        (
            answer.0,
            answer.2["Code"].as_str(),
            answer.2["Message"].as_str()
        ),
        (403, Some("Forbidden"), Some(FORBIDDEN_MESSAGE)),
        "the baseline answer must be the modelled forbidden refusal, got {answer:?}"
    );
    answer
}

#[tokio::test]
async fn every_missing_admin_grant_resolves_to_the_same_refusal() {
    let baseline = baseline_answer().await;

    let cases = [
        Case {
            label: "user-never-promoted",
            kind: IdentityKind::User,
            route: Route::NeverPromoted,
        },
        Case {
            label: "bot-never-promoted",
            kind: IdentityKind::Bot,
            route: Route::NeverPromoted,
        },
        Case {
            label: "user-demoted",
            kind: IdentityKind::User,
            route: Route::Demoted,
        },
        Case {
            label: "bot-demoted",
            kind: IdentityKind::Bot,
            route: Route::Demoted,
        },
        Case {
            label: "user-instance-deleted",
            kind: IdentityKind::User,
            route: Route::InstanceDeleted {
                further_deletions: 0,
            },
        },
        Case {
            label: "bot-instance-deleted",
            kind: IdentityKind::Bot,
            route: Route::InstanceDeleted {
                further_deletions: 0,
            },
        },
        Case {
            // The store's memory of deletions is bounded, so past this many further
            // deletions the deleted ARN reads as one this service never held — a different
            // classification of the same request, and still the same answer.
            label: "user-instance-deletion-forgotten",
            kind: IdentityKind::User,
            route: Route::InstanceDeleted {
                further_deletions: MAX_DELETED_APP_INSTANCES,
            },
        },
    ];

    for case in &cases {
        // One emulator per row: a row that deletes its app instance, or fills the store's
        // memory of deletions, must not carry that into the next.
        let emulator = Emulator::new();
        let instance = emulator
            .app_instance(case.label, &format!("{}-instance-token", case.label))
            .await;
        let admin = identity(
            &emulator,
            &instance,
            case.kind,
            &format!("{}-admin", case.label),
        )
        .await;

        match case.route {
            Route::NeverPromoted => {}
            Route::Demoted => {
                let (status, body) = promote(&emulator, &instance, &admin).await;
                assert_eq!(
                    status, 201,
                    "case {:?}: the setup promotion must answer 201, got {status} {body:?}",
                    case.label
                );
                let (status, body) = demote(&emulator, &instance, &admin).await;
                assert_eq!(
                    status, 204,
                    "case {:?}: the setup demotion must answer 204, got {status} {body:?}",
                    case.label
                );
            }
            Route::InstanceDeleted { further_deletions } => {
                let (status, body) = promote(&emulator, &instance, &admin).await;
                assert_eq!(
                    status, 201,
                    "case {:?}: the setup promotion must answer 201, got {status} {body:?}",
                    case.label
                );
                let (status, body) = delete_app_instance(&emulator, &instance).await;
                assert_eq!(
                    status, 204,
                    "case {:?}: DeleteAppInstance must answer 204, got {status} {body:?}",
                    case.label
                );
                delete_further_app_instances(&emulator, case.label, further_deletions).await;
            }
        }

        // The precondition the one lookup answers on: whichever route the row took, the
        // shared directory holds no record for this pair, so there is nothing a second
        // decision could tell apart.
        assert!(
            !directory_holds(&emulator, &instance, &admin),
            "case {:?}: expected no recorded promotion of {admin} over {instance}",
            case.label
        );

        let before = recorded_promotions(&emulator);
        let answer = describe_admin(&emulator, &instance, &admin).await;
        assert_eq!(
            answer, baseline,
            "case {:?}: expected the same refusal as the baseline {baseline:?}, got {answer:?}",
            case.label
        );
        // A reporting operation: the refused read changed nothing for the next caller, and
        // repeating it answers exactly the same.
        let after = recorded_promotions(&emulator);
        assert_eq!(
            after, before,
            "case {:?}: the refused read must record nothing, got {after} promotions where \
             there were {before}",
            case.label
        );
        let again = describe_admin(&emulator, &instance, &admin).await;
        assert_eq!(
            again, baseline,
            "case {:?}: the repeated read must answer the same refusal {baseline:?}, got \
             {again:?}",
            case.label
        );
    }
}

#[tokio::test]
async fn a_recorded_grant_is_still_served_by_that_one_lookup() {
    // The control for the table above: the same lookup that refuses every missing grant
    // serves the one the directory holds, for either identity kind — so the refusal is a
    // resolution of a record and not a blanket answer from this operation.
    let emulator = Emulator::new();
    let instance = emulator
        .app_instance("one-answer-control", "one-answer-control-token")
        .await;

    for kind in [IdentityKind::User, IdentityKind::Bot] {
        let label = format!("{kind:?}");
        let admin = identity(
            &emulator,
            &instance,
            kind,
            &format!("one-answer-control-{}", label.to_lowercase()),
        )
        .await;
        let (status, body) = promote(&emulator, &instance, &admin).await;
        assert_eq!(
            status, 201,
            "case {label:?}: promoting the administrator must answer 201, got {status} {body:?}"
        );
        assert!(
            directory_holds(&emulator, &instance, &admin),
            "case {label:?}: the promotion of {admin} must be recorded"
        );

        let (status, _shape, held) = describe_admin(&emulator, &instance, &admin).await;
        assert_eq!(
            (status, held["AppInstanceAdmin"]["Admin"]["Arn"].as_str()),
            (200, Some(admin.as_str())),
            "case {label:?}: the held grant must read 200 and report {admin}, got {status} \
             {held:?}"
        );
        assert_eq!(
            held["AppInstanceAdmin"]["AppInstanceArn"].as_str(),
            Some(instance.as_str()),
            "case {label:?}: the held grant must report the app instance it is scoped to, got \
             {held:?}"
        );
    }
}
