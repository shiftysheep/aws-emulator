Issue-Source: trace-sweep-divergence
Issue-Trace: application-insights-application-tag-value-pattern
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: application-insights-application-tag-value-pattern application-insights-ops-item-topic-stored-and-removed
Issue-Shape-Id: com.amazonaws.applicationinsights#EC2WindowsBarleyService
Issue-Key: applicationinsights|CreateApplication|2xx->2xx|$.ApplicationInfo.AnomalyDetectionEnabled
Issue-Key: applicationinsights|CreateApplication|2xx->2xx|$.ApplicationInfo.ApplicationStatus
Issue-Key: applicationinsights|CreateApplication|2xx->2xx|$.ApplicationInfo.AttachMissingPermission
Issue-Key: applicationinsights|CreateApplication|2xx->2xx|$.ApplicationInfo.AutoConfigEnabled
Issue-Key: applicationinsights|CreateApplication|2xx->2xx|$.ApplicationInfo.CWEMonitorEnabled
Issue-Key: applicationinsights|CreateApplication|2xx->2xx|$.ApplicationInfo.HighSeverityProblemsCount
Issue-Key: applicationinsights|CreateApplication|2xx->2xx|$.ApplicationInfo.LowSeverityProblemsCount
Issue-Key: applicationinsights|CreateApplication|2xx->2xx|$.ApplicationInfo.MediumSeverityProblemsCount
Issue-Key: applicationinsights|CreateApplication|2xx->2xx|$.ApplicationInfo.OpsCenterEnabled
Issue-Key: applicationinsights|CreateApplication|2xx->2xx|$.ApplicationInfo.Remarks
Issue-Key: applicationinsights|CreateApplication|2xx->2xx|$.ApplicationInfo.ReplaceCloudWatchConfig
Issue-Key: applicationinsights|CreateApplication|2xx->2xx|$.ApplicationInfo.ResolvedProblemCount
Issue-Key: applicationinsights|DescribeApplication|2xx->2xx|$.ApplicationInfo.AnomalyDetectionEnabled
Issue-Key: applicationinsights|DescribeApplication|2xx->2xx|$.ApplicationInfo.ApplicationStatus
Issue-Key: applicationinsights|DescribeApplication|2xx->2xx|$.ApplicationInfo.AttachMissingPermission
Issue-Key: applicationinsights|DescribeApplication|2xx->2xx|$.ApplicationInfo.AutoConfigEnabled
Issue-Key: applicationinsights|DescribeApplication|2xx->2xx|$.ApplicationInfo.CWEMonitorEnabled
Issue-Key: applicationinsights|DescribeApplication|2xx->2xx|$.ApplicationInfo.HighSeverityProblemsCount
Issue-Key: applicationinsights|DescribeApplication|2xx->2xx|$.ApplicationInfo.LowSeverityProblemsCount
Issue-Key: applicationinsights|DescribeApplication|2xx->2xx|$.ApplicationInfo.MediumSeverityProblemsCount
Issue-Key: applicationinsights|DescribeApplication|2xx->2xx|$.ApplicationInfo.OpsCenterEnabled
Issue-Key: applicationinsights|DescribeApplication|2xx->2xx|$.ApplicationInfo.OpsItemSNSTopicArn
Issue-Key: applicationinsights|DescribeApplication|2xx->2xx|$.ApplicationInfo.Remarks
Issue-Key: applicationinsights|DescribeApplication|2xx->2xx|$.ApplicationInfo.ReplaceCloudWatchConfig
Issue-Key: applicationinsights|DescribeApplication|2xx->2xx|$.ApplicationInfo.ResolvedProblemCount
Issue-Finder-Service: com.amazonaws.applicationinsights#EC2WindowsBarleyService
Issue-Trace-Services: com.amazonaws.applicationinsights#EC2WindowsBarleyService
Issue-Commit: 2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5

# applicationinsights ApplicationInfo omits the application status, problem counters and boolean defaults

