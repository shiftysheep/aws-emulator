// SPDX-License-Identifier: CC0-1.0

//! The NESTED recovery points a backup of a COMPOSITE resource mints beside its own.
//!
//! # The rule this module implements
//!
//! A protected resource that CONTAINS other resources is backed up as a COMPOSITE: the
//! recovery point the job reports is the composite PARENT (`IsParent` true,
//! `StartBackupJob$IsParent`: "a returned boolean value indicating this is a parent
//! (composite) backup job"), and the same job mints one NESTED recovery point per member of
//! that composite in the SAME vault, each carrying `ParentRecoveryPointArn` — "an ARN that
//! uniquely identifies a parent (composite) recovery point" (the member's model doc) — equal
//! to the parent's ARN, and the `CompositeMemberIdentifier` of the member it was taken of.
//! So a client reads the children of one composite backup by filtering the vault's recovery
//! points on that parent (`ListRecoveryPointsByBackupVault$ByParentRecoveryPointArn`), and
//! each child is a recovery point of its own: it is read, has restore metadata, and is what a
//! restore of that member is started from.
//!
//! The members are read from the service that OWNS the composite resource, when the backup is
//! taken, exactly as the resource's own configuration and contents are
//! ([`super::captured_restore_metadata`], [`super::captured_contents`]): that service is the
//! only component that knows what the resource contains. A member nothing can be read for is
//! no member, so a resource whose owning service this emulator cannot ask composes nothing
//! and its backup mints no children at all — rather than a child recovery point standing for
//! something no service holds.
//!
//! One arm per composite resource type; the first is an application STACK
//! (`AWS::CloudFormation::Stack`, AWS Backup's `CloudFormation` resource type), whose members
//! are what CloudFormation itself holds for the stack: its TEMPLATE, captured with the
//! parameter values the stack was deployed with, which is the member a stack is restored from
//! — the restore of a template recovery point creates a change set on a stack, so the
//! parameters that change set carries are the ones this capture stored.

use std::collections::BTreeMap;
use std::time::SystemTime;

/// AWS Backup's resource type for an application stack, as its own `ResourceType` catalogue
/// spells it ([`super::SUPPORTED_RESOURCE_TYPES`], and [`super::resource_type_of`] for the
/// ARN namespace it is read off).
pub const RESOURCE_TYPE_CLOUDFORMATION: &str = "CloudFormation";

/// The restore-metadata key the captured stack PARAMETERS are reported under: the parameter
/// values the stack carried when the backup was taken, which a restore of the template point
/// passes to the change set it creates.
///
/// SOURCE: the restore metadata AWS Backup reports for a `CloudFormation` recovery point
/// (*Metadata for CloudFormation*, which the model's doc for `StartRestoreJob$Metadata`
/// links).
pub const METADATA_STACK_PARAMETERS: &str = "StackParameters";

/// One member of the composite resource a backup was taken of, as the service that owns that
/// resource reported it — everything the nested recovery point for it is minted from.
#[derive(Debug, Clone)]
pub struct CompositeMember {
    /// `CompositeMemberIdentifier`: which member of the composite this is, as the owning
    /// service identifies it within the resource.
    pub member_identifier: String,
    /// The Backup `ResourceType` of the member itself.
    pub resource_type: String,
    /// The ARN of the resource the member is a backup of.
    pub resource_arn: String,
    /// The member's own restore metadata, which is what
    /// `GetRecoveryPointRestoreMetadata` reports for the nested point
    /// ([`super::restore_metadata_of`]).
    pub restore_metadata: BTreeMap<String, String>,
    /// What the backup CAPTURED of the member — the data the nested point holds.
    pub contents: super::CapturedContents,
}

/// The members of the composite resource `resource_arn` names, as the service that owns it
/// holds them; EMPTY for a resource that composes nothing, and for one whose owning service
/// this emulator cannot ask (see the module docs).
///
/// `budget` is how many bytes of captured data the members may hold together — the same
/// ceiling the resource's own capture is bounded by ([`super::captured_contents`]) — and a
/// member larger than it is reported as a capture this emulator will not hold
/// ([`super::CapturedContents::over_budget`]), which is what the start refuses the backup
/// for.
///
/// Asked with NO store guard of this service held: it reads the owning service's own records
/// and opens no socket.
#[must_use]
pub fn captured_composite_members<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    resource_arn: &str,
    budget: i64,
) -> Vec<CompositeMember> {
    match super::resource_type_of(resource_arn).as_deref() {
        Some(RESOURCE_TYPE_CLOUDFORMATION) => {
            captured_stack_members(engine, region, resource_arn, budget)
        }
        // A resource type that composes nothing, and one whose owning service this emulator
        // cannot ask, has no members at all.
        _ => Vec::new(),
    }
}

