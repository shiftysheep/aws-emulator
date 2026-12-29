Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: 96d4c1beb3d729f2acdc29f3d68a98529bc5e1d0

# DEFAULT_MAX_RESULTS' doc sources the default page size from two listings while all six of this service's listings derive it from that constant

_Filed: 2026-12-27T22:42:59Z_
_Operation: ListApplications | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `96d4c1beb3d729f2acdc29f3d68a98529bc5e1d0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::DEFAULT_MAX_RESULTS` is the page size every paginated `List` of this service falls back to when the request carries no `MaxResults`; `crate::state::page_size` is the single conversion all six listings call, and each of them passes `input.max_results` into it.

The constant's own doc states where the number comes from as "`MaxResults` range 1..50 on both `ListEventIntegrations` and `ListDataIntegrations`" — a two-listing census. The crate contradicts that scope in two places of its own: the same module's `page_token_key` doc says "The secret the six listings of this service authenticate their page cursors under", and the suite that pins this very conversion opens with "All six List operations share one conversion of `MaxResults` into the number of records a page holds (`state::page_size`)" and tables "the six listings of this service".

All six listings (`ListApplications`, `ListApplicationAssociations`, `ListDataIntegrations`, `ListDataIntegrationAssociations`, `ListEventIntegrations`, `ListEventIntegrationAssociations`) bind `MaxResults` with the same `range 1..50`, so the number itself is right — but the doc names a third of the operations that justify it, and a reader checking whether the default still holds after a listing is added or changed is pointed at two of six. The defect is the understated census in the doc of a constant the whole listing surface reads.

## Evidence

The two-listing census, services/service-com-amazonaws-appintegrations-amazonappintegrationservice/src/state.rs:39-42:
    /// The page size a paginated `List` uses when the caller sends no `MaxResults`: the
    /// largest page the model allows (`MaxResults` range 1..50 on both
    /// `ListEventIntegrations` and `ListDataIntegrations`).
    pub const DEFAULT_MAX_RESULTS: usize = 50;

The one conversion every listing calls, state.rs:1923-1927:
    pub fn page_size(max_results: Option<i32>) -> usize {
        max_results.map_or(DEFAULT_MAX_RESULTS, |max| {
            usize::try_from(max).unwrap_or(DEFAULT_MAX_RESULTS)
        })
    }

The same module saying six, state.rs:1307-1311: "The secret the six listings of this service authenticate their page cursors under".

The suite that pins the conversion, tests/all/list_page_size.rs:3-9: "The page size every listing of this service derives from the modelled `MaxResults`. // All six List operations share one conversion of `MaxResults` into the number of records a page holds (`state::page_size`), so this suite drives each of them in turn" — and list_page_size.rs:147: "The table's rows are the six listings of this service".

The four callers the doc omits, each `crate::state::page_size(input.max_results)`: src/ops/list_applications.rs:183, src/ops/list_application_associations.rs:197, src/ops/list_data_integration_associations.rs:197, src/ops/list_event_integration_associations.rs:186 — alongside the two it names, src/ops/list_data_integrations.rs:179 and src/ops/list_event_integrations.rs:176.

All six bind the same bound (OPERATIONS.md lines 100, 108, 116, 124, 132, 140): `MaxResults` (integer, range 1..50, @httpQuery(maxResults)).

## Steps to Reproduce

1. Open services/service-com-amazonaws-appintegrations-amazonappintegrationservice/src/state.rs and read lines 39-42: the default page size is sourced from "`MaxResults` range 1..50 on both `ListEventIntegrations` and `ListDataIntegrations`".
2. Grep the crate for `crate::state::page_size(` — six call sites, one per listing handler (list_applications.rs:183, list_application_associations.rs:197, list_data_integrations.rs:179, list_data_integration_associations.rs:197, list_event_integrations.rs:176, list_event_integration_associations.rs:186).
3. Read state.rs:1307 in the same module: "The secret the six listings of this service authenticate their page cursors under".
4. Read tests/all/list_page_size.rs:3-9 and :147, which both say the conversion and its table span all six List operations.
5. Compare with OPERATIONS.md lines 100/108/116/124/132/140: every one of the six listings declares `MaxResults` with `range 1..50`, so the doc's evidence names two of six.
