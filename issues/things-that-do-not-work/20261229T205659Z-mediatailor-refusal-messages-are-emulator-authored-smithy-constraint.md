Issue-Source: trace-sweep-divergence
Issue-Trace: mediatailor-channel-playback-mode-enum-refused
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mediatailor-channel-playback-mode-enum-refused mediatailor-function-sequential-executor-runtime mediatailor-function-type-enum-refused-then-stored mediatailor-playback-configuration-ads-interaction-log-opt-in mediatailor-playback-configuration-beaconing-mode-enum-refused mediatailor-playback-configuration-insertion-mode-values mediatailor-prefetch-schedule-recurring-avail-operator mediatailor-function-mapping-blocks-function-delete mediatailor-source-location-vod-and-live-sources
Issue-Shape-Id: com.amazonaws.mediatailor#MediaTailor
Issue-Key: mediatailor|CreateChannel|4xx->4xx|$.message
Issue-Key: mediatailor|PutFunction|4xx->4xx|$.message
Issue-Key: mediatailor|ConfigureLogsForPlaybackConfiguration|4xx->4xx|$.message
Issue-Key: mediatailor|PutPlaybackConfiguration|4xx->4xx|$.message
Issue-Key: mediatailor|CreatePrefetchSchedule|4xx->4xx|$.message
Issue-Key: mediatailor|GetFunction|4xx->4xx|$.message
Issue-Key: mediatailor|GetPlaybackConfiguration|4xx->4xx|$.message
Issue-Key: mediatailor|DescribeSourceLocation|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.mediatailor#MediaTailor
Issue-Trace-Services: com.amazonaws.mediatailor#MediaTailor
Issue-Commit: 33b9e6974ec82f90afa3dcfbeeccaa36591ff688

# mediatailor: refusal messages are emulator-authored Smithy constraint text, not AWS's per-member wording (8 causes)

> _Note: this issue was identified against the code base at commit `33b9e6974ec82f90afa3dcfbeeccaa36591ff688`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutPlaybackConfiguration

## Description
Every MediaTailor refusal body replayed in this corpus carries the right HTTP status but the wrong message. Validation refusals are rendered by a generic Smithy constraint-violation formatter ("N validation error detected: Value 'X' at 'member.path' failed to satisfy constraint: Member must satisfy enum value set: [...]"), and not-found refusals are rendered by a generic "<Type> <id> not found" formatter. AWS words each of these refusals per member/per resource, and the message is a requirement of the error class. 8 causes.

Cause 1 of 8: CreateChannel - invalid PlaybackMode.
AWS: Smithy: CreateChannel.PlaybackMode is @required and targets enum PlaybackMode with values [LOOP, LINEAR]. Recorded response: 400 with body member `message` holding the fixed sentence "Value for PlaybackMode is not valid." - the whole string is fixed text; AWS does NOT echo the submitted value and does NOT list the accepted set.
Emulator: 400 (status correct) with message "1 validation error detected: Value 'SHUFFLE' at 'playbackMode' failed to satisfy constraint: Member must satisfy enum value set: [LOOP, LINEAR]".
Why: a client that matches on MediaTailor's refusal sentence (or surfaces it to an operator) sees generic framework text naming a lowercased member path that MediaTailor never emits, so refusal-specific handling and log scraping do not fire.
Fix: CreateChannel's input validation in the mediatailor crate - give PlaybackMode its MediaTailor-specific refusal sentence instead of deferring to the shared constraint-message formatter.
Traces: mediatailor-channel-playback-mode-enum-refused#task#1 (and task#2).

Cause 2 of 8: PutFunction - invalid SequentialExecutorConfiguration.Runtime.
AWS: Smithy: PutFunction.SequentialExecutorConfiguration -> SequentialExecutorConfiguration.Runtime is @required, targets enum RuntimeType, documented "Set this to JSONata". Recorded response: 400 with message "sequentialExecutorConfiguration.runtime must be one of [JSONATA], got 'JAVASCRIPT'". Fixed text: "<member path> must be one of [", "], got '", "'"; variable parts: the camelCase member path of the offending member, the accepted value set, and the value taken from the request.
Emulator: 400 with "1 validation error detected: Value 'JAVASCRIPT' at 'sequentialExecutorConfiguration.runtime' failed to satisfy constraint: Member must satisfy enum value set: [JSONATA]".
Why: same member, entirely different sentence - clients keyed on the MediaTailor phrasing cannot classify the refusal.
Fix: PutFunction's validation path.
Traces: mediatailor-function-sequential-executor-runtime#task#4; also mediatailor-function-type-enum-refused-then-stored#task#1 and #task#5.

