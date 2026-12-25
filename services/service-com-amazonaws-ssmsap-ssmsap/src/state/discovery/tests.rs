// SPDX-License-Identifier: CC0-1.0

//! What the discovery of a registration concludes from the owner of its instances.
//!
//! The rule under test: a discovery result is reported only for an instance the owner of
//! instances ANSWERED about — EC2's own answer decides, and the one answer a document can be
//! run on is an instance it reports `running`. Every other answer about that instance (a
//! state that is not `running`, no state at all, no instance for the id, or a refusal EC2
//! worded, whichever class it belongs to) is its answer that no document reached the
//! instance, so the discovery could not be carried out. A hop that reached no service able
//! to answer for an instance is the one case nothing was observed in, and it judges the
//! discovery neither way.
//!
//! The rule the WALK over the instances follows, tested here too: a discovery is carried out
//! on every instance the registration named or on none of them, so a walk holding one hop
//! nothing answered is unjudged as a whole — however the other instances were answered for
//! and wherever in the walk that hop stands — and a walk every instance was answered for
//! carries the refusal worded for the FIRST of them no document could be run on.
//!
//! The rows span what the rule generalises over: every lifecycle state EC2 reports for an
//! instance and a value outside them, the shapes a reply can take around the instance the
//! hop asked about, the error codes a failed hop can carry — including no code at all — and,
//! for the walk, how many instances it covers, which answer each of them reached and in which
//! order.

use super::*;

/// The Region a row's hop is made in, and the one its refusal names.
const REGION: &str = "us-east-1";

/// The instance a row's hop asks about.
const INSTANCE: &str = "i-0abc1234567890def";

/// A second and a third instance, so a walk's answer says WHICH of its instances it is
/// about; both satisfy the modelled `InstanceId` form
/// (`smithy_query(query="shape", shape="InstanceId",
/// model_path="services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json")`:
/// `^i-[\w\d]{8}$|^i-[\w\d]{17}$`), in both lengths it admits.
const SECOND: &str = "i-0fedcba9876543210";
const THIRD: &str = "i-ffffffff";

/// One instance as EC2 reports it, in `state` when a state is given at all.
fn reported(instance_id: &str, state: Option<&str>) -> ::aws_sdk_ec2::types::Instance {
    let mut builder = ::aws_sdk_ec2::types::Instance::builder().instance_id(instance_id);
    if let Some(state) = state {
        builder = builder.state(
            ::aws_sdk_ec2::types::InstanceState::builder()
                .name(::aws_sdk_ec2::types::InstanceStateName::from(state))
                .build(),
        );
    }
    builder.build()
}

/// A reply carrying one reservation per entry of `reservations`, each holding the instances
/// it names.
fn reply(
    reservations: Vec<Vec<::aws_sdk_ec2::types::Instance>>,
) -> ::aws_sdk_ec2::operation::describe_instances::DescribeInstancesOutput {
    ::aws_sdk_ec2::operation::describe_instances::DescribeInstancesOutput::builder()
        .set_reservations(Some(
            reservations
                .into_iter()
                .map(|instances| {
                    ::aws_sdk_ec2::types::Reservation::builder()
                        .set_instances(Some(instances))
                        .build()
                })
                .collect(),
        ))
        .build()
}

/// Whether a verdict is a discovery that could be carried out, said as the assertions read
/// it.
fn described(verdict: &DocumentRun) -> &'static str {
    match verdict {
        DocumentRun::Ran => "a discovery that can be carried out",
        DocumentRun::NotRun(_) => "a discovery no document could be run for",
        DocumentRun::Unanswered => "a hop nobody answered",
    }
}

/// The lifecycle states EC2 reports an instance in (`InstanceState$Name`, the
/// `InstanceStateName` catalogue of the EC2 model:
/// `smithy_query(query="shape",shape="InstanceStateName",
/// model_path="services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json")`),
/// and whether a Systems Manager document can be run on an instance in each of them: only
/// the running instance has an agent to carry one.
const STATES: &[(&str, bool)] = &[
    ("pending", false),
    ("running", true),
    ("shutting-down", false),
    ("terminated", false),
    ("stopping", false),
    ("stopped", false),
];

