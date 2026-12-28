// SPDX-License-Identifier: CC0-1.0

//! WHERE a manual-approval decision is audited: the whole chain an approval-gated release
//! passes through holds in every Region the emulator serves, and each decision's record
//! belongs to the Region the decision was served in.
//!
//! RULE: a call this service serves is performed at the endpoint of the REGION it is signed
//! for — the credential scope of a SigV4 request names the Region whose endpoint it was
//! built for, and an emulated service serves a resource only at the endpoint of the Region
//! that resource lives in — so an execution reads its source object, parks at its approval
//! and publishes that approval's token in whatever Region its pipeline was created in; and
//! the management event the served decision is recorded as carries THAT Region as its
//! `awsRegion`, with the session that signed the decision as its `userIdentity`.
//!
//! The sibling suites pin the two halves of this in ONE Region:
//! `audited_approval_decisions` the record of a decision and of its refused replay, and
//! `audited_approval_attribution` that two reviewers' decisions are each attributed to their
//! own session. This suite varies the one thing neither of them does — the REGION the whole
//! chain is driven in — because an execution whose source action cannot read its object in
//! the Region it is signed for never reaches its approval at all, so no decision exists for
//! event history to hold, and a reviewer's release is auditable in no Region but one.
//!
//! The rows differ along that Region alone: the Region a request naming none is served in,
//! and two others. Everything else about a row — the roles, the bucket, the source object,
//! the pipeline's declaration and the decision submitted — is held constant.
//!
//! The roles are written by `iam:CreateRole`, the reviewer session is minted by
//! `sts:AssumeRole`, the decision is served by CodePipeline (whose execution engine moves
//! the pipeline's artifacts through S3), and every record is read back through
//! `cloudtrail:LookupEvents`, over ONE engine per row. The harness is the sibling suites'
//! (`crate::audited_approval_decisions`), addressed at the row's Region.

use serde_json::{json, Value};

use crate::audited_approval_decisions::{
    assert_codepipeline_record, assert_reviewer_attribution, at, declaration, reviewer_trust,
    settle, Audited, ACTION, CODEPIPELINE_EVENT_SOURCE, PIPELINE_TRUST_POLICY, SETUP_KEY_ID,
    SOURCE_OBJECT_KEY, STAGE,
};

/// The operation whose record every row asserts on.
const OPERATION: &str = "PutApprovalResult";

/// The stage and action [`declaration`] puts the pipeline's S3 source read in — the step that
/// has to be served in the row's own Region for the approval to be reached at all.
const SOURCE_STAGE: &str = "Source";
/// See [`SOURCE_STAGE`].
const SOURCE_ACTION: &str = "Src";

/// The bytes each row's source object carries.
const SOURCE_BYTES: &[u8] = b"the bytes a reviewer released in this Region";

/// The decision every row submits, and the summary submitted with it.
const STATUS: &str = "Approved";
/// See [`STATUS`].
const SUMMARY: &str = "released after review in this Region";

/// The reviewer's role session name, which is also what CloudTrail reports as `Username`.
const SESSION_NAME: &str = "regional-reviewer-session";

/// The Regions the rows drive the chain in: the Region a request naming none is served in
/// ("If you don't specify a Region, the bucket is created in the US East (N. Virginia) Region
/// (us-east-1)", `CreateBucket`), and two others — one of them the Region the client whose
/// release went unaudited was addressed at.
const REGIONS: [&str; 3] = ["us-east-1", "us-west-2", "eu-central-1"];

/// The `actionStates` entry `GetPipelineState` reports for `action` of `stage`.
fn action_state(emulator: &Audited, pipeline: &str, stage: &str, action: &str) -> Value {
    let state = emulator.cp_ok(SETUP_KEY_ID, "GetPipelineState", &json!({ "name": pipeline }));
    state["stageStates"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|reported| reported["stageName"] == json!(stage))
        .filter_map(|reported| reported["actionStates"].as_array())
        .flatten()
        .find(|reported| reported["actionName"] == json!(action))
        .cloned()
        .unwrap_or_else(|| panic!("{pipeline} declares a {stage}/{action} action, got {state}"))
}

