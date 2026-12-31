// SPDX-License-Identifier: CC0-1.0

//! The two arrangements of the AWS Organizations store that the cross-service
//! suites of this crate start from, stated ONCE here.
//!
//! Both are facts another service owns: an account's membership of an
//! organization, and the roster of the consolidated billing family that
//! membership makes. This crate's handlers read them out of that service's own
//! store when a decision is made, so a suite about what they MEAN on the wire
//! has to put them there first — and the two fixtures below are how, so a suite
//! does not keep its own copy of the record's shape and drift from the others
//! the moment that store grows another slot.
//!
//! They came with the suites relocated here from `core/router/tests/all`, whose
//! own `organizations_presented_membership` and `billingconductor_payer_account`
//! modules hold the same two for the suites that stayed there.

use std::sync::Arc;

use service_com_amazonaws_organizations_awsorganizationsv20161128::state::{
    self as organizations, AccountRecord as OrganizationsAccountRecord, ChildRef,
    ComAmazonawsOrganizationsAwsorganizationsv20161128State as OrganizationsState,
    ACCOUNT_JOINED_METHOD_CREATED, ACCOUNT_STATUS_ACTIVE, ARN_REGION, ARN_SERVICE,
    CHILD_TYPE_ACCOUNT, DEFAULT_FEATURE_SET as ORGANIZATIONS_DEFAULT_FEATURE_SET,
};

/// Hold the account this emulator serves in NO organization — neither one it
/// manages nor one it joined — which is the standing a mount leaves and the one
/// a suite that establishes its own organization starts from.
///
/// `engine` is the one engine the suite's services share, so the store this
/// writes is the very store those services' handlers answer from.
pub(crate) fn leave_the_presented_organization(engine: &Arc<engine::InMemoryEngine>) {
    organizations::service_state(&**engine)
        .expect("the engine bears the AWS Organizations store")
        .lock()
        .clear_membership();
}

/// Put `account_id` in the consolidated billing family the way an account joins
/// one: as a member account of the organization the Organizations store records.
///
/// Billing Conductor adds no account to a family — it READS the family's roster
/// from the Organizations store on the shared engine — so this is where a linked
/// account of the emulated account's family comes from. The record is the one
/// that store keeps for a member account, including the root's child edge, so
/// the roster this links into is the same one `ListAccounts` would report.
pub(crate) fn link_account_to_the_organization(
    engine: &Arc<engine::InMemoryEngine>,
    account_id: &str,
) {
    let state = engine.state::<OrganizationsState>();
    let mut store = state.lock();
    if store.organization.is_none() {
        store.create_organization(ORGANIZATIONS_DEFAULT_FEATURE_SET);
    }
    let organization_id = store
        .organization
        .as_ref()
        .expect("the emulated account belongs to an organization")
        .id
        .clone();
    let root_id = store.root().expect("the organization has a root").id.clone();
    store.children.entry(root_id).or_default().push(ChildRef {
        id: account_id.to_string(),
        child_type: CHILD_TYPE_ACCOUNT.to_string(),
    });
    store.accounts.insert(
        account_id.to_string(),
        OrganizationsAccountRecord {
            arn: engine::emulator_arn(
                ARN_SERVICE,
                ARN_REGION,
                &format!("account/{organization_id}/{account_id}"),
            ),
            id: account_id.to_string(),
            email: format!("{account_id}@example.com"),
            name: format!("Linked account {account_id}"),
            status: ACCOUNT_STATUS_ACTIVE.to_string(),
            joined_method: ACCOUNT_JOINED_METHOD_CREATED.to_string(),
            joined_timestamp: aws_smithy_types::DateTime::from(std::time::SystemTime::now()),
        },
    );
}