/// RULE: the state EC2 reports for the instance decides, and the only state a document can
/// be run on is `running` — a state outside the catalogue included, which says nothing
/// about an agent this service could reach.
#[test]
fn only_an_instance_ec2_reports_running_can_take_the_discovery_document() {
    let mut rows: Vec<(String, Option<&str>, bool)> = STATES
        .iter()
        .map(|(state, runs)| (format!("EC2 reports the instance {state}"), Some(*state), *runs))
        .collect();
    // A state EC2 may report that this service does not know, and a reply that reports the
    // instance in no state at all: neither is the owner reporting an instance ready to take
    // a document.
    rows.push((
        "EC2 reports a state outside the catalogue".to_string(),
        Some("hibernated"),
        false,
    ));
    rows.push((
        "EC2 reports the instance in no state".to_string(),
        None,
        false,
    ));

    for (case, state, runs) in rows {
        let answer = reply(vec![vec![reported(INSTANCE, state)]]);
        let verdict = reply_verdict(REGION, &answer, INSTANCE);
        let ran = verdict == DocumentRun::Ran;
        assert_eq!(
            ran,
            runs,
            "case {case:?}: expected {}, got {}",
            if runs {
                "a discovery that can be carried out"
            } else {
                "a discovery no document could be run for"
            },
            described(&verdict)
        );
        // Whatever the state, nothing is left unjudged: EC2 answered about the instance.
        assert_ne!(
            verdict,
            DocumentRun::Unanswered,
            "case {case:?}: EC2 answered about the instance, got {}",
            described(&verdict)
        );
    }
}

/// RULE: a reply that does not report the instance the hop asked about is the owner's
/// answer that no document reached it — a describe of ONE instance either reports that
/// instance or refuses the id — and a reply that reports it running is one a document can
/// be run on, wherever in the reply it stands.
#[test]
fn a_reply_decides_the_discovery_only_where_it_reports_the_instance_running() {
    let other = "i-0fedcba9876543210";
    let rows: Vec<(&str, ::aws_sdk_ec2::operation::describe_instances::DescribeInstancesOutput, bool)> = vec![
        ("a reply carrying no reservation at all", reply(vec![]), false),
        (
            "a reservation carrying no instance",
            reply(vec![vec![]]),
            false,
        ),
        (
            "a reply reporting another instance running",
            reply(vec![vec![reported(other, Some("running"))]]),
            false,
        ),
        (
            "a reply reporting the instance running",
            reply(vec![vec![reported(INSTANCE, Some("running"))]]),
            true,
        ),
        (
            "a reply reporting it running in a second reservation",
            reply(vec![
                vec![reported(other, Some("stopped"))],
                vec![reported(INSTANCE, Some("running"))],
            ]),
            true,
        ),
        (
            "a reply reporting it running beside another instance",
            reply(vec![vec![
                reported(other, Some("terminated")),
                reported(INSTANCE, Some("running")),
            ]]),
            true,
        ),
        (
            "a reply reporting it stopped beside another running one",
            reply(vec![vec![
                reported(other, Some("running")),
                reported(INSTANCE, Some("stopped")),
            ]]),
            false,
        ),
    ];

    for (case, answer, runs) in rows {
        let verdict = reply_verdict(REGION, &answer, INSTANCE);
        assert_eq!(
            verdict == DocumentRun::Ran,
            runs,
            "case {case:?}: expected the reply to be read as {}, got {}",
            if runs {
                "a discovery that can be carried out"
            } else {
                "a discovery no document could be run for"
            },
            described(&verdict)
        );
    }
}

/// RULE: a refusal EC2 itself worded carries an error code of its own, whichever class it
/// belongs to, and each of them is EC2 answering that no document reached the instance;
/// only a failure carrying no code of the service at all is a hop that reached nothing able
/// to answer for an instance, which judges the discovery neither way.
#[test]
fn every_refusal_ec2_words_is_an_answer_and_a_codeless_hop_is_not() {
    // The codes span the classes: the family EC2 answers about an instance id it cannot
    // resolve, a refusal of the hop itself, a throttle, a server-side failure — and the two
    // failures that carry no code EC2 worded, which is what a hop nothing could answer
    // leaves behind.
    let rows: &[(&str, Option<&str>, bool)] = &[
        (
            "a well-formed id EC2 holds no instance for",
            Some("InvalidInstanceID.NotFound"),
            true,
        ),
        (
            "an id EC2 does not read as an instance id",
            Some("InvalidInstanceID.Malformed"),
            true,
        ),
        (
            "a hop EC2 refuses to carry out",
            Some("UnauthorizedOperation"),
            true,
        ),
        ("a throttled hop", Some("RequestLimitExceeded"), true),
        ("a server-side failure", Some("InternalError"), true),
        (
            "a failure carrying an empty code, which names no refusal",
            Some(""),
            false,
        ),
        ("a hop nothing able to answer received", None, false),
    ];

    for (case, code, answered) in rows {
        let verdict = refusal_verdict(REGION, *code, INSTANCE);
        let judged = verdict != DocumentRun::Unanswered;
        assert_eq!(
            judged, *answered,
            "case {case:?}: expected {}, got {}",
            if *answered {
                "a discovery no document could be run for"
            } else {
                "a hop nobody answered"
            },
            described(&verdict)
        );
    }
}

