// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a probe that read one `ReceiveMessage` answer in each
//! serialization this endpoint serves while a sibling change was being written.
//!
//! Nothing is lost: that the delivery a queue holds is read back through EVERY request form of
//! this API — the `awsJson1_0` call, the legacy AWS Query `POST` answered in XML, and the same
//! request answered as JSON — is driven end to end by
//! `service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice`'s
//! `tests/all/custom_sender_delivery_read_by_every_queue_request_form.rs`, and the documents
//! themselves are [`crate::query_compatible_json_documents`]'s. `automod` declares this file as
//! an empty module, which runs no test; the next change to touch this directory should delete
//! it, as this one could not — the tool set that writes a file here cannot remove one.