> _Note: this issue was identified against the code base at commit `2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeApplication

## Description
Every operation that returns an ApplicationInfo (CreateApplication, DescribeApplication, UpdateApplication) answers 200 with a skeletal structure: the emulator serves only the members it stored verbatim from the request and leaves every derived or defaulted member absent, where AWS always populates them.

AWS: ApplicationInfo for a freshly created, monitored application carries ApplicationStatus ("ENABLED" once onboarding completes), Remarks (the empty string when there is nothing to report), the four problem counters HighSeverityProblemsCount / MediumSeverityProblemsCount / LowSeverityProblemsCount / ResolvedProblemCount (0 for a new application), and the booleans AnomalyDetectionEnabled, AttachMissingPermission, AutoConfigEnabled, CWEMonitorEnabled, OpsCenterEnabled and ReplaceCloudWatchConfig — each present with its effective value, never omitted. Smithy: ApplicationInfo declares OpsCenterEnabled, CWEMonitorEnabled, AutoConfigEnabled and AttachMissingPermission as booleans and Remarks as a string; ApplicationStatus, AnomalyDetectionEnabled, ReplaceCloudWatchConfig and the four counters are not in the on-disk model, so for those this is recorded behavior only. OpsItemSNSTopicArn (modelled, @length 20..300, @pattern ^arn:aws(-\w+)*:...$) is present whenever a topic is configured on the application and absent only after it has been removed.

Emulator: all of these members come back as None/absent on a 200 response; the response object contains only what the caller passed in.

Why: a client cannot tell whether an application is onboarded (ApplicationStatus is the documented readiness signal, so a poll loop on it never terminates), cannot read back the opsItem/CloudWatch toggles it just set, and sees null instead of 0 for every problem counter — an SDK that models the counters as non-optional integers or dereferences ApplicationStatus fails outright against the emulator while it succeeds against AWS.

Fix: the applicationinsights crate's ApplicationInfo projection/serializer (the function that renders a stored application record into the response structure) and the application state's defaults on create — the record must carry the status, the four counters and the six booleans and the projection must emit them on every read, instead of only echoing request-supplied members.

Cause 1 of 3: CreateApplication's 200 response omits AnomalyDetectionEnabled, ApplicationStatus, AttachMissingPermission, AutoConfigEnabled, CWEMonitorEnabled, OpsCenterEnabled, ReplaceCloudWatchConfig, Remarks and all four problem counters. Trace: application-insights-application-tag-value-pattern#task#4.

Cause 2 of 3: DescribeApplication on an application created WITH an opsItem SNS topic omits the same twelve members AND OpsItemSNSTopicArn, so the topic that was accepted on create is unreadable. Trace: application-insights-ops-item-topic-stored-and-removed#task#6.

Cause 3 of 3: DescribeApplication after UpdateApplication with RemoveSNSTopic — AWS correctly drops OpsItemSNSTopicArn but still reports OpsCenterEnabled true plus the status, Remarks and the four counters; the emulator reports none of them, so a client cannot distinguish "topic removed" from "application never configured". Trace: application-insights-ops-item-topic-stored-and-removed#task#8.

## Evidence
Cause 1 — fixture application-insights-application-tag-value-pattern step task#4, CreateApplication, expected 200 / actual 200: $.ApplicationInfo.AnomalyDetectionEnabled missing (expected True, got None); ApplicationStatus missing (expected 'ENABLED', got None); AttachMissingPermission missing (expected False); AutoConfigEnabled missing (expected False); CWEMonitorEnabled missing (expected False); HighSeverityProblemsCount / LowSeverityProblemsCount / MediumSeverityProblemsCount / ResolvedProblemCount missing (expected 0); OpsCenterEnabled missing (expected False); Remarks missing (expected ''); ReplaceCloudWatchConfig missing (expected True).

Cause 2 — fixture application-insights-ops-item-topic-stored-and-removed step task#6, DescribeApplication, expected 200 / actual 200: the same twelve members missing, plus $.ApplicationInfo.OpsItemSNSTopicArn missing (expected the configured SNS topic ARN, got None) and OpsCenterEnabled expected True.

Cause 3 — fixture application-insights-ops-item-topic-stored-and-removed step task#8, DescribeApplication after RemoveSNSTopic, expected 200 / actual 200: AnomalyDetectionEnabled (True), ApplicationStatus ('ENABLED'), AttachMissingPermission (False), AutoConfigEnabled (False), CWEMonitorEnabled (False), the four counters (0), OpsCenterEnabled (True), Remarks (''), ReplaceCloudWatchConfig (True) all missing.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Representative: fixture application-insights-application-tag-value-pattern, step task#4 — CreateApplication for a resource group and diff the 200 ApplicationInfo against the recorded one; every derived/defaulted member is absent.
3. Fixture application-insights-ops-item-topic-stored-and-removed, step task#6 — CreateApplication with OpsCenterEnabled=true and an OpsItemSNSTopicArn, then DescribeApplication: the ARN and all defaults are absent.
4. Same fixture, step task#8 — UpdateApplication with RemoveSNSTopic=true, then DescribeApplication: OpsCenterEnabled, ApplicationStatus, Remarks and the counters are still absent.