/// The application-stack arm: the members CloudFormation holds for the stack `stack_arn`
/// names — its TEMPLATE, with the parameter values in force on the stack.
///
/// The stack is read from CloudFormation's own store on the shared engine, the way this
/// service resolves the managed key a vault is encrypted under
/// ([`super::default_encryption_key_arn`]) and the auto scaling in force on a protected
/// resource's capacity ([`super::captured_restore_metadata`]): that service is the keeper of
/// the template and of the parameters it was deployed with. A stack it does not hold, one
/// whose deletion has completed and one carrying no template yet compose nothing, so a
/// backup of them mints no child.
///
/// A parameter the template declares `NoEcho` is captured MASKED, exactly as CloudFormation
/// echoes it back ([`NO_ECHO_MASK`](::service_com_amazonaws_cloudformation_cloudformation::state::NO_ECHO_MASK)):
/// reading a stack's parameters through this service reveals nothing a read of the stack
/// itself does not.
///
/// LOCKING: this takes CloudFormation's store lock and no other, with this service's own
/// store NOT held (the capture runs before the job is stored), so the two can never be taken
/// in opposite orders.
fn captured_stack_members<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    stack_arn: &str,
    budget: i64,
) -> Vec<CompositeMember> {
    use ::service_com_amazonaws_cloudformation_cloudformation::state as cloudformation_store;

    let Some(stacks) = cloudformation_store::service_state(engine) else {
        return Vec::new();
    };
    let captured = {
        let store = stacks.lock();
        store
            .stacks
            .iter()
            .find(|stack| {
                stack.stack_id == stack_arn && stack.region == region && stack.is_live()
            })
            .and_then(|stack| {
                let body = stack.template_body.clone()?;
                let parameters: Vec<(String, String)> = stack
                    .parameters
                    .iter()
                    .map(|parameter| {
                        let value = match parameter.no_echo {
                            true => cloudformation_store::NO_ECHO_MASK.to_string(),
                            false => parameter.value.clone(),
                        };
                        (parameter.key.clone(), value)
                    })
                    .collect();
                Some((stack.stack_name.clone(), body, parameters))
            })
    };
    let Some((stack_name, template_body, parameters)) = captured else {
        return Vec::new();
    };
    let size = i64::try_from(template_body.len()).unwrap_or(i64::MAX);
    let contents = match size > budget {
        // A template this emulator will not hold is captured as a PART of the stack, which
        // is what the start refuses the backup for rather than storing a point holding some
        // of the resource.
        true => super::CapturedContents {
            over_budget: true,
            ..super::CapturedContents::default()
        },
        false => super::CapturedContents {
            cloudformation_template: Some(template_body),
            size_in_bytes: size,
            ..super::CapturedContents::default()
        },
    };
    let mut restore_metadata = BTreeMap::new();
    restore_metadata.insert(
        METADATA_STACK_PARAMETERS.to_string(),
        stack_parameters_document(&parameters),
    );
    vec![CompositeMember {
        // The template is the stack's own member of the composite, so the member it
        // identifies is the stack CloudFormation holds it for.
        member_identifier: stack_name,
        resource_type: RESOURCE_TYPE_CLOUDFORMATION.to_string(),
        resource_arn: stack_arn.to_string(),
        restore_metadata,
        contents,
    }]
}

/// The captured stack parameters as one metadata value: the value in force for each
/// `ParameterKey` of the stack, as a JSON object keyed by that key — so a client reads one
/// parameter's value straight out of it and hands the set back to the change set a restore
/// creates, and a stack with no parameters reports the empty object rather than nothing.
///
/// Visible to the restore that reads it back ([`super::stack_template_restore`]), so the round
/// trip of one document is checked against the one function that writes it.
pub(super) fn stack_parameters_document(parameters: &[(String, String)]) -> String {    let document: ::serde_json::Map<String, ::serde_json::Value> = parameters
        .iter()
        .map(|(key, value)| (key.clone(), ::serde_json::Value::String(value.clone())))
        .collect();
    ::serde_json::Value::Object(document).to_string()
}