/// RULE: the chain of an approval-gated release — the source read, the approval's token, the
/// decision and its record — is served in the Region it is signed for, in every Region.
#[test]
fn a_decision_is_audited_in_the_region_it_was_served_in() {
    for (index, region) in REGIONS.into_iter().enumerate() {
        let case = format!("a release reviewed in {region}");
        let emulator = Audited::in_region(region);
        let account = engine::emulator_account_id().to_string();
        // The pipeline is named after its row, and its bucket after it, so neither can be
        // reached by another row's engine.
        let pipeline = format!("cp-regional-release-{index}");

        // The role the pipeline itself runs under, and the distinct role the reviewer
        // assumes to answer the approval.
        let pipeline_role = emulator.role(
            &format!("cp-regional-pipeline-{index}"),
            PIPELINE_TRUST_POLICY,
        );
        let reviewer_role = emulator.role(
            &format!("cp-regional-reviewer-{index}"),
            &reviewer_trust(&account),
        );
        let (session_key, session_arn) = emulator.assume(&reviewer_role, SESSION_NAME);

        emulator.bucket_with_source(&pipeline, SOURCE_OBJECT_KEY, SOURCE_BYTES);
        emulator.cp_ok(
            SETUP_KEY_ID,
            "CreatePipeline",
            &declaration(&pipeline, &pipeline_role, &pipeline),
        );

        // The execution the creation started reads its source object AT THIS REGION's
        // endpoint and parks at the approval, which publishes the token the reviewer answers
        // — the observable the whole audit rests on, and the one a failed source read takes
        // away.
        let token = settle(&format!("case {case:?}: the approval token"), || {
            let action = action_state(&emulator, &pipeline, STAGE, ACTION);
            action["latestExecution"]["token"]
                .as_str()
                .map(str::to_string)
                .ok_or_else(|| action.to_string())
        });
        let source = action_state(&emulator, &pipeline, SOURCE_STAGE, SOURCE_ACTION);
        assert_eq!(
            source["latestExecution"]["status"],
            json!("Succeeded"),
            "case {case:?}: the source action reads its object in this Region, got {source}"
        );

        // The decision, made with the REVIEWER's session credentials.
        let answered = emulator.cp_ok(
            &session_key,
            OPERATION,
            &json!({
                "pipelineName": pipeline,
                "stageName": STAGE,
                "actionName": ACTION,
                "result": { "status": STATUS, "summary": SUMMARY },
                "token": token,
            }),
        );
        assert!(
            answered["approvedAt"].is_number() || answered["approvedAt"].is_string(),
            "case {case:?}: the accepted decision reports approvedAt, got {answered}"
        );

        // Found the way an auditor finds it: a lookup by event name, and the same record
        // reachable by the serving service's event source.
        let by_name = emulator.lookup("EventName", OPERATION);
        assert_eq!(
            by_name.len(),
            1,
            "case {case:?}: the decision is one record, got {by_name:?}"
        );
        let record = &by_name[0];
        let by_source: Vec<String> = emulator
            .lookup("EventSource", CODEPIPELINE_EVENT_SOURCE)
            .iter()
            .filter_map(|event| at(event, "/eventID"))
            .collect();
        assert!(
            at(record, "/eventID").is_some_and(|id| by_source.contains(&id)),
            "case {case:?}: a lookup by event source reports the decision too, got {by_source:?}"
        );

        // The record of the served call: the operation, CodePipeline as its source, the
        // management category, a write, and THIS Region.
        assert_codepipeline_record(&case, record, OPERATION, false, region);
        assert_eq!(
            at(record, "/errorCode"),
            None,
            "case {case:?}: the served decision carries no error code, got {record}"
        );
        assert!(
            record
                .get("responseElements")
                .is_some_and(|elements| !elements.is_null()),
            "case {case:?}: the served decision records what it answered, got {record}"
        );
        // Attributed to the session that signed it and to the role that issued that session
        // — and to neither the pipeline's own service role nor the setup credential.
        assert_reviewer_attribution(
            &case,
            record,
            &session_key,
            &session_arn,
            &reviewer_role,
            &pipeline_role,
        );
        // The decision as the request carried it.
        for (pointer, expected) in [
            ("/requestParameters/pipelineName", pipeline.as_str()),
            ("/requestParameters/stageName", STAGE),
            ("/requestParameters/actionName", ACTION),
            ("/requestParameters/result/status", STATUS),
            ("/requestParameters/result/summary", SUMMARY),
            ("/requestParameters/token", token.as_str()),
        ] {
            assert_eq!(
                at(record, pointer).as_deref(),
                Some(expected),
                "case {case:?}: the record carries {pointer} as sent, got {record}"
            );
        }

        // And the control plane's own answer agrees with the record on who released it.
        let approval = action_state(&emulator, &pipeline, STAGE, ACTION);
        assert_eq!(
            (
                approval["latestExecution"]["status"].as_str(),
                approval["latestExecution"]["lastUpdatedBy"].as_str(),
            ),
            (Some("Succeeded"), Some(session_arn.as_str())),
            "case {case:?}: the answered approval names this reviewer, got {approval}"
        );
    }
}
