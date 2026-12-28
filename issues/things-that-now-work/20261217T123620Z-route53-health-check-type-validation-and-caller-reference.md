Issue-Source: trace-sweep-divergence
Issue-Trace: route53-create-health-check-alarm-and-calculated-child-references-rejected
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53-create-health-check-alarm-and-calculated-child-references-rejected route53-create-health-check-fields-foreign-to-type-rejected route53-create-health-check-string-match-empty-search-string-accepted route53-list-health-checks-marker-length-edge route53-update-health-check-insufficient-data-status-enum
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|CreateHealthCheck|4xx->2xx|$.ErrorResponse
Issue-Key: route53|CreateHealthCheck|4xx->2xx|status
Issue-Key: route53|CreateHealthCheck|2xx->4xx|$.CreateHealthCheckResponse
Issue-Key: route53|CreateHealthCheck|2xx->4xx|$headers.location
Issue-Key: route53|CreateHealthCheck|2xx->4xx|status
Issue-Key: route53|CreateHealthCheck|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: route53|CreateHealthCheck|4xx->4xx|status
Issue-Key: route53|ListHealthChecks|2xx->4xx|$.ListHealthChecksResponse
Issue-Key: route53|ListHealthChecks|2xx->4xx|status
Issue-Key: route53|UpdateHealthCheck|4xx->2xx|$.ErrorResponse
Issue-Key: route53|UpdateHealthCheck|4xx->2xx|status
Issue-Key: route53|GetHealthCheck|2xx->2xx|$.GetHealthCheckResponse.HealthCheck.HealthCheckVersion
Issue-Related: 20261217T123620Z-route53-refusal-messages-are-emulator-authored-and-diverge.md
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 605bab79fa2006255a57bf0bf551c42fad8be581

# route53 health-check type validation and caller-reference precedence diverge on create, update and list

> _Note: this issue was identified against the code base at commit `605bab79fa2006255a57bf0bf551c42fad8be581`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHealthCheck

## Description
Seven net-new causes in service route53 on the health-check surface: type-specific validations AWS performs are missing, a validation AWS does not perform is applied, the caller-reference conflict takes precedence over input validation, and a marker at its modelled maximum length is refused. Each cause is numbered with its own fixture/step; all seven must be closed before submitting.

Cause 1 of 7: CreateHealthCheck accepts a CLOUDWATCH_METRIC check whose AlarmIdentifier names an alarm that does not exist.
AWS: Smithy: CreateHealthCheck POST /2013-04-01/healthcheck code 201, errors {HealthCheckAlreadyExists 409, InvalidInput 400, TooManyHealthChecks 400}. A CLOUDWATCH_METRIC health check whose AlarmIdentifier names no existing CloudWatch alarm is refused 400 InvalidInput "The specified CloudWatch alarm doesn't exist. Name: <alarm name>, region: <region>" — fixed text with the alarm name and region taken from the request's AlarmIdentifier — and no health check is created.
Emulator: 201, the health check is created and the caller reference consumed. Open issue 20261216T221208Z-cloudwatch-route53-2-net-new-causes-updatehealthcheck-accepts.md reports the UpdateHealthCheck form of this gap and carries no replay key for this step.
Why: a client typo'ing an alarm name gets a health check that evaluates nothing instead of an error, and the created check then blocks the correct create with a 409 (cause 2).
Fix: the CreateHealthCheck handler's CLOUDWATCH_METRIC validation — resolve the AlarmIdentifier against CloudWatch before creating state.
Traces: route53-create-health-check-alarm-and-calculated-child-references-rejected#task#2 (cluster also covers route53-create-health-check-fields-foreign-to-type-rejected#task#4).

Cause 2 of 7: the subsequent valid CLOUDWATCH_METRIC create is refused 409 HealthCheckAlreadyExists instead of 201.
AWS: the valid create answers 201 with the HealthCheck (CallerReference, HealthCheckConfig echoing Type, AlarmIdentifier, InsufficientDataHealthStatus, Inverted/Disabled defaults), HealthCheckVersion 1, the copied CloudWatchAlarmConfiguration, and a Location header (Location is @required on the output).
Emulator: 409 HealthCheckAlreadyExists, no body and no Location — because cause 1 already consumed the caller reference with a check AWS never created.
Why: the caller cannot create the health check at all; its idempotency token is burned by a request that should have been refused.
Fix: closes with cause 1 (no state may be created for a refused request); re-replay this step to confirm.
Traces: route53-create-health-check-alarm-and-calculated-child-references-rejected#task#4 (cluster also covers route53-create-health-check-fields-foreign-to-type-rejected#task#12).

