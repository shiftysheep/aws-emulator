// SPDX-License-Identifier: CC0-1.0

//! The entry a SAML provider's KEY HASHES are reported as, and the element they travel under.
//!
//! "Contains a list of SAMLKeyHashEntry values, each of which pairs a SAML identity provider
//! issuer with its key hashes" (`SAMLKeyHashListType`, `smithy_query(query="shape",
//! shape="SAMLKeyHashListType,SAMLKeyHashEntry")`): the list is the member
//! `GetSAMLProviderResponse$SAMLKeyHashes`, which the model declares with no `@xmlName`, so the
//! element a client reads the hashes under on the awsQuery wire is the member's own name and
//! the read renders it through the derive like every other member of that response
//! (`super::get_saml_provider_types`). The ENTRY is declared here, beside that statement,
//! because it is reached only through that one member.

#[allow(unused_imports)]
use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-iam-awsidentitymanagementv20100508.json");

/// One issuer of a SAML provider's metadata document with the hashes of the signing keys that
/// document publishes for it.
#[smithy_macros::smithy(shape = "com.amazonaws.iam#SAMLKeyHashEntry")]
#[derive(Debug, Clone, Default)]
pub struct SAMLKeyHashEntry {
    /// "The issuer URL of the SAML identity provider that the key hashes are associated with"
    /// (`SAMLKeyHashEntry$IssuerURL`).
    pub issuer_url: Option<String>,
    /// "The list of key hashes for the SAML identity provider issuer"
    /// (`SAMLKeyHashEntry$KeyHashes`).
    pub key_hashes: Option<Vec<String>>,
}
