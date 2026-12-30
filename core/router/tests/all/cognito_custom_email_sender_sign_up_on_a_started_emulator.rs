// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — retired so this target's one test binary stays inside the link budget the
//! x86-64 release refuses to build past, and kept as a file because `automod` declares one
//! module per `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! The RULE it drove — a pool whose `LambdaConfig` carries a `CustomEmailSender` hands every
//! emailed code to that function instead of mailing it, under the issuing stage's own
//! `triggerSource`, for the account the operation stored, with `request.code` a published
//! Encryption SDK message whose data key the pool's `KMSKeyID` wrapped, and a value that
//! function was never handed confirms nothing — is pinned by the suites of the crate that owns
//! the trigger, as this file's own header named them:
//! `services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/tests/all/`'s
//! `custom_email_sender_sign_up_delivery` (the delivery a registration makes, at an address no
//! user holds, at one a confirmed user holds as its verified alias, and at a fresh one after
//! it), `custom_sender_sign_up_delivery_estates` (the same across the pool estates a
//! registration can be made in, feature plan included), `custom_sender_alias_collision_chain`
//! (the delivered codes driving the whole alias-collision chain — the `AliasExistsException`
//! refusal, the code that refusal spent, and the `ForceAliasCreation` migration),
//! `custom_email_sender_live_code` and `custom_email_sender_node_handler` (the code read back
//! out of the delivered message by a holder of the pool's key and by the function itself),
//! `trigger_invoke_permission` (the resource-based grant Amazon Cognito's own principal needs on
//! every trigger function, which each of those suites writes) and
//! `custom_sender_delivery_read_by_every_queue_request_form` (that same delivery read off the
//! sink through EVERY request form the queue API serves — the `awsJson1_0` call, the legacy AWS
//! Query `POST` answered in XML, and that request answered as JSON).
//!
//! What is DROPPED with it, and is NOT claimed to be covered elsewhere: the harness, not the
//! rule — the estate deployed by a CloudFormation stack rather than by this service's own calls,
//! an execution role IAM holds whose only grant is the send the handler makes, and all five
//! services signed and served over the started binary's TLS front door. The rule those legs
//! carried is asserted by the suites above; a second driving of it through the heaviest harness
//! in this target (a suite that STARTS the binary carries the largest body of all) is what the
//! link budget cannot afford, and it is the coverage this directory retires first — dozens of
//! husks beside this one say so. The next change that can delete a path should remove this file,
//! and a change with room in that budget is free to re-home the deploy leg to a cheaper harness.
