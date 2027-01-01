// SPDX-License-Identifier: CC0-1.0

//! @op ListInventoryUsages
//! IMPLEMENTED: reports the places one certificate of the organization's Certificate
//! inventory was observed in use — "lists the places where one certificate was observed in
//! use, such as load balancers and Amazon CloudFront distributions" — one page at a time,
//! sorted by target in ascending order, beside the total number of usages.
//!
//! A usage is a reference another service's resource holds to the certificate, which is
//! that service's own record: it is read from the shared certificate association directory
//! ([`::service_common::acm_certificate_associations`]) — the same record
//! `DescribeCertificate` reports as `InUseBy` — so a usage this page reports is a resource
//! that really is presenting the certificate, and a certificate nothing references reports
//! none.
//!
//! An ORGANIZATION-scoped read, answered in this order:
//!
//! * "The caller must be the organization's management account or its delegated
//!   administrator. If the caller's account is not in an organization, or the caller is
//!   neither of these accounts, the operation returns AccessDeniedException. The message
//!   names the unmet condition" — decided from AWS Organizations' own record of where this
//!   account stands ([`crate::service::inventory_scope`]) BEFORE anything about the
//!   inventory is answered, so a caller outside the scope is told nothing about what the
//!   inventory holds.
//! * "The operation returns ResourceNotFoundException before the first
//!   PutInventoryConfiguration call" — left to a caller INSIDE that scope, which is what
//!   makes the two refusals mean different things.
//! * "It also returns ResourceNotFoundException when the inventory has no certificate with
//!   the identifier" ([`crate::state::inventory_certificate_not_found_message`]).
//!
//! A REPORTING operation (`@readonly`): it writes nothing of its own. The one write on this
//! path is the pass that materialises what the CLOCK already owed — a validation outcome, a
//! setup status, a reference whose release has fallen due — each of which was due at the
//! same instant whether or not anybody read.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `ListInventoryUsages`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-acm-certificatemanager/smithy-model/com-amazonaws-acm-certificatemanager.json")
//! ```
//!
//! Lists the places where one certificate was observed in use, such as load balancers and
//! Amazon CloudFront distributions. Returns one page of usages and the total number of
//! usages. Usages are sorted by target, in ascending order. To read the next page, repeat
//! the request with the NextToken from the previous response and the same
//! CertificateIdentifier. A NextToken from a request for a different certificate returns
//! ValidationException. The caller must be the organization's management account or its
//! delegated administrator. If the caller's account is not in an organization, or the
//! caller is neither of these accounts, the operation returns AccessDeniedException. The
//! message names the unmet condition. The operation returns ResourceNotFoundException
//! before the first PutInventoryConfiguration call. Until then, only the management account
//! can call it; a delegated administrator receives AccessDeniedException. It also returns
//! ResourceNotFoundException when the inventory has no certificate with the identifier.
//!
//! ## Input
//!
//! * `CertificateIdentifier` (ContentHashIdentifier, len 1..64, pattern ^[a-z0-9]{1,64}$)
//!   **required** — The identifier of the certificate whose usages to list, as
//!   SearchInventory returns it.
//! * `MaxResults` (Integer) — The maximum number of usages to return, 1 to 100. Defaults to
//!   25.
//! * `NextToken` (String) — The NextToken from the previous response, to read the next page.
//!
//! ## Output
//!
//! * `NextToken` (String) — Pass this value as NextToken to read the next page. Absent on the
//!   last page.
//! * `TotalCount` (Long) **required** — How many usages the certificate has in total, not
//!   only on this page. Counted when each page is read, so it can change between pages if the
//!   inventory changes.
//! * `TotalCountRelation` (TotalCountRelation, one of: AT_LEAST | EXACT) **required** —
//!   Whether TotalCount is exact or a lower bound.
//! * `Usages` (InventoryUsageList, len ..100) **required** — The usages on this page, sorted
//!   by target in ascending order.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — You do not have access required to perform this
//!   action.
//! * `InternalServerException` (HTTP 500) — The request processing has failed because of an
//!   unknown error, exception, or failure.
//! * `ResourceNotFoundException` (HTTP 400) — The specified certificate cannot be found in
//!   the caller's account or the caller's account cannot be found.
//! * `ThrottlingException` (HTTP 400) — The request was denied because it exceeded a quota.
//! * `ValidationException` (HTTP 400) — The supplied input failed to satisfy constraints of
//!   an Amazon Web Services service.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ListInventoryUsagesError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-acm-certificatemanager.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ListInventoryUsagesError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.acm#ListInventoryUsages")]
#[derive(Debug)]
pub enum ListInventoryUsagesErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::list_inventory_usages::ListInventoryUsagesError`). It is the wrapped
/// modeled enum widened by the organization-scope refusal
/// ([`crate::service::inventory_scope::Refusable`]): that refusal is answered under the
/// modelled `AccessDeniedException` shape but at the status this service answers the
/// condition with, which a plain variant of the modeled enum cannot express. Every modelled
/// error is rendered exactly as it is without the wrapper.
pub type ListInventoryUsagesError =
    crate::service::inventory_scope::Refusable<ListInventoryUsagesErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ListInventoryUsagesErrorModeled> for ListInventoryUsagesError {
    fn from(modeled: ListInventoryUsagesErrorModeled) -> Self {
        Self::Channel(crate::scaffolded::Scaffolded::Modeled(modeled))
    }
}

/// The `ListInventoryUsages` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ListInventoryUsages<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListInventoryUsages<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListInventoryUsages<Eng>
{
    type Input = ListInventoryUsagesInput;
    type Output = ListInventoryUsagesOutput;
    type Error = ListInventoryUsagesError;

    const NAME: &'static str = "ListInventoryUsages";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_INVENTORY_USAGES_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_INVENTORY_USAGES_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // Authorization comes FIRST: AWS decides it at the IAM layer, ahead of the service
        // reading anything, so a refused caller is told nothing about the organization's
        // inventory — not even whether it holds the certificate the request named. The
        // inventory names no resource of its own (the identifier is a content hash, not an
        // ARN), so the request is judged against the resource IAM writes for such a call.
        crate::service::authorization::authorize(
            &*self.engine,
            ctx,
            Self::NAME,
            crate::service::authorization::ANY_RESOURCE,
        )
        .map_err(ListInventoryUsagesErrorModeled::AccessDeniedException)?;

        // Decoded before anything is read, so a token this service did not issue for THIS
        // certificate is refused without reading the store: "a NextToken from a request for
        // a different certificate returns ValidationException".
        let resume_after = input
            .next_token
            .as_deref()
            .map(|token| decode_next_token(token, &input.certificate_identifier))
            .transpose()?;

        // Where this account stands for the organization's inventory, read from AWS
        // Organizations' own store under that store's lock alone — before this service's
        // store is locked, so the two are never held at once.
        let scope = crate::service::inventory_scope::caller_scope(&*self.engine);

        // Unreachable in the assembled emulator (the engine is the shared store).
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(ListInventoryUsagesErrorModeled::InternalServerException(
                InternalServerException {
                    message: Some(STORE_UNAVAILABLE.to_string()),
                },
            )
            .into());
        };

        let now = ::std::time::SystemTime::now();
        let mut store = state.lock();

        // The crate-wide convention: apply whatever the clock already owes before this call
        // reads the store, so what this page reports is what the inventory holds by now.
        store.materialize_due(now);

        // The organization-role precondition, answered BEFORE any refusal about what the
        // inventory holds: the two mean different things, and a caller that may not read the
        // organization's inventory is told that rather than told to go and configure one.
        if let Some(refused) = scope.refusal(
            crate::service::inventory_scope::InventorySurface::CollectedInventory,
            store.inventory_configuration.is_some(),
        ) {
            return Err(crate::service::inventory_scope::Refusable::OutsideTheScope(
                refused,
            ));
        }

        // "The operation returns ResourceNotFoundException before the first
        // PutInventoryConfiguration call": until then the organization has no inventory for
        // a certificate to be in.
        if store.inventory_configuration.is_none() {
            return Err(not_found(
                crate::state::INVENTORY_CONFIGURATION_NOT_FOUND_MESSAGE.to_string(),
            ));
        }

        // Which certificate the identifier addresses, resolved before the directory is
        // read: "it also returns ResourceNotFoundException when the inventory has no
        // certificate with the identifier".
        let Some(certificate) = store.certificate_in_inventory(&input.certificate_identifier) else {
            return Err(not_found(
                crate::state::inventory_certificate_not_found_message(
                    &input.certificate_identifier,
                ),
            ));
        };
        let certificate_arn = certificate.arn.clone();

        // WHICH resources are presenting the certificate is the owning services' own record,
        // read from the shared directory — under this service's store, which is the lock
        // order every reader of that directory in this crate takes. An engine that carries
        // no directory at all holds no reference, which is a certificate in use nowhere.
        let mut observed: Vec<(String, ::std::time::SystemTime)> =
            match crate::state::certificate_association_directory(&*self.engine) {
                Some(directory) => {
                    let mut directory = directory.lock();
                    // A reference whose release has fallen due is no longer a usage: that
                    // was owed at the same instant whether or not anybody read.
                    directory.materialize_due(now);
                    directory.usages_of(&certificate_arn)
                }
                None => Vec::new(),
            };
        // "Usages are sorted by target, in ascending order" — the one order every page and
        // every resumption of this walk follows, so a token names one position in it.
        observed.sort_by(|left, right| left.0.cmp(&right.0));

        // "How many usages the certificate has in total, not only on this page. Counted when
        // each page is read" (`TotalCount` doc) — every usage was counted here, so the count
        // is EXACT rather than a lower bound.
        let total_count = i64::try_from(observed.len()).unwrap_or(i64::MAX);

        // Page size: the caller's `MaxResults`, else the documented default. The model's own
        // `range 1..100` on that member is already enforced before this handler runs, so the
        // clamp here only bounds the DEFAULT path and cannot admit a page the model forbids.
        let limit = input
            .max_results
            .and_then(|max| usize::try_from(max).ok())
            .unwrap_or(DEFAULT_PAGE_SIZE)
            .clamp(1, MAX_PAGE_SIZE);

        // A `NextToken` names the last target the previous page emitted, and this page
        // starts at the first target strictly after it — whether or not that resource is
        // still presenting the certificate, so a caller paging while references are given up
        // keeps the tail instead of losing it.
        let mut remaining = observed
            .into_iter()
            .skip_while(|(target_arn, _)| {
                resume_after
                    .as_deref()
                    .is_some_and(|resumed| target_arn.as_str() <= resumed)
            })
            .peekable();

        let mut usages: Vec<InventoryUsage> = Vec::new();
        let mut last_target: Option<String> = None;
        while usages.len() < limit {
            let Some((target_arn, observed_at)) = remaining.next() else {
                break;
            };
            usages.push(crate::state::inventory_usage(
                &input.certificate_identifier,
                &target_arn,
                observed_at,
            ));
            last_target = Some(target_arn);
        }
        // A token is issued only when a usage is left beyond this page, and it names the
        // last target the page emitted — inside the certificate the page was cut for, so it
        // cannot resume another certificate's walk.
        let next_token = remaining.peek().and(last_target).map(|target_arn| {
            crate::state::encode_page_cursor(&input.certificate_identifier, &target_arn)
        });

        Ok(ListInventoryUsagesOutput {
            usages,
            next_token,
            total_count,
            total_count_relation: TOTAL_COUNT_EXACT.to_string(),
        })
    }
}

/// The most usages one response carries: "the maximum number of usages to return, 1 to 100"
/// (`ListInventoryUsagesRequest$MaxResults` doc), which the model bounds that member at too.
const MAX_PAGE_SIZE: usize = 100;

/// The page size a request that names no `MaxResults` is served: "Defaults to 25"
/// (`ListInventoryUsagesRequest$MaxResults` doc).
const DEFAULT_PAGE_SIZE: usize = 25;

/// `TotalCountRelation$EXACT`: "the count is exact", which is what a count taken over every
/// usage the inventory holds for the certificate is.
const TOTAL_COUNT_EXACT: &str = "EXACT";

/// The server fault this operation answers when the store is unreachable, which cannot
/// happen in the assembled emulator (the engine IS the shared store).
const STORE_UNAVAILABLE: &str = "The Certificate inventory store is unavailable.";

/// The input member this operation's continuation token arrives in, as the model names it
/// (`ListInventoryUsages.NextToken`,
/// `smithy_query(query="operation", operation="ListInventoryUsages")`). The refusal below
/// reports the member by this name, so the path it states is the path of the member the
/// request really carried the token in.
const NEXT_TOKEN_MEMBER: &str = "NextToken";

/// `ResourceNotFoundException` carrying `message`: the refusal for an inventory the
/// organization has not configured yet, and for an identifier the inventory holds no
/// certificate with.
fn not_found(message: String) -> ListInventoryUsagesError {
    ListInventoryUsagesErrorModeled::ResourceNotFoundException(ResourceNotFoundException {
        message: Some(message),
    })
    .into()
}

/// The target a `NextToken` resumes after, or `ValidationException` when the token did not
/// come from this walk of THIS certificate: "a NextToken from a request for a different
/// certificate returns ValidationException" (`ListInventoryUsages` doc).
///
/// Every step is fallible on purpose: the token is caller-supplied, so no value read out of
/// it may panic the handler, and a forged-but-well-encoded token is refused rather than
/// silently answering some other certificate's page. The refusal names the input member the
/// token arrived in and states the one sentence for the class
/// ([`crate::state::malformed_continuation_token_message`]).
fn decode_next_token(
    token: &str,
    certificate_identifier: &str,
) -> Result<String, ListInventoryUsagesError> {
    crate::state::decode_page_cursor(token, certificate_identifier).ok_or_else(|| {
        ListInventoryUsagesErrorModeled::ValidationException(ValidationException {
            message: Some(crate::state::malformed_continuation_token_message(
                NEXT_TOKEN_MEMBER,
            )),
        })
        .into()
    })
}
