// SPDX-License-Identifier: CC0-1.0

//! The wire facts of AWS IDENTITY AND ACCESS MANAGEMENT, the api an `AWS` integration whose
//! `uri` names `iam` addresses.
//!
//! Stated here and read by the one rule every AWS QUERY api's call is placed by
//! ([`super::query_api`]): this module keeps no reading of its own, so an integration to this
//! api is served by the same rule that serves every other query api.
//!
//! The facts are the ones that api's own model publishes
//! (`smithy_query(query="service_info",model_path="services/
//! service-com-amazonaws-iam-awsidentitymanagementv20100508/smithy-model/
//! com-amazonaws-iam-awsidentitymanagementv20100508.json")`): the `awsQuery` protocol, the
//! `sigv4Name` and `arnNamespace` `iam`, the api version its requests state and the XML
//! namespace its documents carry. Its endpoint is PARTITION-GLOBAL — IAM's resources are global,
//! so the service publishes one host for the partition rather than one per Region — which is the
//! host the in-process call is addressed at.

use super::query_api::QueryApi;

/// AWS Identity and Access Management, as [`super::query_api`] places a call against it.
pub(super) const API: QueryApi = QueryApi {
    subdomain: "iam",
    service_name: "AWS Identity and Access Management",
    api_version: "2010-05-08",
    xml_namespace: "https://iam.amazonaws.com/doc/2010-05-08/",
    action_namespace: "iam",
    global_endpoint: true,
};
