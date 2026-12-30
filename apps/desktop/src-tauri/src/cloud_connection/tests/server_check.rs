//! Saving an address checks it against `GET /api/v1/server`, and deployments under different
//! context roots of one host keep separate sign-ins.

use std::time::Duration;

use ora_contracts::{CloudConnection, CloudRevocation, CloudSession};
use pretty_assertions::assert_eq;

use super::super::api::{CallError, ServerIdentity};
use super::super::secret::SessionToken;
use super::super::secure_store::StoredSession;
use super::super::service::Timing;
use super::fakes::BrowserAction;
use super::{SERVER, alice, configured, eventually, harness};

const ALPHA: &str = "https://cloud.example/ora-alpha";
const BETA: &str = "https://cloud.example/ora-beta";

/// The public error code `set_server` failed with, or `saved` when it succeeded.
async fn outcome(h: &super::Harness, address: &str) -> String {
    match h.service.set_server(Some(address.to_owned())).await {
        Ok(_) => "saved".to_owned(),
        Err(error) => error.public_error().code().to_owned(),
    }
}

/// An address is saved only when the server there names itself and its own base address; the
/// published address is compared after the same normalization, so another spelling still matches.
#[tokio::test(flavor = "multi_thread")]
async fn saves_only_an_address_the_server_confirms() {
    let h = harness(None, None, BrowserAction::Record, Timing::default());
    let answer = |identity: Result<ServerIdentity, CallError>| {
        *h.api.identity.lock().expect("identity") = Some(identity);
    };
    let ora_server = |public_url: &str| {
        Ok(ServerIdentity {
            product: "ora-server".to_owned(),
            public_url: public_url.to_owned(),
        })
    };
    let mut outcomes = Vec::new();

    answer(Err(CallError::Unreachable("refused".to_owned())));
    outcomes.push(outcome(&h, ALPHA).await);
    // A 404, or a page that is not the contract's JSON: a page link or another system.
    answer(Err(CallError::Request("server answered 404".to_owned())));
    outcomes.push(outcome(&h, &format!("{ALPHA}/desktop")).await);
    answer(Ok(ServerIdentity {
        product: "something-else".to_owned(),
        public_url: ALPHA.to_owned(),
    }));
    outcomes.push(outcome(&h, ALPHA).await);
    // The root's server answering for a path under it, as a fallback page might.
    answer(ora_server("https://cloud.example"));
    outcomes.push(outcome(&h, ALPHA).await);
    answer(ora_server("not a url"));
    outcomes.push(outcome(&h, ALPHA).await);
    assert_eq!(*h.setting.address.lock().expect("address"), None);

    answer(ora_server("https://Cloud.Example:443/ora-alpha/"));
    outcomes.push(outcome(&h, "cloud.example/ora-alpha/").await);
    assert_eq!(
        outcomes,
        vec![
            "cloud_server_unreachable",
            "cloud_server_not_recognized",
            "cloud_server_not_recognized",
            "cloud_server_not_recognized",
            "cloud_server_not_recognized",
            "saved",
        ]
    );
    assert_eq!(
        (
            h.service.connection().await,
            h.setting.address.lock().expect("address").clone(),
        ),
        (
            CloudConnection::Configured {
                server: ALPHA.to_owned(),
                session: CloudSession::SignedOut { failure: None },
            },
            Some(ALPHA.to_owned()),
        )
    );
    assert!(
        h.api
            .calls
            .lock()
            .expect("calls")
            .contains(&format!("identify {ALPHA}/desktop -"))
    );
}

/// Forgetting the address or keeping the same one never asks the server.
#[tokio::test(flavor = "multi_thread")]
async fn clearing_or_keeping_the_address_skips_the_check() {
    let h = harness(Some(SERVER), None, BrowserAction::Record, Timing::default());
    eventually(
        &h.service,
        configured(CloudSession::SignedOut { failure: None }),
    )
    .await;
    *h.api.identity.lock().expect("identity") =
        Some(Err(CallError::Unreachable("offline".to_owned())));
    let kept = h
        .service
        .set_server(Some(format!("{SERVER}/")))
        .await
        .map(|response| response.connection);
    let cleared = h
        .service
        .set_server(None)
        .await
        .map(|response| response.connection);
    assert_eq!(
        (kept.ok(), cleared.ok()),
        (
            Some(configured(CloudSession::SignedOut { failure: None })),
            Some(CloudConnection::NotConfigured)
        )
    );
}

/// Two deployments on one host are two servers: moving from one to the other signs out of the
/// first only, and the second's stored sign-in is picked up as its own.
#[tokio::test(flavor = "multi_thread")]
async fn deployments_under_different_roots_keep_separate_sign_ins() {
    let h = harness(
        Some(ALPHA),
        Some("ora_dt_alpha"),
        BrowserAction::Record,
        Timing {
            focus_check_interval: Duration::ZERO,
            ..Timing::default()
        },
    );
    h.store.entries.lock().expect("entries").insert(
        BETA.to_owned(),
        StoredSession {
            token: SessionToken::new("ora_dt_beta".to_owned()),
            account: alice(),
        },
    );
    eventually(
        &h.service,
        CloudConnection::Configured {
            server: ALPHA.to_owned(),
            session: CloudSession::SignedIn { account: alice() },
        },
    )
    .await;
    let moved = h
        .service
        .set_server(Some(BETA.to_owned()))
        .await
        .expect("switch");
    assert_eq!(
        (
            moved.revocation,
            h.store.token(ALPHA),
            h.store.token(BETA),
            h.api
                .calls
                .lock()
                .expect("calls")
                .contains(&format!("logout {ALPHA} ora_dt_alpha")),
        ),
        (
            Some(CloudRevocation::Confirmed),
            None,
            Some("ora_dt_beta".to_owned()),
            true,
        )
    );
    // The shared entry for the second deployment is adopted on the next focus check.
    h.service.window_focused();
    eventually(
        &h.service,
        CloudConnection::Configured {
            server: BETA.to_owned(),
            session: CloudSession::SignedIn { account: alice() },
        },
    )
    .await;
}
