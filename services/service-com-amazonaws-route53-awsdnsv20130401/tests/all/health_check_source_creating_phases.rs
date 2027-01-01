// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of ONE rule about how long a health check SOURCE stays in the creating
//! phases, and of what the delete refused while it is there leaves behind.
//!
//! THE RULE: "Route 53 creates a health check source asynchronously, and the initial
//! `HealthCheckSourceStatus` is `CREATE_PENDING`. Call `GetHealthCheckSource` until the status
//! is `CREATE_COMPLETED` before you create health checks that use the source"
//! (`CreateHealthCheckSource`) — so a source is created in order to be USED, and a session that
//! provisions SEVERAL of them waits out one creating span per source before any private health
//! check can name them. The span is therefore the short one every other lifecycle of this
//! service settles in, and what keeps the refusal keyed to the creating phases
//! ("the request also fails … if the status of the health check source is CREATE_PENDING or
//! CREATE_IN_PROGRESS. Wait until the status is CREATE_COMPLETED or CREATE_FAILED, and then try
//! again", `DeleteHealthCheckSource`) reaching the caller that asks for it is the refusal
//! itself: a delete the service refuses leaves the create running and HOLDS the source in the
//! creating phases past that attempt, so every attempt of a client retrying it reads the same
//! refusal, and the source settles once the caller stops asking.
//!
//! Two halves follow from that:
//!
//! 1. Every source of a session provisioning several, one after the other, reaches
//!    `CREATE_COMPLETED` and is one a private health check may be sent from.
//! 2. Every attempt of a client retrying a refused delete is answered with the same refusal,
//!    none of them schedules the delete, and an identical delete is served once the source has
//!    settled.
//!
//! The rows span what the rule generalises over: how many sources the session provisions and
//! how many attempts the retrying client makes. Nothing here waits for a span — every wait is
//! for the CONDITION, looked for until a generous deadline — and the spans themselves are
//! asserted against each other as the constants they are, so the assertion does not depend on
//! how fast the host runs.
//!
//! Every test drives the service through the real router, using the SAME harness the sibling
//! health-check-source suite uses, so what is asserted is the HTTP/restXml behaviour a Route 53
//! client sees.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::health_check_source::{
    CREATE_COMPLETED, CREATE_IN_PROGRESS, CREATE_PENDING, CREATE_HOLD_AFTER_A_REFUSED_DELETE,
    CLIENT_RETRY_WINDOW, DELETE_PENDING, SOURCE_CREATE_SPAN, SOURCE_DELETE_SPAN,
};

// The source harness — the account's VPC, the configurations a source is created with, the
// requests and the poll-until-condition loop — all come from the sibling suite, so no copy of
// any of them lives here.
use crate::health_check_sources::{
    create_health_check, create_source, source_id, source_status, wait_for_status, Subnet,
    CONFIGS, HELD_VPC, VPC_REGION,
};
use crate::hosted_zone_records::{call, router_holding_vpcs, Reply};

/// A router with just this service mounted, with the account holding the VPC every source
/// below is created in.
fn router() -> MultiServiceRouter {
    router_holding_vpcs(&[(HELD_VPC, VPC_REGION)])
}

/// The longest ONE client session may spend on the sources it provisions, uses and retires.
///
/// A bound this suite holds the service's own spans to rather than a span anything waits for:
/// a caller that stands a source up, names it in a private health check and takes it down again
/// does all of it inside one session, so the spans those steps wait out have to fit in one.
const SESSION_BUDGET_SECS: u64 = 60;

/// `DeleteHealthCheckSource` for one source.
async fn delete_source(router: &MultiServiceRouter, id: &str) -> Reply {
    call(
        router,
        "DELETE",
        &format!("/2013-04-01/healthchecksource/{id}"),
        "",
    )
    .await
}

/// Create one source of a session and hand back its id, asserting the create was accepted and
/// that the source starts in a creating status — the span is never zero, so a caller that reads
/// it straight back still sees the phase its create started.
async fn provision(
    router: &MultiServiceRouter,
    case: &str,
    reference: &str,
    subnets: &[Subnet],
) -> String {
    let created = create_source(router, reference, HELD_VPC, subnets, &[]).await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: expected 201 from CreateHealthCheckSource, got {} with body {}",
        created.status, created.body
    );
    let id = source_id(case, &created);
    let started = created
        .first("HealthCheckSourceStatus")
        .unwrap_or_default()
        .to_string();
    assert!(
        started == CREATE_PENDING || started == CREATE_IN_PROGRESS,
        "case {case:?}: an accepted create answers with the source being created, got \
         {started:?}; body {}",
        created.body
    );
    id
}

#[test]
fn the_spans_of_one_sources_lifecycle_fit_in_one_client_session() {
    // What bounds the creating span: a session provisions its sources ONE AT A TIME — each has
    // to be CREATE_COMPLETED before a health check may name it — and then takes them down
    // again, so the spans of every source it holds have to fit in that session together. The
    // rows span what the rule generalises over: how many sources the session provisions.
    for sources in 1..=4u32 {
        let case = format!("a session provisioning {sources} source(s)");
        let waited = SOURCE_CREATE_SPAN * sources + SOURCE_DELETE_SPAN * sources;
        assert!(
            waited.as_secs() <= SESSION_BUDGET_SECS,
            "case {case:?}: its sources take {waited:?} to settle and to go, which does not fit \
             in the {SESSION_BUDGET_SECS}s one client session has"
        );
    }

    // And what keeps the delete refusal reaching a retrying caller is the HOLD rather than a
    // long create: it outlasts the whole window such a client spends on those retries, so no
    // attempt of one falls outside it.
    assert!(
        CREATE_HOLD_AFTER_A_REFUSED_DELETE >= CLIENT_RETRY_WINDOW,
        "the hold a refused delete puts on a creating source is \
         {CREATE_HOLD_AFTER_A_REFUSED_DELETE:?}, which does not cover the {CLIENT_RETRY_WINDOW:?} \
         a client spends retrying the refusal it carries"
    );
}

