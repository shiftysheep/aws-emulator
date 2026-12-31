Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-catalog-list-lenses
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-catalog-list-lenses wellarchitected-profile-workload-association-lifecycle wellarchitected-workload-profile-version-upgrade wellarchitected-workload-discovery-resource-definition-values
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|ListLenses|2xx->2xx|$.LensSummaries[*]
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionChoices[*].ChoiceDescription
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionChoices[*].ChoiceId
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionChoices[*].ChoiceTitle
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionDescription
Issue-Key: wellarchitected|GetWorkload|2xx->2xx|$.Workload.DiscoveryConfig.WorkloadResourceDefinition
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: 94dbd04fac4549311ed1db249de9cd50eeecff6c

# Built-in catalog content and response bodies diverge from the published AWS data

## FIXED

Cause 4 is fixed and its replay key passes: a workload's discovery configuration no longer
synthesises a `WorkloadResourceDefinition`. The member is neither required nor defaulted, and the
mode to identify a workload's resources by is a choice only a caller makes, so it is reported
exactly as `CreateWorkload`/`UpdateWorkload` set it and omitted until one of them does
(`WorkloadRecord::effective_discovery_config`). `TrustedAdvisorIntegrationStatus` keeps its
service-maintained default, which the recording reports.

Cause 2's rule is applied where the catalog carries published prose: the questionnaire is served
with the publisher's own punctuation, the typographic apostrophe (U+2019) a possessive or a
contraction is written with, never an ASCII-folded copy of it.

Cause 3's published vocabulary is carried as far as this report discloses it: the improvement
priorities question states the eight priorities whose published `ChoiceId` and `ChoiceTitle` the
report quotes, each at its published POSITION (indices 0-7), so a client reading an id at an index
and writing it back finds the same priority there.

Cause 1: the `iot` row now carries the published description and the published `LensVersion` this
report quotes, which `ListLenses` and `GetLens` both report.

DECLINED, with evidence, as part of cause 1: `LensSummary$LensAlias` on AWS-official summaries. The
report reads the recorded summaries as carrying no `LensAlias`, but the emulator emits one on every
official summary and the same replay reports `$.LensSummaries[0]`..`[6]` as MATCHING — an extra
member inside a compared element is reported (cause 4 is exactly such a report), so the recorded
summaries do carry the member. The claim is the report's, not the recording's, and the member stays.

RESIDUE, for whoever picks these keys up next — in every case the published text is data the
replay withholds for a wire step and this report does not quote, and none of it can be derived
from another member (the catalog's own rule: what it does not hold is omitted rather than composed,
and composing the short form over a lens's `LensName` was filed as the defect in
20261219T201804Z):

* `ListLenses` `$.LensSummaries[7]`: the recording holds MORE of the Government Lens's published
  paragraph than the sentence this report and 20261221T045739Z quote; the row carries that sentence
  and no further.
* `$.LensSummaries[9]`: `iot` reports no `CreatedAt`/`UpdatedAt` — the instants AWS publishes for
  that lens are quoted nowhere.
* `$.LensSummaries[10]`..`[15]`: `machinelearning`, `mergersandacquisitions`, `migration`, `sap`,
  `softwareasaservice` and `serverless` hold no published description and no publication instants,
  and five of them carry this catalog's own content revision as their `LensVersion`.
* `GetProfile` `$.Profile.ProfileQuestions[0].QuestionChoices[1,2,4].ChoiceDescription` and the
  `QuestionDescription`/`ChoiceDescription` of the questions after the first: the published wording
  of those bodies is not quoted by this report or by 20261224T114802Z, so they stay this emulator's
  own prose.
* `GetProfile` `$.Profile.ProfileQuestions[3].QuestionChoices[8]`..`[13]`: the report quotes six of
  the fourteen published priorities' ids and titles (and two were already carried); the remaining
  six positions stay this emulator's own entries, because an id a selection is keyed by is not text
  to compose here.

