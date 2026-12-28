Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Commit: cde4a07153f46807b30fa667260c5d463d8f7a71

# The lifecycle suite's census says its LAST FOUR suites are the health-check ones, while the file's last two suites are the ClientToken suites

_Filed: 2026-12-27T17:24:00Z_
_Operation: ListAssociatedRoute53HealthChecks | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `cde4a07153f46807b30fa667260c5d463d8f7a71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/recovery_control_lifecycle.rs` opens with a census that tells a reader where in the file each group of suites lives, and the last sentence of it claims the file ENDS with the four suites about `ListAssociatedRoute53HealthChecks`. It does not: the four health-check suites sit at lines 2188, 2254, 2321 and 2387, and TWO further suites follow them — both about `ClientToken` idempotency, neither about what follows a routing control. So the one positional claim the module doc makes about its own layout is false, and a reader who trusts it to find (or to extend) the health-check group lands on the idempotency group instead. The census is the only statement in the crate of which suites cover `ListAssociatedRoute53HealthChecks`, so nothing else corrects it.

## Evidence

The claim — services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/tests/all/recovery_control_lifecycle.rs:21-24:

    //! The last four suites are about what FOLLOWS a routing control: the Amazon Route 53
    //! health checks `ListAssociatedRoute53HealthChecks` reports. Those are resources of
    //! Route 53, so they are built through that service's own API over the same shared engine,
    //! and read back here.

The four health-check suites, which are NOT last (same file):
  :2188 `async fn associated_health_checks_are_the_route53_checks_that_follow_the_control() {`
  :2254 `async fn a_page_is_max_results_long_and_the_next_token_resumes_after_it() {`
  :2321 `async fn the_reported_ids_follow_route53s_own_store() {`
  :2387 `async fn the_refusals_state_the_class_of_the_request() {`

The two suites that actually close the file, both about `ClientToken` and neither about health checks (same file):
  :2473-2482 — `/// A `ClientToken` stands for the request as the create RESOLVES it: an optional member` … `async fn a_client_token_stands_for_the_request_the_create_resolves() {`
  :2596-2600 — `/// The same rule on the sibling creates' own optional members: `CreateCluster`'s` / `/// `NetworkType`, whose default the create resolves, and the `Tags` set a create stores,` … `async fn a_client_token_covers_the_sibling_creates_defaulted_members() {`

Test coverage: the four health-check suites above are the crate's only coverage of `ListAssociatedRoute53HealthChecks` (handler at src/ops/list_associated_route53_health_checks.rs:166-255); the two trailing suites pin `CreateRoutingControl`/`CreateCluster` idempotency. Both groups pass — the defect is the census sentence, which no other text in the crate restates or corrects.

## Steps to Reproduce

1. Read services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/tests/all/recovery_control_lifecycle.rs:21-24 — the module doc states that the LAST FOUR suites of the file cover `ListAssociatedRoute53HealthChecks`.
2. List the file's `#[tokio::test]` suites in order: the health-check group is at lines 2188, 2254, 2321, 2387.
3. Observe the two suites after line 2387: `a_client_token_stands_for_the_request_the_create_resolves` (:2482) and `a_client_token_covers_the_sibling_creates_defaulted_members` (:2600).
4. Read their own docs (:2473-2480 and :2596-2598): both describe `ClientToken` behaviour on `CreateRoutingControl`/`CreateCluster`, not the Route 53 health checks that follow a routing control — so the file's last four suites are not the group the census names.
