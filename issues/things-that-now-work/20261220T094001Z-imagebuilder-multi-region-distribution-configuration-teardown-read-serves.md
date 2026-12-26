Issue-Source: trace-sweep-divergence
Issue-Trace: imagebuilder-distribution-config-multi-region
Issue-Step: teardown#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: imagebuilder-distribution-config-multi-region
Issue-Shape-Id: com.amazonaws.imagebuilder#imagebuilder
Issue-Key: imagebuilder|GetDistributionConfiguration|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.imagebuilder#imagebuilder
Issue-Trace-Services: com.amazonaws.imagebuilder#imagebuilder
Issue-Commit: d7a489c2402521e45ce8a5c4dda6d5d4574ae046

# imagebuilder: multi-region distribution-configuration teardown read serves the bare-ARN not-found wording where the recording requires the resource-labelled template

> _Note: this issue was identified against the code base at commit `d7a489c2402521e45ce8a5c4dda6d5d4574ae046`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDistributionConfiguration

## Description
This issue carries ONE net-new root cause (Cause 1 of 1), found on the wire corpus simparity-wire-aws-v1. Its divergence cluster was marked neither blocked by an unimplemented scaffold stub nor OWNED by any open issue, so nothing already filed carries its replay key. The cluster has exactly 1 member.

RELATED ISSUES, named up front because this cluster is the MIRROR IMAGE of a fix that has already landed, and flipping the shared formatter a further time will simply swap which side fails:
- RESOLVED 20261219T041118Z-imagebuilder-getdistributionconfiguration-not-found-refusal-serves-the-resource.md required the BARE-ARN wording for 6 wire steps across 6 fixtures (standalone create -> delete -> teardown read). Its fix landed and those steps now pass — in this replay none of them is reported. The present cluster is the step that the SAME global flip broke in the other direction, so the two requirements are now both grounded in the wire corpus at once.
- RESOLVED 20261214T162610Z-imagebuilder-wire-replay-getdistributionconfiguration-teardown-read-serves-bare-arn.md required the LABELLED wording for a wire teardown read; it is the earlier incarnation of this same requirement, and it is resolved, so it does NOT cover this cluster.
- OPEN 20261219T195451Z-imagebuilder-reopens-distribution-configuration-not-found-refusal-serves-the.md and OPEN 20261201T123631Z-ec2-iam-imagebuilder-distribution-configuration-not-found-refusal.md both require the LABELLED wording, but from the BEHAVIORAL corpus: their Issue-Trace-Ids name behavioral check ids, not a wire fixture step, so neither carries this cluster's replay key and neither covers it. Their fixer must not close this one by inspection.
- OPEN 20261202T193036Z-ec2-iam-imagebuilder-getdistributionconfiguration-on-a-directly-deleted.md requires the BARE-ARN wording from the behavioral corpus, i.e. the opposite of this cluster.
The global per-resource-type formatter has now been flipped at least eight times in alternating directions (resolved 20261118T174922Z, 20261125T084656Z, 20261130T191241Z, 20261206T102800Z, 20261208T210452Z, 20261213T051757Z, 20261214T162610Z, 20261219T041118Z). Do NOT flip it a ninth time: the recordings demand BOTH templates, so the template must be selected per CALL SITE.

=== Cause 1 of 1: the teardown read of a multi-region distribution configuration is refused with the bare-ARN text instead of AWS's resource-labelled not-found template ===
Fixture: imagebuilder-distribution-config-multi-region, step teardown#6.

