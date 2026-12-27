// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty of cases: the rule it read is pinned over a WIDER table
//! by the crate that owns it, and this crate's one integration-test target links every
//! service crate, so its compiled code has to stay inside the link budget. Only the
//! arrangement its sibling suites reach for ([`link_account_to_the_organization`]) stays.
//!
//! What it held, and where it is carried:
//!
//! * the GATE itself — Billing Conductor is a payer-account-only API, so a caller that is not
//!   the payer account of the consolidated billing family is refused HTTP 403
//!   `AccessDeniedException` with a `Message` built from the request, before anything is read
//!   or written, while the payer is served from persisted state — is read by
//!   `services/service-com-amazonaws-billingconductor-awsbillingconductor/tests/all/payer_account_gate.rs`
//!   over EVERY operation the model declares (its row set is checked against the model), over
//!   each later stage the denied request would otherwise have reached, over the constraint
//!   class that still precedes the gate, and over which account the store records as the
//!   payer — where this suite drove four operations and three payer settings;
//! * the ASSEMBLED-ROUTER dimension it added on top — that no other service's claim or signing
//!   name takes these routes once every service is mounted — is the router's own question
//!   rather than this service's, and is read for the router as a whole by
//!   [`super::assembled_router_refusal_identities`] and by the signing-name routing suites
//!   beside it. The sibling suites that still drive Billing Conductor over the assembled
//!   router ([`super::billingconductor_payer_from_organizations`],
//!   [`super::billing_group_billing_views_follow_billing_conductor`] and
//!   [`super::billing_view_segments_follow_account_relationships`]) keep answering on that
//!   path.

use aws_emulator_router::InMemoryEngine;
use service_com_amazonaws_organizations_awsorganizationsv20161128::state::{
    AccountRecord as OrganizationsAccountRecord, ChildRef,
    ComAmazonawsOrganizationsAwsorganizationsv20161128State as OrganizationsState,
    ACCOUNT_JOINED_METHOD_CREATED, ACCOUNT_STATUS_ACTIVE, ARN_REGION, ARN_SERVICE,
    CHILD_TYPE_ACCOUNT, DEFAULT_FEATURE_SET as ORGANIZATIONS_DEFAULT_FEATURE_SET,
};

/// Put `account_id` in the consolidated billing family the way an account joins one: as a
/// member account of the organization the Organizations store records.
///
/// Billing Conductor adds no account to a family — it READS the family's roster from the
/// Organizations store on the shared engine — so this is where a linked account of the
/// emulated account's family comes from. The record is the one that store keeps for a
/// member account, including the root's child edge, so the roster this links into is the
/// same one `ListAccounts` would report.
///
/// The organization itself is established first, through Organizations' own single
/// organization writer, when this account manages none yet: the organization a linked
/// account belongs to is the one the emulated account MANAGES, which a mounted control
/// plane's own membership — in an organization another account manages — is not.
///
/// `pub(crate)` because the sibling suites that put a linked account in the family reach for
/// this arrangement rather than keeping a copy of it each.
pub(crate) fn link_account_to_the_organization(engine: &InMemoryEngine, account_id: &str) {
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
    let root_id = store
        .root()
        .expect("the organization has a root")
        .id
        .clone();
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
