// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a single-service rule that MOVED into the crate that owns the
//! operation.
//!
//! What it read — the property names `GetSearchSuggestions` answers for a stored trial
//! component, which are the dotted paths of the keys that component carries in a keyed member
//! of its searchable entity — is a rule of the SageMaker CONTROL PLANE alone. It was driven
//! here because the SageMaker METRICS endpoint shares the SigV4 signing name `sagemaker` and
//! was mounted beside the control plane, but nothing the rule asserts reads that endpoint's
//! store: a trial component's metric series live in the metrics service's own state and the
//! control plane holds none, which this suite recorded as a known gap and asserted nothing
//! about. So the rule now lives in
//! `services/service-com-amazonaws-sagemaker-sagemaker/tests/all/search_suggestion_property_names.rs`,
//! row for row and hint for hint, and the two services' coexistence under one signing name —
//! the only thing the metrics call here showed — stays pinned where it belongs, by
//! `crate::sagemaker_signing_name_routing`, whose last test drives `BatchPutMetrics` and
//! `BatchGetMetrics` with the whole family mounted.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! x86-64 release is measured against: a rule that needs ONE service belongs in that service's
//! own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a path should delete it.