impl super::ComAmazonawsBackupCryocontrollerusermanagerState {
    /// The NESTED recovery point `member` is owed inside the composite backup that wrote
    /// `parent`.
    ///
    /// A child is a recovery point of the SAME job in the SAME vault, under the same role,
    /// settling on the same clock — so everything but what makes it that member's is the
    /// parent's: its own ARN, the member's resource and type, the member's captured
    /// configuration and data, the link back to the parent and the member it stands for.
    /// It is never itself a parent: this emulator composes one level, which is the level AWS
    /// Backup's nested recovery points are.
    pub fn nested_recovery_point(
        &mut self,
        parent: &super::RecoveryPoint,
        member: &CompositeMember,
        region: &str,
        now: SystemTime,
    ) -> super::RecoveryPoint {
        let id = self.next_id(now);
        super::RecoveryPoint {
            arn: super::recovery_point_arn(region, &id),
            resource_arn: member.resource_arn.clone(),
            resource_type: Some(member.resource_type.clone()),
            captured_restore_metadata: member.restore_metadata.clone(),
            captured_contents: member.contents.clone(),
            parent_recovery_point_arn: Some(parent.arn.clone()),
            composite_member_identifier: Some(member.member_identifier.clone()),
            is_parent: false,
            ..parent.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The captured parameter document is keyed by `ParameterKey`, carries the value in force
    /// for each, and is the empty object for a stack with none — so a client reads one
    /// parameter's value out of it by its key and hands the set back to a restore.
    ///
    /// The rows span what the rule generalises over: how many parameters the stack carries,
    /// and values that are not plain words (empty, spaced, carrying the characters JSON has to
    /// escape).
    #[test]
    fn the_captured_parameters_are_keyed_by_parameter_key() {
        let pairs = |parameters: &[(&str, &str)]| -> Vec<(String, String)> {
            parameters
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect()
        };
        for (case, parameters, expected) in [
            ("a stack with no parameters", &[][..], "{}"),
            (
                "one parameter",
                &[("Flavour", "vanilla")][..],
                r#"{"Flavour":"vanilla"}"#,
            ),
            (
                "several parameters",
                &[("Shape", "round"), ("Size", "large")][..],
                r#"{"Shape":"round","Size":"large"}"#,
            ),
            ("an empty value", &[("Unset", "")][..], r#"{"Unset":""}"#),
            (
                "a value JSON has to escape",
                &[("Quoted", "a \"b\" \\ c")][..],
                r#"{"Quoted":"a \"b\" \\ c"}"#,
            ),
        ] {
            let document = stack_parameters_document(&pairs(parameters));
            assert_eq!(
                document, expected,
                "case {case:?}: expected {expected:?}, got {document:?}"
            );
        }
    }

    /// Whatever the capture wrote, a restore reads the same pairs back out of it: that
    /// round trip is checked where the restore reads it ([`super::stack_template_restore`]).
    #[test]
    fn the_empty_capture_is_the_empty_document() {
        let document = stack_parameters_document(&[]);
        assert_eq!(
            document, "{}",
            "case \"a stack with no parameters\": expected the empty object, got {document:?}"
        );
    }

    /// One stored recovery point to mint a nested one from: the point a backup of a composite
    /// resource writes, with every member set so what the child INHERITS can be asserted.
    fn parent_point() -> super::super::RecoveryPoint {
        let now = SystemTime::UNIX_EPOCH + ::std::time::Duration::from_secs(1_700_000_000);
        super::super::RecoveryPoint {
            arn: "arn:aws:backup:us-east-1:000000000000:recovery-point:parent".to_string(),
            backup_vault_name: "a-vault".to_string(),
            backup_vault_arn: "arn:aws:backup:us-east-1:000000000000:backup-vault:a-vault"
                .to_string(),
            resource_arn: "arn:aws:cloudformation:us-east-1:000000000000:stack/a-stack/0001"
                .to_string(),
            resource_type: Some(RESOURCE_TYPE_CLOUDFORMATION.to_string()),
            iam_role_arn: "arn:aws:iam::000000000000:role/a-role".to_string(),
            status: "CREATING".to_string(),
            creation_date: now,
            settles_at: now + ::std::time::Duration::from_secs(3),
            completion_date: None,
            backup_size_in_bytes: 0,
            lifecycle: None,
            encryption_key_arn: Some("arn:aws:kms:us-east-1:000000000000:key/a-key".to_string()),
            is_encrypted: true,
            is_parent: true,
            parent_recovery_point_arn: None,
            composite_member_identifier: None,
            tags: BTreeMap::new(),
            source_backup_vault_arn: None,
            index_status: None,
            created_by_job_id: "a-job".to_string(),
            captured_restore_metadata: BTreeMap::new(),
            captured_contents: super::super::CapturedContents::default(),
        }
    }

    /// A nested recovery point is a point of the SAME job in the SAME vault, carrying the
    /// member's own resource, type, configuration and data, the link back to the parent and
    /// the member it was taken of — and an ARN of its own, since it is a recovery point a
    /// client reads, holds and restores from in its own right.
    ///
    /// The rows span what the rule generalises over: which member of a composite the nested
    /// point stands for, and whether that member's own type is the composite resource's.
    #[test]
    fn a_nested_point_is_the_parents_point_for_one_member() {
        let parent = parent_point();
        for (case, member) in [
            (
                "the stack's own template",
                CompositeMember {
                    member_identifier: "a-stack".to_string(),
                    resource_type: RESOURCE_TYPE_CLOUDFORMATION.to_string(),
                    resource_arn: parent.resource_arn.clone(),
                    restore_metadata: [("StackParameters".to_string(), "{}".to_string())]
                        .into_iter()
                        .collect(),
                    contents: super::super::CapturedContents {
                        cloudformation_template: Some("{}".to_string()),
                        size_in_bytes: 2,
                        over_budget: false,
                        ..super::super::CapturedContents::default()
                    },
                },
            ),
            (
                "a member of another type",
                CompositeMember {
                    member_identifier: "Table".to_string(),
                    resource_type: "DynamoDB".to_string(),
                    resource_arn: "arn:aws:dynamodb:us-east-1:000000000000:table/orders"
                        .to_string(),
                    restore_metadata: BTreeMap::new(),
                    contents: super::super::CapturedContents::default(),
                },
            ),
        ] {
            let mut store = super::super::ComAmazonawsBackupCryocontrollerusermanagerState::default();
            let child =
                store.nested_recovery_point(&parent, &member, "us-east-1", parent.creation_date);
            assert_eq!(
                child.parent_recovery_point_arn.as_deref(),
                Some(parent.arn.as_str()),
                "case {case:?}: expected the child to name its parent, got {child:?}"
            );
            assert_eq!(
                child.composite_member_identifier.as_deref(),
                Some(member.member_identifier.as_str()),
                "case {case:?}: expected the child to name the member it stands for, got {child:?}"
            );
            assert_eq!(
                child.resource_type.as_deref(),
                Some(member.resource_type.as_str()),
                "case {case:?}: expected the member's own resource type, got {child:?}"
            );
            assert_eq!(
                child.resource_arn, member.resource_arn,
                "case {case:?}: expected the member's own resource, got {child:?}"
            );
            assert_eq!(
                child.captured_restore_metadata, member.restore_metadata,
                "case {case:?}: expected the member's own captured configuration, got {child:?}"
            );
            assert_eq!(
                child.captured_contents.cloudformation_template,
                member.contents.cloudformation_template,
                "case {case:?}: expected the member's own captured data, got {child:?}"
            );
            assert!(
                !child.is_parent,
                "case {case:?}: expected a nested point to be nobody's parent, got {child:?}"
            );
            assert_ne!(
                child.arn, parent.arn,
                "case {case:?}: expected the child its own recovery point ARN, got {child:?}"
            );
            for (what, inherited, expected) in [
                ("vault", &child.backup_vault_name, &parent.backup_vault_name),
                ("vault ARN", &child.backup_vault_arn, &parent.backup_vault_arn),
                ("role", &child.iam_role_arn, &parent.iam_role_arn),
                ("status", &child.status, &parent.status),
                ("job", &child.created_by_job_id, &parent.created_by_job_id),
            ] {
                assert_eq!(
                    inherited, expected,
                    "case {case:?}: expected the child to carry the backup's own {what}, got \
                     {child:?}"
                );
            }
            assert_eq!(
                child.settles_at, parent.settles_at,
                "case {case:?}: expected the child to settle on the same clock, got {child:?}"
            );
        }
    }
}
