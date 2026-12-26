// SPDX-License-Identifier: CC0-1.0

//! The CloudFormation stack an IMPORT adopts: what Service Catalog has to know about a
//! stack before it can govern it as a provisioned product, read from the service that owns
//! it.
//!
//! "Resource import only supports CloudFormation stack ARNs. CloudFormation StackSets, and
//! non-root nested stacks, are not supported. The CloudFormation stack must have one of the
//! following statuses to be imported: CREATE_COMPLETE, UPDATE_COMPLETE,
//! UPDATE_ROLLBACK_COMPLETE, IMPORT_COMPLETE, and IMPORT_ROLLBACK_COMPLETE"
//! (`ImportAsProvisionedProduct`). Every one of those is a question about the STACK, which
//! is CloudFormation's record rather than this service's, so the import asks CloudFormation
//! over the in-process transport every other seam of this crate uses
//! ([`super::in_process_cloudformation`]) instead of keeping a copy of it.
//!
//! What an import stores is therefore one thing: the HANDLE CloudFormation addresses that
//! stack by, which is the same handle a launch of this service's own is answered with
//! ([`super::LaunchOutcome::Deployed`]). From there on an imported provisioned product is
//! read, reported and TORN DOWN exactly as a launched one — through [`super::Deployment`] —
//! so terminating it deletes that stack, and with it the resources the stack created.

use std::time::SystemTime;

use super::cloudformation::{error_message, in_process_cloudformation};
use super::ComAmazonawsServicecatalogAws242servicecatalogserviceState as CatalogState;
use super::ProvisionedProduct;

/// The `StackStatus` values a stack may be imported FROM: "the CloudFormation stack must
/// have one of the following statuses to be imported: CREATE_COMPLETE, UPDATE_COMPLETE,
/// UPDATE_ROLLBACK_COMPLETE, IMPORT_COMPLETE, and IMPORT_ROLLBACK_COMPLETE"
/// (`ImportAsProvisionedProduct`).
///
/// Every one of them is a status in which the stack's resources stand as the template
/// declares them, which is what makes the stack something a product version can be said to
/// describe; a stack in any other status is mid-operation, rolled back or gone.
pub const IMPORTABLE_STACK_STATUSES: &[&str] = &[
    "CREATE_COMPLETE",
    "UPDATE_COMPLETE",
    "UPDATE_ROLLBACK_COMPLETE",
    "IMPORT_COMPLETE",
    "IMPORT_ROLLBACK_COMPLETE",
];

/// What CloudFormation reports about the stack an import names.
#[derive(Debug, Clone)]
pub struct ImportedStack {
    /// The id CloudFormation minted for the stack — the handle every later read of it and
    /// its teardown address it by, which is the same handle a launch of this service's own
    /// is answered with.
    pub stack_id: String,
    /// The stack's `StackStatus`, which decides whether it may be imported at all
    /// ([`IMPORTABLE_STACK_STATUSES`]).
    pub status: String,
    /// Whether this is a NON-ROOT NESTED stack: one CloudFormation reports a parent stack
    /// for, which resource import does not support.
    pub nested: bool,
}

impl ImportedStack {
    /// Whether the stack's status is one an import may be performed from.
    pub fn importable(&self) -> bool {
        IMPORTABLE_STACK_STATUSES.contains(&self.status.as_str())
    }
}

/// What an import could learn about the stack its `PhysicalId` names.
#[derive(Debug, Clone)]
pub enum StackToImport {
    /// CloudFormation holds the stack, and reports this about it.
    Held(ImportedStack),
    /// CloudFormation ANSWERED that there is no such stack to import — it refused the read
    /// under a code of its own, so what the physical id names does not exist as far as the
    /// service that owns stacks is concerned. Its sentence travels for the log only: the
    /// import reports the resource it could not resolve.
    NotHeld(String),
    /// NOTHING answered, so nothing is known about the stack: no CloudFormation is mounted
    /// beside this service to ask, or the call came back with no answer of the service's at
    /// all. Evidence of nothing rather than of a missing stack, which is why it is not the
    /// same thing as [`StackToImport::NotHeld`].
    Unanswered(String),
}

