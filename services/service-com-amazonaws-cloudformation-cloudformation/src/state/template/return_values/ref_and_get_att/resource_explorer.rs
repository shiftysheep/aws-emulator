// SPDX-License-Identifier: CC0-1.0

//! What `Ref` returns for one of the three `AWS::ResourceExplorer2::*` types and what
//! `Fn::GetAtt` reads off it — one concern of [`super`], carried here so that family's rows live
//! together and [`super::rows`] stays inside the line bound this project holds a file to.
//!
//! * the Region's INDEX publishes the ARN Resource Explorer MINTS for it, which is what its
//!   `Ref` returns — so the value here is a STAND-IN of the `index/<uuid>` form that service
//!   builds, which the deployment re-points at what `CreateIndex` really answered
//!   ([`crate::state::provisioner::resource_explorer`]). The `IndexState` it publishes beside it
//!   is that service's own report of the index, so it carries the stand-in a value only the
//!   owning service can produce has ([`service_assigned_document`]) until the create has
//!   answered;
//! * a VIEW publishes the `ViewArn` that service mints, a `view/<name>/<uuid>` carrying the
//!   declared name, which is a stand-in of the same kind;
//! * a DEFAULT-VIEW ASSOCIATION publishes "the unique identifier of the principal for which the
//!   specified view is the default", which is the account this emulator mints — a value the
//!   naming rules compute, so nothing re-points it.

use super::*;

use crate::state::provisioner::resource_explorer::{self, Resource};

/// What `Ref` returns for a resource of one of these types, and what `Fn::GetAtt` reads off it.
///
/// `attributes` is the map the caller is building for the resource, so a row here adds to the
/// one map every row of the table adds to.
pub(super) fn resource_explorer_return_values(
    resource_type: &str,
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let Some(resource_kind) = resource_explorer::resource_of(resource_type) else {
        // A type this family holds no row for is named by its own declaration, which is what
        // every type with no entry in the table gets.
        return (name.to_string(), attributes);
    };
    let identity = match resource_kind {
        Resource::Index => {
            let arn = resource_explorer::index_arn(region, &generated_uuid(resource_type, name));
            attributes.insert(INDEX_ARN_ATTRIBUTE.to_string(), arn.clone());
            attributes.insert(
                INDEX_STATE_ATTRIBUTE.to_string(),
                service_assigned_document(name, INDEX_STATE_ATTRIBUTE),
            );
            arn
        }
        Resource::View => {
            let arn =
                resource_explorer::view_arn(region, name, &generated_uuid(resource_type, name));
            attributes.insert(VIEW_ARN_ATTRIBUTE.to_string(), arn.clone());
            arn
        }
        Resource::DefaultViewAssociation => {
            let principal = ::emulator_server::emulator_account_id().to_string();
            attributes.insert(
                ASSOCIATED_PRINCIPAL_ATTRIBUTE.to_string(),
                principal.clone(),
            );
            principal
        }
    };
    (identity, attributes)
}

/// The attribute each of the three publishes, as its own "Return values" section names it.
const INDEX_ARN_ATTRIBUTE: &str = "Arn";
const INDEX_STATE_ATTRIBUTE: &str = "IndexState";
const VIEW_ARN_ATTRIBUTE: &str = "ViewArn";
const ASSOCIATED_PRINCIPAL_ATTRIBUTE: &str = "AssociatedAwsPrincipal";