/// RULE: the refusal a failed discovery explains itself with names the instance the
/// document could not be run on, in the Region the hop was made in — so the sentence a
/// client reads is about the instance its own request named, whatever made the hop fail.
#[test]
fn the_refusal_names_the_instance_the_document_could_not_reach() {
    let rows: &[(&str, &str, DocumentRun)] = &[
        (
            "us-east-1",
            "i-0abc1234567890def",
            refusal_verdict("us-east-1", Some("InvalidInstanceID.NotFound"), "i-0abc1234567890def"),
        ),
        (
            "eu-west-1",
            "i-ffffffff",
            refusal_verdict("eu-west-1", Some("UnauthorizedOperation"), "i-ffffffff"),
        ),
        (
            "ap-northeast-1",
            "i-00000000000000001",
            reply_verdict(
                "ap-northeast-1",
                &reply(vec![vec![reported("i-00000000000000001", Some("stopped"))]]),
                "i-00000000000000001",
            ),
        ),
    ];

    for (region, instance_id, verdict) in rows {
        let case = format!("{instance_id} in {region}");
        let refusal = verdict
            .clone()
            .refusal()
            .unwrap_or_else(|| panic!("case {case:?}: expected a refusal, got {}", described(verdict)));
        let expected_resource = format!("on resource: {}", ec2_instance_arn(region, instance_id));
        assert!(
            refusal.contains(&expected_resource),
            "case {case:?}: expected the refusal to name {expected_resource:?}, got {refusal:?}"
        );
        assert!(
            refusal.starts_with("Error executing SSM document - AccessDeniedException User: "),
            "case {case:?}: expected the relayed refusal's own opening, got {refusal:?}"
        );
    }
}

/// What one instance of a walk answered, named as the walk's rule reads it.
#[derive(Debug, Clone, Copy)]
enum Hop {
    /// The owner answered and reported the instance ready to take a document.
    Answered,
    /// The owner answered that no document could be run on the instance.
    Refused,
    /// Nothing able to answer for the instance was reached.
    Unreached,
}

/// What a walk holding `hop` for `instance_id` collected for it, built out of the per-instance
/// helpers so a row is made of answers a real hop reaches.
fn hop(hop: Hop, instance_id: &str) -> DocumentRun {
    match hop {
        Hop::Answered => reply_verdict(
            REGION,
            &reply(vec![vec![reported(instance_id, Some("running"))]]),
            instance_id,
        ),
        Hop::Refused => refusal_verdict(REGION, Some("InvalidInstanceID.NotFound"), instance_id),
        Hop::Unreached => refusal_verdict(REGION, None, instance_id),
    }
}

