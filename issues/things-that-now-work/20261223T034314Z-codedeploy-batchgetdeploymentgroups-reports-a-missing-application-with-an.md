Issue-Source: trace-sweep-divergence
Issue-Trace: batch-get-deployment-groups-after-application-delete
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: batch-get-deployment-groups-after-application-delete
Issue-Shape-Id: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Key: codedeploy|BatchGetDeploymentGroups|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Trace-Services: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Commit: 24af5a461932c8ea5269c68dc50c2f890291b1c3

# CodeDeploy BatchGetDeploymentGroups reports a missing application with an account-scoped message instead of naming the application

> _Note: this issue was identified against the code base at commit `24af5a461932c8ea5269c68dc50c2f890291b1c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetDeploymentGroups

## Description
This bundle has 1 cause.

Cause 1 of 1 - BatchGetDeploymentGroups against an applicationName that does not exist (here: one that was created and then deleted earlier in the same fixture) is refused with the correct error class but the wrong message text.

AWS: Smithy (services/service-com-amazonaws-codedeploy-codedeploy-20141006/smithy-model/com-amazonaws-codedeploy-codedeploy-20141006.json, com.amazonaws.codedeploy#CodeDeploy_20141006): BatchGetDeploymentGroups.applicationName -> ApplicationName, @required, @length(min 1, max 100), @pattern ^[A-Za-z0-9+=,.@_-]*$; modeled error ApplicationDoesNotExistException (errorKind client, httpError 400), documented as "The application does not exist with the user or Amazon Web Services account." The model does not state the sentence, so for the wording this is recorded behavior only: the recording shows CodeDeploy answering HTTP 400, __type ApplicationDoesNotExistException, message 'No application found for name: <applicationName>'. The fixed text of that message is 'No application found for name: ' and its single variable part is the applicationName taken verbatim from the request; the message is scoped to the NAME the caller asked for, never to the caller's account id, and it is singular (one application name per BatchGetDeploymentGroups call, since applicationName is a scalar member).

Emulator: HTTP 400 with the right __type (ApplicationDoesNotExistException) but message 'Applications not found for <accountId>' - plural, scoped to the account rather than the application, and omitting the requested applicationName entirely. The status and error code match; only $.message diverges. (The recorded values 'sim2real-probe-codedeploy-app-17217a7a' and '000000000000' are this run's generated application name and the emulator's account id: the requirement is the template, not these literals.)

Why: the error message is part of the API contract. A client that parses or asserts on CodeDeploy's not-found sentence - tooling that extracts the offending application name from the message to report it, or tests that match 'No application found for name:' - sees text CodeDeploy never returns and cannot tell WHICH application was missing, only which account answered. The account id in the message is also meaningless to a caller who never named an account.

Fix: the BatchGetDeploymentGroups handler's application-lookup path in the codedeploy service (services/service-com-amazonaws-codedeploy-codedeploy-20141006) - when the named application is absent from state it must raise ApplicationDoesNotExistException with the per-name message, interpolating the request's applicationName, rather than reusing an account-scoped plural not-found message.

Related but not covering this: open issue 20261209T141401Z-codedeploy-name-constraint-refusals-return-generic-framework-validation.md covers CodeDeploy @length/@pattern/@required constraint refusals carrying generic Smithy validation text; this cause is a state lookup (the name is well-formed and simply absent) on an operation that issue does not list, so it is filed separately.

Traces: batch-get-deployment-groups-after-application-delete#task#4.

## Evidence
Replayed corpus simparity-wire-aws-v1 against the booted emulator (emulator_up=true, 1162 steps, 23 mismatched). Cluster service=codedeploy, operation=BatchGetDeploymentGroups, verdict=mismatch, divergence_key codedeploy|BatchGetDeploymentGroups|status=400->400|keys=$.message, 1 affected step.

Cause 1 (batch-get-deployment-groups-after-application-delete#task#4): expected status 400, got 400; $.__type matched (ApplicationDoesNotExistException); $.message value_mismatch - expected 'No application found for name: sim2real-probe-codedeploy-app-17217a7a' (fixed text 'No application found for name: ' + the applicationName from the request), got 'Applications not found for 000000000000' (fixed text 'Applications not found for ' + the emulator's account id).

## Steps to Reproduce
1. Boot the emulator and point an AWS SDK/CLI codedeploy client at it.
2. CreateApplication(applicationName='probe-app', computePlatform='Server'), then DeleteApplication(applicationName='probe-app') - or simply pick any applicationName that was never created.
3. Call BatchGetDeploymentGroups(applicationName='probe-app', deploymentGroupNames=['dg-1']).
4. Expect HTTP 400, __type ApplicationDoesNotExistException, message 'No application found for name: probe-app'.
5. Observe HTTP 400, __type ApplicationDoesNotExistException, message 'Applications not found for <accountId>' - the requested application name is absent and the message is account-scoped and plural.
6. Re-replay fixture batch-get-deployment-groups-after-application-delete step task#4 to confirm the fix.