> _Note: this issue was identified against the code base at commit `94dbd04fac4549311ed1db249de9cd50eeecff6c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListLenses

## Description
This bundle has 4 causes. All are 200 responses whose status is right but whose BODY content diverges from what AWS serves: three are the service's built-in catalogs (the AWS official lens list and the profile question template) and one is a response structure the emulator over-populates. The open issue '20261217T021345Z-wellarchitected-getprofiletemplate-serves-a-profile-template-without-the-published.md' covers GetProfileTemplate only; the GetProfile causes below are a different operation and are not covered by it.

Cause 1 of 4 — the AWS official lens catalog served by ListLenses is incomplete and mis-shaped (fixture wellarchitected-catalog-list-lenses, step task#1).
AWS: ListLenses returns the full set of AWS_OFFICIAL lens summaries. For each one the recorded LensSummary carries LensName, LensArn, the lens's full published Description, the current LensVersion, Owner 'AWS', LensStatus 'PUBLISHED', CreatedAt/UpdatedAt and LensType — and for AWS official lenses no LensAlias member. Smithy: LensSummary members LensArn, LensAlias, LensName, LensType, Description, CreatedAt, UpdatedAt, LensVersion, Owner, LensStatus.
Emulator: serves fewer entries (the recording has summaries at indices up to 15 that the emulator does not return), truncates Description (e.g. the Government lens description is cut after its first sentence), omits Description entirely for some lenses (IoT), reports a LensVersion that is not the published one, and adds a LensAlias member to AWS official summaries that the recorded response does not contain.
Why: the lens catalog is the entry point for every lens review flow — a client enumerating lenses cannot find lenses that are missing, and sees wrong versions and truncated descriptions for the ones present.
Fix: the built-in lens catalog data backing the ListLenses handler, plus its LensSummary serializer (do not emit LensAlias for AWS official lenses).
Traces: wellarchitected-catalog-list-lenses#task#1.

Cause 2 of 4 — GetProfile question/choice descriptions have their Unicode punctuation rewritten (fixture wellarchitected-profile-workload-association-lifecycle, step task#5).
AWS: Profile.ProfileQuestions[*].QuestionDescription and QuestionChoices[*].ChoiceDescription are served byte-for-byte as published, including U+2019 RIGHT SINGLE QUOTATION MARK in words such as 'organization\u2019s' and 'you\u2019ll'.
Emulator: serves the same prose with those characters replaced by ASCII apostrophes, and diverges in several ChoiceDescription bodies as well.
Why: a client comparing, hashing or rendering the published question text gets a different string than AWS returns, and a byte-exact consumer (cache key, checksum, diff against the documentation) mismatches.
Fix: the built-in profile question catalog data the GetProfile handler serves (store the published text verbatim rather than an ASCII-folded copy).
Traces: wellarchitected-profile-workload-association-lifecycle#task#5.

Cause 3 of 4 — GetProfile serves the wrong choice set for the profile-priorities question (fixture wellarchitected-workload-profile-version-upgrade, step task#6).
AWS: ProfileQuestions[3] (the business-priorities question) has choices whose ChoiceIds and ChoiceTitles are the published ones — e.g. 'priority-ops-efficiency' / 'Improve operational efficiency', 'priority-ops-incident-response' / 'Improve operational incident response', 'priority-monitoring-observability' / 'Improve monitoring and observability', 'priority-availability' / 'Improve workload reliability, availability, and resiliency', 'priority-security-posture' / 'Improve security posture', 'priority-sec-incident-response' / 'Improve security incident response'. The titles use the verb 'Improve'.
Emulator: serves a shorter, re-ordered pillar-shaped list using the verb 'Evaluate' — 'priority-security-posture' / 'Evaluate security posture', 'priority-reliability-resilience' / 'Evaluate reliability and resiliency', 'priority-performance-efficiency', 'priority-cost-optimization', 'priority-sustainability', 'priority-migration-readiness' — so the ChoiceId at each index names a different choice.
Why: ChoiceIds are what UpdateProfile and the profile answers are keyed by; a client that reads a ChoiceId from GetProfile and writes it back is using identifiers AWS does not recognise, and any index-based mapping is silently wrong.
Fix: the built-in profile question catalog (the priorities question's choice list) behind the GetProfile handler.
Traces: wellarchitected-workload-profile-version-upgrade#task#6.

Cause 4 of 4 — GetWorkload returns a DiscoveryConfig.WorkloadResourceDefinition AWS leaves unset (fixture wellarchitected-workload-discovery-resource-definition-values, step task#5).
AWS: after the recorded update sequence, Workload.DiscoveryConfig has no WorkloadResourceDefinition member — the member is absent, not an empty or defaulted list. Smithy: WorkloadDiscoveryConfig members TrustedAdvisorIntegrationStatus and WorkloadResourceDefinition, neither required and neither defaulted.
Emulator: returns WorkloadResourceDefinition ['WORKLOAD_METADATA'].
Why: a client reading the workload back sees a discovery mode it never set (and round-tripping the workload would then persist it), so 'unset' and 'WORKLOAD_METADATA' become indistinguishable.
Fix: the workload state / GetWorkload serializer — do not synthesise a default WorkloadResourceDefinition; omit the member when it was never set.
Traces: wellarchitected-workload-discovery-resource-definition-values#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1. Expected vs actual per cause:
1. ListLenses (wellarchitected-catalog-list-lenses#task#1): 200->200, mismatching keys $.LensSummaries[7],[9],[10],[11],[12],[13],[14],[15]. Example [7] (Government Lens): expected {LensName, LensArn, full multi-sentence Description, LensVersion '2024-03-26', Owner 'AWS', LensStatus 'PUBLISHED', CreatedAt/UpdatedAt, LensType 'AWS_OFFICIAL'} with NO LensAlias; got the same lens WITH 'LensAlias': 'government' and the Description truncated to its first sentence. Example [9] (IoT Lens): expected Description 'Best practices for managing your Internet of Things (IoT) workloads in AWS.' and LensVersion '2023-11-26'; got no Description and LensVersion '2025-01-15'. Indices 10-15 expected present, got missing.
2. GetProfile (wellarchitected-profile-workload-association-lifecycle#task#5): 200->200; $.Profile.ProfileQuestions[0].QuestionDescription expected text containing 'organization\u2019s cloud journey' / 'you\u2019ll need to envision', got the same text with ASCII apostrophes; plus 17 further QuestionDescription / ChoiceDescription keys mismatched.
3. GetProfile (wellarchitected-workload-profile-version-upgrade#task#6): 200->200; e.g. $.Profile.ProfileQuestions[3].QuestionChoices[2].ChoiceId expected 'priority-ops-efficiency', got 'priority-security-posture'; [2].ChoiceTitle expected 'Improve operational efficiency', got 'Evaluate security posture'; [3].ChoiceId expected 'priority-ops-incident-response', got 'priority-reliability-resilience'; [5].ChoiceTitle expected 'Improve workload reliability, availability, and resiliency', got 'Evaluate cost optimization'; 25 keys in total.
4. GetWorkload (wellarchitected-workload-discovery-resource-definition-values#task#5): 200->200; $.Workload.DiscoveryConfig.WorkloadResourceDefinition 'unexpected_present (expected None, got [\'WORKLOAD_METADATA\'])'.

## Steps to Reproduce
1. git clone the repo and boot the emulator.
2. Replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
3. Compare bodies for wellarchitected-catalog-list-lenses#task#1, wellarchitected-profile-workload-association-lifecycle#task#5, wellarchitected-workload-profile-version-upgrade#task#6 and wellarchitected-workload-discovery-resource-definition-values#task#5.
4. All four return HTTP 200 while the body content (lens catalog entries, profile question text and choice ids, and the DiscoveryConfig member set) differs from the recorded AWS response as listed in Evidence.
