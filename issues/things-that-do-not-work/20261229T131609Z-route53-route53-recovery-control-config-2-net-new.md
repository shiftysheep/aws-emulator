Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53__route53-recovery-control-config.delete-routing-control-with-associated-health-check-rejected route53__route53-recovery-control-config.recovery-control-health-check-for-deleted-routing-control-rejected
Issue-Key: route53__route53-recovery-control-config.delete-routing-control-with-associated-health-check-rejected|_refusal#12|AssertionError|raise AssertionError(f"the call was accepted where a refusal was expected: {out!r}")
Issue-Key: route53__route53-recovery-control-config.recovery-control-health-check-for-deleted-routing-control-rejected|_refusal#14|AssertionError|raise AssertionError(f"the call was accepted where a refusal was expected: {out!r}")
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401 com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Commit: 29528e51943b134459deac5d1be3c668a1139717

# route53__route53-recovery-control-config: 2 net-new causes — DeleteRoutingControl succeeds while a Route 53 RECOVERY_CONTROL health check still references the control, and CreateHealthCheck accepts a RoutingControlArn that names a deleted routing control

> _Note: this issue was identified against the code base at commit `29528e51943b134459deac5d1be3c668a1139717`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteRoutingControl

## Description
TWO net-new root causes across the Route 53 / Route 53 Application Recovery Controller boundary: the reference between a RECOVERY_CONTROL health check and a routing control is not enforced in EITHER direction. Both must be closed before submitting. No open issue covers them: the open recovery-control-config issues (20261226T104305Z-...-createsafetyrule-error-response--r3.md, 20261226T120129Z-...-createcontrolpanel-wrong-behavior.md, 20261226T145323Z-...-describeroutingcontrol-wrong-behavior.md, 20261227T010239Z-...-describesafetyrule-wrong-behavior.md, 20261229T012441Z-...-createsafetyrule-wrong-behavior.md) all concern other operations, and none carries these check ids.

Cause 1 of 2: DeleteRoutingControl deletes a routing control that a Route 53 RECOVERY_CONTROL health check still references.
AWS: recorded behavior only — with a health check of Type RECOVERY_CONTROL whose RoutingControlConfig names the routing control (and with ListAssociatedRoute53HealthChecks reporting that health-check id against the control), DeleteRoutingControl is refused 400 ValidationException with the message 'Cannot delete a routing control with associated health checks' (entirely fixed text, no variable part). The routing control stays DEPLOYED and the health check keeps its Type/RoutingControlArn; once the health check is deleted the association clears and the same DeleteRoutingControl succeeds.
Emulator: DeleteRoutingControl returns 200 with an empty body while the association is live — the call is accepted where a refusal is required.
Why: the health check is left pointing at a routing control that no longer exists, so the dependency AWS protects is destroyed silently. A client that treats the ValidationException as 'detach the health check first' never learns it must, and an orchestration that tears a cluster down in the wrong order corrupts its own recovery configuration instead of being stopped.
Fix: the DeleteRoutingControl handler's dependency gate in the route53-recovery-control-config crate — refuse with ValidationException while any Route 53 health check is associated with the control, using the state that backs ListAssociatedRoute53HealthChecks.
Traces: route53__route53-recovery-control-config.delete-routing-control-with-associated-health-check-rejected.

Cause 2 of 2: CreateHealthCheck accepts a RECOVERY_CONTROL health check whose RoutingControlArn names a DELETED routing control.
AWS: Smithy (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json) CreateHealthCheck -> POST /2013-04-01/healthcheck, 201, errors HealthCheckAlreadyExists(409), InvalidInput(400), TooManyHealthChecks(400). For Type=RECOVERY_CONTROL, Route 53 resolves the referenced routing control and, when it does not exist, refuses 400 InvalidInput with "Route53 couldn't get the specified routing control: Routing control <panel-id><routing-control-id> does not exist in control panel <panel-id>" — the quoted sentence is fixed text, and the two ids are taken from the request's RoutingControlArn (its control-panel id and its routing-control id); no health check is created. The same create against a LIVE routing control is accepted and the control then lists that health-check id.
Emulator: the create on the deleted control is ACCEPTED — 201 with a HealthCheck whose HealthCheckConfig echoes Type RECOVERY_CONTROL and the dangling RoutingControlArn, HealthCheckVersion 1.
Why: the client ends up with a health check wired to nothing, which in AWS cannot exist. Failover built on that health check has no defined state, and the typo/stale-ARN class of mistake that AWS catches at create time surfaces only later as unexplained routing behavior.
Fix: the CreateHealthCheck handler's RECOVERY_CONTROL branch — resolve RoutingControlArn against the recovery-control state and refuse InvalidInput with the quoted sentence when the routing control is absent, before storing anything.
Traces: route53__route53-recovery-control-config.recovery-control-health-check-for-deleted-routing-control-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 325/377 checks passed (86.2%), bootstrap_signal false; service route53__route53-recovery-control-config 0/2 (0%), both failures net-new (neither marked 'ALREADY FILED' nor 'OWNED by').

