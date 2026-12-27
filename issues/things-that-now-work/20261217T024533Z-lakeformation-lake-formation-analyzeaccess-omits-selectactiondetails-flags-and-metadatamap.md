Issue-Source: trace-sweep-divergence
Issue-Trace: lakeformation-analyze-access-column-grant-decision
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lakeformation-analyze-access-column-grant-decision
Issue-Shape-Id: com.amazonaws.lakeformation#AWSLakeFormation
Issue-Key: lakeformation|AnalyzeAccess|2xx->2xx|$.AccessDecision.ContributingGrants[*].IssuingSource
Issue-Key: lakeformation|AnalyzeAccess|2xx->2xx|$.AccessDecision.ContributingGrants[*].MetadataMap
Issue-Key: lakeformation|AnalyzeAccess|2xx->2xx|$.AccessDecision.SelectActionDetails.IsCellFiltering
Issue-Key: lakeformation|AnalyzeAccess|2xx->2xx|$.AccessDecision.SelectActionDetails.IsColumnFiltering
Issue-Key: lakeformation|AnalyzeAccess|2xx->2xx|$.AccessDecision.SelectActionDetails.IsPartialAccess
Issue-Key: lakeformation|AnalyzeAccess|2xx->2xx|$.AccessDecision.SelectActionDetails.IsRowFiltering
Issue-Key: lakeformation|AnalyzeAccess|2xx->2xx|$.AccessDecision.ContributingGrants
Issue-Key: lakeformation|AnalyzeAccess|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.lakeformation#AWSLakeFormation
Issue-Trace-Services: com.amazonaws.lakeformation#AWSLakeFormation
Issue-Commit: 7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e

# Lake Formation AnalyzeAccess omits SelectActionDetails flags and MetadataMap and mis-cases IssuingSource

> _Note: this issue was identified against the code base at commit `7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AnalyzeAccess

## Description
Three causes in the AnalyzeAccess access-decision response.

Cause 1 of 3 - the access decision drops the filtering flags and the grant metadata, and writes IssuingSource in the wrong form. AWS (recorded behavior only for the member names, since this model revision does not carry them): a 200 AnalyzeAccess response for a partial column grant carries AccessDecision.SelectActionDetails with the boolean flags IsColumnFiltering, IsCellFiltering, IsRowFiltering and IsPartialAccess describing how the principal's SELECT is narrowed (true for the dimensions that filter, false for the others), and every AccessDecision.ContributingGrants entry carries a MetadataMap whose keys are contribution, issuingReason, issuer and policyType - issuer being the account that holds the grant and issuingReason the human-readable reason - alongside IssuingSource. The recorded IssuingSource value for an explicit grant is the upper-snake token EXPLICITLY_GRANTED; only the prose in the Smithy doc for AccessContribution.IssuingSource ("for example Explicitly Granted or Data Lake Administrator") uses the spaced title-case form, and that prose is not the wire value. Emulator: SelectActionDetails carries none of the four flags (all null), ContributingGrants[0].MetadataMap is absent, and IssuingSource is serialized as the doc-prose string 'Explicitly Granted'. Why: AnalyzeAccess exists so a client can explain an access decision; without the filtering flags and the metadata map it cannot tell that access is column-filtered and partial, and a client switching on IssuingSource == 'EXPLICITLY_GRANTED' never matches. Fix: the AnalyzeAccess handler's decision builder and the AccessDecision/AccessContribution serializers (take the wire token from the recorded enumeration, not from the member's documentation). Traces: lakeformation-analyze-access-column-grant-decision#task#6.

Cause 2 of 3 - an empty ContributingGrants list is emitted where AWS omits the member. AWS: when no grant contributes to the decision, AccessDecision omits ContributingGrants entirely rather than returning an empty list (Smithy: AccessDecision.ContributingGrants -> AccessContributionList, not required and with no default). Emulator: returns ContributingGrants: []. Why: a client that distinguishes "not evaluated/absent" from "evaluated and empty" - e.g. by testing for the key's presence before reading it - reads the opposite of AWS's answer. Fix: the AccessDecision serializer must elide absent list members instead of defaulting them to []. Note this is the inverse of the eliding defect filed for GetDataCellsFilter.ColumnNames; both are the same serializer's absent-vs-empty handling and must be made to match the recording member by member. Traces: lakeformation-analyze-access-column-grant-decision#task#8.

Cause 3 of 3 - the error-type header on the not-found refusal does not match the recorded shape. AWS: AnalyzeAccess on a resource that does not exist is refused with HTTP 400 and EntityNotFoundException (Smithy: AnalyzeAccess errors include EntityNotFoundException, httpError 400); the body matched the recording, only the x-amzn-errortype header diverges in shape. Emulator: sends the bare shape name 'EntityNotFoundException' where the recorded header has a different shape. Hypothesis: AWS Lake Formation emits the error type with its Coral namespace suffix (Code:namespace-url form) rather than the bare name. Why: a client that parses x-amzn-errortype by splitting on ':' or matching the full header value does not recognize the error, so its retry/branching on EntityNotFoundException silently falls through to a generic failure. Fix: the error serializer that writes the x-amzn-errortype header for this service. Traces: lakeformation-analyze-access-column-grant-decision#task#9.

## Evidence
Cause 1 (task#6, status 200 both sides): $.AccessDecision.ContributingGrants[0].IssuingSource expected 'EXPLICITLY_GRANTED', got 'Explicitly Granted'; $.AccessDecision.ContributingGrants[0].MetadataMap expected {'contribution': 'ALLOW_PARTIALLY', 'issuingReason': 'Explicitly Granted : Partial column grant on a table', 'issuer': '<grant-holding account id>', 'policyType': 'Allow'}, got None; $.AccessDecision.SelectActionDetails.IsColumnFiltering expected True, IsPartialAccess expected True, IsCellFiltering expected False, IsRowFiltering expected False - all four got None.
Cause 2 (task#8, status 200 both sides): $.AccessDecision.ContributingGrants expected absent (None), got [].
Cause 3 (task#9, status 400 both sides): $headers.x-amzn-errortype shape_mismatch - recorded header shape vs the emulator's 'EntityNotFoundException'.

## Steps to Reproduce
Replay fixture lakeformation-analyze-access-column-grant-decision (steps task#6, task#8, task#9). Minimal repro: grant SELECT on a subset of a table's columns to a principal, then call lakeformation.analyze_access(Principal=..., Resource={'Table': ...}) and inspect AccessDecision - AWS returns SelectActionDetails with IsColumnFiltering/IsPartialAccess true and IsCellFiltering/IsRowFiltering false plus ContributingGrants[0].MetadataMap and IssuingSource 'EXPLICITLY_GRANTED'; the emulator returns none of the flags, no MetadataMap and 'Explicitly Granted'. Call it for a principal with no contributing grant (AWS omits ContributingGrants, emulator returns []), and for a resource that does not exist (compare the x-amzn-errortype header).
