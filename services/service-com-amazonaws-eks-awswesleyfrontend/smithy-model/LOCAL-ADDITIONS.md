# Local additions to the Smithy model snapshot

`com-amazonaws-eks-awswesleyfrontend.json` in this directory is a snapshot of the published
Amazon EKS model and is kept EXACTLY as shipped: it is a third-party artefact consumed at
build time by `#[smithy_macros::smithy]`, so an edit there would be invisible to a reader of
the crate's source and lost on the next refresh.

Two members of this service are held to NO constraint the published snapshot states for them,
and one shape carries a member the snapshot does not declare at all. All three are declared in
this crate's own source instead, from a small overlay model beside the snapshot
(`local-additions.json`), so each declaration is generated the same way every modelled
shape is — one member list, one set of constraint traits, no hand-written schema,
serializer or validator.

## `DescribeAddonVersionsRequest$maxResults` is not a bound this listing applies

- **What AWS does**: the add-on version catalog is answered WHOLE — every add-on that
  matches the request's filters, and no `nextToken` — whatever page size the request asks
  for, including a page size above the hundred the member's documentation prints and one
  below the one it prints as the minimum. The listing never pages, so the member names no
  page it could cut: it publishes no bounds and narrows nothing.
- **What the snapshot declares**: `@range(min: 1, max: 100)` on
  `DescribeAddonVersionsRequestMaxResults`, the shape only this operation targets. Held to
  it, the request walk in front of the operation refuses a request the recorded service
  answers.
- **Where it is declared**: `src/ops/types/describe_addon_versions_types.rs`, which holds
  this operation's input type. It is generated from `local-additions.json`, which restates
  `DescribeAddonVersionsRequest` against the snapshot's own members and `@httpQuery`
  bindings — so the request is read exactly as the snapshot binds it — with the page size
  carrying no `@range` at all.
- **What else is in the overlay**: only the shapes those members target, and only as much of
  each as codegen reads: the page-size integer, the string list the three filter members
  are, and the plain string the snapshot targets for the other three — each named by the
  snapshot's own shape id, so the overlay restates the snapshot and contradicts it nowhere
  but on the page size.
- **What is NOT in it**: the page-size shapes of the listings that page and are held to the
  published range (`ListClusters`, `ListAddons`, `ListNodegroups`). Each keeps the snapshot's
  own `@range(min: 1, max: 100)` and still refuses a page size outside it, at either end.

`tests/all/listing_page_size_contract.rs` pins both halves on the wire — which listings
refuse a page size outside the published bounds and which answer every page size whole —
beside `tests/all/addon_versions.rs`, which holds the catalog to the same answer at every
page size. If the snapshot is ever refreshed with the unbounded page size, the local
declaration should give way to the modelled shape, and the derive in that types module
should go back to naming the snapshot alone.

## `DescribeClusterVersionsRequest$maxResults` accepts a wider range than it declares

- **What AWS does**: the published cluster-version calendar answers a `maxResults` of ZERO
  with the whole calendar and no `nextToken` — the value asks for no page limit rather than
  for a page of no rows — and refuses one above a hundred with
  `InvalidParameterException`. So the range the read accepts runs from zero, not from one.
- **What the snapshot declares**: `@range(min: 1, max: 100)` on
  `DescribeClusterVersionMaxResults`, the shape only this operation targets. Held to it, the
  request walk in front of the operation refuses a page size the recorded service answers
  with the listing.
- **Where it is declared**: `src/ops/types/describe_cluster_versions_types.rs`, which holds
  this operation's input type. It is generated from `local-additions.json`, which restates
  `DescribeClusterVersionsRequest` against the snapshot's own members and `@httpQuery`
  bindings — so the request is read exactly as the snapshot binds it — with the page size
  carrying no `@range` at all.
- **What bounds it instead**: the range the OPERATION accepts, with the sentence it refuses
  one outside that range with, in `src/service/parameter_contract.rs`
  (`page_size_contract`), answered before dispatch by `src/service/page_size_sentence.rs`.
  One bound, in one place, so nothing can refuse a page size the listing accepts.
- **What else is in the overlay for it**: only the shapes its members target, and only as
  much of each as codegen reads: the page-size integer, the boxed boolean of its two flags,
  the string list its version filter is, the two status enums with the snapshot's own values,
  and the plain string the snapshot targets for the rest — each named by the snapshot's own
  shape id.

`tests/all/listing_page_size_contract.rs` pins it on the wire beside the other listings.

## `PodIdentityAssociationSummary` answers with `roleArn`

- **What AWS does**: every recorded 200 `ListPodIdentityAssociations` response carries
  `associations[].roleArn`, the IAM role of each association — the same role
  `DescribePodIdentityAssociation` reports for it.
- **What the snapshot declares**: the shape's six other members, and documentation listing
  `roleArn` among the members the summary drops compared with the full
  `PodIdentityAssociation`. Declared that way, a listing reports no role at all, so a
  client reconciling which role each service account maps to has to describe every row.
- **Where it is declared**: `src/ops/types/list_pod_identity_associations_types.rs`, which
  holds this operation's types. It is generated from `local-additions.json`, which
  restates the structure against the snapshot's own members and targets and adds that one.
- **What else is in the overlay for it**: nothing — every member targets the plain string
  the snapshot targets, which the overlay already declares.
- **Where the value comes from**: `crate::state::PodIdentityAssociationRecord::to_summary`,
  the one projection the listing runs, off the same field the describe reports, so a list
  and a describe of one association cannot name different roles.

`tests/all/list_pod_identity_associations.rs` pins it on the wire: every listed row
carries the role its create named, and it agrees with the describe of the same
association. If the snapshot is ever refreshed with that member, the local declaration
should give way to the modelled shape.