/// What a row expects the walk to answer, and for a refused walk the instance whose refusal
/// it must carry.
#[derive(Debug)]
enum Expected {
    Ran,
    Unanswered,
    RefusedAbout(&'static str),
}

/// One row of the walk table: how the assertions name the case, the answer each instance of
/// the walk reached in the order the walk reached them, and what the walk must answer.
type WalkRow = (&'static str, &'static [(Hop, &'static str)], Expected);

/// RULE: a discovery is carried out on every instance the registration named or on none of
/// them — so one hop nothing able to answer was reached on leaves the WHOLE walk unjudged,
/// however the other instances were answered for and wherever in the walk that hop stands,
/// and only a walk every instance was answered for reports an outcome: the refusal worded for
/// the FIRST instance no document could be run on, or a discovery that can be carried out
/// where every instance was reported ready.
#[test]
fn one_hop_nobody_answered_leaves_the_whole_walk_unjudged() {
    let rows: &[WalkRow] = &[
        // A walk every instance was answered for reports an outcome, whatever its length.
        ("no instance at all", &[], Expected::Ran),
        (
            "one instance reported ready",
            &[(Hop::Answered, INSTANCE)],
            Expected::Ran,
        ),
        (
            "every instance reported ready",
            &[
                (Hop::Answered, INSTANCE),
                (Hop::Answered, SECOND),
                (Hop::Answered, THIRD),
            ],
            Expected::Ran,
        ),
        (
            "one instance refused",
            &[(Hop::Refused, INSTANCE)],
            Expected::RefusedAbout(INSTANCE),
        ),
        (
            "a refused instance after a ready one",
            &[(Hop::Answered, INSTANCE), (Hop::Refused, SECOND)],
            Expected::RefusedAbout(SECOND),
        ),
        (
            "a refused instance ahead of a ready one",
            &[(Hop::Refused, SECOND), (Hop::Answered, INSTANCE)],
            Expected::RefusedAbout(SECOND),
        ),
        (
            "two refused instances, the first of them deciding",
            &[(Hop::Refused, SECOND), (Hop::Refused, THIRD)],
            Expected::RefusedAbout(SECOND),
        ),
        // A hop nothing answered decides the walk, in any position and against any other
        // answer the walk collected.
        (
            "one unreached instance",
            &[(Hop::Unreached, INSTANCE)],
            Expected::Unanswered,
        ),
        (
            "an unreached instance ahead of a refused one",
            &[(Hop::Unreached, INSTANCE), (Hop::Refused, SECOND)],
            Expected::Unanswered,
        ),
        (
            "an unreached instance after a refused one",
            &[(Hop::Refused, SECOND), (Hop::Unreached, INSTANCE)],
            Expected::Unanswered,
        ),
        (
            "an unreached instance between a ready and a refused one",
            &[
                (Hop::Answered, INSTANCE),
                (Hop::Unreached, SECOND),
                (Hop::Refused, THIRD),
            ],
            Expected::Unanswered,
        ),
        (
            "an unreached instance after a refused and a ready one",
            &[
                (Hop::Refused, SECOND),
                (Hop::Answered, INSTANCE),
                (Hop::Unreached, THIRD),
            ],
            Expected::Unanswered,
        ),
        (
            "an unreached instance beside ready ones only",
            &[
                (Hop::Answered, INSTANCE),
                (Hop::Unreached, SECOND),
                (Hop::Answered, THIRD),
            ],
            Expected::Unanswered,
        ),
    ];

    for (case, hops, expected) in rows {
        let verdicts: Vec<DocumentRun> = hops
            .iter()
            .map(|(answer, instance_id)| hop(*answer, instance_id))
            .collect();
        let answer = walk_verdict(verdicts);
        match expected {
            Expected::Ran => assert_eq!(
                answer,
                DocumentRun::Ran,
                "case {case:?}: expected a discovery that can be carried out, got {}",
                described(&answer)
            ),
            Expected::Unanswered => {
                assert_eq!(
                    answer,
                    DocumentRun::Unanswered,
                    "case {case:?}: expected a hop nobody answered, got {}",
                    described(&answer)
                );
                let refusal = answer.refusal();
                assert!(
                    refusal.is_none(),
                    "case {case:?}: a walk nobody answered for words no refusal, got {refusal:?}"
                );
            }
            Expected::RefusedAbout(instance_id) => {
                let refusal = answer.clone().refusal().unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected the refusal of {instance_id}, got {}",
                        described(&answer)
                    )
                });
                let expected_resource =
                    format!("on resource: {}", ec2_instance_arn(REGION, instance_id));
                assert!(
                    refusal.contains(&expected_resource),
                    "case {case:?}: expected the walk's refusal to name {expected_resource:?}, \
                     got {refusal:?}"
                );
            }
        }
    }
}

/// RULE: only the refusal EC2's answer produced reaches a caller as one — a discovery that
/// can be carried out and a hop nobody answered word none, because this service would
/// otherwise state, as the owner's answer, something it never said.
#[test]
fn a_run_that_was_not_refused_words_no_refusal() {
    let rows: &[(&str, DocumentRun)] = &[
        ("a discovery that can be carried out", DocumentRun::Ran),
        ("a hop nobody answered", DocumentRun::Unanswered),
    ];
    for (case, verdict) in rows {
        let refusal = verdict.clone().refusal();
        assert!(
            refusal.is_none(),
            "case {case:?}: expected no refusal, got {refusal:?}"
        );
    }
}
