// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate already
//! builds against — Amazon S3, IAM, STS and the Bedrock Runtime inference plane beside the
//! Bedrock control plane — so it now lives in that crate instead of in this one's single
//! integration-test target, whose compiled code has to stay inside the link budget.
//!
//! The rule it reads — an automated evaluation job Amazon Bedrock reports as finished has
//! SAVED its results under the prefix `outputDataConfig.s3Uri` named, where a `ListObjectsV2`
//! reports them, while a job whose output location the object store holds nothing of reaches
//! `Failed` with the sentences it failed on — is read unchanged, over the same rows and
//! through the same five-service assembly, at
//! `services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/tests/all/bedrock_evaluation_job_saves_its_results_in_s3.rs`,
//! which carries the harness its two sibling suites share.
