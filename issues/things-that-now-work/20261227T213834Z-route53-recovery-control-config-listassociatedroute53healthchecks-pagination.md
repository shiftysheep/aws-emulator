Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Commit: 7802062efae18ca1c2223cdbc65135621f5357ad

# A NextToken this service issued is refused 400 once the item it resumes at is removed, aborting the paged walk

_Filed: 2026-12-27T21:38:34Z_
_Operation: ListAssociatedRoute53HealthChecks | Class: pagination_

> _Note: this issue was identified against the code base at commit `7802062efae18ca1c2223cdbc65135621f5357ad`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every list operation of this crate pages through `crate::state::paginate`, whose cursor is the KEY (the ARN, or for health checks the Route 53 id) of the next page's first item. The cursor is resolved by looking that key up in the CURRENT ordered set with `position(..)?`; when the item the cursor names is no longer in the set, `paginate` answers `None` and the handler turns a token the service itself issued into the operation's modelled client error (HTTP 400 `ValidationException`).

For `ListAssociatedRoute53HealthChecks` the item is a Route 53 health check that this service does not own: the handler's own module doc states that the one consequence of such a check being deleted in Route 53 is that it "stops being reported here". The code does more than that — if the deleted check happens to be the one the caller's `NextToken` resumes at, the whole continuation is refused and the checks Route 53 STILL holds after the cursor are never reported at all. The same holds for the other four list operations over their own resources: delete the resource a page's `NextToken` names (through `DeleteCluster`, `DeleteControlPanel`, `DeleteRoutingControl` or `DeleteSafetyRule`) and the next page call is a 400 instead of a page of the items that remain.

`paginate`'s own doc claims the key-based cursor is what makes the walk robust to an item "created or deleted between two pages"; the code only delivers half of that claim (no item is returned twice) and loses the rest of the walk instead.

## Evidence

Handler doc claim — services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/src/ops/list_associated_route53_health_checks.rs:11-18:
```
//! A health check is a RESOURCE OF ROUTE 53, not of this service: a client creates one with
//! `CreateHealthCheck` and makes it follow a routing control by naming that control in
//! `HealthCheckConfig$RoutingControlArn`. This operation therefore reports what that
//! service holds at the moment of the call rather than a list of its own, so a health check
//! deleted there stops being reported here.
//!
//! A pure read: the cursor is the id of the next page's first item, so paging needs no
//! server-side bookkeeping and this call writes nothing.
```

Shared cursor doc — src/state.rs:1189-1193:
```
/// The cursor is the KEY of the first item of the next page, not an index, so it needs
/// no server-side bookkeeping — a list call stays a pure read — and an item created or
/// deleted between two pages never shifts an already-returned item into view twice.
/// `None` when `next_token` names no item in `ordered`, which the caller answers with
/// the list operation's modelled client error.
```

The code that breaks it — src/state.rs:1203-1206:
```
    let start = match next_token {
        None => 0,
        Some(token) => ordered.iter().position(|item| key(item) == token)?,
    };
```

And the refusal it produces — src/ops/list_associated_route53_health_checks.rs:230-246:
```
        let Some(page) = crate::state::paginate(
            &ordered,
            |id: &String| id.as_str(),
            input.next_token.as_deref(),
            input.max_results,
        ) else {
            return Err(
                ListAssociatedRoute53HealthChecksErrorModeled::ValidationException(
                    ValidationException {
                        message: "NextToken does not name a health check associated with \
                                  this routing control"
                            .to_string(),
                    },
                )
                .into(),
            );
        };
```
The same `paginate` call with the same 400 fallback is in src/ops/list_clusters.rs:170-182, src/ops/list_control_panels.rs:207-220, src/ops/list_routing_controls.rs:201-214 and src/ops/list_safety_rules.rs:198-211.

Test coverage: the deleted-cursor case is exercised nowhere. `tests/all/recovery_control_lifecycle.rs:2445-2459` only sends tokens that were NEVER minted ("a token that is no health check id", "a well-formed id nothing was minted for"), and `tests/all/recovery_control_lifecycle.rs:2317-2376` ("a health check created there appears and one deleted there stops being reported") exercises the deletion only on an UNPAGED read, with no `NextToken` in play. `tests/all/list_clusters.rs:223-226` likewise uses a never-minted ARN. `grep -i 'deleted.*(token|cursor|resume)'` over `tests/` finds only the idempotency-ledger assertion at tests/all/recovery_control_lifecycle.rs:639.

## Steps to Reproduce

1. Create a cluster and a control panel, then a routing control under that panel.
2. Through Route 53 on the same engine, create three health checks whose `HealthCheckConfig$RoutingControlArn` names that routing control.
3. GET `/routingcontrol/{enc(arn)}/associatedRoute53HealthChecks?MaxResults=1` — the page carries one id and a `NextToken` naming the SECOND id (state.rs:1214).
4. Delete that second health check in Route 53 (`DELETE /healthcheck/{id}`), as tests/all/recovery_control_lifecycle.rs:2345 does.
5. GET `/routingcontrol/{enc(arn)}/associatedRoute53HealthChecks?MaxResults=1&NextToken=<that token>`.
6. Observed: HTTP 400 `ValidationException` "NextToken does not name a health check associated with this routing control" — the third health check, which Route 53 still holds, is never reported. Expected per the handler's own doc: the deleted check "stops being reported" and the walk continues with the checks that remain.
7. Repeat with `ListClusters`: create 3 clusters, page with `MaxResults=1`, `DeleteCluster` the cluster the returned `NextToken` names, then resume with that token — HTTP 400 "NextToken does not name a cluster in this account".