AWS: Smithy (services/service-com-amazonaws-imagebuilder-imagebuilder/smithy-model/com-amazonaws-imagebuilder-imagebuilder.json): GetDistributionConfiguration is GET /GetDistributionConfiguration with success code 200 and one required httpQuery member distributionConfigurationArn (target DistributionConfigurationArn, pattern ^arn:aws[^:]*:imagebuilder:[^:]+:(?:[0-9]{12}|aws):distribution-configuration/[a-z0-9-_]+$); its output is requestId plus distributionConfiguration. Its modeled errors are CallRateLimitExceededException (429), ClientException (400), ForbiddenException (403), InvalidRequestException (400), ServiceException (500) and ServiceUnavailableException (503). ResourceNotFoundException is NOT bound to this operation, so the model states nothing about this refusal and the requirement here is recorded behavior only. The recording requires, for this call site's read of a distribution-configuration ARN that no longer exists: HTTP 404 with error code ResourceNotFoundException and message "The following required resource 'DistributionConfiguration' cannot be found: '<distributionConfigurationArn>'." The FIXED text of that template is "The following required resource '", "' cannot be found: '" and "'."; its VARIABLE parts are the resource label of the resource being resolved (DistributionConfiguration here) and the ARN echoed back from the request's distributionConfigurationArn. The partition, region, 12-digit account id and generated configuration name inside any recorded ARN are per-run values that fill that template and are NOT part of the requirement.

Emulator: the HTTP status is correct (404, expected 404) and so is the error code (ResourceNotFoundException); only the message text diverges. The emulator answers the bare-ARN template instead: "The resource ARN '<distributionConfigurationArn>' was not found." — fixed text "The resource ARN '" and "' was not found.", with the request's ARN as its only variable part. The resource label is dropped entirely and the "required resource ... cannot be found" phrasing is replaced wholesale. The replay reports this as $.message value_mismatch on 1 step.

Why: an HTTP status, an error code and an error message are all requirements. A client, deployment tool or operator that matches AWS's fixed not-found text — or that tells an unresolvable REQUIRED REFERENCE apart from a plain read miss by exactly this wording — sees a mismatch on an otherwise correct refusal, and error text captured against the emulator is not portable back to real AWS. Because the divergence falls on a teardown step, scripted cleanup that treats "already gone" as success by matching the labelled message instead reports an unexpected error and leaves a multi-region distribution configuration's teardown looking failed.

Fix: the not-found branch of the GetDistributionConfiguration handler in the imagebuilder service crate and the shared not-found message formatter it calls. The correct fix is NOT another global flip — the resolved issues above prove the wire corpus requires the bare-ARN text for a standalone own read of a directly deleted configuration and the labelled text here, so the formatter must take the template from the CALL SITE / resolution context (own read of a configuration this account deleted standalone -> bare-ARN; resolution of a configuration held as a required reference, as on this multi-region teardown path -> resource-labelled) rather than from one global entry per resource type. File and line citations belong under Traces, never a patch.

Traces: imagebuilder-distribution-config-multi-region#teardown#6 (representative and the cluster's only member).

## Evidence
One replay of the wire corpus simparity-wire-aws-v1 against the emulator built from this checkout: 530 steps total, 478 passed (score_pct 90.2), 47 mismatched, 0 errored, 5 blocked, 61 fixtures replayed, 0 unreplayable, 0 target-not-up, bootstrap_signal false, emulator_up true ("/__admin/health answered 200 and the :39367 data listener accepts") — so imagebuilder answers and this is a fidelity divergence, not a bootstrap gap. get_bootstrap_status reports the imagebuilder crate (service-com-amazonaws-imagebuilder-imagebuilder) bootstrapped and NOTHING pending.

7 divergence clusters were reported. 6 carry a non-empty owned_by and are therefore excluded: logs|DeleteLogGroup (owned by 20261103T165236Z-logs-cloudwatch-logs-deleteloggroup-refuses-an-existing-log-group.md) and four imagebuilder clusters covering the list maxResults bound, the clientToken length refusal and the nextToken/WorkflowExecution refusals (ListContainerRecipes, SendWorkflowStepAction and ListWorkflowStepExecutions x3, all owned by 20261216T234518Z-imagebuilder-5-net-new-divergences-list-maxresults-bound.md). No cluster carried a stub_path. The cluster below is the unowned remainder.