#[tokio::test]
async fn every_source_a_session_provisions_in_turn_becomes_one_a_private_check_can_use() {
    // The rule's first half, end to end: a session that stands up several sources, waiting for
    // each before it asks for the next, has every one of them reach `CREATE_COMPLETED` and
    // reports each as a source a private health check may be sent from — "you can't use the
    // source in a health check until its status is CREATE_COMPLETED"
    // (`HealthCheckSource$HealthCheckSourceStatus`). The rows are the source configurations the
    // sibling suite pins, one source per configuration, provisioned one after the other.
    let router = router();
    let mut provisioned = Vec::new();

    for (index, row) in CONFIGS.iter().enumerate() {
        let case = format!("source {} of the session", index + 1);
        let id = provision(&router, &case, &format!("in-turn-{index}"), row.subnets).await;
        // Waited for the CONDITION the documentation names, before the next source is asked
        // for — which is what makes the session's wait one creating span per source.
        wait_for_status(&router, &case, &id, CREATE_COMPLETED).await;
        provisioned.push((case, id));
    }
    assert_eq!(
        provisioned.len(),
        CONFIGS.len(),
        "every configuration of the table must have provisioned its source, got {provisioned:?}"
    );

    for (case, id) in &provisioned {
        // Still completed once the session has moved on: a read is a report, so waiting for
        // another source moved none of the sources before it.
        let status = source_status(&router, case, id).await;
        assert_eq!(
            status, CREATE_COMPLETED,
            "case {case:?}: a source the session already waited out stays {CREATE_COMPLETED}, \
             got {status}"
        );
        // And the service agrees that it is usable, which is what the session provisioned it
        // for.
        let check = create_health_check(
            &router,
            &format!("check-for-{id}"),
            Some("PRIVATE"),
            Some(id),
        )
        .await;
        assert_eq!(
            check.status, 201,
            "case {case:?}: a private health check must be servable from a {CREATE_COMPLETED} \
             source, got {} with body {}",
            check.status, check.body
        );
    }
}

#[tokio::test]
async fn every_attempt_of_a_client_retrying_a_refused_delete_reads_the_same_refusal() {
    // The rule's second half: the refusal keyed to the creating phases is one an AWS SDK client
    // retries by itself, so it has to survive every attempt that client makes — the last one,
    // whose answer the caller is given, included. A refused delete leaves the create running and
    // holds the source in the creating phases, so each attempt is answered the same way and none
    // of them schedules the delete; once the caller stops asking the source settles and the very
    // same delete is served. The rows span how many attempts the client makes before it raises
    // the refusal: a default AWS SDK makes three in its standard retry mode and five in its
    // legacy one.
    let rows = [3usize, 5];
    for attempts in rows {
        let case = format!("a client of {attempts} attempts");
        // One source per row, in its own store, so no row reads what another left.
        let router = router();
        let id = provision(&router, &case, "retried-delete", CONFIGS[0].subnets).await;

        for attempt in 1..=attempts {
            let refusal = delete_source(&router, &id).await;
            assert_eq!(
                (refusal.status, refusal.error_code()),
                (400, "PriorRequestNotComplete"),
                "case {case:?}: attempt {attempt} of the delete must be refused while the source \
                 is still being created, got {} {:?}; body {}",
                refusal.status,
                refusal.error_code(),
                refusal.body
            );
            let message = refusal.first("Error/Message").unwrap_or("").to_string();
            assert!(
                message.contains(&id)
                    && (message.ends_with(&format!("in status {CREATE_PENDING}."))
                        || message.ends_with(&format!("in status {CREATE_IN_PROGRESS}."))),
                "case {case:?}: attempt {attempt} must name the source and the creating status \
                 it is in, got {message:?}"
            );
            // The refused delete scheduled nothing: the source is still being created, not
            // being deleted.
            let status = source_status(&router, &case, &id).await;
            assert!(
                status == CREATE_PENDING || status == CREATE_IN_PROGRESS,
                "case {case:?}: after attempt {attempt} the create must still be running, got \
                 status {status}"
            );
        }

        // Once the caller has been given the refusal and stops asking, the source settles on
        // its own and the identical delete is served — which is what the refusal told the caller
        // to wait for. Waited out for the LAST row only, the refusals above being what the
        // other rows are there for.
        if attempts != *rows.last().expect("the table holds a row") {
            continue;
        }
        wait_for_status(&router, &case, &id, CREATE_COMPLETED).await;
        let accepted = delete_source(&router, &id).await;
        assert_eq!(
            accepted.status, 200,
            "case {case:?}: the delete must be served once the source is {CREATE_COMPLETED}, got \
             {} with body {}",
            accepted.status, accepted.body
        );
        assert_eq!(
            accepted.first("HealthCheckSourceStatus"),
            Some(DELETE_PENDING),
            "case {case:?}: an accepted delete answers {DELETE_PENDING}, got {:?}; body {}",
            accepted.first("HealthCheckSourceStatus"),
            accepted.body
        );
    }
}
