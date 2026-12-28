Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatch-event-destination-dimension-ceiling-on-create-and-update
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatch-event-destination-dimension-ceiling-on-create-and-update sesv2-cloudwatch-destination-dimension-charset-and-length sesv2-cloudwatch-destination-dimension-count-limit sesv2-cloudwatch-destination-email-header-reserved-names-rejected sesv2-cloudwatch-event-destination-dimension-limit-on-create sesv2-configuration-set-event-destination-count-limit sesv2-event-destination-cloudwatch-dimension-count-boundary sesv2-event-destination-definition-names-exactly-one-target sesv2-event-destination-dimension-name-and-value-bounds sesv2-cloudwatch-event-destination-dimension-limit-on-update
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Key: sesv2|CreateConfigurationSetEventDestination|4xx->2xx|$
Issue-Key: sesv2|CreateConfigurationSetEventDestination|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: sesv2|CreateConfigurationSetEventDestination|4xx->2xx|status
Issue-Key: sesv2|UpdateConfigurationSetEventDestination|4xx->2xx|$
Issue-Key: sesv2|UpdateConfigurationSetEventDestination|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: sesv2|UpdateConfigurationSetEventDestination|4xx->2xx|status
Issue-Key: sesv2|GetConfigurationSetEventDestinations|2xx->2xx|$.EventDestinations[*]
Issue-Key: sesv2|GetConfigurationSetEventDestinations|2xx->2xx|$.EventDestinations[*].CloudWatchDestination.DimensionConfigurations[*].DimensionName
Issue-Key: sesv2|GetConfigurationSetEventDestinations|2xx->2xx|$.EventDestinations
Issue-Key: sesv2|GetConfigurationSetEventDestinations|2xx->2xx|$.EventDestinations[*].CloudWatchDestination.DimensionConfigurations[*]
Issue-Key: sesv2|GetConfigurationSetEventDestinations|2xx->2xx|$.EventDestinations[*].MatchingEventTypes[*]
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: 51816ea51eb2129848ca81335493d1be042a636a

# SESv2 CloudWatch event destination dimension validation is not enforced

