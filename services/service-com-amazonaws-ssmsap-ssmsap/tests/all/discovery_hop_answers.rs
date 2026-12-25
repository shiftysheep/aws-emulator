// SPDX-License-Identifier: CC0-1.0

//! What the hop into the owner of an instance lets a discovery conclude, over the REAL hop.
//!
//! RULE under test: the discovery a registration runs on an Amazon EC2 instance is reported
//! as carried out only where EC2 itself answers for that instance and reports it RUNNING —
//! a document reaches an instance through the agent running on it. Every other answer EC2
//! gives about the instance (a state that is not `running`, or a refusal of the id,
//! whichever class it belongs to) is its answer that no document reached the instance, so
//! the discovery could not be carried out and the refusal this service relays explains it.
//! Only a hop that reached no service able to answer for an instance leaves the discovery
//! UNJUDGED: nothing was observed about the instance, so this service neither reports a
//! discovery result it did not get nor words a refusal nobody gave it.
//!
//! The three answers are what `RegisterApplication` and `StartApplicationRefresh` settle as
//! (the suites `tests/all/registration_outcome.rs` and `tests/all/refresh_discovery.rs`
//! drive those outcomes over the wire); this suite pins the ANSWERS themselves, across the
//! very hop a handler makes — the AWS SDK over the in-process callback — which is the only
//! place the unanswered hop can be told from the other two.
//!
//! The rows span what the rule generalises over: whether an owner of instances is mounted
//! beside this service at all, the state that owner reports an instance in, both lengths the
//! modelled instance-id form admits, an id that owner does not read as an instance id,
//! how many instances one discovery is handed and which of them the owner answers for.

use service_com_amazonaws_ssmsap_ssmsap::state::discovery::{run_document, DocumentRun};

use crate::application_lifecycle::{Emulator, REGION};
use crate::ec2_instance_shutdown::{await_instance_states, Emulator as WithEc2};
use crate::registration_outcome::{discovery_refusal, without_request_id};

/// A long-form id EC2 holds no instance for: it issues `i-` and 17 hexadecimal digits of a
/// counter that starts at one, so nothing in this emulator is launched under an all-`f`
/// counter value, while the id satisfies the modelled `InstanceId` form.
const UNHELD_LONG: &str = "i-0ffffffffffffffff";

/// The same, in the SHORT form the modelled `InstanceId` also admits
/// (`smithy_query(query="shape", shape="InstanceId")`: `^i-[\w\d]{8}$|^i-[\w\d]{17}$`).
const UNHELD_SHORT: &str = "i-ffffffff";

/// An id inside that modelled form which EC2 does not read as an instance id at all, so its
/// owner resolves it to no instance either.
const UNREADABLE: &str = "i-0zzzzzzzzzzzzzzzz";

/// How the assertions name an answer.
fn described(answer: &DocumentRun) -> &'static str {
    match answer {
        DocumentRun::Ran => "a discovery that can be carried out",
        DocumentRun::NotRun(_) => "a discovery no document could be run for",
        DocumentRun::Unanswered => "a hop nobody answered",
    }
}

/// Assert that `answer` refuses the discovery with the sentence this service relays for
/// `instance_id`, which is what a failed registration explains itself with.
fn assert_refused(case: &str, answer: DocumentRun, instance_id: &str) {
    let relayed = answer.refusal().unwrap_or_else(|| {
        panic!("case {case:?}: expected the relayed refusal, got no refusal at all")
    });
    assert_eq!(
        without_request_id(case, &relayed),
        discovery_refusal(instance_id),
        "case {case:?}: expected the refusal to be about {instance_id}, got {relayed:?}"
    );
}

/// Assert that `answer` is a discovery that can be carried out.
fn assert_ran(case: &str, answer: &DocumentRun) {
    assert_eq!(
        answer,
        &DocumentRun::Ran,
        "case {case:?}: expected a discovery that can be carried out, got {}",
        described(answer)
    );
}

