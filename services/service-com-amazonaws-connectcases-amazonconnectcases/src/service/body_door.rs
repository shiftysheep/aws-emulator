// SPDX-License-Identifier: CC0-1.0

//! The FRONT DOOR this service's operations are served behind: which operations the
//! body-validating layer ahead of the handlers fronts, and the one it does not.
//!
//! The rule that layer applies, the violations it reads and the answer it states are the
//! shared ones ([`::service_common::front_door`]); this module holds only the per-service
//! half — the table of operations served behind it, built from the one shared engine. See
//! [`crate::service`] for what each half of the rule is and what the recordings show.

use ::service_common::front_door::{FrontDoor, FrontDoorTable};
use ::smithy_server_runtime::OperationRoutingTable;
use ::std::sync::Arc;

use super::template_wire_form::ServedTemplate;

/// `GetTemplate` is served behind the same door and then behind one layer more: its success
/// body carries a member the model does not declare, which only the layer holding the
/// rendered bytes can write ([`super::template_wire_form`]). It is wired by hand rather than
/// through `serve` because that layer wraps the door rather than the operation.
const GET_TEMPLATE: &str = "GetTemplate";

/// Every modelled operation the body-validating layer fronts, each wrapped in the shared
/// front door and keyed by its own modelled name (which [`FrontDoorTable`] reads off the
/// operation), so the rule is applied by ONE code path rather than per operation.
///
/// `CreateCase` is absent on purpose: the recordings show its body refused in the modelled
/// per-member wording rather than with the door's fixed sentence, so it is left to the
/// generated routing table (see [`crate::service`]). Every other operation is here,
/// including the ones that bind nothing to the body — such an operation simply never has a
/// body violation to find, which the door reads off its input schema.
///
/// Four of them are served behind one more layer each, added after the loop below under the
/// same modelled name: the two related-item writes, whose body carries constraints at UNION
/// members that the framework's walk cannot see ([`super::union_member_bounds`]), and the two
/// operations whose LIST members travel outside the request body, whose refusal quotes the
/// collection the request carried ([`super::uri_list_clauses`]).
pub fn table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let mut front_door = FrontDoorTable::new();
    front_door
        .serve(crate::ops::batch_get_case_rule::BatchGetCaseRule::new(Arc::clone(engine)))
        .serve(crate::ops::batch_get_field::BatchGetField::new(Arc::clone(engine)))
        .serve(crate::ops::batch_put_field_options::BatchPutFieldOptions::new(Arc::clone(
            engine,
        )))
        .serve(crate::ops::batch_update_case::BatchUpdateCase::new(Arc::clone(engine)))
        .serve(crate::ops::create_case_rule::CreateCaseRule::new(Arc::clone(engine)))
        .serve(crate::ops::create_domain::CreateDomain::new(Arc::clone(engine)))
        .serve(crate::ops::create_field::CreateField::new(Arc::clone(engine)))
        .serve(crate::ops::create_layout::CreateLayout::new(Arc::clone(engine)))
        .serve(crate::ops::create_template::CreateTemplate::new(Arc::clone(engine)))
        .serve(crate::ops::delete_case::DeleteCase::new(Arc::clone(engine)))
        .serve(crate::ops::delete_case_rule::DeleteCaseRule::new(Arc::clone(engine)))
        .serve(crate::ops::delete_domain::DeleteDomain::new(Arc::clone(engine)))
        .serve(crate::ops::delete_field::DeleteField::new(Arc::clone(engine)))
        .serve(crate::ops::delete_layout::DeleteLayout::new(Arc::clone(engine)))
        .serve(crate::ops::delete_related_item::DeleteRelatedItem::new(Arc::clone(engine)))
        .serve(crate::ops::delete_template::DeleteTemplate::new(Arc::clone(engine)))
        .serve(crate::ops::get_case::GetCase::new(Arc::clone(engine)))
        .serve(crate::ops::get_case_audit_events::GetCaseAuditEvents::new(Arc::clone(engine)))
        .serve(crate::ops::get_case_event_configuration::GetCaseEventConfiguration::new(
            Arc::clone(engine),
        ))
        .serve(crate::ops::get_domain::GetDomain::new(Arc::clone(engine)))
        .serve(crate::ops::get_layout::GetLayout::new(Arc::clone(engine)))
        .serve(crate::ops::get_merge_cases_status::GetMergeCasesStatus::new(Arc::clone(engine)))
        .serve(crate::ops::list_case_rules::ListCaseRules::new(Arc::clone(engine)))
        .serve(crate::ops::list_cases_for_contact::ListCasesForContact::new(Arc::clone(engine)))
        .serve(crate::ops::list_domains::ListDomains::new(Arc::clone(engine)))
        .serve(crate::ops::list_fields::ListFields::new(Arc::clone(engine)))
        .serve(crate::ops::list_layouts::ListLayouts::new(Arc::clone(engine)))
        .serve(crate::ops::list_tags_for_resource::ListTagsForResource::new(Arc::clone(engine)))
        .serve(crate::ops::list_templates::ListTemplates::new(Arc::clone(engine)))
        .serve(crate::ops::put_case_event_configuration::PutCaseEventConfiguration::new(
            Arc::clone(engine),
        ))
        .serve(crate::ops::search_all_related_items::SearchAllRelatedItems::new(Arc::clone(
            engine,
        )))
        .serve(crate::ops::search_cases::SearchCases::new(Arc::clone(engine)))
        .serve(crate::ops::search_related_items::SearchRelatedItems::new(Arc::clone(engine)))
        .serve(crate::ops::start_merge_cases::StartMergeCases::new(Arc::clone(engine)))
        .serve(crate::ops::tag_resource::TagResource::new(Arc::clone(engine)))
        .serve(crate::ops::update_case::UpdateCase::new(Arc::clone(engine)))
        .serve(crate::ops::update_case_rule::UpdateCaseRule::new(Arc::clone(engine)))
        .serve(crate::ops::update_field::UpdateField::new(Arc::clone(engine)))
        .serve(crate::ops::update_layout::UpdateLayout::new(Arc::clone(engine)))
        .serve(crate::ops::update_related_item::UpdateRelatedItem::new(Arc::clone(engine)))
        .serve(crate::ops::update_template::UpdateTemplate::new(Arc::clone(engine)));
    let mut table = front_door.finish();
    // The same door this table's `new()` builds for every other operation
    // (`FrontDoorTable::serve`), with the template's wire form answered around it.
    table.add_operation(
        GET_TEMPLATE,
        Box::new(ServedTemplate::new(FrontDoor::new(
            crate::ops::get_template::GetTemplate::new(Arc::clone(engine)),
        ))),
    );
    // The operations served behind one layer MORE than the door, each built from the same
    // shared engine and keyed by the same modelled name the loop above keys one by.
    super::union_member_bounds::serve(&mut table, engine);
    super::uri_list_clauses::serve(&mut table, engine);
    table
}
