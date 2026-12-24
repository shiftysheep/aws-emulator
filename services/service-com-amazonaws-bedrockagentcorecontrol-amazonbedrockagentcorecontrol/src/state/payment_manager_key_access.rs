// SPDX-License-Identifier: CC0-1.0

//! What a payment manager's own customer managed key lets a READ of its payment
//! connectors report.
//!
//! A payment manager carries a `kmsKeyArn` and the execution role the service runs as
//! for it (`roleArn`), and the connector material it holds is wrapped under that key:
//! serving a connector's name back therefore needs `kms:Decrypt` on the key, asked for
//! the manager's execution role and under the encryption context the payments plane
//! passes the manager's own ARN in
//! ([`PAYMENTS_MANAGER_ENCRYPTION_CONTEXT_KEY`]). The key's own KEY POLICY is what
//! decides that use — "in a key policy, the value of the Resource element is `*`, which
//! means this KMS key" (KMS Developer Guide, *Key policies*) — so a policy that
//! explicitly DENIES the role that unwrap leaves the service holding ciphertext it
//! cannot read.
//!
//! The answer is the same for every read of a connector, which is why it lives here
//! rather than in any one `ops/` file: `GetPaymentConnector` and the rows of
//! `ListPaymentConnectors` render from one record ([`PaymentConnectorRecord`]), so they
//! withhold the same member under the same decision and cannot drift about either.
//!
//! KMS is reached the way the framework documents a handler reaching another emulated
//! service ([`smithy_server_runtime::OperationContext::callback`]): the AWS SDK driven
//! over the emulator's own in-process transport, through the tree's one reading of a
//! caller-supplied key identifier
//! ([`service_common::kms_key::endpoint_holding`]), so nothing here opens a socket and
//! the identifier is resolved in the Region its own ARN names.
//!
//! An answer that is NOT KMS stating this key's policy — a manager carrying no key at
//! all, an emulator with no KMS mounted to ask, a policy this emulator could not read —
//! establishes nothing, so nothing is withheld: a member is masked only where the policy
//! KMS answered with denies the unwrap.

use super::*;

use ::service_common::iam_authorization::{self as iam, Decision};

use crate::ops::types::{GetPaymentConnectorOutput, PaymentConnectorSummary};

/// The fixed literal a read of a payment connector reports in place of a member it
/// could not decrypt.
///
/// Entirely fixed text: it names nothing of the connector, so one mask serves every
/// withheld member of every connector. The model states no mask — masking is recorded
/// behaviour rather than a modelled member — so the literal is the recorded one.
pub const WITHHELD_MEMBER_MASK: &str = "[UNAVAILABLE]";

/// The encryption-context entry the payments plane passes the payment manager's ARN in,
/// which is what a key policy confines a payments grant to ONE manager with.
pub const PAYMENTS_MANAGER_ENCRYPTION_CONTEXT_KEY: &str =
    "kms:EncryptionContext:aws:payments-manager:arn";

/// The KMS operation unwrapping a connector's stored material needs: serving it back is
/// a decryption, so a policy that refuses this action refuses the read of the member.
const DECRYPT_ACTION: &str = "kms:Decrypt";

/// What one payment manager's key fences: the key its connectors are wrapped under, the
/// execution role the service unwraps them as, and the manager ARN that unwrap carries
/// in its encryption context.
///
/// Read off the record under the store's guard and carried out of it, so the question
/// KMS answers is asked with NO lock held.
#[derive(Debug, Clone)]
pub struct PaymentManagerKeyFence {
    /// The customer managed key the manager's connector material is wrapped under, and
    /// `None` for a manager carrying none — which fences nothing, there being no
    /// customer policy to judge.
    kms_key_arn: Option<String>,
    /// The execution role the service unwraps that material as, which is the principal
    /// the key policy is read for.
    role_arn: String,
    /// The manager's own ARN, the value the unwrap passes in
    /// [`PAYMENTS_MANAGER_ENCRYPTION_CONTEXT_KEY`].
    payment_manager_arn: String,
}