> _Note: this issue was identified against the code base at commit `51816ea51eb2129848ca81335493d1be042a636a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConfigurationSetEventDestination

## Description
SESv2 accepts CloudWatch event-destination dimension configurations that AWS refuses: the per-destination dimension ceiling, the DimensionName charset/length rule and the reserved EMAIL_HEADER names are all unchecked on both the create and the update path, and the illegal destinations are then persisted and served back by GetConfigurationSetEventDestinations. This issue bundles 10 causes; all ten must be closed before submitting.

Cause 1 of 10 - CreateConfigurationSetEventDestination accepts a CloudWatchDestination that violates the dimension rules.
AWS: Smithy CreateConfigurationSetEventDestination input {ConfigurationSetName (httpLabel, required), EventDestinationName (required), EventDestination -> EventDestinationDefinition (required)}, errors AlreadyExistsException(400), BadRequestException(400) 'The input you provided is invalid.', LimitExceededException(400), NotFoundException(404). CloudWatchDestination.DimensionConfigurations is a required list of CloudWatchDimensionConfiguration {DimensionName (required), DimensionValueSource (required), DefaultDimensionValue (required)}; the Smithy doc for DimensionName states it 'can only contain ASCII letters (a-z, A-Z), numbers (0-9), underscores (_), or dashes (-)' and 'can contain no more than 255 characters'. The per-destination ceiling is service-side (recorded behavior only): a destination carrying 11 dimension configurations is refused HTTP 400 with message 'CloudWatch destinations cannot have more than 10 dimensions.' - that text is entirely fixed, it carries no request value - and an x-amzn-errortype header naming the error class. The recordings refuse the same way, with their own message for each rule, when a DimensionName contains a character outside the charset (e.g. a period), when a DimensionName or DefaultDimensionValue exceeds its length ceiling, and when DimensionValueSource is EMAIL_HEADER with a reserved header name such as From or Return-Path; in every case the event destination is NOT created.
Emulator: every one of these creates answers HTTP 200 with an empty body, no message and no x-amzn-errortype header at all, and the destination is stored.
Why: a client that uses the API to validate its metric dimensioning gets no error here and then fails against AWS; worse, dimensions AWS would never publish (over-limit, illegal names, reserved headers) end up in the emulator's state and in its CloudWatch publication path.
Fix: the CreateConfigurationSetEventDestination handler's EventDestinationDefinition validation - validate CloudWatchDestination.DimensionConfigurations (count, each DimensionName's charset and length, each DefaultDimensionValue's charset and length, and the reserved EMAIL_HEADER names) before the destination is inserted into state.
Traces: cloudwatch-event-destination-dimension-ceiling-on-create-and-update#task#3 (representative; 16 steps in the cluster, spanning the count, charset/length and reserved-header fixtures).

Cause 2 of 10 - UpdateConfigurationSetEventDestination accepts the same illegal dimension configurations.
AWS: the update path applies the identical validation; a destination updated to 11 dimension configurations is refused HTTP 400 with 'CloudWatch destinations cannot have more than 10 dimensions.' and the previously stored destination is left unchanged.
Emulator: the update answers HTTP 200 with an empty body, no message and no x-amzn-errortype header, and overwrites the stored destination with the illegal configuration.
Why: a refusal that AWS makes atomic instead mutates live state, so a client that catches the error and keeps using the old destination is working against a destination that silently changed.
Fix: the UpdateConfigurationSetEventDestination handler must run the same shared EventDestinationDefinition validator as the create path, ahead of any mutation.
Traces: cloudwatch-event-destination-dimension-ceiling-on-create-and-update#task#4 (5 steps in the cluster).

Cause 3 of 10 - GetConfigurationSetEventDestinations serves the destination AWS never created (ceiling fixture).
AWS: after the over-limit create and update are refused, the read returns only the legal destination (ten dimension configurations, Enabled true, MatchingEventTypes as created).
Emulator: the read returns the eleven-dimension destination that Cause 1/2 wrongly accepted, so the whole EventDestinations entry differs - a different destination name and an eleventh DimensionConfiguration that should not exist.
Why: the read path is how a client confirms its event-destination state; it reports a configuration AWS would never hold.
Fix: no separate fix in the serializer - it follows from Causes 1 and 2, but it must be re-replayed to confirm the state is clean.
Traces: cloudwatch-event-destination-dimension-ceiling-on-create-and-update#task#5.

Cause 4 of 10 - the charset/length fixture's read shows four illegal destinations persisted.
AWS: only the destination whose DimensionName and DefaultDimensionValue satisfy the charset and length rules exists after the probe.
Emulator: GetConfigurationSetEventDestinations returns extra entries holding a DimensionName containing a period, a DimensionName longer than the 255-character ceiling and a DefaultDimensionValue longer than its ceiling.
Why: same as Cause 3, for the charset and length rules specifically.
Fix: follows from Cause 1's DimensionName/DefaultDimensionValue validation.
Traces: sesv2-cloudwatch-destination-dimension-charset-and-length#task#7.

Cause 5 of 10 - the dimension-count fixture's read shows the eleven-dimension destination persisted.
AWS: the read returns only the destination with ten dimension configurations.
Emulator: an extra EventDestinations entry carries eleven dimension configurations (dim01..dim11).
Why: same as Cause 3, for the count ceiling.
Fix: follows from Cause 1.
Traces: sesv2-cloudwatch-destination-dimension-count-limit#task#6 (2 steps in the cluster).

Cause 6 of 10 - reserved EMAIL_HEADER dimension names are persisted and read back.
AWS: a CloudWatchDimensionConfiguration with DimensionValueSource EMAIL_HEADER may not name a reserved SMTP header; the recordings keep only the destination dimensioned on a custom header (X-Campaign-Id), and the destinations dimensioned on From and Return-Path do not exist.
Emulator: GetConfigurationSetEventDestinations returns the From-dimensioned destination in the first slot and an extra Return-Path-dimensioned destination.
Why: a client dimensioning on a reserved header gets a metric estate the emulator permits and AWS rejects.
Fix: follows from Cause 1's reserved-header check.
Traces: sesv2-cloudwatch-destination-email-header-reserved-names-rejected#task#5 (2 steps in the cluster).

Cause 7 of 10 - the same fixture's second read confirms the reserved-header destinations survive.
AWS: the read returns the custom-header destination with DimensionName X-Campaign-Id in the first slot and nothing dimensioned on a reserved header.
Emulator: the first slot's DimensionName is 'From' and the Return-Path destination is still present.
Why: the illegal destinations are not transient - they persist across reads.
Fix: follows from Cause 1.
Traces: sesv2-cloudwatch-destination-email-header-reserved-names-rejected#task#7.

Cause 8 of 10 - after the over-limit create, EventDestinations is a populated list where AWS reports none.
AWS: the refused create leaves the configuration set with NO event destinations, so GetConfigurationSetEventDestinations returns no EventDestinations member at all.
Emulator: the read returns a list holding the eleven-dimension destination (Lane01..Lane11).
Why: a client that reads the destination list to decide whether to retry the create sees a destination that should not exist and skips the retry.
Fix: follows from Cause 1.
Traces: sesv2-cloudwatch-event-destination-dimension-limit-on-create#task#3.

Cause 9 of 10 - the legal ten-dimension destination created under the same name reads back with eleven dimensions.
AWS: the destination holds exactly the ten dimension configurations the accepted create supplied.
Emulator: DimensionConfigurations[10] (Lane11) is still present, because the earlier illegal create was never rejected and its state was not replaced.
Why: the stored dimension set does not match the request that created it, so every metric published from it is dimensioned wrongly.
Fix: follows from Cause 1.
Traces: sesv2-cloudwatch-event-destination-dimension-limit-on-create#task#5.

Cause 10 of 10 - a refused over-limit update is applied, replacing both the dimensions and MatchingEventTypes.
AWS: after the over-limit update is refused, the destination still has its pre-update dimension set (two configurations) and its pre-update MatchingEventTypes, whose first entry is BOUNCE.
Emulator: the read shows nine extra DimensionConfigurations (Lane03..Lane11) and MatchingEventTypes[0] changed to DELIVERY - the whole refused update landed.
Why: this is the clearest client-visible harm of Cause 2 - a rejected update silently rewrote which events the destination matches.
Fix: follows from Cause 2 (validate before mutating).
Traces: sesv2-cloudwatch-event-destination-dimension-limit-on-update#task#4.

Related but not covering: open issue 20261217T070027Z-cloudwatch-sesv2-the-account-wide-aws-ses-send.md reports the DefaultDimensionValue CHARSET check missing on Update (a behavioral check); it does not carry any of the replay keys above, and the dimension COUNT ceiling, the DimensionName charset/length rule and the reserved EMAIL_HEADER names are not in it. Open issue 20261026T031713Z-cloudwatch-ses-sesv2-createconfigurationseteventdestination-is-an-unimplemented-scaffold.md describes a 501 stub; the operation now answers 200, so it does not cover these.

## Evidence
Replay of simparity-wire-aws-v1 (81 fixtures, 495 steps, 418 passed, 77 mismatched; emulator up, /__admin/health 200).

Cause 1 (cluster of 16 steps, representative cloudwatch-event-destination-dimension-ceiling-on-create-and-update#task#3, CreateConfigurationSetEventDestination): status expected 400, got 200; body expected {'message': 'CloudWatch destinations cannot have more than 10 dimensions.'}, got {} (empty_body); header x-amzn-errortype expected present (shaped, not asserted literally), got None. Other members of the cluster: sesv2-cloudwatch-destination-dimension-charset-and-length#task#2..#5, sesv2-cloudwatch-destination-dimension-count-limit#task#4, sesv2-cloudwatch-destination-email-header-reserved-names-rejected#task#2/#3, sesv2-cloudwatch-event-destination-dimension-limit-on-create#task#2, sesv2-configuration-set-event-destination-count-limit#task#12, sesv2-event-destination-cloudwatch-dimension-count-boundary#task#3, sesv2-event-destination-definition-names-exactly-one-target#task#3/#4, sesv2-event-destination-dimension-name-and-value-bounds#task#3/#4/#5.

Cause 2 (cluster of 5 steps, representative ...#task#4, UpdateConfigurationSetEventDestination): status expected 400, got 200; expected {'message': 'CloudWatch destinations cannot have more than 10 dimensions.'}, got {}; x-amzn-errortype missing.

Cause 3 (...#task#5, GetConfigurationSetEventDestinations): $.EventDestinations[0] expected the 10-dimension destination (probe_dim_01..probe_dim_10, Enabled true, MatchingEventTypes [DELIVERY, SEND]); got the eleven-dimension destination instead.

Cause 4 (sesv2-cloudwatch-destination-dimension-charset-and-length#task#7): $.EventDestinations[0] expected the destination whose DimensionName is 'campaign' / 'ses:configuration-set' plus the max-length legal pair; got a destination whose DimensionName is 'camp.aign'. $.EventDestinations[1] expected None, got a destination whose DimensionName is 256 'd' characters. $.EventDestinations[2] and [4] likewise extra.

Cause 5 (sesv2-cloudwatch-destination-dimension-count-limit#task#6, also #task#8): $.EventDestinations[1] expected None, got a destination with DimensionConfigurations dim01..dim11 (11 entries).

Cause 6 (sesv2-cloudwatch-destination-email-header-reserved-names-rejected#task#5, also sesv2-event-destination-definition-names-exactly-one-target#task#5): $.EventDestinations[0] expected the EMAIL_HEADER destination on DimensionName 'X-Campaign-Id'; got one on 'From'. $.EventDestinations[2] expected None, got one on 'Return-Path'.

Cause 7 (same fixture #task#7): $.EventDestinations[0].CloudWatchDestination.DimensionConfigurations[0].DimensionName expected 'X-Campaign-Id', got 'From'; $.EventDestinations[2] still the 'Return-Path' destination.

Cause 8 (sesv2-cloudwatch-event-destination-dimension-limit-on-create#task#3): $.EventDestinations expected None (absent), got a one-element list holding the destination with Lane01..Lane11.

Cause 9 (same fixture #task#5): $.EventDestinations[0].CloudWatchDestination.DimensionConfigurations[10] expected None, got {'DimensionName': 'Lane11', 'DimensionValueSource': 'MESSAGE_TAG', 'DefaultDimensionValue': 'unset11'}.

Cause 10 (sesv2-cloudwatch-event-destination-dimension-limit-on-update#task#4): DimensionConfigurations[2]..[10] all expected None but present (Lane03..Lane11), and $.EventDestinations[0].MatchingEventTypes[0] expected 'BOUNCE', got 'DELIVERY'.

Smithy reference (services/service-com-amazonaws-sesv2-simpleemailservice-v2): CreateConfigurationSetEventDestination POST /v2/email/configuration-sets/{ConfigurationSetName}/event-destinations, errors AlreadyExistsException/BadRequestException/LimitExceededException(400), NotFoundException(404); CloudWatchDestination.DimensionConfigurations required; DimensionName doc: ASCII letters, numbers, '_' or '-' only, no more than 255 characters.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus; re-replay the fixtures/steps named in Issue-Trace/Issue-Step and trace_ids.
2. Cause 1: CreateConfigurationSet, then CreateConfigurationSetEventDestination whose CloudWatchDestination carries 11 DimensionConfigurations; expect HTTP 400, body {'message': 'CloudWatch destinations cannot have more than 10 dimensions.'} and an x-amzn-errortype header. Repeat with a DimensionName containing a period, with a DimensionName and a DefaultDimensionValue past their length ceilings, and with DimensionValueSource EMAIL_HEADER naming 'From' / 'Return-Path'; each must be refused 400 and create nothing.
3. Cause 2: create a legal destination, then UpdateConfigurationSetEventDestination with 11 DimensionConfigurations; expect the same 400 and the stored destination (dimensions AND MatchingEventTypes) unchanged.
4. Causes 3-10: after each refusal, GetConfigurationSetEventDestinations and assert only the legal destinations are present - no eleventh DimensionConfiguration, no period/over-length DimensionName, no over-length DefaultDimensionValue, no reserved-header dimension, and, where no legal destination was created, no EventDestinations member at all.
