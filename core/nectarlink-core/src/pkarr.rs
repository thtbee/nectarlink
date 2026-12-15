// SPDX-License-Identifier: MPL-2.0
//! Publishes this device's home relay to the pkarr relay in Away mode, so a
//! paired device away from this network can find it by its ID.
//!
//! This takes the place of iroh's `PkarrPublisher`, which retries a failed
//! publish after 1 s, then 2 s, 3 s and so on with no cap and no jitter, and
//! starts again from 1 s each time a new one is made. The address lookups are
//! rebuilt whenever mDNS changes pace (every screen on and off on a phone), so
//! on a network where publishing fails a phone sent a fresh HTTPS request
//! every few seconds all day (#800). Here one publisher lives as long as Away
//! mode is on, failures back off exponentially up to [`RETRY_MAX`] with
//! jitter, and only a change of home relay is published early.

use std::time::Duration;

use iroh::{
    Endpoint,
    address_lookup::{
        AddressLookup, DEFAULT_PKARR_TTL, DEFAULT_REPUBLISH_INTERVAL, EndpointData, EndpointInfo,
        N0_DNS_PKARR_RELAY_PROD, N0_DNS_PKARR_RELAY_STAGING, PkarrRelayClient,
    },
};
use tokio::{sync::watch, time::Instant};
use tokio_util::sync::{CancellationToken, DropGuard};

use crate::Result;

/// The wait after the first failed publish; it doubles with each failure.
pub(crate) const RETRY_FIRST: Duration = Duration::from_secs(5);
/// The longest wait between failed publishes. A record published earlier
/// stays good meanwhile as long as the home relay hasn't changed.
pub(crate) const RETRY_MAX: Duration = Duration::from_secs(15 * 60);
/// How far a retry may move either way from its nominal wait, so devices
/// that lost the network together don't retry in step.
const JITTER: f64 = 0.2;
/// A new home relay is published after this long, so a burst of changes
/// (the network coming back) goes out once.
const SETTLE: Duration = Duration::from_secs(2);
/// A new home relay is never published sooner than this after the previous
/// attempt, so a relay that keeps flipping can't turn into a request loop.
pub(crate) const MIN_GAP: Duration = Duration::from_secs(30);
/// The longest one publish may take. iroh's HTTP client has no timeout of
/// its own, and a request stuck on a connection that went quiet would hold
/// up every publish after it.
const PUBLISH_TIMEOUT: Duration = Duration::from_secs(30);

/// The wait before the next attempt after `failures` failed ones in a row:
/// [`RETRY_FIRST`] doubled per failure up to [`RETRY_MAX`], moved by up to
/// [`JITTER`] either way. `jitter` is a random number in `0.0..1.0`.
pub(crate) fn retry_delay(failures: u32, jitter: f64) -> Duration {
    let doublings = failures.saturating_sub(1).min(16);
    let nominal = RETRY_FIRST.saturating_mul(1 << doublings).min(RETRY_MAX);
    nominal.mul_f64(1.0 + JITTER * (2.0 * jitter.clamp(0.0, 1.0) - 1.0))
}

/// The wait before publishing a home relay that just changed, given how long
/// ago the previous attempt was and how far off the next planned one is.
/// Brings that one forward, never closer than [`MIN_GAP`] after the previous
/// attempt.
pub(crate) fn change_wait(since_last_attempt: Option<Duration>, until_planned: Option<Duration>) -> Duration {
    let gap_left = since_last_attempt.map_or(Duration::ZERO, |since| MIN_GAP.saturating_sub(since));
    let wait = SETTLE.max(gap_left);
    until_planned.map_or(wait, |planned| planned.min(wait))
}

/// What goes to the pkarr relay for `data`: its relay URLs only (never the
/// IP addresses or the name LAN discovery announces), or nothing while there
/// is no home relay, which would only replace a good record with an empty one.
pub(crate) fn published_data(data: &EndpointData) -> Option<EndpointData> {
    let mut relays = EndpointData::default();
    for url in data.relay_urls() {
        relays.add_relay_url(url.clone());
    }
    relays.has_addrs().then_some(relays)
}

/// Publishes the home relay while it is alive; dropping it stops the task.
pub(crate) struct Publisher {
    endpoint_id: iroh::EndpointId,
    latest: watch::Sender<Option<EndpointInfo>>,
    _stop: DropGuard,
}