Cause 3 of 7: fields foreign to the health-check Type are not refused, and the caller-reference conflict answers instead.
AWS: a TCP health check that also carries ResourcePath is refused 400 InvalidInput 'TCP health checks must not have a resource path specified.' — fixed text, nothing interpolated — and likewise for the other type/field combinations AWS rejects; nothing is created, so the caller reference stays free for the next attempt.
Emulator: 409 HealthCheckAlreadyExists 'A different health check has already been created with the specified caller reference. If that health check has been deleted, Route 53 will still maintain the caller reference for a number of days.' — the request is never validated because an earlier (wrongly accepted) create already took the reference, and the conflict check runs before input validation.
Why: six distinct refusals in one fixture are replaced by one conflict, so a client learns nothing about the field it got wrong; and even with a fresh reference, validation must precede the conflict check so the refusal names the real fault.
Fix: the CreateHealthCheck handler's per-Type field validation (which members are permitted for each HealthCheckConfig.Type) and the ordering of input validation before the caller-reference conflict lookup.
Traces: route53-create-health-check-fields-foreign-to-type-rejected#task#5 (cluster also covers that fixture's task#6, task#7, task#8, task#9 and task#10).

Cause 4 of 7: an HTTP_STR_MATCH health check with an empty SearchString is refused where AWS accepts it.
AWS: Smithy: SearchString @length min 0 max 255 — an empty string is inside the facet. The recorded response is 201 with the HealthCheck echoing SearchString as an empty element, HealthCheckVersion 1 and a Location header.
Emulator: 400, no body, no Location.
Why: a legitimate create is impossible; a client that clears a search string (the documented way to match any body) is refused outright.
Fix: the CreateHealthCheck handler's HTTP_STR_MATCH validation — SearchString must be accepted empty, per its @length min 0.
Traces: route53-create-health-check-string-match-empty-search-string-accepted#task#5.

Cause 5 of 7: ListHealthChecks refuses a Marker at the modelled maximum length.
AWS: Smithy: ListHealthChecks GET /2013-04-01/healthcheck, Marker -> PageMarker @length 0..64 (httpQuery 'marker'), errors {IncompatibleVersion 400, InvalidInput 400}. A 64-character marker is inside the facet; the recorded response is 200 echoing Marker and MaxItems.
Emulator: 400 with no ListHealthChecksResponse body.
Why: the boundary value of the paging token is rejected, so a paging loop that happens to be handed a maximum-length marker stops with a 400 instead of returning its page.
Fix: the ListHealthChecks query-parameter validation — the Marker length bound must be inclusive of 64.
Traces: route53-list-health-checks-marker-length-edge#task#2.

Cause 6 of 7: UpdateHealthCheck accepts InsufficientDataHealthStatus on a CALCULATED health check.
AWS: Smithy: UpdateHealthCheck POST /2013-04-01/healthcheck/{HealthCheckId}, errors {HealthCheckVersionMismatch 409, InvalidInput 400, NoSuchHealthCheck 404}. Setting InsufficientDataHealthStatus on a CALCULATED check is refused 400 InvalidInput 'Invalid parameter : Calculated health checks must not have an insufficient data health status specified.' — fixed text, nothing interpolated — and the health check is unchanged.
Emulator: 200; the update is applied.
Why: a member that has no meaning for the check's type is silently stored, so the check's reported configuration is one AWS would never serve.
Fix: UpdateHealthCheck's per-Type field validation (shares the table cause 3 needs).
Traces: route53-update-health-check-insufficient-data-status-enum#task#3.

Cause 7 of 7: HealthCheckVersion is bumped by the update AWS refuses.
AWS: because the update of cause 6 is refused, GetHealthCheck still reports HealthCheckVersion 1 — the version counts only applied updates.
Emulator: GetHealthCheck reports HealthCheckVersion 2.
Why: the version is the optimistic-concurrency token a client passes back on UpdateHealthCheck; a version incremented by a refused request desynchronises every holder of the previous value and makes their next conditional update fail with HealthCheckVersionMismatch.
Fix: closes with cause 6 (the version must advance only when state changes); re-replay this step to confirm.
Traces: route53-update-health-check-insufficient-data-status-enum#task#4.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (780/894 steps passed, bootstrap_signal=false, 58 divergence clusters).

