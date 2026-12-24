Issue-Source: trace-sweep-divergence
Issue-Trace: amplifygen3-environment-access-control-disable-and-list
Issue-Step: task#14
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifygen3-environment-access-control-disable-and-list
Issue-Shape-Id: com.amazonaws.amplifygen3#Omega
Issue-Key: amplifygen3|DisableAccessControl|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.amplifygen3#Omega
Issue-Trace-Services: com.amazonaws.amplifygen3#Omega
Issue-Commit: 54f49f8e542e6b842083836fb740ad055fafcf67

# amplifygen3 DisableAccessControl environment-not-found message uses non-AWS wording

> _Note: this issue was identified against the code base at commit `54f49f8e542e6b842083836fb740ad055fafcf67`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DisableAccessControl

## Description
Cause 1 of 1: DisableAccessControl against an environment name that does not exist under an existing app returns the correct status and error type but an error message the service never emits.

AWS: Smithy services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json - DisableAccessControl (DELETE /apps/{AppName}/environments/{EnvironmentName}/access-control, AppName and EnvironmentName are @required httpLabel members) models ResourceNotFoundException with httpError 404. The recorded response for an unknown environment of a known app is 404 ResourceNotFoundException with the service's environment-not-found template, as the recording shows it: "Environment with name '<environmentName>' not found in app '<appName>'". Fixed text: "Environment with name '", "' not found in app '", and the closing "'". Variable parts: <environmentName> and <appName>, taken verbatim from the request's URI labels. The particular generated app/environment names in the recording are per-run values that merely fill those slots and are not part of the requirement.

Emulator: answers 404 (status and error type correct) with a message of its own invention - 'The app <appName> has no environment named <environmentName>.' - dropping AWS's single quotes, reversing the order of the two names, and appending a trailing period AWS does not emit.

Why: a client that surfaces, logs, or matches on the message sees text AWS never produces. Because an unknown APP and an unknown ENVIRONMENT both arrive as ResourceNotFoundException with the same 404, message-substring matching is the only way a client can tell them apart; the emulator's wording defeats that, and golden-file/message assertions fail.

Fix: the not-found error-construction path of the DisableAccessControl handler - better, the shared app/environment lookup helper it calls - so the message is built from AWS's environment-not-found template with the requested environment and app names interpolated in AWS's order.

Related: open issue 20261217T133139Z-amplifygen3-app-and-environment-not-found-and-conflict.md reports the same wrong template for GetApp / DeleteApp / CreateApp / GetEnvironment / CreateEnvironment, but it does not cover the DisableAccessControl refusal path and the replay reports this cluster as unowned, so it is filed separately here.

Traces: amplifygen3-environment-access-control-disable-and-list#task#14.

## Evidence
Replay verdict: mismatch. expected_status 404, actual_status 404 - only $.message diverges.

  expected: "Environment with name '<environmentName>' not found in app '<appName>'"
  actual:   'The app <appName> has no environment named <environmentName>.'

Recorded cluster detail (fixture amplifygen3-environment-access-control-disable-and-list, step task#14, affected_count 1):
  $.message: value_mismatch (expected "Environment with name 'absent-5b96313f' not found in app 'sim2real-probe-ag3-3a871a20'", got 'The app sim2real-probe-ag3-3a871a20 has no environment named absent-5b96313f.')

Fixed vs variable: "Environment with name '", "' not found in app '" and the trailing quote are AWS's fixed text; the environment name and app name are the variable parts and come from the request URI. The emulator interpolates the right names into the wrong template.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Create an app and at least one environment under it (fixture amplifygen3-environment-access-control-disable-and-list does this in its earlier steps).
3. Call DisableAccessControl - DELETE /apps/<existingApp>/environments/<environmentThatDoesNotExist>/access-control (step task#14).
4. Observe the response is 404 ResourceNotFoundException (correct) but $.message reads 'The app <appName> has no environment named <environmentName>.' instead of AWS's "Environment with name '<environmentName>' not found in app '<appName>'".