impl std::fmt::Debug for Publisher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Publisher").field("endpoint_id", &self.endpoint_id).finish_non_exhaustive()
    }
}

impl Publisher {
    /// Starts publishing for `endpoint`. Must be called inside its runtime.
    pub(crate) fn new(endpoint: &Endpoint) -> Result<Self> {
        let relay = if iroh::endpoint::force_staging_infra() {
            N0_DNS_PKARR_RELAY_STAGING
        } else {
            N0_DNS_PKARR_RELAY_PROD
        };
        let relay: url::Url = relay.parse().map_err(|e| crate::error::net_chain(&e))?;
        let resolver = endpoint.dns_resolver().map_err(crate::error::net)?.clone();
        let client = PkarrRelayClient::new(relay, endpoint.tls_config().clone(), resolver);
        let secret = endpoint.secret_key().clone();
        let (latest, rx) = watch::channel(None);
        let stop = CancellationToken::new();
        tokio::spawn(run(client, secret, rx, stop.clone()));
        Ok(Self { endpoint_id: endpoint.id(), latest, _stop: stop.drop_guard() })
    }
}

impl AddressLookup for Publisher {
    fn publish(&self, data: &EndpointData) {
        let Some(relays) = published_data(data) else { return };
        let info = EndpointInfo::from_parts(self.endpoint_id, relays);
        self.latest.send_if_modified(move |current| {
            if current.as_ref() == Some(&info) {
                false
            } else {
                *current = Some(info);
                true
            }
        });
    }
}