Cause 3 of 8: ConfigureLogsForPlaybackConfiguration - invalid AdsInteractionLog.PublishOptInEventTypes member.
AWS: Smithy: ConfigureLogsForPlaybackConfiguration.AdsInteractionLog carries the opt-in event type list. Recorded response: 400 with message "You are using an invalid value for PublishOptInEventTypes More information on valid values can be found here: https://docs.aws.amazon.com/mediatailor/latest/apireference/API_Operations.html" - the entire sentence is fixed text (including the missing period before "More"); it names only the member, and echoes neither the offending value nor the accepted set.
Emulator: 400 with "1 validation error detected: Value 'RAW_TRACKING_EVENT' at 'adsInteractionLog.publishOptInEventTypes.2.member' failed to satisfy constraint: Member must satisfy enum value set: [RAW_ADS_RESPONSE, RAW_ADS_REQUEST, ...]".
Why: the emulator leaks an internal list-index member path and the whole enum set in a message AWS deliberately keeps short and documentation-pointing.
Fix: ConfigureLogsForPlaybackConfiguration's validation path.
Traces: mediatailor-playback-configuration-ads-interaction-log-opt-in#task#4.

Cause 4 of 8: PutPlaybackConfiguration - invalid BeaconingConfiguration.ClientSide.ReportingMode.
AWS: Smithy: ClientSideBeaconingConfiguration.ReportingMode is @required and targets enum ClientSideBeaconingMode. Recorded response: 400 with message "ReportingMode has an invalid value. Accepted values are: ['DISABLED', 'INSIGHTS', 'PROXY']". Fixed text: "ReportingMode has an invalid value. Accepted values are: [" + the accepted-value list, each quoted and comma-separated, + "]". Note AWS's live accepted set includes PROXY, which the checked-in model's ClientSideBeaconingMode does not enumerate - the recording is authoritative here, so the refusal must name the three-value set (and PROXY should not itself be refused).
Emulator: 400 with "1 validation error detected: Value 'ENABLED' at 'beaconingConfiguration.clientSide.reportingMode' failed to satisfy constraint: Member must satisfy enum value set: [DISABLED, INSIGHTS]".
Why: both the sentence and the advertised accepted set are wrong, so a client told which values to retry with is told the wrong ones.
Fix: PutPlaybackConfiguration's validation path and the ClientSideBeaconingMode value set it validates against.
Traces: mediatailor-playback-configuration-beaconing-mode-enum-refused#task#1 (and #task#5); mediatailor-playback-configuration-insertion-mode-values#task#3.

Cause 5 of 8: CreatePrefetchSchedule - invalid recurring avail-matching-criteria operator.
AWS: Smithy: CreatePrefetchSchedule.RecurringPrefetchConfiguration -> RecurringConsumption.AvailMatchingCriteria[].Operator targets enum Operator with the single value [EQUALS]. Recorded response: 400 with message "recurringPrefetchConfiguration.recurringConsumption.availMatchingCriteria[0].operator must be EQUALS, not NOT_EQUALS". Fixed text: "<member path> must be EQUALS, not <submitted value>"; the list element is addressed with a ZERO-BASED bracket index (`availMatchingCriteria[0]`), and the submitted value comes from the request.
Emulator: 400 with "1 validation error detected: Value 'NOT_EQUALS' at 'recurringPrefetchConfiguration.recurringConsumption.availMatchingCriteria.1.member.operator' failed to satisfy constraint: Member must satisfy enum value set: [EQUALS]" - a different sentence AND a different path convention (one-based dotted `.1.member.` instead of zero-based `[0]`).
Why: the message points the caller at element 1 of the list when the offending element is element 0, so the caller edits the wrong criterion.
Fix: CreatePrefetchSchedule's validation path, plus the list-element path rendering shared by the constraint formatter.
Traces: mediatailor-prefetch-schedule-recurring-avail-operator#task#4.

