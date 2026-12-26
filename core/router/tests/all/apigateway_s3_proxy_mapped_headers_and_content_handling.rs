// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! harness mounts, so it now lives in that crate instead of in this one's single integration-test
//! target, whose compiled code has to stay inside the link budget.
//!
//! The four rules it reads — the response headers a 200 integration response projects, the form
//! `Integration$contentHandling` carries a payload to the backend in, the form
//! `IntegrationResponse$contentHandling` and a response template answer it in, and the refusal a
//! call outside the integration role's grant earns — are read unchanged, over the same rows, at
//! `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/apigateway_s3_proxy_mapped_headers_and_content_handling.rs`,
//! beside the harness it shares with `apigateway_s3_service_integration` there.
