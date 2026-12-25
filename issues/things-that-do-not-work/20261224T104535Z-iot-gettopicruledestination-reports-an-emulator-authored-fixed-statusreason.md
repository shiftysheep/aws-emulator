Issue-Source: trace-sweep-divergence
Issue-Trace: iot-topic-rule-destination-http-lifecycle
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-topic-rule-destination-http-lifecycle
Issue-Shape-Id: com.amazonaws.iot#AWSIotService
Issue-Key: iot|GetTopicRuleDestination|2xx->2xx|$.topicRuleDestination.statusReason
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService
Issue-Commit: 733f74be14420cf8eb6d519eaa88ffda222ebfca

# iot GetTopicRuleDestination reports an emulator-authored fixed statusReason for an unconfirmed HTTP destination

> _Note: this issue was identified against the code base at commit `733f74be14420cf8eb6d519eaa88ffda222ebfca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTopicRuleDestination

## Description
ONE net-new cause, found by replaying the wire corpus (simparity-wire-aws-v1) against the emulator built from this checkout. The cluster is reported with an EMPTY stub_path and an EMPTY owned_by, so no open issue carries its replay key. Service identity: Smithy services/service-com-amazonaws-iot-awsiotservice/smithy-model/com-amazonaws-iot-awsiotservice.json, AWSIotService, protocol restJson1.

=== Cause 1 of 1: the statusReason an unconfirmed topic rule destination reports is a fixed emulator-authored sentence, not of the shape AWS reports ===
AWS: Smithy GetTopicRuleDestination (GET /destinations/{arn}) -> GetTopicRuleDestinationResponse{topicRuleDestination: TopicRuleDestination}; TopicRuleDestination$statusReason targets String and is documented as "Additional details or reason why the topic rule destination is in the current status", and TopicRuleDestination$status documents IN_PROGRESS as "A topic rule destination was created but has not been confirmed". The model puts no pattern or length on statusReason, so this is recorded behavior only: for an HTTP destination still IN_PROGRESS the recording carries a statusReason whose literal value is NOT asserted but whose SHAPE is (the recording's expected renders as '<shaped-not-asserted>', i.e. the reason AWS reports is a per-destination/per-run sentence about the confirmation that is in flight, not a constant). The emulator's value fails that shape assertion, on 200 vs 200 with every other member of topicRuleDestination matching.
Emulator: 200, status IN_PROGRESS, but $.topicRuleDestination.statusReason is one hard-coded constant for the whole unconfirmed status - AWAITING_CONFIRMATION_REASON in services/service-com-amazonaws-iot-awsiotservice/src/state/topic_rule_destinations.rs, "Awaiting confirmation. The confirmation message has not been sent to the destination endpoint yet." - written onto the record by RegisteredTopicRuleDestination::new and ::challenge_again and copied verbatim into view()/summary(). The whole string is fixed text: it carries nothing from the request (no confirmation URL), nothing from the record (no ARN, no token) and nothing from the clock, which is precisely why it cannot be the reason AWS states for a confirmation challenge that has in fact been dispatched. It also contradicts the emulator's own create path, which starts a confirmation challenge (create_topic_rule_destination.rs calls crate::state::start_confirmation_challenge before answering), so the reply asserts the message has not been sent while the service claims to have sent it.
Why: statusReason is the one member a caller reads to find out WHY a destination is stuck short of confirmation (challenge in flight, endpoint unreachable, confirmation timed out). A constant sentence that always says the challenge was never sent makes every unconfirmed destination indistinguishable from every other, hides a destination that is genuinely failing confirmation, and breaks a client that keys its retry/alerting on the reported reason or validates its form. Combined with the service's own IN_PROGRESS semantics it tells an operator to go looking for a challenge that was in fact dispatched.
Fix: the topic-rule-destination state in services/service-com-amazonaws-iot-awsiotservice/src/state/topic_rule_destinations.rs (the AWAITING_CONFIRMATION_REASON constant and the writers RegisteredTopicRuleDestination::new / ::challenge_again, projected by view() and summary() and served by the GetTopicRuleDestination handler) must derive the reason from the destination's actual confirmation state, of the form the recording shows, rather than stating one fixed sentence for the entire unconfirmed status.
Related open issues, neither of which owns this replay key: 20261029T175031Z-iot-cfn-deployed-aws-iot-topicrule-is-not.md (behavioral; its Cause 3 is that no DestinationConfirmation callback reaches the confirmationUrl) and 20261109T122953Z-iot-3-net-new-causes-describeendpoint-publishes-real.md.
Traces: iot-topic-rule-destination-http-lifecycle#task#2 (cluster affected_count 1).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 252 fixtures replayed, 1558 steps, 1467 passed, 91 mismatched, 20 divergence clusters, score 94.2%, bootstrap_signal false, emulator_up true.

Cause 1 - fixture iot-topic-rule-destination-http-lifecycle, step task#2, GetTopicRuleDestination, verdict=mismatch, expected_status 200 / actual_status 200, stub_path empty, owned_by empty, affected_count 1:
  "$.topicRuleDestination.statusReason: value_mismatch (expected '<shaped-not-asserted>', got 'Awaiting confirmation. The confirmation message has not been sent to the destination endpoint yet.')"
  divergence_key: service=iot|GetTopicRuleDestination|status=200->200|keys=$.topicRuleDestination.statusReason

Expected: for a topic rule destination in status IN_PROGRESS, $.topicRuleDestination.statusReason is a reason derived from that destination's confirmation state, of the recorded shape (the recording does not pin its literal value).
Actual: the same fixed sentence for every unconfirmed destination - "Awaiting confirmation. The confirmation message has not been sent to the destination endpoint yet." - entirely fixed text with no part taken from the request or the record. Source: services/service-com-amazonaws-iot-awsiotservice/src/state/topic_rule_destinations.rs, const AWAITING_CONFIRMATION_REASON (set in RegisteredTopicRuleDestination::new and ::challenge_again, projected in view() and summary(); the crate's own unit test the_unconfirmed_status_has_one_reason_and_every_other_status_has_none pins the constant).

## Steps to Reproduce
All against the emulator's data listener with any sigv4 credentials, region us-west-2.

Cause 1:
1. iot.create_topic_rule_destination(destinationConfiguration={'httpUrlConfiguration': {'confirmationUrl': '<a URL the emulator's destination policy accepts>'}}) -> 200; note $.topicRuleDestination.arn and status IN_PROGRESS.
2. iot.get_topic_rule_destination(arn=<that arn>) -> 200; read $.topicRuleDestination.statusReason. Observe the constant 'Awaiting confirmation. The confirmation message has not been sent to the destination endpoint yet.'
3. Repeat steps 1-2 for a SECOND destination with a different confirmationUrl: the reported statusReason is byte-identical, carrying nothing that identifies the destination or the state of its challenge.
4. Replay iot-topic-rule-destination-http-lifecycle#task#2 to confirm the fix.