Cause 1 — [mismatch] route53__route53-recovery-control-config.delete-routing-control-with-associated-health-check-rejected: after CreateCluster -> CreateControlPanel -> CreateRoutingControl (polled DEPLOYED) and r53.create_health_check(HealthCheckConfig={'Type': 'RECOVERY_CONTROL', 'RoutingControlArn': <rc-arn>}), with ListAssociatedRoute53HealthChecks reporting [<hc-id>] for the control, arc.delete_routing_control(RoutingControlArn=<rc-arn>) returned:
  AssertionError: the call was accepted where a refusal was expected: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '2', ...}}}
Expected: ClientError code 'ValidationException' with Message exactly 'Cannot delete a routing control with associated health checks', the control still DEPLOYED, and the health check still carrying ('RECOVERY_CONTROL', <rc-arn>).

Cause 2 — [mismatch] route53__route53-recovery-control-config.recovery-control-health-check-for-deleted-routing-control-rejected: a second routing control was created, deleted, and confirmed gone (DescribeRoutingControl not-found); CreateHealthCheck for that ARN returned:
  AssertionError: the call was accepted where a refusal was expected: {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'HealthCheck': {'Id': '<generated>', 'CallerReference': 'sim2real-xsvc-<uuid>', 'HealthCheckConfig': {'Type': 'RECOVERY_CONTROL', 'Inverted': False, 'Disabled': False, 'RoutingControlArn': 'arn:aws:route53-recovery-control::<account>:controlpanel/<panel-id>/routingcontrol/<rc-id>'}, 'HealthCheckVersion': 1}}
Expected: ClientError code 'InvalidInput' with Message "Route53 couldn't get the specified routing control: Routing control <panel-id><rc-id> does not exist in control panel <panel-id>" (ids taken from the submitted ARN), and no health check existing for that ARN afterwards. The control-case create against the LIVE routing control must still be accepted and show up in ListAssociatedRoute53HealthChecks.
(The ARNs, ids and CallerReference above are per-run generated values; the account id and host in the recorded response are environment values and are not part of the requirement.)

Model evidence: CreateHealthCheck (route53) = POST /2013-04-01/healthcheck, 201, input CallerReference (@length 1-64, required) + HealthCheckConfig (required), errors HealthCheckAlreadyExists(409) / InvalidInput(400) / TooManyHealthChecks(400) — InvalidInput is the modeled client-side refusal for an unresolvable RoutingControlArn.

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the behavioral suite simparity-behavioral-aws-v1 (run_behavioral_suite).
3. Cause 1: replay route53__route53-recovery-control-config.delete-routing-control-with-associated-health-check-rejected — create a cluster (poll DEPLOYED), a control panel and a routing control (poll DEPLOYED); create a Route 53 health check of Type RECOVERY_CONTROL naming that routing control; wait until ListAssociatedRoute53HealthChecks reports the health-check id; call DeleteRoutingControl. It must raise ValidationException with Message 'Cannot delete a routing control with associated health checks', leave the control DEPLOYED and leave the health check's config intact. After DeleteHealthCheck clears the association, the same DeleteRoutingControl must succeed.
4. Cause 2: replay route53__route53-recovery-control-config.recovery-control-health-check-for-deleted-routing-control-rejected — create two routing controls, delete one and confirm DescribeRoutingControl reports it gone; call CreateHealthCheck with HealthCheckConfig={'Type': 'RECOVERY_CONTROL', 'RoutingControlArn': <deleted-arn>}. It must raise InvalidInput with "Route53 couldn't get the specified routing control: Routing control <panel-id><routing-control-id> does not exist in control panel <panel-id>", and no health check must exist for that ARN. The same create against the surviving routing control must be accepted and appear in ListAssociatedRoute53HealthChecks.