Cause 6 of 8: GetFunction - unknown function.
AWS: Smithy: GetFunction GET /function/{FunctionId}. Recorded response: 404 with message "Function sim2real_probe_mt_fmd_d621f604 for customer 000000000000 not found". Fixed text: "Function ", " for customer ", " not found"; variable parts: the FunctionId from the request URI and the caller's AWS account id.
Emulator: 404 (status correct) with message "Function sim2real_probe_mt_fmd_d621f604 not found" - the " for customer <accountId>" clause is dropped entirely.
Why: the account clause is how a caller distinguishes "no such function in THIS account" from a cross-account lookup; its absence changes the diagnostic.
Fix: GetFunction's not-found message builder.
Traces: mediatailor-function-mapping-blocks-function-delete#task#8; also mediatailor-function-sequential-executor-runtime#task#5 and #task#9, mediatailor-function-type-enum-refused-then-stored#task#2 and #task#8.

Cause 7 of 8: GetPlaybackConfiguration - unknown playback configuration.
AWS: Smithy: GetPlaybackConfiguration GET /playbackConfiguration/{Name}. Recorded response: 404 with message "configuration sim2real-probe-mediatailor-pc-2e614f83 not found for awsAccountId: 000000000000". Fixed text: "configuration " (lowercase), " not found for awsAccountId: "; variable parts: the Name from the request URI and the caller's account id.
Emulator: 404 with message "PlaybackConfiguration sim2real-probe-mediatailor-pc-2e614f83 not found" - wrong noun, wrong word order, no account clause.
Why: as above - the emulator's sentence shares no fixed text with AWS's, so message-matching clients misclassify.
Fix: GetPlaybackConfiguration's not-found message builder.
Traces: mediatailor-playback-configuration-beaconing-mode-enum-refused#task#2 (and #task#8); mediatailor-playback-configuration-insertion-mode-values#task#6.

Cause 8 of 8: DescribeSourceLocation - unknown source location.
AWS: Smithy: DescribeSourceLocation GET /sourceLocation/{SourceLocationName}. Recorded response: 404 with message "The specified source-location doesn't exist." - the entire sentence is fixed text; AWS names NO identifier at all for this error class.
Emulator: 404 with message "SourceLocation sim2real-probe-mt-sl-4137c6f4 not found".
Why: the emulator substitutes a templated identifier message where AWS emits a fixed sentence, so any client asserting on the documented sentence fails.
Fix: DescribeSourceLocation's not-found message builder.
Traces: mediatailor-source-location-vod-and-live-sources#task#18.

Related but NOT covering this: the resolved issue "MediaTailor error responses omit message and requestId and answer 400 where AWS answers 404" fixed the status/presence of `message`; the message TEXT of each of the eight refusals above is still the emulator's own.

## Evidence
All eight causes replayed with the expected HTTP status but a diverging `$.message`.

