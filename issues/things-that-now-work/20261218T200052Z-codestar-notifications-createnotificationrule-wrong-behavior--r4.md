Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.codestarnotifications#CodeStarNotifications_20191015
Issue-Commit: 9e78e0ff5b59b92bd9bd2cf563dd7308bc317b9e

# The idempotency fingerprint canonicalises EventTypeIds on a premise the crate's own store and DescribeNotificationRule contradict

_Filed: 2026-12-18T20:00:52Z_
_Operation: CreateNotificationRule | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `9e78e0ff5b59b92bd9bd2cf563dd7308bc317b9e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

CreateNotificationRule folds `EventTypeIds` into the ClientRequestToken fingerprint through `state::fingerprint_collection`, which SORTS the entries, and the handler states the premise for doing so: "none of them carries an order in the rule this request would store". That premise is false for `EventTypeIds`. The handler stores the list exactly as the request listed it (`event_type_ids: input.event_type_ids.clone()`), DescribeNotificationRule reports it by walking that stored Vec in order, and the crate's own lifecycle test asserts the reported order position-by-position ("EventTypes: one summary per stored id, in the order the rule stores them").

The observable consequence: Create(token T, EventTypeIds=[A, B]) stores and reports [A, B]. A second call with the SAME token and EventTypeIds=[B, A] fingerprints identically, so it takes the replay branch and answers 200 with the first rule's ARN while storing nothing of [B, A] - a later DescribeNotificationRule still reports [A, B], the order the second request did not ask for. The crate's criterion for canonicalising a collection (`state::canonical_collection`: "A collection whose STORED form carries no order - a list the handler keys by one of its members, or a map") does not cover `EventTypeIds`: it is neither keyed by a member (that is `Targets`, which `rule_targets_from` keys by address) nor a map (that is `Tags`, a BTreeMap).

Either side of the contradiction can be the one that moves - the store/report could hold a canonical order so the fingerprint's premise becomes true, or the fingerprint could stop canonicalising this member - but as written the crate asserts one thing in `create_notification_rule.rs` and the opposite in `describe_notification_rule.rs` plus its own test, and a replay reports a rule whose event-type order differs from the replayed request's.

## Evidence

Premise stated by the handler that builds the fingerprint - services/service-com-amazonaws-codestarnotifications-codestarnotifications-20191015/src/ops/create_notification_rule.rs:262-266:
```
// The parameters this token is allowed to replay: anything else under the same
// token is the "repeated with a changed parameter" the member documents. The
// scalars enter in a fixed order; every COLLECTION enters as ONE field, canonically
// ordered, because none of them carries an order in the rule this request would
// store, so the order the request listed one in is not a parameter of the request.
```
and the field itself - create_notification_rule.rs:275:
```
st::fingerprint_collection(input.event_type_ids.iter().cloned()),
```

The criterion that canonicalisation is supposed to satisfy - src/state.rs:915-918 (`canonical_collection`):
```
/// A collection whose STORED form carries no order — a list the handler keys by one of
/// its members, or a map — is a set as far as an idempotent replay is concerned, so the
/// incidental order the request happened to list it in must not reach the hash: two
/// requests whose parameters are equal fingerprint equal, however each listed them.
```
(and src/state.rs:919-923: `canonical_collection` sorts: `entries.sort();`)

The other side - the rule DOES carry the request's order. create_notification_rule.rs:356:
```
event_type_ids: input.event_type_ids.clone(),
```
src/ops/describe_notification_rule.rs:195-207:
```
let event_types = rule
    .event_type_ids
    .iter()
    .map(|id| { let resolved = st::resolve_event_type(id); EventTypeSummary { ... } })
    .collect();
```

The crate's own test pins that order as observable - tests/all/notification_rule_lifecycle.rs:389 and :402-409:
```
// EventTypes: one summary per stored id, in the order the rule stores them.
...
for (index, id) in case.event_type_ids.iter().enumerate() {
    let summary = &event_types[index];
    assert_eq!(string(summary, "EventTypeId"), *id,
        "case {:?}: expected EventTypeId {id:?} at {index}, got {summary}", case.label);
```

The replay behaviour is pinned by tests/all/notification_rule_lifecycle.rs:1413-1416, whose stated reason is the premise above and is what this finding contradicts:
```
/// The collections a `ClientRequestToken` is matched on carry no order in the rule a
/// create stores, so a replay that differs only in the order it lists one of them reports
/// the first request's rule — while a replay that changes what a collection CONTAINS is
/// still the "repeated with a changed parameter" the member refuses.
```
(rows built from `PERMUTATIONS_OF_THREE`, tests/all/notification_rule_lifecycle.rs:1395-1404).

## Steps to Reproduce

1. POST /createNotificationRule with ClientRequestToken="tok-1", Name="rule-one", Resource="arn:aws:codecommit:us-east-1:123456789012:Repo", DetailType="BASIC", Targets=[], EventTypeIds=["codecommit-repository-pull-request-created", "codecommit-repository-pull-request-merged"] — note the returned Arn.
2. POST /describeNotificationRule for that Arn and observe EventTypes reported in the order the create listed them (pull-request-created, then pull-request-merged), as tests/all/notification_rule_lifecycle.rs:389 asserts.
3. POST /createNotificationRule again with the SAME ClientRequestToken="tok-1" and the EventTypeIds listed in the reverse order (["...pull-request-merged", "...pull-request-created"]), everything else identical.
4. Observe 200 with the first rule's Arn: state::canonical_collection sorted the list before hashing, so the permuted request fingerprints equal (src/ops/create_notification_rule.rs:275, src/state.rs:919-923).
5. POST /describeNotificationRule for that Arn again: EventTypes is still in the FIRST request's order, so the replay was answered as 'the same parameters' for a member whose order the rule stores and reports — contradicting create_notification_rule.rs:262-266 ("none of them carries an order in the rule this request would store").
