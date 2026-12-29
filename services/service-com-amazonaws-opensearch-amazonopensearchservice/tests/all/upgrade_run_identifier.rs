// SPDX-License-Identifier: CC0-1.0

//! The identifier `UpgradeDomain` hands back for the run it records.
//!
//! RULE: `UpgradeDomainResponse$UpgradeId` is "the unique identifier of the domain upgrade"
//! (`smithy_query(query="operation",operation="UpgradeDomain")`), targeting `String` with no
//! pattern and no length, so what the service owes a caller is not a layout but an IDENTITY:
//! the service mints one identifier per run it records, hands that identifier back, every
//! later statement it makes about that run names the same identifier, and no two runs share
//! one. A caller that stores the identifier can therefore use it to tell one run of a domain
//! from another and to recognise the run the service names back to it.
//!
//! The cases span the runs the rule generalises over: an upgrade, a repeated call against
//! the run still being performed (which the service refuses by NAMING that run), an
//! eligibility check — which "does not actually perform the upgrade", so a repeat of it
//! reports the identifier of the run the domain already holds rather than minting a second —
//! and runs of two different domains, which never share an identifier.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client sees.
//! The harness comes from [`super::domain_lifecycle`] and the `UpgradeDomain` call from
//! [`super::upgrade_history`]; this suite adds no second copy of either.

use ::std::time::Duration;

use ::service_com_amazonaws_opensearch_amazonopensearchservice::state::UPGRADE_STATUS_IN_PROGRESS;

use super::domain_lifecycle::{error_code, hold_work, poll_until, string_member, Answer, Emulator};
use super::upgrade_history::{settled_domain, upgrade};
use super::upgrade_status::status;

/// Far enough out that no run a case starts can fall due while the case reads it, so an
/// assertion about a run still being performed never races the clock.
const HELD: Duration = Duration::from_secs(600);

/// The engine version every domain below is created on, and the targets the runs name —
/// each one `GetCompatibleVersions` offers for that version.
const SOURCE: &str = "OpenSearch_1.3";
const FIRST_TARGET: &str = "OpenSearch_2.3";
const SECOND_TARGET: &str = "OpenSearch_2.5";

/// The `UpgradeId` of an accepted `UpgradeDomain`, asserted to be an identifier at all.
fn minted_identifier(answer: &Answer, case: &str) -> String {
    assert_eq!(
        answer.status, 200,
        "case {case}: expected HTTP 200 from UpgradeDomain, got {} with {:?}",
        answer.status, answer.body
    );
    let identifier = string_member(&answer.body, "UpgradeId", case);
    assert!(
        !identifier.trim().is_empty(),
        "case {case}: expected the run's own identifier, got {identifier:?}"
    );
    identifier
}

/// Look again until the run `name` is performing has fallen due, so the call a case takes
/// next records a run of its own rather than being refused as a second run of one still
/// being performed. Polls the CONDITION — the step status the service reports — rather than
/// waiting a fixed stretch of time.
async fn run_settled(emulator: &Emulator, name: &str, case: &str) {
    poll_until(case, || async {
        let answer = status(emulator, name).await;
        answer.status == 200
            && answer.body["StepStatus"].as_str() != Some(UPGRADE_STATUS_IN_PROGRESS)
    })
    .await;
}

/// RULE: the identifier an accepted `UpgradeDomain` answers with addresses the run the
/// service recorded — the refusal of a second call against that run, which exists precisely
/// because the first one does, names the identifier the first call handed back.
#[tokio::test]
async fn the_identifier_an_upgrade_answers_with_names_the_run_the_service_records() {
    let emulator = Emulator::new();
    let name = "upgrade-identity";
    settled_domain(&emulator, name, SOURCE).await;

    let started = upgrade(&emulator, name, FIRST_TARGET, false).await;
    let identifier = minted_identifier(&started, "the upgrade started");

    // Hold the run in flight, so the next call lands while the domain is still performing
    // it — the state in which the service refuses a second run rather than starting one.
    hold_work(&emulator, name, HELD);
    let repeated = upgrade(&emulator, name, SECOND_TARGET, false).await;
    assert_eq!(
        (repeated.status, error_code(&repeated).as_str()),
        (409, "ResourceAlreadyExistsException"),
        "case a second upgrade while the first is being performed: expected the refusal that \
         names the run already being performed, got {} with {:?}",
        repeated.status,
        repeated.body
    );
    let message = repeated.body["message"].as_str().unwrap_or_default();
    assert!(
        message.contains(&identifier),
        "case a second upgrade while the first is being performed: expected the refusal to \
         name the run {identifier:?}, got {message:?}"
    );
}

/// RULE, the other half: one identifier per run recorded. A repeated eligibility check
/// records nothing new, so it reports the identifier the domain already holds; an upgrade and
/// a run on another domain each record a run of their own, so each has an identifier of its
/// own and no two of them share one.
#[tokio::test]
async fn every_recorded_run_has_an_identifier_of_its_own() {
    let emulator = Emulator::new();
    let one = "upgrade-identity-one";
    let other = "upgrade-identity-other";
    settled_domain(&emulator, one, SOURCE).await;
    settled_domain(&emulator, other, SOURCE).await;

    let checked = upgrade(&emulator, one, FIRST_TARGET, true).await;
    let check_identifier = minted_identifier(&checked, "the eligibility check");
    run_settled(&emulator, one, "the eligibility check falling due").await;
    let rechecked = upgrade(&emulator, one, SECOND_TARGET, true).await;
    assert_eq!(
        minted_identifier(&rechecked, "the repeated eligibility check"),
        check_identifier,
        "case the repeated eligibility check: expected the identifier of the check the domain \
         already holds, got {:?}",
        rechecked.body
    );

    // A check performs nothing, so the domain is free to take the upgrade itself on; that
    // upgrade is a run of its own, as is the one the other domain records.
    run_settled(&emulator, one, "the repeated check falling due").await;
    let upgraded = upgrade(&emulator, one, FIRST_TARGET, false).await;
    let upgrade_identifier = minted_identifier(&upgraded, "the upgrade");
    let elsewhere = upgrade(&emulator, other, FIRST_TARGET, false).await;
    let elsewhere_identifier = minted_identifier(&elsewhere, "the other domain's upgrade");

    for (case, left, right) in [
        (
            "the upgrade against the check it followed",
            &upgrade_identifier,
            &check_identifier,
        ),
        (
            "the other domain's upgrade against this domain's",
            &elsewhere_identifier,
            &upgrade_identifier,
        ),
        (
            "the other domain's upgrade against this domain's check",
            &elsewhere_identifier,
            &check_identifier,
        ),
    ] {
        assert_ne!(
            left, right,
            "case {case}: expected each recorded run to have an identifier of its own, got \
             {left:?} twice"
        );
    }
}