/// RULE: with no owner of the instances mounted beside this service, the hop reaches
/// nothing able to answer for one — so whatever the ids it was handed, the discovery is left
/// unjudged and no refusal is worded.
#[tokio::test]
async fn a_hop_no_service_answers_judges_the_discovery_neither_way() {
    let emulator = Emulator::new();
    let ctx = emulator.context();
    let rows: &[(&str, &[&str])] = &[
        ("one long-form id", &[UNHELD_LONG]),
        ("one short-form id", &[UNHELD_SHORT]),
        ("an id EC2 would not read as one", &[UNREADABLE]),
        (
            "several instances, none of them answered for",
            &[UNHELD_LONG, UNHELD_SHORT],
        ),
    ];

    for (case, instances) in rows {
        let instances: Vec<String> = instances.iter().map(|id| (*id).to_string()).collect();
        let answer = run_document(&ctx, REGION, &instances).await;
        assert_eq!(
            answer,
            DocumentRun::Unanswered,
            "case {case:?}: expected a hop nobody answered, got {}",
            described(&answer)
        );
        assert_eq!(
            answer.refusal(),
            None,
            "case {case:?}: a hop nobody answered words no refusal"
        );
    }
}

/// RULE: with the owner of the instances mounted beside this service, its answer decides —
/// an instance it reports running is one the discovery can be carried out on, and an id it
/// resolves to no instance of the account, in either form the model admits or in none of
/// them, is a discovery that could not be carried out.
#[tokio::test]
async fn the_owners_answer_about_the_instance_decides_the_discovery() {
    let emulator = WithEc2::new();
    let launched = emulator.launch_running(1).await[0].clone();
    let ctx = emulator.sap_context();

    // An instance EC2 holds and reports running: the one answer a document can be carried
    // to an instance on.
    let held = vec![launched.clone()];
    assert_ran(
        "an instance its owner reports running",
        &run_document(&ctx, REGION, &held).await,
    );

    // Ids that owner resolves to no instance at all, whatever its reason for refusing them.
    for (case, instance_id) in [
        ("a long-form id EC2 holds no instance for", UNHELD_LONG),
        ("a short-form id EC2 holds no instance for", UNHELD_SHORT),
        ("an id EC2 does not read as an instance id", UNREADABLE),
    ] {
        let instances = vec![instance_id.to_string()];
        let answer = run_document(&ctx, REGION, &instances).await;
        assert_refused(case, answer, instance_id);
    }

    // A discovery is carried out on every instance it was handed or on none: the walk is
    // refused for the FIRST instance no document could be run on, whichever position it is
    // in.
    let case = "an instance EC2 holds beside one it does not";
    let instances = vec![launched.clone(), UNHELD_LONG.to_string()];
    assert_refused(case, run_document(&ctx, REGION, &instances).await, UNHELD_LONG);
    let case = "an id EC2 holds nothing for ahead of one it does";
    let instances = vec![UNREADABLE.to_string(), launched.clone()];
    assert_refused(case, run_document(&ctx, REGION, &instances).await, UNREADABLE);
}

/// RULE: the state EC2 reports the instance in is what decides, so the same instance the
/// discovery could be carried out on stops being one once its owner reports it stopped —
/// and is one again once that owner reports it running.
#[tokio::test]
async fn an_instance_is_only_one_a_document_reaches_while_ec2_reports_it_running() {
    let emulator = WithEc2::new();
    let launched = emulator.launch_running(1).await;
    let instance = launched[0].clone();
    let instances = vec![instance.clone()];
    let ctx = emulator.sap_context();

    assert_ran(
        "an instance its owner reports running",
        &run_document(&ctx, REGION, &instances).await,
    );

    emulator
        .ec2()
        .stop_instances()
        .instance_ids(&instance)
        .send()
        .await
        .unwrap_or_else(|error| panic!("setup: EC2 must stop {instance}: {error:?}"));
    await_instance_states(&emulator, "stopped", &launched, "stopped").await;
    let case = "an instance its owner reports stopped";
    assert_refused(case, run_document(&ctx, REGION, &instances).await, &instance);

    emulator
        .ec2()
        .start_instances()
        .instance_ids(&instance)
        .send()
        .await
        .unwrap_or_else(|error| panic!("setup: EC2 must start {instance}: {error:?}"));
    await_instance_states(&emulator, "running again", &launched, "running").await;
    assert_ran(
        "an instance its owner reports running again",
        &run_document(&ctx, REGION, &instances).await,
    );
}