[mismatch] service=imagebuilder | GetDistributionConfiguration | status 404 -> 404 | keys=$.message
  divergence_key: service=imagebuilder|GetDistributionConfiguration|status=404->404|keys=$.message
  fixture: imagebuilder-distribution-config-multi-region
  step:    teardown#6
  affected_count: 1  (affected: imagebuilder-distribution-config-multi-region#teardown#6)
  verdict: mismatch; expected_status 404, actual_status 404
  detail:  $.message: value_mismatch

Expected (recording), reading the deleted multi-region distribution configuration:
  HTTP 404, code ResourceNotFoundException
  message "The following required resource 'DistributionConfiguration' cannot be found: '<distributionConfigurationArn>'."
Observed:
  HTTP 404, code ResourceNotFoundException
  message "The resource ARN '<distributionConfigurationArn>' was not found."   <- DIVERGES

Required template's fixed text: "The following required resource '" + <resource label> + "' cannot be found: '" + <arn echoed from the request> + "'."  —  served template's fixed text: "The resource ARN '" + <arn echoed from the request> + "' was not found." The status and the error code match; only the message text diverges. The ARN printed in the raw replay output (arn:aws:imagebuilder:us-west-2:000000000000:distribution-configuration/sim2real-probe-imagebuilder-ib-dist-multi-ecca2561) is generated per run: its partition, region, account id and generated name fill the template and are not part of the requirement.

Regression context: resolved issue 20261219T041118Z recorded the EXACT inverse (6 wire steps requiring the bare-ARN text while the emulator served the labelled one). Those 6 steps pass in this replay and this one now fails, which is the signature of a single shared formatter having been flipped globally rather than split per call site.

## Steps to Reproduce
1. Build the emulator from this checkout and boot it; confirm /__admin/health answers 200 and the data listener accepts.
2. Replay wire fixture imagebuilder-distribution-config-multi-region, or reproduce it by hand:
   a. imagebuilder CreateDistributionConfiguration(name=<tok>, distributions=[{region: <region-A>, amiDistributionConfiguration: {name: "<tok>-{{ imagebuilder:buildDate }}"}}, {region: <region-B>, amiDistributionConfiguration: {name: "<tok>-{{ imagebuilder:buildDate }}"}}], clientToken=<uuid>) — a configuration distributing to more than one Region — and keep the returned distributionConfigurationArn.
   b. Run the fixture's task steps, then its teardown: DeleteDistributionConfiguration(distributionConfigurationArn=<that arn>).
3. At teardown#6, GetDistributionConfiguration(distributionConfigurationArn=<that same, now dead, arn>).
   Expected (this recording): HTTP 404, x-amzn-errortype ResourceNotFoundException, message "The following required resource 'DistributionConfiguration' cannot be found: '<distributionConfigurationArn>'." with the resource label DistributionConfiguration and the ARN echoed from the request.
   Observed: HTTP 404, ResourceNotFoundException, message "The resource ARN '<distributionConfigurationArn>' was not found.".
4. Before changing anything, reconcile with RESOLVED 20261219T041118Z and 20261214T162610Z and with OPEN 20261219T195451Z, 20261202T193036Z and 20261201T123631Z. Two of those require the bare-ARN text and three require the labelled text, so make the not-found formatter select its template from the CALL SITE / resolution context instead of flipping the single global per-resource-type entry a ninth time.
5. Re-replay the wire corpus and confirm imagebuilder-distribution-config-multi-region#teardown#6 passes AND that the 6 steps fixed by 20261219T041118Z are not re-broken: imagebuilder-create-distribution-configuration-rejects-a-region-entry-with-no-outputs#teardown#6 and #teardown#7, imagebuilder-create-distribution-configuration-rejects-an-unknown-region#teardown#5, imagebuilder-distribution-configuration-accepts-an-empty-distribution-list#teardown#4, imagebuilder-ibp-traj-cleanup-in-dependency-order#task#19, imagebuilder-ibp-traj-distribution-config-mistakes#teardown#9.