1) CreateChannel (mediatailor-channel-playback-mode-enum-refused#task#1), 400->400:
   expected $.message = 'Value for PlaybackMode is not valid.'
   actual   $.message = "1 validation error detected: Value 'SHUFFLE' at 'playbackMode' failed to satisfy constraint: Member must satisfy enum value set: [LOOP, LINEAR]"

2) PutFunction (mediatailor-function-sequential-executor-runtime#task#4), 400->400:
   expected "sequentialExecutorConfiguration.runtime must be one of [JSONATA], got 'JAVASCRIPT'"
   actual   "1 validation error detected: Value 'JAVASCRIPT' at 'sequentialExecutorConfiguration.runtime' failed to satisfy constraint: Member must satisfy enum value set: [JSONATA]"

3) ConfigureLogsForPlaybackConfiguration (mediatailor-playback-configuration-ads-interaction-log-opt-in#task#4), 400->400:
   expected 'You are using an invalid value for PublishOptInEventTypes More information on valid values can be found here: https://docs.aws.amazon.com/mediatailor/latest/apireference/API_Operations.html'
   actual   "1 validation error detected: Value 'RAW_TRACKING_EVENT' at 'adsInteractionLog.publishOptInEventTypes.2.member' failed to satisfy constraint: Member must satisfy enum value set: [RAW_ADS_RESPONSE, RAW_ADS_REQUEST, RAW_BID_REQUEST, RAW_BID_RESPONSE, PRE_ADS_REQUEST_HOOK_SUMMARY, PRE_ADS_REQUEST_FUNCTION_COMPLETED, POST_ADS_RESPONSE_HOOK_SUMMARY, POST_ADS_RESPONSE_FUNCTION_COMPLETED, PRE_MANIFEST_INSERTION_HOOK_SUMMARY, PRE_MANIFEST_INSERTION_FUNCTION_COMPLETED]"

4) PutPlaybackConfiguration (mediatailor-playback-configuration-beaconing-mode-enum-refused#task#1), 400->400:
   expected "ReportingMode has an invalid value. Accepted values are: ['DISABLED', 'INSIGHTS', 'PROXY']"
   actual   "1 validation error detected: Value 'ENABLED' at 'beaconingConfiguration.clientSide.reportingMode' failed to satisfy constraint: Member must satisfy enum value set: [DISABLED, INSIGHTS]"

5) CreatePrefetchSchedule (mediatailor-prefetch-schedule-recurring-avail-operator#task#4), 400->400:
   expected 'recurringPrefetchConfiguration.recurringConsumption.availMatchingCriteria[0].operator must be EQUALS, not NOT_EQUALS'
   actual   "1 validation error detected: Value 'NOT_EQUALS' at 'recurringPrefetchConfiguration.recurringConsumption.availMatchingCriteria.1.member.operator' failed to satisfy constraint: Member must satisfy enum value set: [EQUALS]"

6) GetFunction (mediatailor-function-mapping-blocks-function-delete#task#8), 404->404:
   expected 'Function <functionId> for customer <accountId> not found'
   actual   'Function <functionId> not found'

7) GetPlaybackConfiguration (mediatailor-playback-configuration-beaconing-mode-enum-refused#task#2), 404->404:
   expected 'configuration <name> not found for awsAccountId: <accountId>'
   actual   'PlaybackConfiguration <name> not found'

8) DescribeSourceLocation (mediatailor-source-location-vod-and-live-sources#task#18), 404->404:
   expected "The specified source-location doesn't exist."
   actual   'SourceLocation <name> not found'

(The identifiers above are this recording's values; the requirement is the fixed text plus the request/state-derived variable parts named in the description.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: POST /channel/{name} with PlaybackMode not in [LOOP, LINEAR] -> fixture mediatailor-channel-playback-mode-enum-refused, step task#1. Compare $.message.
3. Cause 2: PUT /function/{id} with SequentialExecutorConfiguration.Runtime = JAVASCRIPT -> mediatailor-function-sequential-executor-runtime#task#4.
4. Cause 3: PUT /configureLogs/playbackConfiguration with an AdsInteractionLog.PublishOptInEventTypes element outside the accepted set -> mediatailor-playback-configuration-ads-interaction-log-opt-in#task#4.
5. Cause 4: PUT /playbackConfiguration with BeaconingConfiguration.ClientSide.ReportingMode = ENABLED -> mediatailor-playback-configuration-beaconing-mode-enum-refused#task#1.
6. Cause 5: POST /prefetchSchedule/{config}/{name} with RecurringPrefetchConfiguration.RecurringConsumption.AvailMatchingCriteria[0].Operator = NOT_EQUALS -> mediatailor-prefetch-schedule-recurring-avail-operator#task#4.
7. Cause 6: GET /function/{id} for a function that does not exist -> mediatailor-function-mapping-blocks-function-delete#task#8.
8. Cause 7: GET /playbackConfiguration/{name} for a configuration that does not exist -> mediatailor-playback-configuration-beaconing-mode-enum-refused#task#2.
9. Cause 8: GET /sourceLocation/{name} for a source location that does not exist -> mediatailor-source-location-vod-and-live-sources#task#18.
Each step returns the correct status and a non-AWS message.
