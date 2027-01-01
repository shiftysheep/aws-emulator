// SPDX-License-Identifier: CC0-1.0

//! The cases this suite held asserted that pointing a secret at another KMS key
//! re-encrypted the versions the service's own staging labels reach, which is what
//! `UpdateSecretRequest$KmsKeyId` reads as. AWS records the opposite: a key change leaves
//! every version already stored sealed under the key it was written with, so the suite was
//! rewritten against that rule and now lives in
//! [`crate::secret_key_change_keeps_each_versions_key`], beside the authority half of the
//! same rule in [`crate::secret_customer_key_caller_authority`].
