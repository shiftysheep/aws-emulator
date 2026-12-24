// SPDX-License-Identifier: CC0-1.0

//! A RETIRED suite, intentionally empty — the husk of one driving of rules its siblings pin.
//!
//! What it held: an encrypted EBS volume's data key, requested of AWS KMS under the key that
//! protects the volume with the volume's own id in the `aws:ebs:id` encryption context, read
//! back through `cloudtrail:LookupEvents` over three services on one engine.
//!
//! Every rule it drove is pinned beside it:
//!
//! * that the data key is drawn FOR THAT VOLUME — one key per volume, under an encryption
//!   context carrying the new volume's id, as the record's own `requestParameters` report, and
//!   none at all for a volume under no customer managed key — is pinned over a wider table by
//!   the EC2 crate's own
//!   `services/service-com-amazonaws-ec2-amazonec2/tests/all/volume_data_key_audit.rs`, which
//!   mounts Amazon EC2 and AWS KMS on one engine and reads the very document that lookup
//!   reports;
//! * that a record of a KMS call names the key it acted on as `(AWS::KMS::Key, <key ARN>)`
//!   among its `resources` is pinned by the KMS crate's own
//!   `services/service-com-amazonaws-kms-trentservice/tests/all/audited_key_resources.rs`;
//! * that a served and a refused call reach `cloudtrail:LookupEvents` over the assembled
//!   router, each under the serving service's own `eventSource`, is pinned by
//!   `ec2_management_events.rs` in this directory.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a binary that does not link blocks every release, and a further driving
//! of rules its siblings already pin is the first thing to go.
