// SPDX-License-Identifier: CC0-1.0

//! WHICH invalidation a create announces when its `CallerReference` has been used before — in
//! the two conditions the replayed-create suite does not reach: after the clock has FINISHED
//! the batch the reference already names, and when the same reference is used under ANOTHER
//! parent.
//!
//! RULE: the URI a create announces is the created resource's OWN path — the parent whose
//! record holds it, then the identifier that same answer publishes for it — so a repeat is
//! announced at the invalidation the reference already names however far the clock has taken
//! it, and a reference reused under a different parent is a different invalidation announced
//! under that parent. A `CallerReference` identifies one invalidation of one resource ("if you
//! make a second invalidation request with the same value for `CallerReference`, and if the
//! rest of the request is the same, CloudFront … returns information about the invalidation
//! request that you previously created with the same `CallerReference`",
//! `smithy_query(query="doc",shape="InvalidationBatch",member="CallerReference")`), so it never
//! carries across the resource the batch was submitted against.
//!
//! Scope: the two surfaces that create an invalidation, driven through
//! [`crate::replayed_invalidation_create_announces_one_invalidation`]'s own harness — that
//! suite owns the repeat answered straight after the create, this one the repeat the clock has
//! moved on and the reference used twice over. The first create's header is
//! [`crate::create_location_header`]'s and [`crate::announced_location_identifier`]'s table.
//!
//! The rows differ along what the rule generalises over: which parent holds the invalidation
//! (a distribution and a distribution TENANT), how many objects the batch names, and — for the
//! reused reference — whether the two parents are of the same kind or of different kinds.
//!
//! Nothing here waits for a span of the host's clock: the finished state is polled for until it
//! arrives or a generous deadline passes.

use std::time::Instant;

use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{
    batch_xml, call, emulator, Answer, API_VERSION, HOST, POLL_INTERVAL, READY_DEADLINE,
};
use crate::replayed_invalidation_create_announces_one_invalidation::{
    published_id, surface, Parent, Surface,
};

/// The status a batch CloudFront has finished reports.
const COMPLETED: &str = "Completed";

/// The absolute URI `surface` announces for the invalidation `id`.
fn announced(surface: &Surface, id: &str) -> String {
    format!("https://{HOST}/{API_VERSION}/{}/{id}", surface.collection())
}