/// Ask CloudFormation about the stack `physical_id` names ([`StackToImport`]).
///
/// `PhysicalId` "only currently supports CloudFormation stack IDs", and a stack id IS the
/// ARN CloudFormation addresses the stack by, so the value is passed to CloudFormation's
/// own read as the stack it names rather than parsed here: what a stack is and whether it
/// exists are that service's answers to give.
pub async fn stack_to_import(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_id: &str,
) -> StackToImport {
    use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

    let described = match in_process_cloudformation(ctx, region)
        .describe_stacks()
        .stack_name(physical_id)
        .send()
        .await
    {
        Ok(described) => described,
        Err(error) => {
            // A refusal CloudFormation answered under a code of its own is its verdict on
            // the read — the stack is not one it holds; anything else answered nothing.
            let refused = error
                .as_service_error()
                .and_then(ProvideErrorMetadata::code)
                .is_some();
            let reason = error_message(error);
            return match refused {
                true => StackToImport::NotHeld(reason),
                false => StackToImport::Unanswered(reason),
            };
        }
    };
    match described.stacks.unwrap_or_default().into_iter().next() {
        Some(held) => StackToImport::Held(ImportedStack {
            // The id CloudFormation holds for the stack addresses it for every later read,
            // a deleted stack included; a stack it reported without one is addressed by the
            // value the request named it with, which is what resolved it here.
            stack_id: held
                .stack_id
                .filter(|id| !id.is_empty())
                .unwrap_or_else(|| physical_id.to_string()),
            status: held
                .stack_status
                .map(|status| status.as_str().to_string())
                .unwrap_or_default(),
            // "Non-root nested stacks are not supported": a nested stack is one
            // CloudFormation reports a PARENT for.
            nested: held
                .parent_id
                .is_some_and(|parent_stack| !parent_stack.is_empty()),
        }),
        None => StackToImport::NotHeld(super::no_stack_named_message(physical_id)),
    }
}

/// The sentence an import of a stack whose status it cannot be performed from is refused
/// with: the stack the request named, the status CloudFormation holds it in, and the
/// statuses an import is performed from, which the operation's own documentation lists
/// ([`IMPORTABLE_STACK_STATUSES`]).
pub fn stack_status_not_importable_message(stack: &str, status: &str) -> String {
    format!(
        "Stack {stack} is in {status} status, which is not valid for import. The stack must \
         be in one of the following statuses: {}.",
        IMPORTABLE_STACK_STATUSES.join(", ")
    )
}

/// The sentence an import of a non-root NESTED stack is refused with: resource import is
/// documented over root stacks, and only the stack the request named is variable.
pub fn nested_stack_not_importable_message(stack: &str) -> String {
    format!("Stack {stack} is a non-root nested stack, which is not supported for import.")
}

/// The sentence an import of a stack this account already governs as a provisioned product
/// is refused with: a resource that is already under this service's management is
/// ASSOCIATED WITH SERVICE CATALOG, and a second import of it would associate it twice.
/// The refusal addresses the RESOURCE the caller named and nothing else — its only
/// variable part is the `PhysicalId` the request carried, taken verbatim — so it names
/// neither the provisioned product that governs the resource nor any other handle of this
/// service's own, which the caller never asked about and cannot act on.
pub fn already_imported_message(physical_id: &str) -> String {
    format!(
        "Resource with physical id {physical_id} has already been associated with Service \
         Catalog."
    )
}

impl CatalogState {
    /// The provisioned product this account already governs the stack `stack_id` through,
    /// or `None` when no live provisioned product is backed by it.
    ///
    /// A stack stands behind ONE provisioned product: a launch stood it up for that product
    /// or an import adopted it for one, so a second import of the same stack would leave two
    /// provisioned products governing one deployment and two terminations deleting it.
    pub fn provisioned_product_by_stack(
        &self,
        stack_id: &str,
        now: SystemTime,
    ) -> Option<&ProvisionedProduct> {
        self.live_provisioned_products(now)
            .find(|provisioned| provisioned.stack() == Some(stack_id))
    }
}
