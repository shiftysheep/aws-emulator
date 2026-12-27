Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Commit: 527841332cc45e59b79a55c7171b67d27f927edc

# not_found_message's doc claims every 404 in this crate is worded through it, while two routing-control lookups word their own

_Filed: 2026-12-26T14:53:23Z_
_Operation: DescribeRoutingControl | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `527841332cc45e59b79a55c7171b67d27f927edc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::not_found_message` is documented as the single, universal source of this service's `ResourceNotFoundException$Message`: its doc states that AWS words *every* such refusal as the one fixed sentence and that, consequently, "every lookup in this crate builds its 404 message here rather than phrasing its own".

That is not true of this crate, and the same file says so forty lines later. Two lookups deliberately phrase their own sentence: `routing_control_describe_not_found_message` (called by `DescribeRoutingControl`) and `routing_control_update_not_found_message` (called by `UpdateRoutingControl`). Their own docs state outright that they do NOT state the shared sentence, and the crate's test suite header for the shared sentence names them as the two exceptions that are deliberately kept out of its table.

The effect is a stale, over-generalised rule statement sitting on the helper every other lookup calls. A reader (or a later change) taking it at face value would conclude the two routing-control sentences are a bug to be "tidied up" into the shared one — which both of those helpers' docs warn explicitly would make their recorded refusals diverge. No response bytes are wrong today; the defect is that the crate states one rule in two mutually exclusive ways in the same file, and the copy that is wrong is the one every other handler reads.

Fix is doc-only: narrow `not_found_message`'s claim to the lookups that actually state it (cluster, control panel, safety rule, and `DeleteRoutingControl`) and point at the two that word their own, exactly as `tests/all/not_found_message.rs` already does. Every response and every existing test stays unchanged.

## Evidence

The over-general claim — services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/src/state.rs:1246-1252:
```
/// Route 53 ARC words every such refusal as the one fixed sentence
/// `No record corresponding to <noun> Arn(<arn>)`: the kind of resource that was looked
/// up, and the ARN the request asked for, echoed unchanged. Nothing else in it varies,
/// so every lookup in this crate builds its 404 message here rather than phrasing its
/// own.
pub fn not_found_message(noun: &str, arn: &str) -> String {
    format!("No record corresponding to {noun} Arn({arn})")
```

The same file contradicting it — src/state.rs:1258-1259 (doc of `routing_control_describe_not_found_message`):
```
/// This one read does not state the [`not_found_message`] sentence the cluster, the control
/// panel and the safety rule lookups answer.
```
and src/state.rs:1291 (doc of `routing_control_update_not_found_message`):
```
/// The update's recorded refusal states its own sentence rather than the read's: ...
```

The two call sites that bypass the "every lookup" rule:
- src/ops/describe_routing_control.rs:187 — `message: crate::state::routing_control_describe_not_found_message(`
- src/ops/update_routing_control.rs:139 — `message: crate::state::routing_control_update_not_found_message(arn),`

Test coverage, which already words the rule correctly — tests/all/not_found_message.rs:5-16:
```
//! Most requests that resolve a recovery-control ARN and find no such resource are
//! refused with `ResourceNotFoundException` (404) whose `message` is one fixed sentence:
...
//! TWO operations are the exception, because their own recorded refusals carry another
//! sentence: `DescribeRoutingControl` and `UpdateRoutingControl` name the routing control
//! and its control panel by the ids the ARN nests, each in its own words. They are
//! therefore not rows of the table below
```
(`tests/all/update_routing_control.rs` pins both exception sentences; `tests/all/not_found_message.rs` pins the shared one, `DeleteRoutingControl` included.)

## Steps to Reproduce

1. Read services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/src/state.rs:1246-1252 — the doc of `not_found_message` asserts "every lookup in this crate builds its 404 message here rather than phrasing its own".
2. Read src/state.rs:1255-1307 — `routing_control_describe_not_found_message` and `routing_control_update_not_found_message` each build their OWN sentence, and their docs state they do not use the shared one.
3. Grep the call sites: src/ops/describe_routing_control.rs:187 and src/ops/update_routing_control.rs:139 call those two helpers, not `not_found_message`, so two of the crate's six ARN lookups do not satisfy the quoted claim.
4. Compare with tests/all/not_found_message.rs:5-16, which states the same rule with the two exceptions named — the test suite and the helper doc disagree about the crate's own rule.