impl PaymentManagerKeyFence {
    /// What `manager`'s key fences, read off the stored record.
    #[must_use]
    pub fn of(manager: &PaymentManagerRecord) -> Self {
        Self {
            kms_key_arn: manager
                .kms_key_arn
                .clone()
                .filter(|kms_key_arn| !kms_key_arn.trim().is_empty()),
            role_arn: manager.role_arn.clone(),
            payment_manager_arn: manager.payment_manager_arn.clone(),
        }
    }

    /// Whether the key's own policy DENIES this manager's execution role the unwrap, so
    /// a read of one of its connectors has material it cannot decrypt.
    ///
    /// A deny is decided with the account's own spellings beside the role's
    /// ([`iam::account_principals`], which documents exactly that: a key policy denying
    /// the account refuses each of its principals), and only an explicit `Deny` about
    /// this request withholds anything — a policy that states nothing about it, and
    /// every answer that is not KMS stating a policy, establish nothing (see the module
    /// docs).
    ///
    /// A READ: it asks KMS and judges, and changes nothing anywhere.
    pub async fn withholds_members(
        &self,
        ctx: &smithy_server_runtime::OperationContext<'_>,
        region: &str,
    ) -> bool {
        let Some(kms_key_arn) = self.kms_key_arn.as_deref() else {
            return false;
        };
        let Some(policy) = key_policy(ctx, region, kms_key_arn).await else {
            return false;
        };
        let mut principals = vec![self.role_arn.clone()];
        principals.extend(iam::account_principals(&self.role_arn));
        let context = [(
            PAYMENTS_MANAGER_ENCRYPTION_CONTEXT_KEY.to_string(),
            self.payment_manager_arn.clone(),
        )];
        let published = [PAYMENTS_MANAGER_ENCRYPTION_CONTEXT_KEY];
        let request = iam::Request::new(DECRYPT_ACTION, kms_key_arn, &principals)
            .with_context(&context)
            .with_published_keys(&published);
        iam::resource_decision(&policy, &request) == Decision::Denied
    }
}

/// The key policy KMS holds for `kms_key_arn`, or `None` when KMS stated none.
///
/// The identifier is resolved over the tree's one reading of a caller-supplied key
/// identifier, so this question reaches the same endpoint in the same Region as every
/// other one put to KMS about a key a request named.
async fn key_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kms_key_arn: &str,
) -> Option<String> {
    let client = ::service_common::kms_key::endpoint_holding(ctx, region, kms_key_arn)?;
    match client.get_key_policy().key_id(kms_key_arn).send().await {
        Ok(answer) => answer.policy().map(str::to_string),
        // Not KMS reporting a policy, so nothing is established about the key and
        // nothing is withheld. Worth a debug line, because a deployment with no KMS to
        // ask is one where this gate does not run; the stored value is rendered in its
        // escaped `Debug` form, so a key ARN carrying a newline cannot forge a log line.
        Err(error) => {
            ::tracing::debug!(
                kms_key = ?kms_key_arn,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "KMS did not state a key policy for the key this payment manager names, so \
                 the connector's members are not judged against one"
            );
            None
        }
    }
}

/// Withhold from one listed row the member the service could not decrypt: the row stays
/// listed, reporting the status and the metadata it needs no decryption for, and the
/// name it holds under the key is the mask.
pub fn withhold_summary_members(summary: &mut PaymentConnectorSummary) {
    summary.name = WITHHELD_MEMBER_MASK.to_string();
}

/// The same withholding for a read of ONE connector, off the same mask: a listing and
/// `GetPaymentConnector` cannot disagree about which member is withheld or what stands
/// in its place.
pub fn withhold_read_members(output: &mut GetPaymentConnectorOutput) {
    output.name = WITHHELD_MEMBER_MASK.to_string();
}