/// Look again until the invalidation `id` of `surface` reports itself [`COMPLETED`] — the
/// terminal state the clock owes a submitted batch — or [`READY_DEADLINE`] passes, which fails
/// the case. The CONDITION is what is waited for, never a span of the host's clock.
async fn awaited_completion(
    router: &MultiServiceRouter,
    case: &str,
    surface: &Surface,
    id: &str,
) -> Answer {
    let deadline = Instant::now() + READY_DEADLINE;
    loop {
        let read = surface.read(router, id).await;
        if read.root().text_at("Status") == Some(COMPLETED) {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: the invalidation {id} never reached {COMPLETED}, last answer {}",
            read.raw
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A create whose batch the clock has already FINISHED is still the same request again: the
/// repeat is answered about that invalidation and announces it at its own path, carrying the
/// status the record has reached rather than a second, fresh invalidation.
#[tokio::test]
async fn a_repeat_of_a_finished_batch_announces_that_invalidation() {
    let router = emulator();

    for (index, parent) in [Parent::Distribution, Parent::Tenant].into_iter().enumerate() {
        let slug = format!("settled-repeat-{index}");
        let surface = surface(&router, parent, &slug).await;
        let case = format!("{} / a finished batch", surface.label());
        let batch = batch_xml(&slug, &["/index.html", "/a/*"]);

        let created = surface.create(&router, &batch).await;
        assert_eq!(
            created.status, 201,
            "case {case}: expected HTTP 201 from the create, got {} with {}",
            created.status, created.raw
        );
        let id = published_id(&created, &case);
        let finished = awaited_completion(&router, &case, &surface, &id).await;
        assert_eq!(
            finished.root().text_at("Status"),
            Some(COMPLETED),
            "case {case}: expected the batch to have finished, got {:?}",
            finished.root().text_at("Status")
        );

        let repeated = surface.create(&router, &batch).await;
        assert_eq!(
            repeated.status, 201,
            "case {case}: expected HTTP 201 from the repeat, got {} with {}",
            repeated.status, repeated.raw
        );
        let repeated_id = published_id(&repeated, &case);
        assert_eq!(
            repeated_id, id,
            "case {case}: expected the repeat to report the invalidation already created \
             ({id:?}), got {repeated_id:?}"
        );
        assert_eq!(
            repeated.header("location"),
            announced(&surface, &id),
            "case {case}: expected the repeat to announce {:?}, got {:?}",
            announced(&surface, &id),
            repeated.header("location")
        );
        assert_eq!(
            repeated.root().text_at("Status"),
            Some(COMPLETED),
            "case {case}: expected the repeat to report the status the record has reached, got \
             {:?}",
            repeated.root().text_at("Status")
        );

        // Following what the repeat announced reaches that one finished invalidation.
        let followed = call(
            &router,
            "GET",
            &format!("/{API_VERSION}/{}/{id}", surface.collection()),
            None,
            None,
        )
        .await;
        assert_eq!(
            followed.status, 200,
            "case {case}: following the announced URI must reach the invalidation, got {} with {}",
            followed.status, followed.raw
        );
        assert_eq!(
            followed.root().text_at("Id"),
            Some(id.as_str()),
            "case {case}: expected the announced URI to reach {id:?}, got {:?}",
            followed.root().text_at("Id")
        );
    }
}

/// A `CallerReference` identifies one invalidation of ONE resource: the same reference carrying
/// the same batch against another parent creates that parent's own invalidation, announced
/// under that parent and by its own id — never the invalidation the reference names elsewhere.
#[tokio::test]
async fn one_caller_reference_under_two_parents_announces_two_invalidations() {
    let router = emulator();

    // Each row: the two parents the one reference is used under — of the same kind, and of
    // different kinds.
    let rows = [
        ("two distributions", Parent::Distribution, Parent::Distribution),
        ("a distribution and a tenant", Parent::Distribution, Parent::Tenant),
        ("two tenants", Parent::Tenant, Parent::Tenant),
    ];

    for (index, (shape, first, second)) in rows.into_iter().enumerate() {
        let case = format!("one reference under {shape}");
        let left = surface(&router, first, &format!("shared-reference-{index}-left")).await;
        let right = surface(&router, second, &format!("shared-reference-{index}-right")).await;
        // One reference, one batch, submitted against each parent in turn.
        let reference = format!("shared-reference-{index}");
        let batch = batch_xml(&reference, &["/index.html"]);

        let created = left.create(&router, &batch).await;
        assert_eq!(
            created.status, 201,
            "case {case}: expected HTTP 201 from the first create, got {} with {}",
            created.status, created.raw
        );
        let left_id = published_id(&created, &case);

        let crossed = right.create(&router, &batch).await;
        assert_eq!(
            crossed.status, 201,
            "case {case}: expected HTTP 201 from the create under the other parent, got {} with \
             {}",
            crossed.status, crossed.raw
        );
        let right_id = published_id(&crossed, &case);
        assert_ne!(
            right_id, left_id,
            "case {case}: expected the other parent's own invalidation, got the one \
             {left_id:?} the reference names under the first"
        );

        for (label, surface, id, answer) in [
            ("the first parent", &left, &left_id, &created),
            ("the other parent", &right, &right_id, &crossed),
        ] {
            assert_eq!(
                answer.header("location"),
                announced(surface, id),
                "case {case}: expected {label} to announce its own invalidation at {:?}, got {:?}",
                announced(surface, id),
                answer.header("location")
            );
            let followed = call(
                &router,
                "GET",
                &format!("/{API_VERSION}/{}/{id}", surface.collection()),
                None,
                None,
            )
            .await;
            assert_eq!(
                followed.status, 200,
                "case {case}: following {label}'s announced URI must reach its invalidation, got \
                 {} with {}",
                followed.status, followed.raw
            );
            assert_eq!(
                followed.root().text_at("Id"),
                Some(id.as_str()),
                "case {case}: expected {label}'s announced URI to reach {id:?}, got {:?}",
                followed.root().text_at("Id")
            );
        }

        // Neither invalidation lives under the other parent: the announced path is the
        // resource's own, so the id does not resolve beneath the parent that does not hold it.
        let foreign = left.read(&router, &right_id).await;
        assert_eq!(
            foreign.status, 404,
            "case {case}: expected the other parent's invalidation {right_id:?} to be absent \
             from the first, got {} with {}",
            foreign.status, foreign.raw
        );
    }
}