async fn run(
    client: PkarrRelayClient,
    secret: iroh::SecretKey,
    mut latest: watch::Receiver<Option<EndpointInfo>>,
    stop: CancellationToken,
) {
    let mut failures: u32 = 0;
    let mut last_attempt: Option<Instant> = None;
    let mut planned: Option<Instant> = None;
    loop {
        let at = planned;
        let due = async move {
            match at {
                Some(at) => tokio::time::sleep_until(at).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            _ = stop.cancelled() => return,
            changed = latest.changed() => {
                if changed.is_err() {
                    return;
                }
                let now = Instant::now();
                let wait = change_wait(
                    last_attempt.map(|t| now.saturating_duration_since(t)),
                    planned.map(|t| t.saturating_duration_since(now)),
                );
                planned = Some(now + wait);
                continue;
            }
            () = due => {}
        }
        let Some(info) = latest.borrow_and_update().clone() else {
            planned = None;
            continue;
        };
        last_attempt = Some(Instant::now());
        let result = tokio::select! {
            _ = stop.cancelled() => return,
            result = publish(&client, &secret, &info) => result,
        };
        match result {
            Ok(()) => {
                if failures > 0 {
                    tracing::info!(after = failures, "published the home relay to pkarr");
                }
                failures = 0;
                planned = Some(Instant::now() + DEFAULT_REPUBLISH_INTERVAL);
            }
            Err(error) => {
                failures = failures.saturating_add(1);
                let wait = retry_delay(failures, rand::random::<f64>());
                if failures == 1 {
                    tracing::info!(%error, retry_in = ?wait, "can't publish the home relay to pkarr");
                } else {
                    tracing::debug!(%error, failures, retry_in = ?wait, "can't publish the home relay to pkarr");
                }
                planned = Some(Instant::now() + wait);
            }
        }
    }
}

async fn publish(
    client: &PkarrRelayClient,
    secret: &iroh::SecretKey,
    info: &EndpointInfo,
) -> std::result::Result<(), String> {
    let packet = info.to_pkarr_signed_packet(secret, DEFAULT_PKARR_TTL).map_err(|e| e.to_string())?;
    within(PUBLISH_TIMEOUT, client.publish(&packet)).await
}

/// `publish` as a failure once it has taken longer than `limit`.
async fn within<E: std::fmt::Display>(
    limit: Duration,
    publish: impl Future<Output = std::result::Result<(), E>>,
) -> std::result::Result<(), String> {
    match tokio::time::timeout(limit, publish).await {
        Ok(result) => result.map_err(|e| e.to_string()),
        Err(_) => Err(format!("no answer in {} s", limit.as_secs())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_publish_that_never_answers_fails_in_time() {
        let stuck = std::future::pending::<std::result::Result<(), String>>();
        assert!(within(Duration::from_millis(20), stuck).await.is_err());
        assert_eq!(within(Duration::from_secs(5), async { Ok::<(), String>(()) }).await, Ok(()));
        assert_eq!(
            within(Duration::from_secs(5), async { Err::<(), _>("refused") }).await,
            Err("refused".to_owned())
        );
    }

    #[test]
    fn failures_back_off_exponentially_up_to_a_cap() {
        assert_eq!(retry_delay(1, 0.5), RETRY_FIRST);
        assert_eq!(retry_delay(2, 0.5), RETRY_FIRST * 2);
        assert_eq!(retry_delay(3, 0.5), RETRY_FIRST * 4);
        assert_eq!(retry_delay(9, 0.5), RETRY_MAX);
        assert_eq!(retry_delay(u32::MAX, 0.5), RETRY_MAX);
        // 0 is treated as the first failure, never as no wait.
        assert_eq!(retry_delay(0, 0.5), RETRY_FIRST);
    }

    fn about(actual: Duration, expected: Duration) -> bool {
        actual.abs_diff(expected) < Duration::from_millis(1)
    }

    #[test]
    fn jitter_stays_within_a_fifth_either_way() {
        for failures in [1, 4, 40] {
            let nominal = retry_delay(failures, 0.5);
            assert!(about(retry_delay(failures, 0.0), nominal.mul_f64(0.8)));
            assert!(about(retry_delay(failures, 1.0), nominal.mul_f64(1.2)));
            assert!(about(retry_delay(failures, 7.0), nominal.mul_f64(1.2)), "out of range is clamped");
            assert!(about(retry_delay(failures, -1.0), nominal.mul_f64(0.8)), "out of range is clamped");
        }
    }

    #[test]
    fn a_day_of_failures_is_a_few_requests_an_hour() {
        // iroh's own publisher made about 400 attempts in 24 hours of failures
        // (1 s, 2 s, 3 s...), more each time it was rebuilt.
        let day = Duration::from_secs(24 * 3600);
        let mut elapsed = Duration::ZERO;
        let mut attempts = 0u32;
        while elapsed < day {
            attempts += 1;
            elapsed += retry_delay(attempts, 0.5);
        }
        assert!(attempts <= 110, "{attempts} attempts in a day");
    }

    #[test]
    fn a_new_relay_is_published_soon_but_not_in_a_loop() {
        // Nothing tried yet: after the settle time.
        assert_eq!(change_wait(None, None), SETTLE);
        // Tried long ago: after the settle time too.
        assert_eq!(change_wait(Some(Duration::from_secs(600)), Some(Duration::from_secs(240))), SETTLE);
        // Tried 10 s ago: not before MIN_GAP has passed since.
        assert_eq!(change_wait(Some(Duration::from_secs(10)), None), MIN_GAP - Duration::from_secs(10));
        // A planned attempt that's sooner anyway stays.
        assert_eq!(
            change_wait(Some(Duration::from_secs(10)), Some(Duration::from_secs(1))),
            Duration::from_secs(1)
        );
        // A long backoff is cut short by a real change, within MIN_GAP.
        assert_eq!(
            change_wait(Some(Duration::from_secs(5)), Some(RETRY_MAX)),
            MIN_GAP - Duration::from_secs(5)
        );
    }

    #[test]
    fn only_relays_are_published_and_never_an_empty_record() {
        let addr: std::net::SocketAddr = "192.168.1.20:4433".parse().unwrap();
        let relay: iroh::RelayUrl = "https://relay.example.org./".parse().unwrap();

        let lan_only = EndpointData::from_iter([iroh::TransportAddr::Ip(addr)])
            .with_user_data("Bee's phone".parse().unwrap());
        assert!(published_data(&lan_only).is_none());

        let both = EndpointData::from_iter([
            iroh::TransportAddr::Ip(addr),
            iroh::TransportAddr::Relay(relay.clone()),
        ])
        .with_user_data("Bee's phone".parse().unwrap());
        let published = published_data(&both).expect("the relay is published");
        assert_eq!(published.relay_urls().collect::<Vec<_>>(), vec![&relay]);
        assert_eq!(published.ip_addrs().count(), 0);
        assert!(published.user_data().is_none(), "the device name stays on the LAN");
    }
}
