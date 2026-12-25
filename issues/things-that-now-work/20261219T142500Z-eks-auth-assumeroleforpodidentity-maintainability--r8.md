Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.eksauth#EKSAuthFrontend
Issue-Commit: f7d85b1fe24152297bf03ad6fd6c413141500f86

# Read the pod identity association's `roleArn` through service-common's one ARN parse instead of this crate's hand-rolled six-field split

_Filed: 2026-12-19T14:25:00Z_
_Operation: AssumeRoleForPodIdentity | Class: maintainability_

> _Note: this issue was identified against the code base at commit `f7d85b1fe24152297bf03ad6fd6c413141500f86`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::is_role_arn` — the predicate `association_refusal` gates every pod identity association on, and therefore the rule that decides which records `AssumeRoleForPodIdentity` can resolve an exchange against — splits the candidate ARN into its colon-separated fields by hand and re-states what a well-formed ARN is (the literal `arn` head, a non-empty partition, the field count).

The workspace already owns that reading, and this very crate already calls it: `state/role_session.rs` reads the same association's `roleArn` through `::service_common::arn::parse`, whose own documentation declares itself "The ONE parse: a service that needs more than the vendor … reads it from here rather than splitting the value again, so no two services can disagree about what an ARN is", and whose module header says a service reads its ARN members against the shared requirements "so no two services disagree about what 'the ARN of an IAM role' is". So the crate carries two readings of one `roleArn`: one that splits the value itself, and one that asks the shared parse — and they can drift (they already differ on whether a `role/` resource field carrying a colon is an ARN).

The fix is to read the six fields through `::service_common::arn::parse` and keep this crate's own extra requirements on top of them — vendor `iam`, an empty Region field, a twelve-digit account and a non-empty role name that does not end in `/` — so every refusal the eligibility suite pins stays exactly as it is and no response changes.

## Evidence

The hand-rolled span, `services/service-com-amazonaws-eksauth-eksauthfrontend/src/state.rs:926-954`:
```
fn is_role_arn(arn: &str) -> bool {
    let mut fields = arn.split(':');
    let (
        Some("arn"),
        Some(partition),
        Some("iam"),
        Some(""),
        Some(account),
        Some(resource),
        None,
    ) = (
        fields.next(), fields.next(), fields.next(),
        fields.next(), fields.next(), fields.next(), fields.next(),
    )
    else {
        return false;
    };
    !partition.is_empty()
        && account.len() == 12
        && account.bytes().all(|b| b.is_ascii_digit())
        && resource
            .strip_prefix("role/")
            .is_some_and(|name| !name.is_empty() && !name.ends_with('/'))
}
```

The crate API that already replaces it — and that this crate already calls on the SAME value, `services/service-com-amazonaws-eksauth-eksauthfrontend/src/state/role_session.rs:378`:
```
    let parsed = ::service_common::arn::parse(role_arn)?;
```

The shared parse claiming the job, `services/common/src/arn.rs:82-90`:
```
/// `value`'s six fields, or `None` when `value` is not a well-formed resource ARN.
///
/// Well formed here means all six fields are present, the first is literally `arn`,
/// and the partition, the vendor and the resource are non-empty. The ONE parse: a
/// service that needs more than the vendor (the region an ARN names, the resource type
/// it addresses) reads it from here rather than splitting the value again, so no two
/// services can disagree about what an ARN is.
```
and its module header, `services/common/src/arn.rs:44-47`:
```
//! a particular AWS resource has to name (an IAM role, a Secrets Manager secret, an S3
//! object, an ACM certificate), with the constants for the resources several services bind.
//! A service reads its own model's ARN members against those, so no two services disagree
//! about what "the ARN of an IAM role" is, and keeps only the refusal's envelope to itself.
```

Test coverage that must stay green and unchanged: `tests/all/association_eligibility.rs:149-205` pins every `AssociationRefusal::RoleArn` row ("a value that is no ARN at all", "an IAM user ARN", "a role ARN carrying a region", "a role ARN whose account is not twelve digits", "a role ARN with an empty partition", "a role ARN naming a path and no role name", "a role ARN with no role name at all", "an ARN of another service") and the admitted rows (`tests/all/association_eligibility.rs:107-148`, including "a role under a path" and "a role of another partition"), driven through both seams by `both_registration_seams_admit_the_same_entries` (`association_eligibility.rs:325`) and `the_exchange_answers_the_same_whichever_seam_registered_the_entry` (`association_eligibility.rs:422`), plus `the_registration_seam_refuses_what_eks_refuses` (`tests/all/assume_role_for_pod_identity.rs:713`).

## Steps to Reproduce

1. Open `services/service-com-amazonaws-eksauth-eksauthfrontend/src/state.rs:926` and read `is_role_arn`: the six (seven, counting the trailing `None`) `fields.next()` calls re-implement what a well-formed resource ARN is.
2. Open `services/service-com-amazonaws-eksauth-eksauthfrontend/src/state/role_session.rs:378` and see the same association `roleArn` read through `::service_common::arn::parse`, the shared parse.
3. Read `services/common/src/arn.rs:82-90`: the shared parse states it is "The ONE parse", read "rather than splitting the value again, so no two services can disagree about what an ARN is".
4. Confirm the two readings already diverge: `arn:aws:iam::000000000000:role/a:b` is refused by `is_role_arn` (its trailing `None` field check fails) but parses fine through `::service_common::arn::parse`, whose `resource` field keeps its colons — so any fix must keep this crate's extra field requirements explicit on top of the shared parse.
5. Re-run `cargo test -p service-com-amazonaws-eksauth-eksauthfrontend`: every row of `tests/all/association_eligibility.rs` and `the_registration_seam_refuses_what_eks_refuses` must pass unchanged.
