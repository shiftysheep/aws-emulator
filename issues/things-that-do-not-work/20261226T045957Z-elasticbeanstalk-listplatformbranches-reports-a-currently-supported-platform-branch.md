Issue-Source: trace-sweep-divergence
Issue-Trace: elasticbeanstalk-catalog-list-platform-branches
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticbeanstalk-catalog-list-platform-branches
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk|ListPlatformBranches|2xx->2xx|$.ListPlatformBranchesResponse.ListPlatformBranchesResult.PlatformBranchSummaryList.member[*]
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 5e9fbd9bf02a0e23ecb0d8137157438b8628ecd8

# elasticbeanstalk ListPlatformBranches reports a currently supported platform branch as Deprecated

> _Note: this issue was identified against the code base at commit `5e9fbd9bf02a0e23ecb0d8137157438b8628ecd8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPlatformBranches

## Description
ONE net-new cause in the elasticbeanstalk emulator, grounded in a wire-fixture step the replay reported as a mismatch and which the report marked neither stub-blocked nor OWNED by an open issue.

--- Cause 1 of 1: the platform-branch catalog assigns the wrong support life-cycle state to a branch that is still supported ---
Fixture: elasticbeanstalk-catalog-list-platform-branches, step task#8 (affected_count 1).

AWS: Smithy (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice) models ListPlatformBranches with input {Filters: SearchFilters, MaxRecords: PlatformBranchMaxRecords @range min 1, NextToken: Token} -> output {PlatformBranchSummaryList, NextToken}, no modelled errors, @paginated(inputToken NextToken, outputToken NextToken, pageSize MaxRecords); so a well-formed listing answers 200. PlatformBranchSummary carries {PlatformName, BranchName, LifecycleState -> PlatformBranchLifecycleState, BranchOrder (default 0), SupportedTierList}, and LifecycleState is documented "The support life cycle state of the platform branch. Possible values: beta | supported | deprecated | retired". The per-branch life-cycle value is the published AWS catalog's, so for the exact value AWS serves for a given branch this is recorded behavior only: the recording shows the branch whose PlatformName is 'PHP', BranchName 'PHP 8.2 running on 64bit Amazon Linux 2023', BranchOrder '12100' and SupportedTierList ['WebServer/Standard','Worker/SQS/HTTP'] carrying LifecycleState 'Supported' — i.e. a branch on a current Amazon Linux 2023 platform, which AWS still supports, is reported in the supported state and NOT in a withdrawn one. The requirement is the mapping branch -> LifecycleState, not the one list position the recording happens to show it at.

Emulator: at the same position the emulator serves the branch with every other member identical (PlatformName 'PHP', BranchName 'PHP 8.2 running on 64bit Amazon Linux 2023', BranchOrder '12100', SupportedTierList {member: ['WebServer/Standard','Worker/SQS/HTTP']}) but LifecycleState 'Deprecated' instead of 'Supported'. HTTP status is 200 both sides and no error code is involved — the single diverging field is $.ListPlatformBranchesResponse.ListPlatformBranchesResult.PlatformBranchSummaryList.member[4].LifecycleState, which the comparator reports as the whole member being missing/extra because the summaries are matched structurally.

Why: LifecycleState is the member a client uses to decide whether a branch may still be built on. A consumer that filters ListPlatformBranches for supported branches (the EB CLI, the console platform picker, and any pipeline that pins a solution stack) drops this branch entirely, or warns that a brand-new AL2023 PHP platform is withdrawn and must be migrated off. Conversely a client enumerating deprecated branches to plan migrations gets a false positive. Because the response is a 200 with a plausible enum value, nothing surfaces as an error — the client simply acts on the wrong life-cycle fact.

Fix: the read-only platform-branch catalog that backs ListPlatformBranches (and the DescribePlatformVersion/ListPlatformVersions projection of PlatformBranchLifecycleState that must agree with it) — each catalog row's LifecycleState must carry the state AWS publishes for that branch, with current platform branches in the supported state rather than defaulting to a withdrawn one. NOTE ON EXISTING ISSUES: the closest matches are all RESOLVED, so none of them covers this — 20261217T001832Z-elasticbeanstalk-listplatformbranches-catalog-is-stale-newest-branch-absent-and.md, 20261220T031139Z-elasticbeanstalk-3-net-new-causes-listplatformbranches-reports-supported.md and 20261218T194258Z-elasticbeanstalk-2-net-new-causes-the-listplatformbranches-lifecyclestate.md are [fixed], and their fixes left this row mislabelled. The only OPEN platform-catalog issue, 20261225T175513Z-elasticbeanstalk-2-causes-listplatformversions-serves-aws-owned-summaries.md, is about PlatformSummary$PlatformLifecycleState ('recommended | empty') on ListPlatformVersions — a different member on a different operation — and does not cover PlatformBranchSummary$LifecycleState.

Traces: elasticbeanstalk-catalog-list-platform-branches#task#8.

## Evidence
Replay of trace set simparity-wire-aws-v1 (82 fixtures, 527 steps, 514 passed, 13 mismatched, 0 errored, 0 blocked, score 97.5%); emulator up (/__admin/health answered 200 and the data listener accepts).

Cause 1 — fixture elasticbeanstalk-catalog-list-platform-branches, step task#8, operation ListPlatformBranches, expected_status 200 / actual_status 200, verdict mismatch, affected_count 1, stub_path empty, owned_by empty:

  $.ListPlatformBranchesResponse.ListPlatformBranchesResult.PlatformBranchSummaryList.member[4]: missing
    (expected {'LifecycleState': 'Supported', 'BranchOrder': '12100', 'SupportedTierList': {'member': ['WebServer/Standard', 'Worker/SQS/HTTP']}, 'BranchName': 'PHP 8.2 running on 64bit Amazon Linux 2023', 'PlatformName': 'PHP'},
         got      {'PlatformName': 'PHP', 'BranchName': 'PHP 8.2 running on 64bit Amazon Linux 2023', 'LifecycleState': 'Deprecated', 'BranchOrder': '12100', 'SupportedTierList': {'member': ['WebServer/Standard', 'Worker/SQS/HTTP']}})
  $....PlatformBranchSummaryList.member[4]: extra (same pair, reported from the other side)

  divergence_key: service=elasticbeanstalk|ListPlatformBranches|status=200->200|keys=$.ListPlatformBranchesResponse.ListPlatformBranchesResult.PlatformBranchSummaryList.member[4]

Every member of the summary agrees except LifecycleState: expected 'Supported', served 'Deprecated'. No error code and no message are involved (both sides are 200); BranchName/PlatformName/BranchOrder/SupportedTierList above are the catalog's published values for this branch and are the part of the record that already matches.

Model reference: Smithy com.amazonaws.elasticbeanstalk#ListPlatformBranches {Filters, MaxRecords @range min 1, NextToken} -> {PlatformBranchSummaryList, NextToken}, errors []; com.amazonaws.elasticbeanstalk#PlatformBranchSummary{PlatformName, BranchName, LifecycleState -> PlatformBranchLifecycleState "Possible values: beta | supported | deprecated | retired", BranchOrder default 0, SupportedTierList "Possible values: WebServer/Standard | Worker/SQS/HTTP"}. The concrete state AWS publishes per branch is not in the model — recorded behavior only.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay fixture elasticbeanstalk-catalog-list-platform-branches and stop at step task#8, which issues ListPlatformBranches (POST /, Action=ListPlatformBranches) and reads ListPlatformBranchesResult.PlatformBranchSummaryList.
3. Find the summary whose PlatformName is 'PHP' and BranchName is 'PHP 8.2 running on 64bit Amazon Linux 2023' (member[4] in the recording) and read its LifecycleState.
4. Observe the emulator reports 'Deprecated' where the recording has 'Supported', while PlatformName, BranchName, BranchOrder ('12100') and SupportedTierList (['WebServer/Standard','Worker/SQS/HTTP']) all agree.
5. Equivalently: call ListPlatformBranches with Filters=[{Type:'LifecycleState',Operator:'=',Values:['Supported']}] and observe this branch is absent from the supported set, and present under Values:['Deprecated'].
6. After a fix, re-replay elasticbeanstalk-catalog-list-platform-branches#task#8 to confirm.
