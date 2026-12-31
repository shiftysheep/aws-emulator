// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate already
//! builds against, so it now lives in that crate instead of in this one's single
//! integration-test target, whose compiled code has to stay inside the link budget.
//!
//! The rule it reads — the work an accepted asynchronous job owes stays owed until something
//! has RECORDED what it established, so the first reporting call past the job's due completion
//! performs a run its holder never wrote back and never performs one that was written back —
//! is read unchanged, over the same claim states, at
//! `services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/tests/all/bedrock_evaluation_job_run_claim_is_given_back.rs`,
//! beside the harness it shares there.
