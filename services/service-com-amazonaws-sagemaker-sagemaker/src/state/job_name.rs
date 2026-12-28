// SPDX-License-Identifier: CC0-1.0

//! The ONE sentence SageMaker refuses a create whose JOB NAME the account already holds
//! with, shared by every family of job.
//!
//! A job's name identifies it within an account and a Region, so a create naming a job the
//! account already holds adds no record: it is refused with the modelled `ResourceInUse`
//! rather than overwriting the job the caller still has. Recorded behaviour words that
//! refusal the SAME way whatever family the job belongs to — a processing job and a
//! transform job collide with the same sentence, whose single variable part is the ARN of
//! the job already holding the name — so the sentence is stated once here and every job
//! create answers with it, instead of each family inventing a wording of its own for one
//! rule. A client that recognises the sentence recognises the collision for every job
//! family, and reads the colliding job's ARN out of it without re-deriving one.
//!
//! Resource kinds that are NOT jobs keep their own collision sentences (see
//! [`super::RESOURCE_IN_USE_MESSAGE`] and the per-kind sentences beside it): this module is
//! about the job families only, which is the scope recorded behaviour words alike.

/// How SageMaker refuses a create whose job name the account already holds: fixed text,
/// with the ARN of the job already holding the name in round brackets as its only variable
/// part.
///
/// The ARN is what the sentence carries rather than the name, because it is what lets a
/// caller describe the colliding job straight from the refusal.
#[must_use]
pub fn job_name_in_use(existing_job_arn: &str) -> String {
    format!(
        "Job name must be unique within an AWS account and region, and a job with this name \
         already exists ({existing_job_arn})"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the sentence carries the colliding job's ARN ONCE, in round brackets at its
    /// end, and nothing else of the job — so the family it belongs to, the Region it lives
    /// in and the name it holds reach the caller only through that ARN, and the text before
    /// the bracket is the same for every one of them.
    #[test]
    fn the_collision_sentence_carries_only_the_colliding_jobs_arn() {
        // Rows span the job families this service mints ARNs for, the Region the job lives
        // in, and the shape of the job's own name.
        let arns = [
            "arn:aws:sagemaker:us-east-1:000000000000:processing-job/nightly",
            "arn:aws:sagemaker:eu-west-1:000000000000:transform-job/t",
            "arn:aws:sagemaker:ap-southeast-2:000000000000:training-job/fit-7",
            "arn:aws:sagemaker:us-west-2:000000000000:compilation-job/compile-model",
            "arn:aws:sagemaker:us-east-2:000000000000:hyper-parameter-tuning-job/sweep",
            "arn:aws:sagemaker:us-east-1:000000000000:inference-recommendations-job/rec-1",
        ];

        let mut fixed_halves: Vec<String> = Vec::new();
        for arn in arns {
            let sentence = job_name_in_use(arn);
            let bracketed = format!("({arn})");
            assert!(
                sentence.ends_with(&bracketed),
                "case {arn:?}: the sentence must end with the bracketed ARN, got {sentence:?}"
            );
            assert_eq!(
                sentence.matches(arn).count(),
                1,
                "case {arn:?}: the ARN must appear exactly once, got {sentence:?}"
            );
            let fixed = sentence[..sentence.len() - bracketed.len()].to_string();
            assert!(
                !fixed.contains("job/") && !fixed.contains("arn:"),
                "case {arn:?}: nothing of the job may reach the caller outside the ARN, got \
                 {fixed:?}"
            );
            fixed_halves.push(fixed);
        }

        // One fixed half for every family, so a client matches the sentence whatever family
        // the colliding job belongs to.
        fixed_halves.sort_unstable();
        fixed_halves.dedup();
        assert_eq!(
            fixed_halves.len(),
            1,
            "every family shares one fixed text, got {fixed_halves:?}"
        );
    }
}
