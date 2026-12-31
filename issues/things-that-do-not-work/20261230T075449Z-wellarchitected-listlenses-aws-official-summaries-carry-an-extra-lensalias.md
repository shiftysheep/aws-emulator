Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-catalog-list-lenses
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-catalog-list-lenses
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|ListLenses|2xx->2xx|$.LensSummaries[*]
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: bab69719bb4662becb694befccdd735a690e4638

# ListLenses AWS-official summaries carry an extra LensAlias and shortened descriptions

> _Note: this issue was identified against the code base at commit `bab69719bb4662becb694befccdd735a690e4638`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListLenses

## Description
One net-new cause: the AWS-official lens summaries ListLenses pages over are not the records AWS publishes.
AWS: Smithy ListLenses (GET /lenses, 200) -> ListLensesOutput.LensSummaries, a list of LensSummary (LensArn, LensAlias, LensName, LensType, Description, CreatedAt, UpdatedAt, LensVersion, Owner, LensStatus). Recorded behavior only for the catalog's content: for an AWS-official lens the recorded summary carries LensName, LensArn, Description, LensVersion, Owner, LensStatus, CreatedAt, UpdatedAt and LensType and does NOT carry LensAlias, and its Description is the lens's full published text — for arn:aws:wellarchitected::aws:lens/government the whole paragraph beginning 'The Government Lens helps people understand the special context and requirements of government and how to best deliver meaningful service and policy outcomes on AWS.' and continuing through the service-outcomes guidance.
Emulator: the same positions are served with a LensAlias member added (e.g. 'government', 'iot') and the Description cut back to its first sentence, and the summaries at indices 7, 9, 10, 11, 12, 13, 14 and 15 of the page all fail to match — so the catalog rows for the AWS-official lenses in that span differ from the published ones in membership/order as well as in those members.
Why: ListLenses is the discovery call for the lens vocabulary. A client that renders lens descriptions shows text AWS does not publish, a client that diffs or hashes catalog rows sees spurious changes from the extra member, and any consumer keyed on the position or identity of the official lenses reads a different catalog from AWS's.
Fix: the published AWS-official lens catalog in crate::state — crate::state::OFFICIAL_LENS_CATALOG and crate::state::OfficialLens::summary, which services/service-com-amazonaws-wellarchitected-wellarchitectedapiservicelambda/src/ops/list_lenses.rs:219-227 projects verbatim; the handler's filtering and paging are not implicated.
Traces: wellarchitected-catalog-list-lenses#task#1.
Not covered by anything already filed: the replay reports no owner for this cluster, and the RESOLVED issue 20261229T140128Z-wellarchitected-built-in-catalog-content-and-response-bodies-diverge.md cannot cover a live failure.

## Evidence
Cluster service=wellarchitected|ListLenses|status=200->200|keys=$.LensSummaries[7],[9],[10],[11],[12],[13],[14],[15], fixture wellarchitected-catalog-list-lenses step task#1, verdict mismatch, expected_status 200, actual_status 200. Detail for index 7: expected {'LensName': 'Government Lens', 'LensArn': 'arn:aws:wellarchitected::aws:lens/government', 'Description': 'The Government Lens helps people understand the special context and requirements of government ... as an indicator of readiness for government service launches, and to inform AWS Enterprise Support event management.', 'LensVersion': '2024-03-26', 'Owner': 'AWS', 'LensStatus': 'PUBLISHED', 'CreatedAt': ..., 'UpdatedAt': ..., 'LensType': 'AWS_OFFICIAL'}, got the same row plus 'LensAlias': 'government' and with Description truncated to its first sentence. Index 9 (arn:aws:wellarchitected::aws:lens/iot) likewise got an added 'LensAlias': 'iot'. Indices 10..15 are reported as further non-matching summaries in the same page. (Timestamps are per-environment values and are not part of the requirement.)

## Steps to Reproduce
Replay the wire fixture wellarchitected-catalog-list-lenses, step task#1. By hand: GET /lenses (ListLenses) against the emulator and inspect LensSummaries for the AWS_OFFICIAL entries — AWS's recorded summaries carry no LensAlias and carry each lens's full published Description (e.g. the Government Lens paragraph), while the emulator's rows add LensAlias and serve only the first sentence; compare the rows at page positions 7 and 9..15 against the published lens catalog.