Cause 1 — route53-create-health-check-alarm-and-calculated-child-references-rejected#task#2, CreateHealthCheck, expected 400 / actual 201: $.ErrorResponse missing — expected {'Error': {'Type': 'Sender', 'Code': 'InvalidInput', 'Message': "The specified CloudWatch alarm doesn't exist. Name: sim2real-probe-r53none-4c15237f, region: us-west-2"}} (affected_count 2).
Cause 2 — same fixture#task#4, CreateHealthCheck, expected 201 / actual 409: $.CreateHealthCheckResponse missing (expected HealthCheck with CallerReference, HealthCheckConfig{Type CLOUDWATCH_METRIC, AlarmIdentifier{Region, Name}, InsufficientDataHealthStatus LastKnownStatus, Inverted false, Disabled false}, HealthCheckVersion '1', CloudWatchAlarmConfiguration{...}), $headers.location missing (affected_count 2).
Cause 3 — route53-create-health-check-fields-foreign-to-type-rejected#task#5, CreateHealthCheck, expected 400 / actual 409: Code expected 'InvalidInput', got 'HealthCheckAlreadyExists'; Message expected 'TCP health checks must not have a resource path specified.', got 'A different health check has already been created with the specified caller reference. If that health check has been deleted, Route 53 will still maintain the caller reference for a number of days.' (affected_count 6 — task#5..task#10).
Cause 4 — route53-create-health-check-string-match-empty-search-string-accepted#task#5, CreateHealthCheck, expected 201 / actual 400: $.CreateHealthCheckResponse missing (expected HealthCheckConfig{Port 443, Type HTTP_STR_MATCH, ResourcePath '/', FullyQualifiedDomainName <host>, SearchString '', RequestInterval 30, FailureThreshold 3, MeasureLatency false, Inverted false, Disabled false, EnableSNI false}, HealthCheckVersion '1'), $headers.location missing.
Cause 5 — route53-list-health-checks-marker-length-edge#task#2, ListHealthChecks, expected 200 / actual 400: $.ListHealthChecksResponse missing (expected {'Marker': '<64-char marker>', 'MaxItems': '1'}).
Cause 6 — route53-update-health-check-insufficient-data-status-enum#task#3, UpdateHealthCheck, expected 400 / actual 200: $.ErrorResponse missing — expected {'Error': {'Type': 'Sender', 'Code': 'InvalidInput', 'Message': 'Invalid parameter : Calculated health checks must not have an insufficient data health status specified.'}}.
Cause 7 — route53-update-health-check-insufficient-data-status-enum#task#4, GetHealthCheck, 200/200: $.GetHealthCheckResponse.HealthCheck.HealthCheckVersion expected '1', got '2'.

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): CreateHealthCheck POST /2013-04-01/healthcheck code 201, CallerReference -> HealthCheckNonce @length 1..64, output Location @required @httpHeader Location, errors {HealthCheckAlreadyExists 409, InvalidInput 400, TooManyHealthChecks 400}; UpdateHealthCheck SearchString @length 0..255, InsufficientDataHealthStatus enum, errors {HealthCheckVersionMismatch 409, InvalidInput 400, NoSuchHealthCheck 404}; ListHealthChecks Marker -> PageMarker @length 0..64 @httpQuery marker, errors {IncompatibleVersion 400, InvalidInput 400}.

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1/2: fixture route53-create-health-check-alarm-and-calculated-child-references-rejected, steps task#2 and task#4 — CreateHealthCheck Type=CLOUDWATCH_METRIC naming a non-existent alarm (expect 400 InvalidInput with the alarm name and region in the message and NO health check created), then the valid create with the same caller reference (expect 201 with a Location header).
4. Cause 3: fixture route53-create-health-check-fields-foreign-to-type-rejected, step task#5 — CreateHealthCheck Type=TCP carrying ResourcePath; expect 400 InvalidInput 'TCP health checks must not have a resource path specified.'
5. Cause 4: fixture route53-create-health-check-string-match-empty-search-string-accepted, step task#5 — CreateHealthCheck Type=HTTP_STR_MATCH with an empty SearchString; expect 201.
6. Cause 5: fixture route53-list-health-checks-marker-length-edge, step task#2 — GET /2013-04-01/healthcheck?marker=<64 characters>&maxitems=1; expect 200.
7. Cause 6/7: fixture route53-update-health-check-insufficient-data-status-enum, steps task#3 and task#4 — UpdateHealthCheck on a CALCULATED check with InsufficientDataHealthStatus (expect 400 InvalidInput), then GetHealthCheck (HealthCheckVersion must still be 1).
