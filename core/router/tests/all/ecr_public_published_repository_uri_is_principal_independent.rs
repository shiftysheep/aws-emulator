// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite whose rule the OWNING crate now drives.
//!
//! What it read — that the gallery address `Repository$repositoryUri` publishes is a property
//! of where that plane is SERVED, so every principal reading a repository is published the one
//! value and neither the identity a request speaks for nor what it claims about the endpoint it
//! reached moves it — needs `ecr-public` beside IAM, which holds the identity-based documents,
//! and STS, which resolves which principal an access key speaks for. That is three services,
//! but this crate DEPENDS on all three
//! (`services/service-com-amazonaws-ecrpublic-spencerfrontendservice/Cargo.toml` names the IAM
//! and STS crates), so its own test binary mounts exactly the set this suite built: the rows
//! now live in
//! `services/service-com-amazonaws-ecrpublic-spencerfrontendservice/tests/all/identity_authorization.rs`,
//! as `every_principal_is_published_the_same_gallery_address_for_a_repository`, over the same
//! class — each principal (the creating IAM user, a reading IAM user, the account's own
//! ambient credential), each operation that publishes the value (the create, the named read,
//! the unfiltered page), each endpoint form a request claims to have reached, and each
//! repository-name form the modelled pattern admits — with the composition
//! `repositoryUri == registryUri + "/" + repositoryName` read through `DescribeRegistries` by
//! that same principal. Which address this process publishes for each address it can be served
//! at stays where it was, in that crate's own `published_gallery_address` suite.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget: a
//! suite whose services are all reachable from the owning crate's own test binary belongs
//! there. The file is left without items only because `automod` declares one module per `.rs`
//! file in this directory; the next change to touch it should delete it.
